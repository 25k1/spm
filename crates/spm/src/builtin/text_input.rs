use super::letter;
use super::letters::Word;
use crate::cp;
use crate::error::DataError;
use crate::pack::ResourcePack;

const SKIP: u8 = 0x7f;
const SPACE: u8 = b' ';
const LONGEST_TEXT: usize = 0xfe00;
const TEXT_BUFFER: usize = 0x10000 + 0x100;
const LONGEST_WORD: u8 = 0xfa;
const YO: u8 = cp!("ё")[0];
const YO_UPPER: u8 = cp!("Ё")[0];
const A: u8 = cp!("а")[0];
const ER: u8 = cp!("р")[0];
const UPPER_A: u8 = cp!("А")[0];

#[derive(Debug, Clone)]
pub(super) struct TextTables {
    pause_punctuation: Vec<u8>,
    word_breaks: Vec<u8>,
    spaced_punctuation: Vec<u8>,
    latin_letters: [u8; 32],
}

impl TextTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let name = |part: &str| format!("builtin.text.{part}");
        Ok(Self {
            pause_punctuation: super::first_string(pack, &name("pause_punctuation"))?,
            word_breaks: super::first_string(pack, &name("word_breaks"))?,
            spaced_punctuation: super::first_string(pack, &name("spaced_punctuation"))?,
            latin_letters: super::fixed(pack, &name("latin_letters"), "damaged text tables")?,
        })
    }
}

fn simplify(c: u8) -> u8 {
    if c == YO_UPPER || c == YO {
        return YO;
    }
    if c >= A {
        return c;
    }
    if c >= UPPER_A {
        return c + (A - UPPER_A);
    }
    if c.is_ascii_alphabetic() || c == b'\\' {
        return c;
    }
    if c == b'\'' {
        return b'+';
    }
    if c == b'"' || c == b'(' || c == b')' {
        return b',';
    }
    if b".,!?:+;/><#".contains(&c) || c.is_ascii_digit() {
        return c;
    }
    if (0x21..=0x40).contains(&c) {
        return b',';
    }
    SKIP
}

fn is_mark(c: u8) -> bool {
    c == b'+' || c == b'\\'
}

#[derive(Debug, Clone)]
pub(super) struct Token {
    pub(super) word: Word,
    pub(super) terminator: u8,
    pub(super) has_stress_marks: bool,
    pub(super) start: usize,
}

#[derive(Debug, Clone, Default)]
pub(super) struct TextInput {
    text: Vec<u8>,
    origins: Vec<usize>,
    position: usize,
    newlines: u16,
    word: Word,
}

impl TextInput {
    pub(super) fn start(&mut self, t: &TextTables, cp1251: &[u8]) {
        let length = cp1251.len().min(LONGEST_TEXT);
        self.text.clear();
        self.text.resize(TEXT_BUFFER, 0);
        self.text[..length].copy_from_slice(&cp1251[..length]);
        self.normalize(t, length);
        self.position = 0;
    }

    fn normalize(&mut self, tables: &TextTables, length: usize) {
        let t = &mut self.text;
        self.origins.clear();
        let mut i = 0;
        let mut out = 0usize;
        let mut last = SKIP;
        while t[i] != 0 {
            let pause = tables.pause_punctuation.contains(&t[i]);
            let mut m = simplify(t[i]);
            if m == SKIP {
                if t[i] == b'\n' {
                    if self.newlines == 1 {
                        m = b'.';
                    }
                    self.newlines = self.newlines.wrapping_add(1);
                }
            } else if m != SPACE {
                self.newlines = 0;
            }
            if m != SKIP {
                t[out] = m;
                self.origins.push(i);
                out += 1;
            } else if last != SKIP || (t[i] == SPACE && t[i + 1] == b'?') {
                t[out] = SPACE;
                self.origins.push(i);
                out += 1;
            }
            last = if pause { SKIP } else { m };
            i += 1;
        }
        if out < length {
            t[out..length].fill(0);
        }
    }

    pub(super) fn next(&mut self, tables: &TextTables) -> Option<Token> {
        let t = &self.text;
        let w = &mut self.word.bytes;
        w[0] = 0;
        let mut marks = false;
        if t.get(self.position).is_none_or(|&c| c == 0) {
            return None;
        }
        let mut k;
        let mut first = None;
        loop {
            let ch = t[self.position];
            k = super::position_in(&tables.word_breaks, ch);
            if k == 0 && w[0] < LONGEST_WORD {
                first.get_or_insert(self.position);
                w[0] += 1;
                w[usize::from(w[0])] = ch;
            }
            if is_mark(ch) {
                marks = true;
                while is_mark(t[self.position + 1]) {
                    self.position += 1;
                }
            }
            self.position += 1;
            if k > 1 || (k == 1 && w[0] > 0) {
                break;
            }
        }
        let mut terminator = tables.word_breaks[super::index(k - 1)];
        if terminator == 0 {
            terminator = b'.';
        }
        if terminator == SPACE {
            while t[self.position] == SPACE {
                self.position += 1;
            }
            if tables.spaced_punctuation.contains(&t[self.position]) {
                terminator = t[self.position];
                self.position += 1;
            }
        }
        let length = usize::from(w[0]);
        for c in &mut w[1..=length] {
            if *c == YO {
                *c = letter('ё');
            } else if *c >= ER {
                *c = *c - ER + letter('р');
            } else if *c >= A {
                *c = *c - A + letter('а');
            } else if (0x60..=0x7f).contains(c) {
                *c = tables.latin_letters[usize::from(*c - 0x60)];
            } else if (0x40..=0x5f).contains(c) && *c != b'\\' {
                *c = tables.latin_letters[usize::from(*c - 0x40)];
            }
        }
        for c in &mut w[1..=length] {
            if *c == b'\\' {
                *c = b'+';
            }
        }
        let start = first.and_then(|p| self.origins.get(p)).copied().unwrap_or_default();
        Some(Token { word: self.word.clone(), terminator, has_stress_marks: marks, start })
    }
}
