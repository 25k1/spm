pub(crate) fn widen(sample: u8) -> i16 {
    (i16::from(sample) - 0x80) * 0x100
}

#[cfg_attr(not(any(test, feature = "builtin")), expect(dead_code))]
pub(crate) fn widen_all(pcm: &[u8], out: &mut Vec<i16>) {
    out.clear();
    out.extend(pcm.iter().map(|&b| widen(b)));
}

pub(crate) fn saturate(v: i64) -> i16 {
    i16::try_from(v).unwrap_or(if v < 0 { i16::MIN } else { i16::MAX })
}

#[cfg(test)]
mod tests {
    use super::{saturate, widen, widen_all};

    #[test]
    fn eight_bit_samples_widen_to_16_bits_around_the_midpoint() {
        assert_eq!(widen(0), -32768);
        assert_eq!(widen(0x80), 0);
        assert_eq!(widen(0xff), 32512);
        let mut out = vec![9];
        widen_all(&[0x7f, 0x80, 0x81], &mut out);
        assert_eq!(out, [-256, 0, 256]);
    }

    #[test]
    fn saturate_clamps_to_the_sample_range() {
        assert_eq!(saturate(40000), i16::MAX);
        assert_eq!(saturate(-40000), i16::MIN);
        assert_eq!(saturate(-5), -5);
    }
}
