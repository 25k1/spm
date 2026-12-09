use std::collections::HashMap;
use std::collections::hash_map::Entry;

use super::{index, wrap16};
use crate::error::DataError;
use crate::pack::ResourcePack;

const WORK_SIZE: i32 = 0x50000;
const OUTPUT_BASE: i32 = 0x1400;
const HEADER_BYTES: i32 = 5;
const SILENCE: u8 = 0x80;
const PAUSE_LENGTH: usize = 0x800;
const FADE_SAMPLES: usize = 32;
const FULL_PERCENT: usize = 100;
const MIN_PERIOD_GAP: i32 = 0x1e;
const TICKS: i32 = 0x60;
pub(super) const RECORD_SIZE: usize = 13;

fn name_key(name: &[u8]) -> i32 {
    let mut p = 0;
    while p < name.len() && name[p] == b' ' {
        p += 1;
    }
    let mut negative = false;
    if p < name.len() && (name[p] == b'+' || name[p] == b'-') {
        negative = name[p] == b'-';
        p += 1;
    }
    let mut k: i32 = 0;
    let mut any = false;
    while p < name.len() && name[p].is_ascii_digit() {
        k = k.wrapping_mul(10).wrapping_add(i32::from(name[p] - b'0'));
        p += 1;
        any = true;
    }
    if !any {
        return 0;
    }
    if negative { k.wrapping_neg() } else { k }
}

fn interpolate(pa: i32, pb: i32, t: i32, n: i32) -> i32 {
    wrap16(wrap16(pb.wrapping_sub(pa).wrapping_mul(t)) / n + pa)
}

fn total(pa: i32, pb: i32, n: i32) -> i32 {
    let mut t = 0;
    for c in 0..n {
        t = wrap16(t + interpolate(pa, pb, c, n));
    }
    t
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Record {
    pub(super) name: Vec<u8>,
    pub(super) duration: i16,
    pub(super) pitch_start: i16,
    pub(super) pitch_end: i16,
}

impl Record {
    pub(super) fn parse(b: &[u8]) -> Self {
        let name = &b[..7];
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        Self { name: name[..end].to_vec(), duration: le16(b, 7).cast_signed(), pitch_start: le16(b, 9).cast_signed(), pitch_end: le16(b, 11).cast_signed() }
    }
}

#[derive(Debug, Clone, Copy)]
struct Unit {
    offset: i32,
    size: i32,
}

#[derive(Debug, Clone)]
pub(super) struct UnitTables {
    samples: Box<[u8]>,
    index: HashMap<i32, Unit>,
    tail: [u8; 0x68],
    codes: [u16; 100],
}

impl UnitTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let samples = pack.bytes("dictor.units")?.into();
        let list = pack.bytes("dictor.unit_index")?;
        let mut index = HashMap::new();
        for record in list.as_chunks::<12>().0 {
            let key = le32(record, 0).cast_signed();
            if let Entry::Vacant(e) = index.entry(key) {
                e.insert(Unit { offset: le32(record, 4).cast_signed(), size: le32(record, 8).cast_signed() });
            }
        }
        let damaged = || DataError::new("damaged Диктор tables");
        let tail = pack.bytes("dictor.phrase_tail")?.try_into().map_err(|_| damaged())?;
        let code_bytes = pack.bytes("dictor.unit_codes")?;
        if code_bytes.len() != 200 {
            return Err(damaged());
        }
        let mut codes = [0; 100];
        for (c, b) in codes.iter_mut().zip(code_bytes.as_chunks::<2>().0) {
            *c = u16::from_le_bytes(*b);
        }
        Ok(Self { samples, index, tail, codes })
    }

    fn find(&self, key: i32) -> Option<Unit> {
        self.index.get(&key).copied()
    }

    fn sample_bytes(&self, u: Unit) -> i32 {
        let bytes = u.size.wrapping_add(u.size & 1);
        match usize::try_from(u.offset) {
            Ok(o) if o < self.samples.len() => bytes.min(i32::try_from(self.samples.len() - o).unwrap_or(i32::MAX)),
            _ => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct UnitSynthesizer {
    work: Box<[u8]>,
}

impl UnitSynthesizer {
    pub(super) fn new() -> Self {
        Self { work: vec![0; index(WORK_SIZE)].into_boxed_slice() }
    }

    fn resolve(t: &UnitTables, name: &[u8]) -> Vec<u8> {
        if t.find(name_key(name)).is_some() {
            return name.to_vec();
        }
        if name.starts_with(b"87") {
            return b"951111".to_vec();
        }
        if name.starts_with(b"89") {
            return b"991111".to_vec();
        }
        let k = if name.is_empty() { 0 } else { name_key(name) / 10000 };
        let code = t.codes[usize::try_from(k).ok().filter(|&k| k < 100).unwrap_or(0)];
        let [lo, hi] = code.to_le_bytes();
        let mut out = name[..name.len().min(2)].to_vec();
        out.extend([hi / 16 + b'0', hi % 16 + b'0', lo / 16 + b'0', lo % 16 + b'0']);
        if name.len() > 6 {
            out.extend_from_slice(&name[6..]);
        }
        out
    }

    fn copy_words(&mut self, dst: i32, src: i32, n: i32) {
        if n <= 0 {
            return;
        }
        let in_range = |at: i32, len: i32| at >= 0 && at + len <= WORK_SIZE;
        let mut i = 0;
        while i < n - 1 {
            let ok = in_range(src + i, 2);
            let a = if ok { self.work[index(src + i)] } else { SILENCE };
            let b = if ok { self.work[index(src + i + 1)] } else { SILENCE };
            if in_range(dst + i, 2) {
                self.work[index(dst + i)] = a;
                self.work[index(dst + i + 1)] = b;
            }
            i += 2;
        }
        if n & 1 != 0 && in_range(dst + n - 1, 1) {
            self.work[index(dst + n - 1)] = if in_range(src + n - 1, 1) { self.work[index(src + n - 1)] } else { SILENCE };
        }
    }

    fn fill(&mut self, at: i32, n: i32, value: u8) {
        let from = at.clamp(0, WORK_SIZE);
        let to = at.saturating_add(n).clamp(0, WORK_SIZE);
        if to > from {
            self.work[index(from)..index(to)].fill(value);
        }
    }

    #[expect(clippy::too_many_arguments)]
    fn period(&mut self, t: &UnitTables, dst: i32, src: i32, marks: &[i16], tick: i32, k: i32, pa: i32, pb: i32, n: i32) -> i32 {
        let p = interpolate(pa, pb, tick, n);
        let have = wrap16(i32::from(marks[index(k + 1)]) - i32::from(marks[index(k)]));
        if have >= p {
            self.copy_words(dst, src, p);
            return p;
        }
        let gap = p - have;
        self.copy_words(dst, src, have);
        let from_tail = gap.min(0x68);
        for i in 0..from_tail {
            let at = dst + have + i;
            if (0..WORK_SIZE).contains(&at) {
                self.work[index(at)] = t.tail[index(i)];
            }
        }
        if gap > from_tail {
            self.fill(dst + have + from_tail, gap - from_tail, SILENCE);
        }
        p
    }

    fn emit_periods(&mut self, t: &UnitTables, order: impl Iterator<Item = i32>, marks: &[i16], pa: i32, pb: i32, n: i32) -> i32 {
        let (mut out, mut dst) = (0i32, OUTPUT_BASE);
        for (tick, k) in (0..).zip(order) {
            let r = self.period(t, dst, i32::from(marks[index(k)]), marks, tick, k, pa, pb, n);
            out = out.wrapping_add(r);
            dst = dst.wrapping_add(r);
        }
        wrap16(out)
    }

    fn periods(t: &UnitTables, u: Unit) -> (Vec<i16>, i32) {
        // The size in the index can be odd. Pitch marks are stored as complete words.
        let count = t.sample_bytes(u).max(0) / 2;
        let mut marks = vec![0; index(count) + 8];
        let start = index(u.offset);
        for (i, m) in marks.iter_mut().enumerate().take(index(count)) {
            *m = le16(&t.samples, start + 2 * i).cast_signed();
        }
        (marks, (count - 1).max(0))
    }

    #[expect(clippy::many_single_char_names)]
    fn synthesize(&mut self, t: &UnitTables, r: &Record) -> i32 {
        let absolute = r.name.first().is_some_and(|&c| c >= b'8');
        let percent = if absolute { 100 } else { i32::from(r.duration) };
        let millis = if absolute { i32::from(r.duration) } else { 0 };
        let name = Self::resolve(t, &r.name);
        let key = name_key(&name);
        let Some(samples) = t.find(key) else { return -1 };
        self.fill(0, OUTPUT_BASE, SILENCE);
        let size = samples.size;
        let bytes = t.sample_bytes(samples).min(WORK_SIZE);
        let start = index(samples.offset.max(0));
        self.work[..index(bytes)].copy_from_slice(&t.samples[start..start + index(bytes)]);
        let marks_unit = t.find(key.wrapping_neg());
        let Some(marks_unit) = marks_unit.filter(|_| r.pitch_start != 0 && r.pitch_end != 0) else {
            let n = wrap16(size.wrapping_sub(HEADER_BYTES).wrapping_mul(percent.min(100)) / 100);
            self.copy_words(OUTPUT_BASE, HEADER_BYTES, n);
            return n;
        };
        let (mut marks, mut used) = Self::periods(t, marks_unit);
        let mut k = 0;
        while used > k {
            if wrap16(i32::from(marks[index(k + 1)]) - i32::from(marks[index(k)])) >= MIN_PERIOD_GAP {
                k += 1;
                continue;
            }
            let mut i = k;
            while used > i {
                marks[index(i)] = marks[index(i + 1)];
                i += 1;
            }
            marks[index(i)] = 0;
            used = (used - 1).max(0);
            k += 1;
        }
        let span = if used != 0 { wrap16(i32::from(marks[index(used)]) - i32::from(marks[0])) } else { wrap16(size.wrapping_sub(HEADER_BYTES)) };
        let length = wrap16(if millis == 0 { span * percent / 100 } else { millis * 100 * 10 / TICKS });
        let pa = 1_000_000 / i32::from(r.pitch_start) / TICKS;
        let pb = 1_000_000 / i32::from(r.pitch_end) / TICKS;
        let twice = wrap16(length * 2);
        let sum = pa + pb;
        let n = if sum == 0 { 2 } else { twice / sum + i32::from(twice % sum != 0) }.max(2);
        if used < n {
            let n = if total(pa, pb, n) < length { n + 1 } else { n };
            let (extra, half) = (n - used, used / 2);
            let order = (0..half).chain((0..extra).map(|_| half)).chain(half..used);
            self.emit_periods(t, order, &marks, pa, pb, n)
        } else {
            let n = if total(pa, pb, n) < length { n + 1 } else { n };
            let (skip, half) = (used - n, n / 2);
            let order = (0..half).chain(half + skip..used);
            self.emit_periods(t, order, &marks, pa, pb, n)
        }
    }

    fn despike(&mut self, n: i32) {
        for i in 0..n - 2 {
            let at = index(OUTPUT_BASE + i);
            let (a, b, c) = (i32::from(self.work[at]), i32::from(self.work[at + 1]), i32::from(self.work[at + 2]));
            if (b - a).abs() > 100 && (c - b).abs() > 100 {
                self.work[at + 1] = u8::try_from((a + c) >> 1).unwrap_or(0);
            }
        }
    }

    pub(super) fn render(&mut self, t: &UnitTables, phrase: &[Record], pauses: i32, sink: &mut dyn FnMut(&[u8]) -> bool) -> bool {
        for (i, r) in phrase.iter().enumerate() {
            let n = self.synthesize(t, r);
            if n < 1 {
                return false;
            }
            let n = n.min(WORK_SIZE - OUTPUT_BASE);
            self.despike(n);
            let pcm = &self.work[index(OUTPUT_BASE)..index(OUTPUT_BASE + n)];
            let mut edge;
            let output = if i == 0 || i + 1 == phrase.len() {
                edge = pcm.to_vec();
                let fade = edge.len().min(FADE_SAMPLES);
                if i == 0 {
                    fade_from_silence(edge.iter_mut().take(fade), fade);
                }
                if i + 1 == phrase.len() {
                    fade_from_silence(edge.iter_mut().rev().take(fade), fade);
                }
                &edge
            } else {
                pcm
            };
            if !sink(output) {
                return false;
            }
        }
        let pause = vec![SILENCE; PAUSE_LENGTH * usize::try_from(pauses).unwrap_or(0) / FULL_PERCENT];
        if !pause.is_empty() {
            sink(&pause);
        }
        true
    }
}

fn fade_from_silence<'a>(samples: impl Iterator<Item = &'a mut u8>, length: usize) {
    for (i, sample) in samples.enumerate() {
        let value = (usize::from(*sample) * i + usize::from(SILENCE) * (length - i)) / length;
        *sample = u8::try_from(value).unwrap_or(SILENCE);
    }
}

#[cfg(test)]
mod tests {
    use super::{Record, SILENCE, fade_from_silence, name_key};

    #[test]
    fn unit_names_are_read_as_numbers() {
        assert_eq!(name_key(b" -12a"), -12);
        assert_eq!(name_key(b"951111"), 951_111);
        assert_eq!(name_key(b"x"), 0);
        let r = Record::parse(b"8911\0\0\0\x10\0\x0c\0\xff\xff");
        assert_eq!((r.name.as_slice(), r.duration, r.pitch_start, r.pitch_end), (&b"8911"[..], 16, 12, -1));
    }

    #[test]
    fn fade_connects_speech_to_silence_at_the_edge() {
        let mut pcm = [228; 6];
        fade_from_silence(pcm.iter_mut().take(4), 4);
        assert_eq!(pcm, [SILENCE, 153, 178, 203, 228, 228]);
    }
}
