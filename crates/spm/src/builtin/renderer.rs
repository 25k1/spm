use super::{FULL_PERCENT, low8, low16, s8, s16};
use crate::bytes::ByteReader;
use crate::error::DataError;
use crate::pack::ResourcePack;
use crate::synthesis::levels::NEUTRAL_TUNE;

const FIRST_UNVOICED: u8 = 0x7b;
const FIRST_NOISE: u8 = 0xa9;
const CYCLE: u16 = 0x5622;
const SECOND_OSCILLATOR_PHASE: u16 = 0x2b11;
const SAMPLE_DATA_OFFSET: i32 = 0x2b;
const PAUSE_RATE: i32 = 10000;
const PAUSE_BLOCK: i64 = 1000;
const INITIAL_PITCH: u8 = 0x65;
const INITIAL_CLASS: u8 = 0x14;
const IDLE_ECHO: u8 = 0x40;
const SILENT_FILTER: u16 = 0xffff;
const NOISE_TAPS: i32 = 0x2d;
const ECHO_SIZE: usize = 0x8000;

#[derive(Debug, Clone)]
pub(super) struct Bank {
    samples: Vec<u8>,
    pub(super) lengths: [u16; 256],
    offsets: [u16; 256],
    pub(super) short_length: u8,
}

#[derive(Debug, Clone)]
pub(super) struct RenderTables {
    pub(super) banks: [Bank; 2],
    noise_filters: Vec<u16>,
    amplitude: u16,
    pause_units: u16,
    noise_mode: u8,
    plain_mix: bool,
}

fn words(bytes: &[u8]) -> Result<[u16; 256], DataError> {
    if bytes.len() != 512 {
        return Err(DataError::new("damaged renderer tables"));
    }
    let mut out = [0; 256];
    for (o, pair) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
        *o = u16::from_le_bytes(*pair);
    }
    Ok(out)
}

impl RenderTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let bank = |k: usize| -> Result<Bank, DataError> {
            let name = format!("builtin.bank.{k}");
            let samples = pack.bytes(&name)?;
            if samples.len() != 0x10000 {
                return Err(DataError::new("damaged waveform bank"));
            }
            Ok(Bank {
                samples: samples.to_vec(),
                lengths: words(pack.bytes(&format!("{name}.lengths"))?)?,
                offsets: words(pack.bytes(&format!("{name}.offsets"))?)?,
                short_length: 0,
            })
        };
        let mut banks = [bank(0)?, bank(1)?];
        let mut r = ByteReader::new(pack.bytes("builtin.render")?);
        let amplitude = r.u16()?;
        let pause_units = r.u16()?;
        let noise_mode = r.u8()?;
        let plain_mix = r.u8()? != 0;
        banks[0].short_length = r.u8()?;
        banks[1].short_length = r.u8()?;
        let filters = pack.bytes("builtin.noise_filters")?;
        let noise_filters = filters.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
        Ok(Self { banks, noise_filters, amplitude, pause_units, noise_mode, plain_mix })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Element {
    pub(super) code: u8,
    pub(super) pitch_class: u8,
    pub(super) duration: u16,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PitchSegment {
    pub(super) start: u8,
    pub(super) step: u8,
    pub(super) period: u16,
}

pub(super) type Contour = [PitchSegment; 16];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct VoiceSetup {
    pub(super) bank: i32,
    pub(super) register_low: i32,
    pub(super) register_high: i32,
    pub(super) timbre: i32,
    pub(super) tune: u16,
    pub(super) melody_numerator: u16,
    pub(super) melody_denominator: u16,
    pub(super) echo: u16,
}

#[derive(Debug, Clone)]
struct State {
    mix: u16,
    step: [u16; 2],
    phase: [u16; 2],
    position: [u16; 2],
    current: u16,
    next: u16,
    limit: u16,
    weight: u16,
    cross_weight: u16,
    last_first: u16,
    last_second: u16,
    voiced: bool,
    filter_a: u16,
    filter_b: u16,
    pitch: u8,
    pause_clock: u16,
    echo_position: u16,
    echo: Box<[u8]>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            mix: 0,
            step: [0; 2],
            phase: [0; 2],
            position: [0; 2],
            current: 0,
            next: 0,
            limit: 0,
            weight: 0,
            cross_weight: 0,
            last_first: 0,
            last_second: 0,
            voiced: false,
            filter_a: 0,
            filter_b: 0,
            pitch: 0,
            pause_clock: 0,
            echo_position: 0,
            echo: vec![0; ECHO_SIZE].into_boxed_slice(),
        }
    }
}

fn odd_parity(mut v: i32) -> bool {
    let mut odd = false;
    while v != 0 {
        odd ^= v & 1 != 0;
        v >>= 1;
    }
    odd
}

fn sar(v: i32, n: i32) -> i32 {
    s16(v) >> n
}

fn tune_offset(tune: u16) -> i32 {
    i32::from(tune) - NEUTRAL_TUNE
}

#[derive(Debug, Clone, Default)]
pub(super) struct Renderer {
    s: State,
}

impl Renderer {
    fn emit(s: &mut State, voice: &VoiceSetup, out: &mut Vec<u8>) {
        let mut b = ((i32::from(s.mix) >> 8) + 0x80) & 0xff;
        let at = s.echo_position;
        if voice.echo == 0 {
            s.echo[usize::from(at & 0x7fff)] = IDLE_ECHO;
            s.echo_position = at.wrapping_add(1);
        } else {
            b >>= 1;
            s.echo[usize::from(at & 0x7fff)] = low8(b);
            s.echo_position = at.wrapping_add(1);
            let back = (i32::from(s.echo_position) - i32::from(voice.echo)) & 0x7fff;
            b = (b + i32::from(s.echo[super::index(back)])) & 0xff;
        }
        out.push(low8(b));
    }

    fn noise_sample(s: &mut State, t: &RenderTables, voice: &VoiceSetup, out: &mut Vec<u8>) {
        let leave_voicing = |s: &mut State| {
            if s.voiced {
                s.voiced = false;
                s.filter_a = 0;
            }
        };
        if t.noise_mode == 0 {
            leave_voicing(s);
            s.filter_a = s.filter_b;
            s.mix = low16(s16(i32::from(s.mix)) / 2);
            s.filter_b = s.mix;
            s.mix = s.mix.wrapping_add(s.filter_a);
        } else if t.noise_mode == 2 {
            leave_voicing(s);
            s.mix = low16(s16(i32::from(s.filter_a)) / 2 + s16(i32::from(s.mix)) / 2);
            s.filter_a = s.mix;
        }
        Self::emit(s, voice, out);
    }

    pub(super) fn pulse(&mut self, voice: &VoiceSetup, out: &mut Vec<u8>) {
        self.s.mix = 0;
        Self::emit(&mut self.s, voice, out);
    }

    pub(super) fn pause(&mut self, t: &RenderTables, voice: &VoiceSetup, percent: i32, out: &mut Vec<u8>) {
        if t.pause_units == 0 || t.pause_units >= 0x8000 {
            return;
        }
        let cycles = (i64::from(t.pause_units) + 1) * PAUSE_BLOCK * i64::from(percent) / i64::from(FULL_PERCENT);
        let s = &mut self.s;
        for _ in 0..cycles {
            while s.pause_clock <= CYCLE {
                s.pause_clock = low16(i32::from(s.pause_clock) + PAUSE_RATE + tune_offset(voice.tune));
                s.mix = 0;
                Self::noise_sample(s, t, voice, out);
            }
            s.pause_clock = s.pause_clock.wrapping_sub(CYCLE);
        }
    }

    pub(super) fn clear_echo(&mut self) {
        self.s.echo.fill(IDLE_ECHO);
    }

    pub(super) fn render(
        &mut self,
        t: &RenderTables,
        elements: &[Element],
        contour: &Contour,
        voice: &VoiceSetup,
        out: &mut Vec<u8>,
        starts: Option<&mut Vec<usize>>,
    ) {
        let bank = &t.banks[super::index(voice.bank & 1)];
        Pass { s: &mut self.s, t, bank, elements, contour, voice, out, starts, i: 0, class: INITIAL_CLASS, period: 0, full: 0 }.run();
    }
}

struct Pass<'a> {
    s: &'a mut State,
    t: &'a RenderTables,
    bank: &'a Bank,
    elements: &'a [Element],
    contour: &'a Contour,
    voice: &'a VoiceSetup,
    out: &'a mut Vec<u8>,
    starts: Option<&'a mut Vec<usize>>,
    i: usize,
    class: u8,
    period: u16,
    full: u16,
}

impl Pass<'_> {
    fn run(&mut self) {
        self.s.mix = 0;
        self.s.weight = 0;
        self.s.cross_weight = 0;
        self.s.pitch = INITIAL_PITCH;
        self.full = self.t.amplitude;
        self.s.phase = [0, SECOND_OSCILLATOR_PHASE];
        self.i = 0;
        while self.i < self.elements.len() {
            if let Some(starts) = &mut self.starts {
                starts.push(self.out.len());
            }
            let code = self.elements[self.i].code;
            if code < FIRST_UNVOICED {
                self.voiced(code);
            } else if code < FIRST_NOISE {
                self.unvoiced(code);
            } else {
                self.noise(code);
            }
            self.i += 1;
        }
    }

    fn pointer(&self, code: u8) -> i32 {
        SAMPLE_DATA_OFFSET + i32::from(self.bank.offsets[usize::from(code)])
    }

    fn sample(&self, at: i32) -> i32 {
        s8(i32::from(self.bank.samples[super::index(at & 0xffff)]))
    }

    fn retune(&mut self) {
        let v = self.voice;
        let x = 0x100 - ((0xa9 - v.register_low * 0x14) + (v.register_high * 9 + v.timbre - 4) * 2);
        let mut rate = s8(x);
        if rate == 0 {
            rate = 1;
        }
        let step = low16(1_000_000 / rate + tune_offset(v.tune));
        self.s.step[0] = step;
        let denominator = s16(i32::from(v.melody_denominator));
        if denominator != 0 {
            self.s.step[1] = low16(s16(i32::from(step)) * s16(i32::from(v.melody_numerator)) / denominator);
        }
    }

    fn enter_class(&mut self) {
        let c = self.elements[self.i].pitch_class;
        if c != self.class {
            self.class = c;
            let segment = self.contour[usize::from(c & 15)];
            self.s.pitch = segment.start;
            self.period = segment.period;
        }
    }

    fn tick(&mut self) {
        self.period = self.period.wrapping_sub(1);
        if self.period != 0 {
            return;
        }
        let segment = self.contour[usize::from(self.class & 15)];
        self.period = segment.period;
        self.s.pitch = self.s.pitch.wrapping_add(segment.step);
        self.retune();
    }

    fn voice_sample(&mut self) {
        if !self.s.voiced {
            self.s.voiced = true;
            self.s.last_first = 0;
            self.s.last_second = 0;
        }
        self.s.mix = self.s.last_first;
        let plain = self.t.plain_mix;
        for k in 0..2 {
            let pos = i32::from(self.s.position[k]);
            let limit = i32::from(self.s.limit);
            let mut v = 0;
            if pos < limit {
                v = (self.sample(i32::from(self.s.current) + pos) + 3) * i32::from(self.s.weight);
            }
            if self.s.cross_weight != 0 && pos < limit {
                v += (self.sample(i32::from(self.s.next) + pos) + 3) * i32::from(self.s.cross_weight);
            }
            v &= 0xffff;
            if k == 0 {
                self.s.last_first = low16(v);
                self.s.mix = if plain { low16(v) } else { low16(i32::midpoint(s16(v), s16(i32::from(self.s.mix))) + s16(i32::from(self.s.last_second))) };
            } else {
                if !plain {
                    v = s16(v) / 2;
                }
                self.s.last_second = low16(v);
                self.s.mix = low16(i32::from(self.s.mix) + v);
            }
        }
        let short_length = self.bank.short_length;
        for k in 0..2 {
            self.s.phase[k] = self.s.phase[k].wrapping_add(self.s.step[k]);
            while self.s.phase[k] >= CYCLE {
                self.s.phase[k] = self.s.phase[k].wrapping_sub(CYCLE);
                let pos = self.s.position[k].wrapping_add(1);
                self.s.position[k] = pos;
                let limit = self.s.limit;
                if (u16::from(self.s.pitch) < pos && u16::from(short_length) > limit) || (pos > limit && u16::from(short_length) < limit) {
                    self.s.position[k] = 0;
                }
            }
        }
        Renderer::emit(self.s, self.voice, self.out);
    }

    fn begin_element(&mut self, code: u8, reset: bool) {
        if reset {
            self.s.position = [0, 0];
        }
        self.s.current = low16(self.pointer(code));
        self.s.limit = low16(i32::from(self.bank.lengths[usize::from(code)]) - 7);
        self.enter_class();
        self.retune();
    }

    fn voiced(&mut self, code: u8) {
        let p = self.pointer(code);
        let full = self.full;
        let reset = (self.s.weight == full && p != i32::from(self.s.current))
            || (self.s.cross_weight == full && p != i32::from(self.s.next))
            || (self.s.weight == 0 && self.s.cross_weight == 0);
        let following = self.elements.get(self.i + 1).map_or(0, |e| e.code);
        self.s.next = low16(self.pointer(following));
        self.begin_element(code, reset);
        let duration = self.elements[self.i].duration;
        let mut n = duration;
        loop {
            let d = s16(i32::from(duration));
            let w = if d == 0 { 0 } else { s16(i32::from(n)) * s16(i32::from(full)) / d };
            self.s.weight = low16(w);
            self.s.cross_weight = low16(i32::from(full) - w);
            self.voice_sample();
            self.voice_sample();
            self.tick();
            n = n.wrapping_sub(1);
            if n == 0 {
                break;
            }
        }
        self.s.weight = 0;
        self.s.cross_weight = full;
    }

    fn unvoiced(&mut self, code: u8) {
        let p = self.pointer(code);
        let full = self.full;
        let reset = self.s.weight == full || (self.s.cross_weight == full && p != i32::from(self.s.next)) || (self.s.weight == 0 && self.s.cross_weight == 0);
        self.begin_element(code, reset);
        let mut n = self.elements[self.i].duration;
        self.s.weight = full;
        self.s.cross_weight = 0;
        let short_length = u16::from(self.bank.short_length);
        loop {
            self.voice_sample();
            self.voice_sample();
            self.tick();
            n = n.saturating_sub(1);
            let after = i32::from(self.s.position[0]) + 1;
            if n == 0 && short_length > self.s.limit && after >= i32::from(self.s.pitch) {
                break;
            }
            if after < i32::from(self.s.limit) {
                continue;
            }
            if short_length > self.s.limit {
                continue;
            }
            break;
        }
        if n == 0 {
            for _ in 0..5 {
                self.voice_sample();
            }
        }
        self.s.weight = 0;
        self.s.cross_weight = 0;
    }

    fn noise(&mut self, code: u8) {
        let k = super::index(((i32::from(code) - i32::from(FIRST_NOISE)) * 2) & 0xff);
        self.s.weight = 0;
        self.s.cross_weight = 0;
        self.s.filter_a = 0;
        let filter = |at: usize| self.t.noise_filters.get(at).copied().unwrap_or(SILENT_FILTER);
        let c1 = filter(k + 1);
        let c0 = s16(i32::from(filter(k)));
        let mut n = self.elements[self.i].duration;
        if c1 == SILENT_FILTER {
            while n != 0 {
                self.s.mix = 0;
                Renderer::emit(self.s, self.voice, self.out);
                Renderer::emit(self.s, self.voice, self.out);
                n -= 1;
            }
            return;
        }
        let (mut y2, mut y1, mut y0, mut lfsr) = (0i32, 0i32, 0i32, 0xffi32);
        let shift = i32::from(c1 & 0xff);
        let mut remaining = s16(i32::from(n));
        let soft = c1 & 0x8000 != 0;
        loop {
            if odd_parity(lfsr & NOISE_TAPS) {
                lfsr |= 0x8000;
            }
            lfsr >>= 1;
            let excitation = sar(lfsr, 2);
            let mut damp = sar(y0, 1);
            damp = (damp + sar(damp, 2)) & 0xffff;
            if !soft {
                damp = (damp + sar(damp, 2)) & 0xffff;
            }
            let t = s16(s16(y1) * 2 - s16(y2));
            let high = ((t * c0) >> 16) & 0xffff;
            let dx = (high * 2 - damp) & 0xffff;
            y2 = excitation & 0xffff;
            let y = (excitation + dx) & 0xffff;
            y0 = y1;
            y1 = y;
            self.s.mix = low16(if shift < 16 {
                sar(y, shift & 0x1f)
            } else if y & 0x8000 != 0 {
                -1
            } else {
                0
            });
            Renderer::noise_sample(self.s, self.t, self.voice, self.out);
            Renderer::noise_sample(self.s, self.t, self.voice, self.out);
            remaining -= 1;
            if remaining < 0 {
                break;
            }
        }
    }
}
