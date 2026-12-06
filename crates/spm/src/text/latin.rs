use super::cp1251::{from_utf8, is_latin_letter};
use super::spelling::spell;
use crate::cp;

const SOUNDS: [&[u8]; 26] = [
    cp!("а"),
    cp!("б"),
    cp!("ц"),
    cp!("д"),
    cp!("е"),
    cp!("ф"),
    cp!("г"),
    cp!("х"),
    cp!("и"),
    cp!("дж"),
    cp!("к"),
    cp!("л"),
    cp!("м"),
    cp!("н"),
    cp!("о"),
    cp!("п"),
    cp!("к"),
    cp!("р"),
    cp!("с"),
    cp!("т"),
    cp!("у"),
    cp!("в"),
    cp!("в"),
    cp!("кс"),
    cp!("ы"),
    cp!("з"),
];
const OPEN_E: &[u8] = cp!("э");

fn is_vowel(c: u8) -> bool {
    b"aeiouy".contains(&c)
}

fn written(word: &[u8], out: &mut Vec<u8>) {
    let mut previous = None;
    for &letter in word {
        let c = letter.to_ascii_lowercase();
        if c == b'e' && previous.is_none_or(is_vowel) {
            out.extend_from_slice(OPEN_E);
        } else {
            out.extend_from_slice(SOUNDS[usize::from(c - b'a')]);
        }
        previous = Some(c);
    }
}

fn spelled(word: &[u8], out: &mut Vec<u8>) {
    out.push(b' ');
    out.extend(from_utf8(&spell(&String::from_utf8_lossy(word))));
    out.push(b' ');
}

pub(crate) fn read_latin(cp1251: &[u8], as_written: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(cp1251.len());
    for run in cp1251.chunk_by(|&a, &b| is_latin_letter(a) == is_latin_letter(b)) {
        if !is_latin_letter(run[0]) {
            out.extend_from_slice(run);
        } else if as_written && run.len() > 1 {
            written(run, &mut out);
        } else {
            spelled(run, &mut out);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::cp1251::{from_utf8, to_utf8};
    use super::read_latin;

    fn read(utf8: &str, as_written: bool) -> String {
        to_utf8(&read_latin(&from_utf8(utf8), as_written))
    }

    #[test]
    fn latin_words_are_read_letter_by_letter_as_written_and_single_letters_by_their_english_names() {
        assert_eq!(read("Windows", true), "виндовс");
        assert_eq!(read("GitHub NVDA", true), "гитхуб нвда");
        assert_eq!(read("Google Chrome", true), "гоогле цхроме");
        assert_eq!(read("email idea test", true), "эмаил идеа тест");
        assert_eq!(read("xyz jquery city", true), "ксыз джкуэры циты");
        assert_eq!(read("x86 и C++", true), " э'кс 86 и  си' ++");
        assert_eq!(read("Wi-Fi", true), "ви-фи");
        assert_eq!(read("ok!", false), " о'у, ке'й !");
        assert_eq!(read("Привет, мир", true), "Привет, мир");
        assert_eq!(read("", true), "");
    }
}
