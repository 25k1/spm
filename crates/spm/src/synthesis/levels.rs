pub(crate) const LEVEL_COUNT: i32 = 10;
pub(crate) const SPEED_COUNT: i32 = 15;
pub(crate) const TUNE_STEPS: i32 = 101;
pub(crate) const TUNE_UNIT: i32 = 20;
pub(crate) const NEUTRAL_TUNE: i32 = 1000;

const fn wrapped(v: i32, count: i32) -> i32 {
    (v.cast_unsigned() % count.cast_unsigned()).cast_signed()
}

pub(crate) const fn level(v: i32) -> i32 {
    wrapped(v, LEVEL_COUNT)
}

pub(crate) const fn speed(v: i32) -> i32 {
    wrapped(v, SPEED_COUNT)
}

pub(crate) const fn tune(v: i32) -> i32 {
    wrapped(v, TUNE_STEPS) * TUNE_UNIT
}

#[cfg(test)]
mod tests {
    use super::{NEUTRAL_TUNE, level, speed, tune};

    #[test]
    fn levels_and_tune_wrap_like_the_originals_unsigned_arithmetic() {
        assert_eq!(level(7), 7);
        assert_eq!(level(12), 2);
        assert_eq!(level(-1), 5);
        assert_eq!(speed(16), 1);
        assert_eq!(tune(50), NEUTRAL_TUNE);
        assert_eq!(tune(100), 2000);
        assert_eq!(tune(150), 980);
    }
}
