use super::SAMPLE_RATE;
use super::pcm::saturate;

#[derive(Debug, Clone)]
pub(crate) struct TwoTapResampler {
    step: i64,
    acc: i64,
    previous: i32,
}

impl TwoTapResampler {
    pub(crate) fn new(step: i32) -> Self {
        Self { step: i64::from(step), acc: 0, previous: 0 }
    }

    pub(crate) fn push(&mut self, sample: i32, out: &mut Vec<i16>) {
        let half = sample >> 1;
        while self.acc <= i64::from(SAMPLE_RATE) {
            self.acc += self.step;
            out.push(saturate(i64::from(half + self.previous)));
            self.previous = half;
        }
        self.acc -= i64::from(SAMPLE_RATE);
    }
}

#[cfg(test)]
mod tests {
    use super::super::SAMPLE_RATE;
    use super::TwoTapResampler;

    #[test]
    fn produces_rate_over_step_samples_per_input_sample_plus_one_at_the_start() {
        let mut resampler = TwoTapResampler::new(i32::try_from(SAMPLE_RATE / 2).unwrap());
        let mut out = Vec::new();
        for _ in 0..100 {
            resampler.push(1000, &mut out);
        }
        assert_eq!(out.len(), 201);
        assert_eq!(out.last(), Some(&1000));
    }

    #[test]
    fn halves_round_towards_negative_infinity() {
        let mut resampler = TwoTapResampler::new(i32::try_from(SAMPLE_RATE).unwrap() + 1);
        let mut out = Vec::new();
        for s in [-3, -1, 3, 1] {
            resampler.push(s, &mut out);
        }
        assert_eq!(out, [-2, -3, 0, 1]);
    }
}
