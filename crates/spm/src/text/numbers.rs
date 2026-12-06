use super::cp1251::is_digit;
use crate::cp;

const ONES: [&[u8]; 20] = [
    cp!("ноль"),
    cp!("один"),
    cp!("два"),
    cp!("три"),
    cp!("четыре"),
    cp!("пять"),
    cp!("шесть"),
    cp!("семь"),
    cp!("восемь"),
    cp!("девять"),
    cp!("десять"),
    cp!("одиннадцать"),
    cp!("двенадцать"),
    cp!("тринадцать"),
    cp!("четырнадцать"),
    cp!("пятнадцать"),
    cp!("шестнадцать"),
    cp!("семнадцать"),
    cp!("восемнадцать"),
    cp!("девятнадцать"),
];
const TENS: [&[u8]; 10] =
    [b"", b"", cp!("двадцать"), cp!("тридцать"), cp!("сорок"), cp!("пятьдесят"), cp!("шестьдесят"), cp!("семьдесят"), cp!("восемьдесят"), cp!("девяносто")];
const HUNDREDS: [&[u8]; 10] =
    [b"", cp!("сто"), cp!("двести"), cp!("триста"), cp!("четыреста"), cp!("пятьсот"), cp!("шестьсот"), cp!("семьсот"), cp!("восемьсот"), cp!("девятьсот")];
const FEMININE_ONE: &[u8] = cp!("одна");
const FEMININE_TWO: &[u8] = cp!("две");
const DECIMAL_POINT: &[u8] = cp!("запятая");
const PERCENT: &[u8] = cp!("процентов");
const LONGEST_NUMBER: usize = 12;
const LONGEST_FRACTION: usize = 3;

struct Scale {
    value: u64,
    forms: [&'static [u8]; 3],
    feminine: bool,
}

const SCALES: [Scale; 3] = [
    Scale { value: 1_000_000_000, forms: [cp!("миллиард"), cp!("миллиарда"), cp!("миллиардов")], feminine: false },
    Scale { value: 1_000_000, forms: [cp!("миллион"), cp!("миллиона"), cp!("миллионов")], feminine: false },
    Scale { value: 1000, forms: [cp!("тысяча"), cp!("тысячи"), cp!("тысяч")], feminine: true },
];

fn index(n: u64) -> usize {
    usize::try_from(n).expect("a number below a thousand")
}

fn append(out: &mut Vec<u8>, word: &[u8]) {
    if !out.is_empty() {
        out.push(b' ');
    }
    out.extend_from_slice(word);
}

fn under_thousand(mut n: u64, feminine: bool, out: &mut Vec<u8>) {
    let mut any = false;
    if n >= 100 {
        append(out, HUNDREDS[index(n / 100)]);
        n %= 100;
        any = true;
    }
    if n >= 20 {
        append(out, TENS[index(n / 10)]);
        n %= 10;
        any = true;
    }
    if n != 0 || !any {
        let word = match n {
            1 if feminine => FEMININE_ONE,
            2 if feminine => FEMININE_TWO,
            _ => ONES[index(n)],
        };
        append(out, word);
    }
}

fn scale_form(scale: &Scale, k: u64) -> &'static [u8] {
    match (k % 100, k % 10) {
        (11..=14, _) => scale.forms[2],
        (_, 1) => scale.forms[0],
        (_, 2..=4) => scale.forms[1],
        _ => scale.forms[2],
    }
}

fn digit_by_digit(digits: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for &c in digits {
        append(&mut out, ONES[usize::from(c - b'0')]);
    }
    out
}

fn parse(digits: &[u8]) -> u64 {
    digits.iter().fold(0, |v, &c| v * 10 + u64::from(c - b'0'))
}

fn digits_at(s: &[u8], at: usize) -> &[u8] {
    let length = s[at..].iter().take_while(|&&c| is_digit(c)).count();
    &s[at..at + length]
}

pub(crate) fn number_words(mut n: u64) -> Vec<u8> {
    if n == 0 {
        return ONES[0].to_vec();
    }
    let mut out = Vec::new();
    for scale in &SCALES {
        if n < scale.value {
            continue;
        }
        let k = n / scale.value;
        n %= scale.value;
        if !scale.feminine || k != 1 {
            under_thousand(k, scale.feminine, &mut out);
        }
        append(&mut out, scale_form(scale, k));
    }
    if n != 0 {
        under_thousand(n, false, &mut out);
    }
    out
}

pub(crate) fn spell_numbers(cp1251: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(cp1251.len());
    let mut i = 0;
    while i < cp1251.len() {
        let c = cp1251[i];
        if !is_digit(c) {
            if c == b'%' {
                out.push(b' ');
                out.extend_from_slice(PERCENT);
                out.push(b' ');
            } else {
                out.push(c);
            }
            i += 1;
            continue;
        }
        let whole = digits_at(cp1251, i);
        let mut end = i + whole.len();
        let mut fraction: &[u8] = &[];
        if end + 1 < cp1251.len() && matches!(cp1251[end], b'.' | b',') && is_digit(cp1251[end + 1]) {
            fraction = digits_at(cp1251, end + 1);
            end += 1 + fraction.len();
        }
        let mut spoken = if whole.len() > LONGEST_NUMBER { digit_by_digit(whole) } else { number_words(parse(whole)) };
        if !fraction.is_empty() {
            spoken.push(b' ');
            spoken.extend_from_slice(DECIMAL_POINT);
            spoken.push(b' ');
            spoken.extend(if fraction.len() <= LONGEST_FRACTION { number_words(parse(fraction)) } else { digit_by_digit(fraction) });
        }
        out.push(b' ');
        out.extend(spoken);
        out.push(b' ');
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::cp1251::{from_utf8, to_utf8};
    use super::{number_words, spell_numbers};

    #[test]
    fn number_words_spells_cardinal_numbers() {
        assert_eq!(to_utf8(&number_words(0)), "ноль");
        assert_eq!(to_utf8(&number_words(21)), "двадцать один");
        assert_eq!(to_utf8(&number_words(2000)), "две тысячи");
        assert_eq!(to_utf8(&number_words(1_234_567)), "один миллион двести тридцать четыре тысячи пятьсот шестьдесят семь");
        assert_eq!(to_utf8(&number_words(1_011_000_000)), "один миллиард одиннадцать миллионов");
        assert_eq!(to_utf8(&number_words(999_999_999_999)).split(' ').next(), Some("девятьсот"));
    }

    #[test]
    fn spell_numbers_replaces_digit_runs_in_text() {
        assert_eq!(to_utf8(&spell_numbers(&from_utf8("25%"))), " двадцать пять  процентов ");
        assert_eq!(to_utf8(&spell_numbers(&from_utf8("3,5 кг"))), " три запятая пять  кг");
        assert_eq!(to_utf8(&spell_numbers(b"1.2345")), " один запятая два три четыре пять ");
        assert_eq!(to_utf8(&spell_numbers(b"1234567890123")), " один два три четыре пять шесть семь восемь девять ноль один два три ");
        assert_eq!(to_utf8(&spell_numbers(b"7.")), " семь .");
        assert_eq!(spell_numbers(b"abc"), b"abc");
    }
}
