use super::levels::{SPEED_COUNT, speed};

pub(crate) type StepTempos = [f64; SPEED_COUNT as usize];

pub(crate) const TOP_RATE: i32 = 100;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RateChoice {
    pub(crate) step: usize,
    pub(crate) stretch: f64,
}

pub(crate) fn choose_rate(rate: i32, tempos: &StepTempos) -> RateChoice {
    let slowest = tempos[0].ln();
    let fastest = tempos[tempos.len() - 1].ln();
    let target = slowest + (fastest - slowest) * f64::from(rate) / f64::from(TOP_RATE);
    let same_tempo = (fastest - slowest) / (2.0 * f64::from(TOP_RATE));
    let mut best = RateChoice { step: 0, stretch: 0.0 };
    let mut best_distance = f64::INFINITY;
    for (step, tempo) in tempos.iter().enumerate() {
        let distance = (target - tempo.ln()).abs();
        if distance < best_distance {
            best_distance = distance;
            best = RateChoice { step, stretch: if distance < same_tempo { 1.0 } else { target.exp() / tempo } };
        }
    }
    best
}

#[expect(clippy::cast_possible_truncation)]
pub(crate) fn rate_of_step(step: i32, tempos: &StepTempos) -> i32 {
    let slowest = tempos[0].ln();
    let fastest = tempos[tempos.len() - 1].ln();
    let tempo = tempos[usize::try_from(speed(step)).unwrap_or(0)];
    ((tempo.ln() - slowest) / (fastest - slowest) * f64::from(TOP_RATE)).round() as i32
}

#[cfg(test)]
mod tests {
    use super::super::levels::SPEED_COUNT;
    use super::{StepTempos, TOP_RATE, choose_rate, rate_of_step};

    const TEMPOS: StepTempos = [1.0, 1.074, 1.151, 1.255, 1.371, 1.513, 1.68, 1.904, 2.181, 2.567, 2.973, 3.377, 3.752, 4.12, 4.465];

    #[test]
    fn fine_rate_picks_the_nearest_speed_level_and_stretches_the_rest() {
        assert_eq!(choose_rate(0, &TEMPOS), super::RateChoice { step: 0, stretch: 1.0 });
        assert_eq!(choose_rate(TOP_RATE, &TEMPOS), super::RateChoice { step: 14, stretch: 1.0 });
        let mut previous = 0.0;
        for rate in 0..=TOP_RATE {
            let c = choose_rate(rate, &TEMPOS);
            let tempo = TEMPOS[c.step] * c.stretch;
            assert!(tempo > previous, "{rate}");
            assert!((c.stretch - 1.0).abs() <= 0.08, "{rate}");
            previous = tempo;
        }
        let middle = choose_rate(50, &TEMPOS);
        assert!((middle.stretch * TEMPOS[middle.step] - 4.465f64.sqrt()).abs() < 1e-9);
        for step in 0..SPEED_COUNT {
            let back = choose_rate(rate_of_step(step, &TEMPOS), &TEMPOS);
            assert_eq!(back.step, usize::try_from(step).unwrap());
            assert_eq!(back.stretch, 1.0);
        }
    }
}
