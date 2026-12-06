use super::spelling::spell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReadingOptions {
    pub(crate) numbers: bool,
    pub(crate) markup: bool,
}

impl Default for ReadingOptions {
    fn default() -> Self {
        Self { numbers: true, markup: false }
    }
}

fn append_spelled(c: char, out: &mut String) {
    out.push(' ');
    out.push_str(&spell(c.encode_utf8(&mut [0; 4])));
    out.push(' ');
}

pub(crate) fn apply_reading(utf8: &str, options: ReadingOptions) -> String {
    let mut out = String::with_capacity(utf8.len());
    for c in utf8.chars() {
        match c {
            '{' | '}' | '<' | '>' if options.markup => append_spelled(c, &mut out),
            '{' | '}' | '<' | '>' => out.push(' '),
            '0'..='9' if !options.numbers => append_spelled(c, &mut out),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{ReadingOptions, apply_reading};

    #[test]
    fn reading_switches_spell_numbers_and_markup() {
        assert_eq!(apply_reading("ab 12 {x}", ReadingOptions::default()), "ab 12  x ");
        assert_eq!(apply_reading("12", ReadingOptions { numbers: false, markup: false }), " оди'н  два' ");
        assert_eq!(apply_reading("<b>", ReadingOptions { numbers: true, markup: true }), " ме'ньше b бо'льше ");
        assert_eq!(apply_reading("Привет", ReadingOptions { numbers: false, markup: false }), "Привет");
    }
}
