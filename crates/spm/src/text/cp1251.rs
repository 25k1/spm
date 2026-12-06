const UPPER_HALF: [u16; 64] = [
    0x0402, 0x0403, 0x201A, 0x0453, 0x201E, 0x2026, 0x2020, 0x2021, 0x20AC, 0x2030, 0x0409, 0x2039, 0x040A, 0x040C, 0x040B, 0x040F, 0x0452, 0x2018, 0x2019,
    0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0xFFFD, 0x2122, 0x0459, 0x203A, 0x045A, 0x045C, 0x045B, 0x045F, 0x00A0, 0x040E, 0x045E, 0x0408, 0x00A4, 0x0490,
    0x00A6, 0x00A7, 0x0401, 0x00A9, 0x0404, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x0407, 0x00B0, 0x00B1, 0x0406, 0x0456, 0x0491, 0x00B5, 0x00B6, 0x00B7, 0x0451,
    0x2116, 0x0454, 0x00BB, 0x0458, 0x0405, 0x0455, 0x0457,
];

const LOWER_PAIRS: [(u8, u8); 15] = [
    (0xa8, 0xb8),
    (0x80, 0x90),
    (0x81, 0x83),
    (0x8a, 0x9a),
    (0x8c, 0x9c),
    (0x8d, 0x9d),
    (0x8e, 0x9e),
    (0x8f, 0x9f),
    (0xa1, 0xa2),
    (0xa3, 0xbc),
    (0xa5, 0xb4),
    (0xaa, 0xba),
    (0xaf, 0xbf),
    (0xb2, 0xb3),
    (0xbd, 0xbe),
];

const VOWELS: &[u8] = crate::cp!("аеёиоуыэюяАЕЁИОУЫЭЮЯ");

fn unicode_of(b: u8) -> char {
    match b {
        0..0x80 => char::from(b),
        0xc0.. => char::from_u32(0x410 + u32::from(b - 0xc0)).unwrap_or(char::REPLACEMENT_CHARACTER),
        _ => char::from_u32(u32::from(UPPER_HALF[usize::from(b - 0x80)])).unwrap_or(char::REPLACEMENT_CHARACTER),
    }
}

pub(crate) fn cp1251_byte(c: char) -> Option<u8> {
    let c = match c {
        '\u{2212}' | '\u{2010}' | '\u{2011}' => '-',
        '\u{0301}' => '\'',
        _ => c,
    };
    let code = u32::from(c);
    match code {
        0 | 0xfffd => None,
        1..0x80 => u8::try_from(code).ok(),
        0x410..=0x44f => u8::try_from(code - 0x410 + 0xc0).ok(),
        _ => UPPER_HALF.iter().position(|&u| u32::from(u) == code).and_then(|i| u8::try_from(0x80 + i).ok()),
    }
}

pub(crate) fn from_utf8(utf8: &str) -> Vec<u8> {
    utf8.chars().map(|c| cp1251_byte(c).unwrap_or(b' ')).collect()
}

#[must_use]
pub fn to_utf8(cp1251: &[u8]) -> String {
    cp1251.iter().map(|&b| unicode_of(b)).collect()
}

pub(crate) fn lower(c: u8) -> u8 {
    match c {
        b'A'..=b'Z' | 0xc0..=0xdf => c + 0x20,
        _ => LOWER_PAIRS.iter().find(|&&(up, _)| up == c).map_or(c, |&(_, low)| low),
    }
}

pub(crate) fn lower_all(s: &[u8]) -> Vec<u8> {
    s.iter().map(|&c| lower(c)).collect()
}

pub(crate) const fn is_russian_letter(c: u8) -> bool {
    c >= 0xc0 || c == 0xa8 || c == 0xb8
}

pub(crate) const fn is_latin_letter(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

pub(crate) const fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

pub(crate) const fn is_space(c: u8) -> bool {
    matches!(c, b' ' | 9..=13 | 0xa0 | 0x1c..=0x1f)
}

pub(crate) fn is_russian_vowel(c: u8) -> bool {
    VOWELS.contains(&c)
}

pub(crate) fn count_russian_vowels(s: &[u8]) -> usize {
    s.iter().filter(|&&c| is_russian_vowel(c)).count()
}

pub(crate) fn strip_left(s: &[u8]) -> &[u8] {
    let start = s.iter().position(|&c| !is_space(c)).unwrap_or(s.len());
    &s[start..]
}

pub(crate) fn strip_right(s: &[u8]) -> &[u8] {
    let end = s.iter().rposition(|&c| !is_space(c)).map_or(0, |i| i + 1);
    &s[..end]
}

pub(crate) fn strip(s: &[u8]) -> &[u8] {
    strip_right(strip_left(s))
}

const fn literal_char(s: &[u8], at: usize) -> (u8, usize) {
    let b = s[at];
    if b < 0x80 {
        return (b, 1);
    }
    assert!(b & 0xe0 == 0xc0 && at + 1 < s.len(), "only 1- and 2-byte UTF-8 is supported");
    let c = ((b as u32 & 0x1f) << 6) | (s[at + 1] as u32 & 0x3f);
    let byte = match c {
        0x410..=0x44f => c - 0x410 + 0xc0,
        0x401 => 0xa8,
        0x451 => 0xb8,
        _ => panic!("character has no cp1251 letter"),
    };
    (byte.to_le_bytes()[0], 2)
}

pub(crate) const fn literal_len(s: &str) -> usize {
    let s = s.as_bytes();
    let mut at = 0;
    let mut n = 0;
    while at < s.len() {
        at += literal_char(s, at).1;
        n += 1;
    }
    n
}

pub(crate) const fn literal<const N: usize>(s: &str) -> [u8; N] {
    let s = s.as_bytes();
    let mut out = [0u8; N];
    let mut at = 0;
    let mut n = 0;
    while at < s.len() {
        let (b, width) = literal_char(s, at);
        assert!(n < N, "the literal is longer than expected");
        out[n] = b;
        at += width;
        n += 1;
    }
    assert!(n == N, "the literal is shorter than expected");
    out
}

macro_rules! cp {
    ($s:literal) => {{
        const BYTES: [u8; $crate::text::cp1251::literal_len($s)] = $crate::text::cp1251::literal($s);
        &BYTES as &'static [u8]
    }};
}

pub(crate) use cp;

#[cfg(test)]
mod tests {
    use super::{count_russian_vowels, from_utf8, is_russian_vowel, lower, lower_all, strip, strip_left, strip_right, to_utf8};

    #[test]
    fn cp1251_round_trips_the_russian_alphabet() {
        let alphabet = "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя";
        let cp = from_utf8(alphabet);
        assert_eq!(cp.len(), 66);
        assert_eq!(to_utf8(&cp), alphabet);
    }

    #[test]
    fn from_utf8_maps_stress_accents_and_dashes_and_blanks_what_cp1251_cannot_hold() {
        assert_eq!(to_utf8(&from_utf8("му\u{301}ка")), "му'ка");
        assert_eq!(from_utf8("a\u{2212}b"), b"a-b");
        assert_eq!(to_utf8(&from_utf8("€")), "€");
        assert_eq!(from_utf8("café"), b"caf ");
        assert_eq!(from_utf8("\u{fffd}\0"), b"  ");
    }

    #[test]
    fn compile_time_cp1251_literals() {
        assert_eq!(crate::cp!("ся"), b"\xf1\xff");
        assert_eq!(crate::cp!(""), b"");
        assert_eq!(crate::cp!("ёЁa"), b"\xb8\xa8a");
    }

    #[test]
    fn letter_classes_and_case() {
        assert!(is_russian_vowel(crate::cp!("ё")[0]));
        assert!(!is_russian_vowel(crate::cp!("ш")[0]));
        assert!(super::is_russian_letter(crate::cp!("ё")[0]) && !super::is_russian_letter(b'z'));
        assert_eq!(count_russian_vowels(&from_utf8("молоко")), 3);
        assert_eq!(lower(crate::cp!("Ж")[0]), crate::cp!("ж")[0]);
        assert_eq!(lower(crate::cp!("Ё")[0]), crate::cp!("ё")[0]);
        assert_eq!(lower_all(&from_utf8("ПрИвЕт")), from_utf8("привет"));
    }

    #[test]
    fn strip_removes_spaces_at_both_ends() {
        assert_eq!(strip(b"  a b \n"), b"a b");
        assert_eq!(strip_left(b"  a "), b"a ");
        assert_eq!(strip_right(b"  a "), b"  a");
        assert_eq!(strip(b"   "), b"");
    }
}
