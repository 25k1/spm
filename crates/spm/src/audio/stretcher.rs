use std::f64::consts::PI;
use std::sync::LazyLock;

use super::pcm::saturate;

const HOP: usize = 256;
const FRAME_SIZE: usize = 2 * HOP;
const HOP_I64: i64 = 256;
const FRAME_SIZE_I64: i64 = 512;
const TOLERANCE: i64 = 160;
const TINY_ENERGY: f64 = 1e-3;
const COARSE_STEP: i64 = 4;
const COARSE_STRIDE: usize = 2;

#[expect(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
static WINDOW: LazyLock<[f32; FRAME_SIZE]> = LazyLock::new(|| std::array::from_fn(|n| (0.5 - 0.5 * (2.0 * PI * n as f64 / FRAME_SIZE as f64).cos()) as f32));

#[expect(clippy::cast_possible_truncation)]
fn round_to_i64(v: f64) -> i64 {
    v.round() as i64
}

#[expect(clippy::cast_possible_truncation)]
fn to_sample(v: f32) -> i16 {
    saturate(v.round() as i64)
}

#[expect(clippy::cast_precision_loss)]
fn as_f64(v: i64) -> f64 {
    v as f64
}

fn offset(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn slice_at(input: &[f32], base: i64, start: i64, length: usize) -> Option<&[f32]> {
    let k = usize::try_from(start - base).ok()?;
    input.get(k..k.checked_add(length)?)
}

#[derive(Debug, Clone)]
pub(crate) struct TimeStretcher {
    tempo: f64,
    input: Vec<f32>,
    base: i64,
    received: i64,
    frame: i64,
    previous: i64,
    emitted: i64,
    overlap: [f32; FRAME_SIZE],
}

impl Default for TimeStretcher {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl TimeStretcher {
    pub(crate) fn new(tempo: f64) -> Self {
        Self { tempo, input: Vec::new(), base: 0, received: 0, frame: 0, previous: 0, emitted: 0, overlap: [0.0; FRAME_SIZE] }
    }

    pub(crate) fn tempo(&self) -> f64 {
        self.tempo
    }

    #[expect(clippy::float_cmp)]
    pub(crate) fn identity(&self) -> bool {
        self.tempo == 1.0
    }

    #[expect(clippy::float_cmp)]
    pub(crate) fn set_tempo(&mut self, tempo: f64) {
        if tempo == self.tempo {
            return;
        }
        self.reset();
        self.tempo = tempo;
    }

    fn at(&self, i: i64) -> f32 {
        usize::try_from(i - self.base).ok().and_then(|k| self.input.get(k)).copied().unwrap_or(0.0)
    }

    fn nominal(&self, frame: i64) -> i64 {
        round_to_i64(as_f64(frame) * as_f64(HOP_I64) * self.tempo)
    }

    fn window(&self, start: i64, length: usize) -> Option<&[f32]> {
        slice_at(&self.input, self.base, start, length)
    }

    fn similarity<const STRIDE: usize>(&self, candidate: i64, natural: i64) -> f64 {
        let mut correlation = 0.0;
        let mut energy = TINY_ENERGY;
        let a: Option<&[f32; HOP]> = self.window(candidate, HOP).and_then(|w| w.try_into().ok());
        let b: Option<&[f32; HOP]> = self.window(natural, HOP).and_then(|w| w.try_into().ok());
        if let (Some(a), Some(b)) = (a, b) {
            let mut n = 0;
            while n < HOP {
                let c = f64::from(a[n]);
                correlation += c * f64::from(b[n]);
                energy += c * c;
                n += STRIDE;
            }
        } else {
            let mut n = 0;
            while n < HOP {
                let c = f64::from(self.at(candidate + offset(n)));
                correlation += c * f64::from(self.at(natural + offset(n)));
                energy += c * c;
                n += STRIDE;
            }
        }
        correlation / energy.sqrt()
    }

    fn search<const STRIDE: usize>(&self, (from, to): (i64, i64), centre: i64, natural: i64, step: i64) -> i64 {
        let mut best = centre.clamp(from, to.max(from));
        let mut best_score = f64::NEG_INFINITY;
        let mut p = from;
        while p <= to {
            let score = self.similarity::<STRIDE>(p, natural);
            if score > best_score {
                best_score = score;
                best = p;
            }
            p += step;
        }
        best
    }

    fn best_position(&self, frame: i64) -> i64 {
        if frame == 0 {
            return 0;
        }
        let natural = self.previous + HOP_I64;
        let centre = self.nominal(frame);
        let lowest = (centre - TOLERANCE).max(0);
        let coarse = self.search::<COARSE_STRIDE>((lowest, centre + TOLERANCE), centre, natural, COARSE_STEP);
        let fine = (lowest.max(coarse - COARSE_STEP + 1), (centre + TOLERANCE).min(coarse + COARSE_STEP - 1));
        self.search::<1>(fine, centre, natural, 1)
    }

    fn process_frame(&mut self, out: &mut Vec<i16>, limit: i64) {
        let p = self.best_position(self.frame);
        let first = self.frame == 0;
        if let Some(source) = slice_at(&self.input, self.base, p, FRAME_SIZE) {
            for (n, (o, &x)) in self.overlap.iter_mut().zip(source).enumerate() {
                let w = if first && n < HOP { 1.0 } else { WINDOW[n] };
                *o += w * x;
            }
        } else {
            for n in 0..FRAME_SIZE {
                let w = if first && n < HOP { 1.0 } else { WINDOW[n] };
                self.overlap[n] += w * self.at(p + offset(n));
            }
        }
        let count = (limit - self.emitted).clamp(0, HOP_I64);
        out.extend(self.overlap[..usize::try_from(count).unwrap_or(0)].iter().map(|&v| to_sample(v)));
        self.emitted += count;
        self.overlap.copy_within(HOP.., 0);
        self.overlap[HOP..].fill(0.0);
        self.previous = p;
        self.frame += 1;
        let keep_from = (self.previous + HOP_I64).min(self.nominal(self.frame) - TOLERANCE);
        if keep_from > self.base {
            let drop = usize::try_from(keep_from - self.base).unwrap_or(usize::MAX).min(self.input.len());
            self.input.drain(..drop);
            self.base += offset(drop);
        }
    }

    fn needed(&self) -> i64 {
        (self.previous + FRAME_SIZE_I64).max(self.nominal(self.frame) + TOLERANCE + FRAME_SIZE_I64)
    }

    fn within_input(&self) -> bool {
        as_f64((self.frame + 1) * HOP_I64) * self.tempo <= as_f64(self.received)
    }

    pub(crate) fn push(&mut self, samples: &[i16], out: &mut Vec<i16>) {
        self.input.extend(samples.iter().map(|&s| f32::from(s)));
        self.received += offset(samples.len());
        while self.needed() <= self.received && self.within_input() {
            self.process_frame(out, i64::MAX);
        }
    }

    pub(crate) fn drain(&mut self, out: &mut Vec<i16>) {
        let target = round_to_i64(as_f64(self.received) / self.tempo);
        while self.emitted < target {
            self.process_frame(out, target);
        }
        self.reset();
    }

    fn reset(&mut self) {
        self.input.clear();
        self.base = 0;
        self.received = 0;
        self.frame = 0;
        self.previous = 0;
        self.emitted = 0;
        self.overlap.fill(0.0);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::SAMPLE_RATE;
    use super::{TimeStretcher, round_to_i64};

    pub(crate) fn sine(hertz: f64, count: usize, amplitude: f64) -> Vec<i16> {
        (0..count)
            .map(|i| {
                let v = (amplitude * (2.0 * std::f64::consts::PI * hertz * f64::from(u32::try_from(i).unwrap()) / f64::from(SAMPLE_RATE)).sin()).round();
                i16::try_from(round_to_i64(v)).unwrap()
            })
            .collect()
    }

    fn frequency(s: &[i16]) -> f64 {
        let crossings = s.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        f64::from(u32::try_from(crossings).unwrap()) / 2.0 * f64::from(SAMPLE_RATE) / f64::from(u32::try_from(s.len()).unwrap())
    }

    fn stretched(input: &[i16], tempo: f64, piece: usize) -> Vec<i16> {
        let mut stretcher = TimeStretcher::new(tempo);
        let mut out = Vec::new();
        for chunk in input.chunks(piece) {
            stretcher.push(chunk, &mut out);
        }
        stretcher.drain(&mut out);
        out
    }

    #[test]
    fn time_stretching_changes_the_duration_and_keeps_the_pitch() {
        let input = sine(180.0, SAMPLE_RATE as usize * 2, 8000.0);
        for tempo in [0.5, 0.8, 1.25, 2.0, 3.0] {
            let out = stretched(&input, tempo, 1000);
            let expected = round_to_i64(f64::from(u32::try_from(input.len()).unwrap()) / tempo);
            assert_eq!(i64::try_from(out.len()).unwrap(), expected, "{tempo}");
            let middle = &out[out.len() / 4..out.len() / 4 + out.len() / 2];
            assert!((frequency(middle) - 180.0).abs() < 180.0 * 0.03, "{tempo}");
            let jump = middle.windows(2).map(|w| (i32::from(w[1]) - i32::from(w[0])).abs()).max().unwrap();
            assert!(jump < 600, "{tempo}");
        }
    }

    #[test]
    fn time_stretching_does_not_depend_on_how_the_input_is_split_and_drains_exactly() {
        let input = sine(240.0, 30001, 8000.0);
        assert_eq!(stretched(&input, 1.7, 7), stretched(&input, 1.7, 30001));
        let mut stretcher = TimeStretcher::new(1.5);
        let mut out = Vec::new();
        stretcher.push(&input[..100], &mut out);
        stretcher.drain(&mut out);
        assert_eq!(out.len(), 67);
        stretcher.drain(&mut out);
        assert_eq!(out.len(), 67);
    }
}
