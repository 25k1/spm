use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{decompose_compatible, is_combining_mark};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use super::cp1251::{cp1251_byte, from_utf8};
use super::symbols::symbol_name;

fn append_folded(c: char, out: &mut Vec<u8>) {
    let mut folded = Vec::new();
    let mut representable = true;
    decompose_compatible(c, |part| {
        if is_combining_mark(part) {
            return;
        }
        match cp1251_byte(part) {
            Some(b) => folded.push(b),
            None => representable = false,
        }
    });
    if representable {
        out.extend_from_slice(&folded);
    } else {
        out.push(b' ');
    }
}

pub(crate) fn to_cp1251(utf8: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(utf8.len());
    for c in utf8.nfc() {
        if let Some(b) = cp1251_byte(c) {
            out.push(b);
        } else if is_combining_mark(c) {
        } else if let Some(name) = symbol_name(c) {
            out.push(b' ');
            out.extend_from_slice(&from_utf8(name));
            out.push(b' ');
        } else {
            append_folded(c, &mut out);
        }
    }
    out
}

pub(crate) fn composed(utf8: &str) -> String {
    utf8.nfc().collect()
}

pub(crate) fn case_folded(utf8: &str) -> String {
    caseless::default_case_fold_str(utf8).nfc().collect()
}

pub(crate) fn is_word_character(c: char) -> bool {
    matches!(
        c.general_category(),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::DecimalNumber
            | GeneralCategory::LetterNumber
            | GeneralCategory::OtherNumber
    )
}

#[cfg(test)]
mod tests {
    use super::super::cp1251::from_utf8;
    use super::super::symbols::symbol_name;
    use super::{case_folded, composed, is_word_character, to_cp1251};

    #[test]
    fn text_cp1251_can_hold_converts_exactly_as_before() {
        for s in ["Привет, мир! 25%.", "Ёлка — «ёж» №5…", "му\u{301}ка", "a\u{2212}b", "Tab\there"] {
            assert_eq!(to_cp1251(s), from_utf8(s), "{s}");
        }
    }

    #[test]
    fn unicode_text_is_normalised_and_folded_before_the_cp1251_boundary() {
        assert_eq!(to_cp1251("е\u{308}ж"), from_utf8("ёж"));
        assert_eq!(to_cp1251("и\u{306}од"), from_utf8("йод"));
        assert_eq!(to_cp1251("café naïve"), b"cafe naive");
        assert_eq!(to_cp1251("\u{fb01}le"), b"file");
        assert_eq!(to_cp1251("ＡＢＣ"), b"ABC");
        assert_eq!(to_cp1251("до\u{300}м"), from_utf8("дом"));
        assert_eq!(to_cp1251("x\u{1F600}y"), b"x y");
        assert_eq!(to_cp1251("\u{fffd}"), b" ");
    }

    #[test]
    fn symbols_outside_cp1251_are_read_by_their_russian_names() {
        assert_eq!(symbol_name('≥'), Some("больше или равно"));
        assert_eq!(symbol_name('₽'), Some("рубль"));
        assert_eq!(symbol_name('Ж'), None);
        assert_eq!(to_cp1251("x ≥ 5"), from_utf8("x  больше или равно  5"));
        assert_eq!(to_cp1251("10 м²"), from_utf8("10 м в квадрате "));
        assert_eq!(to_cp1251("½"), from_utf8(" одна вторая "));
        assert_eq!(to_cp1251("α"), from_utf8(" альфа "));
        assert_eq!(to_cp1251("±§"), from_utf8("±§"));
    }

    #[test]
    fn composing_and_case_folding() {
        assert_eq!(composed("и\u{306}"), "й");
        assert_eq!(case_folded("NVDA Ёж Straße"), "nvda ёж strasse");
        assert!(is_word_character('ж'));
        assert!(is_word_character('7'));
        assert!(is_word_character('\u{301}'));
        assert!(!is_word_character('.'));
        assert!(!is_word_character(' '));
    }
}
