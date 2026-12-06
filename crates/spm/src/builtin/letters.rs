use super::buffers::{PHONEME_SIZE, PhonemeBuffer, WORD_GAP};
use super::{first_string, fixed, index, letter, low8, position_in, string_list};
use crate::error::DataError;
use crate::pack::ResourcePack;
use crate::text::cp1251::is_digit;

const SPACE: u8 = 0x20;
const JOIN: u8 = 0x2b;
const STRESS_MARK: u8 = 0x34;
const NO_MARK: u16 = 0xffff;
const CAPACITY: i32 = PHONEME_SIZE - 1;
const DIGIT_SLASH: u8 = 0x2f;
const SOFT_SIGN: u8 = letter('ь');
const HARD_SIGN: u8 = letter('ъ');
const LETTER_O: u8 = letter('о');
const LETTER_I: u8 = letter('и');
const LETTER_YA: u8 = letter('я');
const LETTER_T: u8 = letter('т');
const LETTER_SH: u8 = letter('ш');
const LETTER_ZH: u8 = letter('ж');
const LETTER_M: u8 = letter('м');
const LETTER_N: u8 = letter('н');

type Map = [u8; 16];
type Words = Vec<Vec<u8>>;

#[derive(Debug, Clone)]
pub(super) struct LetterTables {
    phrase_punctuation: Vec<u8>,
    spelled_letters: Vec<u8>,
    consonants: Vec<u8>,
    vowels: Vec<u8>,
    iotated_vowels: Vec<u8>,
    plain_vowels: Vec<u8>,
    softeners: Vec<u8>,
    voiced: Vec<u8>,
    voiceless: Vec<u8>,
    voicing_context: Vec<u8>,
    palatal_context: Vec<u8>,
    named_symbols: Vec<u8>,
    short_endings: Vec<u8>,
    long_endings: Vec<u8>,
    end_codes: Map,
    final_consonants: Map,
    softened_consonants: Map,
    softened_voiced: Map,
    hard_consonants: Map,
    vowel_sounds: Map,
    iotation: Map,
    soft_stops: Map,
    hard_stops: Map,
    letter_names: Words,
    symbol_names: Words,
    short_ending_sounds: Words,
    long_ending_sounds: Words,
    units: Words,
    tens: Words,
    hundreds: Words,
    feminine: Words,
    scales: Words,
}

impl LetterTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let name = |part: &str| format!("builtin.letters.{part}");
        let text = |part: &str| first_string(pack, &name(part));
        let map = |part: &str| fixed::<16>(pack, &name(part), "damaged letter tables");
        let words = |part: &str| string_list(pack, &name(part));
        Ok(Self {
            phrase_punctuation: text("phrase_punctuation")?,
            spelled_letters: text("spelled_letters")?,
            consonants: text("consonants")?,
            vowels: text("vowels")?,
            iotated_vowels: text("iotated_vowels")?,
            plain_vowels: text("plain_vowels")?,
            softeners: text("softeners")?,
            voiced: text("voiced")?,
            voiceless: text("voiceless")?,
            voicing_context: text("voicing_context")?,
            palatal_context: text("palatal_context")?,
            named_symbols: text("named_symbols")?,
            short_endings: text("short_endings")?,
            long_endings: text("long_endings")?,
            end_codes: map("end_codes")?,
            final_consonants: map("final_consonants")?,
            softened_consonants: map("softened_consonants")?,
            softened_voiced: map("softened_voiced")?,
            hard_consonants: map("hard_consonants")?,
            vowel_sounds: map("vowel_sounds")?,
            iotation: map("iotation")?,
            soft_stops: map("soft_stops")?,
            hard_stops: map("hard_stops")?,
            letter_names: words("letter_names")?,
            symbol_names: words("symbol_names")?,
            short_ending_sounds: words("short_ending_sounds")?,
            long_ending_sounds: words("long_ending_sounds")?,
            units: words("units")?,
            tens: words("tens")?,
            hundreds: words("hundreds")?,
            feminine: words("feminine")?,
            scales: words("scales")?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Word {
    pub(super) bytes: [u8; 256],
}

impl Default for Word {
    fn default() -> Self {
        Self { bytes: [0; 256] }
    }
}

impl Word {
    fn length(&self) -> i32 {
        i32::from(self.bytes[0])
    }

    fn at(&self, k: i32) -> u8 {
        self.bytes[index(k & 0xff)]
    }
}

fn is_mark(c: u8) -> bool {
    c == JOIN || c == b'\\'
}

fn find_sub(haystack: &[u8], needle: &[u8]) -> i32 {
    haystack.windows(needle.len()).position(|w| w == needle).map_or(0, |p| i32::try_from(p).unwrap_or(i32::MAX) + 1)
}

#[derive(Debug, Clone, Default)]
pub(super) struct PhraseBuilder {
    buffer: PhonemeBuffer,
    length: i32,
    word_start: i32,
    group_end: u8,
    context: [u8; 4],
    position: u8,
    stressed: bool,
    mark_position: u16,
    tag: u32,
}

impl PhraseBuilder {
    pub(super) fn reset(&mut self) {
        self.buffer.fill(WORD_GAP);
        self.length = 0;
    }

    pub(super) fn phonemes(&self) -> &PhonemeBuffer {
        &self.buffer
    }

    pub(super) fn group_end(&self) -> u8 {
        self.group_end
    }

    fn put(&mut self, v: u8) -> bool {
        if self.length < CAPACITY {
            self.buffer.set_tagged(self.length, v, self.tag);
            self.length += 1;
            return true;
        }
        self.buffer.set(CAPACITY, WORD_GAP);
        false
    }

    fn put_mapped(&mut self, map: &Map, k: i32) -> bool {
        self.put(map[index(k & 0xff) % map.len()])
    }

    fn put_word(&mut self, words: &Words, k: i32) -> bool {
        if let Some(word) = words.get(index(k & 0xff)) {
            for &c in word {
                if self.length >= CAPACITY {
                    break;
                }
                self.buffer.set_tagged(self.length, c, self.tag);
                self.length += 1;
            }
        }
        self.buffer.set(CAPACITY, WORD_GAP);
        self.length < CAPACITY
    }

    fn finish_phrase_word(&mut self, t: &LetterTables, terminator: u8) -> bool {
        let k = position_in(&t.named_symbols, terminator);
        if k != 0 {
            if self.buffer.at(self.length - 1) != WORD_GAP {
                self.put_mapped(&t.end_codes, 1);
            }
            self.put_word(&t.symbol_names, k);
            return self.put_mapped(&t.end_codes, 1);
        }
        if self.buffer.at(self.length - 1) == WORD_GAP && self.length > 0 {
            self.length -= 1;
        }
        let k = position_in(&t.phrase_punctuation, terminator);
        let mut ok = self.put_mapped(&t.end_codes, k);
        self.group_end = t.end_codes[index(k) % t.end_codes.len()];
        if k > 1 {
            self.word_start = self.length;
            ok = false;
        }
        ok
    }

    pub(super) fn add_word(&mut self, t: &LetterTables, word: &Word, terminator: u8, has_stress_marks: bool, tag: u32) -> bool {
        self.word_start = self.length;
        self.tag = tag;
        let ok = Converter { b: self, t, w: word, marks: has_stress_marks }.run();
        ok && self.finish_phrase_word(t, terminator)
    }

    pub(super) fn close(&mut self) {
        self.length = self.word_start;
        for k in self.length..PHONEME_SIZE - 1 {
            self.buffer.set_tagged(k, WORD_GAP, 0);
        }
        if self.buffer.at(self.length - 1) == WORD_GAP {
            self.buffer.set(self.length - 1, self.buffer.at(self.length - 1).wrapping_add(1));
            self.buffer.set_tagged(self.length, WORD_GAP, 0);
        }
        if (0..PHONEME_SIZE).any(|k| (0x2b..=0x33).contains(&self.buffer.at(k))) {
            return;
        }
        self.buffer.set_tagged(self.length.min(CAPACITY), 0x2b, 0);
    }
}

struct Converter<'a> {
    b: &'a mut PhraseBuilder,
    t: &'a LetterTables,
    w: &'a Word,
    marks: bool,
}

impl Converter<'_> {
    fn c(&self, i: usize) -> u8 {
        self.b.context[i]
    }

    fn set_c(&mut self, i: usize, v: u8) {
        self.b.context[i] = v;
    }

    fn found(set: &[u8], c: u8) -> bool {
        position_in(set, c) != 0
    }

    fn run(&mut self) -> bool {
        let mut ok = true;
        if self.w.length() == 0 {
            return ok;
        }
        self.b.stressed = false;
        if is_digit(self.w.at(1)) && is_digit(self.w.at(self.w.length())) {
            ok = self.number();
        }
        self.b.mark_position = NO_MARK;
        let first = self.first();
        self.set_c(1, first);
        loop {
            if self.advance() == SPACE {
                return ok;
            }
            self.set_c(0, self.c(1));
            let here = self.here();
            self.set_c(1, here);
            let ahead = self.ahead();
            self.set_c(2, ahead);
            let two_ahead = self.two_ahead();
            self.set_c(3, two_ahead);
            let t = self.t;
            let k = position_in(&t.spelled_letters, self.c(1));
            if k != 0 && self.c(0) == SPACE && self.c(2) == SPACE {
                self.b.mark_position = super::low16(self.b.length);
                ok = self.b.put_word(&t.letter_names, k - 1);
                continue;
            }
            let pos = i32::from(self.b.position);
            let len = self.w.length();
            if len == pos + 2
                && pos != 1
                && let Some(r) = self.ending(3, &t.short_endings, &t.short_ending_sounds, 3)
            {
                ok = r;
                continue;
            }
            if len == pos + 3
                && let Some(r) = self.ending(4, &t.long_endings, &t.long_ending_sounds, 4)
            {
                ok = r;
                continue;
            }
            if Self::found(&t.vowels, self.c(1)) {
                ok = self.vowel();
                continue;
            }
            if Self::found(&t.softeners, self.c(1)) && (Self::found(&t.iotated_vowels, self.c(2)) || self.c(2) == SOFT_SIGN) {
                let k = position_in(&t.softeners, self.c(0));
                if k != 0 {
                    ok = self.b.put_mapped(&t.iotation, k);
                }
            }
            let k = position_in(&t.consonants, self.c(1));
            if k == 0 {
                continue;
            }
            ok = self.consonant(k);
        }
    }

    fn at(&self, k: i32) -> u8 {
        if (k & 0xff) > self.w.length() { SPACE } else { self.w.at(k) }
    }

    fn skippable(&self, k: i32) -> bool {
        is_mark(self.w.at(k)) && k <= self.w.length()
    }

    fn here(&self) -> u8 {
        self.at(i32::from(self.b.position))
    }

    fn ahead(&mut self) -> u8 {
        let mut k = (i32::from(self.b.position) + 1) & 0xff;
        while self.skippable(k) {
            self.b.stressed = true;
            k = (k + 1) & 0xff;
        }
        self.at(k)
    }

    fn two_ahead(&self) -> u8 {
        let mut k = (i32::from(self.b.position) + 1) & 0xff;
        while self.skippable(k) {
            k = (k + 1) & 0xff;
        }
        k = (k + 1) & 0xff;
        while self.skippable(k) {
            k = (k + 1) & 0xff;
        }
        self.at(k)
    }

    fn first(&mut self) -> u8 {
        self.b.position = 0;
        SPACE
    }

    fn advance(&mut self) -> u8 {
        self.b.position = self.b.position.wrapping_add(1);
        while self.skippable(i32::from(self.b.position)) {
            self.b.position = self.b.position.wrapping_add(1);
            if self.b.mark_position == NO_MARK {
                self.b.put(STRESS_MARK);
            }
            self.b.stressed = false;
        }
        self.here()
    }

    fn vowel(&mut self) -> bool {
        let t = self.t;
        let (c0, c1, c2) = (self.c(0), self.c(1), self.c(2));
        if c0 == SOFT_SIGN || (Self::found(&t.iotated_vowels, c1) && (Self::found(&t.vowels, c0) || c0 == SPACE || c0 == HARD_SIGN)) {
            self.b.put(0xa);
        }
        let mut k = position_in(&t.plain_vowels, c1) + position_in(&t.iotated_vowels, c1);
        if self.marks && c1 == LETTER_O && !self.b.stressed {
            k += 1;
        } else if c1 == LETTER_I {
            k = 6;
        }
        let stressed = self.b.stressed;
        if c1 == LETTER_YA && !stressed && c0 != SPACE && c2 != SPACE && self.marks {
            k = 2;
        }
        if c1 == LETTER_YA && !stressed && c0 == SPACE && self.marks {
            k = 2;
        }
        if c1 == LETTER_YA && c2 == LETTER_T {
            k = 5;
        }
        self.b.put_mapped(&t.vowel_sounds, k)
    }

    fn consonant(&mut self, k: i32) -> bool {
        let t = self.t;
        let (c1, c2, c3) = (self.c(1), self.c(2), self.c(3));
        if k < 10 {
            let map = if c2 == SOFT_SIGN || Self::found(&t.iotated_vowels, c2) { &t.soft_stops } else { &t.hard_stops };
            return self.b.put_mapped(map, k);
        }
        let vl = position_in(&t.voiceless, c1);
        let vd = position_in(&t.voiced, c1);
        if c2 == SPACE || Self::found(&t.voicing_context, c2) {
            if c2 == LETTER_SH && vl + vd == 2 {
                return self.b.put(0x27);
            }
            return self.b.put_mapped(&t.final_consonants, vl + vd);
        }
        if c2 == SOFT_SIGN {
            if c3 == SPACE || Self::found(&t.voicing_context, c3) {
                return self.b.put_mapped(&t.softened_consonants, vl + vd);
            }
            return if vl != 0 { self.b.put_mapped(&t.softened_consonants, vl) } else { self.b.put_mapped(&t.softened_voiced, vd) };
        }
        if Self::found(&t.iotated_vowels, c2) {
            return if vl != 0 { self.b.put_mapped(&t.softened_consonants, vl) } else { self.b.put_mapped(&t.softened_voiced, vd) };
        }
        if Self::found(&t.palatal_context, c2) {
            if c2 == LETTER_ZH && vl + vd == 2 {
                return self.b.put(9);
            }
            return self.b.put_mapped(&t.hard_consonants, vl + vd);
        }
        if vl != 0 {
            return self.b.put_mapped(&t.final_consonants, vl);
        }
        if c2 == LETTER_ZH && vd == 2 {
            return self.b.put(9);
        }
        self.b.put_mapped(&t.hard_consonants, vd)
    }

    fn ending(&mut self, size: i32, endings: &[u8], sounds: &Words, divisor: i32) -> Option<bool> {
        let p = i32::from(self.b.position);
        let n = self.w.length();
        let mut sub = Vec::new();
        if p <= n {
            let start = p.max(1);
            let count = size.min(n - start + 1);
            for j in 0..count {
                sub.push(self.w.at(start + j));
            }
        }
        let mut k = if sub.is_empty() { 0 } else { find_sub(endings, &sub) };
        let first = if size == 3 { 1 } else { 5 };
        if k == first && p == 3 && self.w.at(1) == LETTER_M && self.w.at(2) == LETTER_N {
            k = 0;
        }
        if k == first && p == 5 && self.w.at(3) == LETTER_M && self.w.at(4) == LETTER_N {
            k = 0;
        }
        if size == 4 && p == 1 {
            if k == 0xd {
                self.b.put(0xa);
            } else {
                k = 0;
            }
        }
        if k == 0 || (k - 1) % divisor != 0 {
            return None;
        }
        k = if size == 3 { k / 3 } else { k >> 2 };
        if (if size == 3 { k == 3 } else { k > 3 }) && Self::found(&self.t.consonants, self.c(0)) {
            k += 1;
        }
        let ok = self.b.put_word(sounds, k);
        self.b.position = low8(self.w.length());
        Some(ok)
    }

    fn hundreds(&mut self, plain_ones: bool) -> bool {
        let t = self.t;
        let mut ok = true;
        self.set_c(3, b'0');
        let (c0, c1, c2) = (self.c(0), self.c(1), self.c(2));
        if c0 > b'0' && c0 <= b'9' {
            ok = self.b.put_word(&t.hundreds, i32::from(c0) - i32::from(b'1'));
            self.b.put(WORD_GAP);
        }
        if (c1 > b'1' && c1 <= b'9') || (c1 == b'0' && c0 == DIGIT_SLASH) {
            ok = self.b.put_word(&t.tens, i32::from(c1) - i32::from(b'0'));
            self.b.put(WORD_GAP);
        } else if c1 == b'1' {
            self.set_c(3, b':');
        }
        let c3 = self.c(3);
        if (c2 == b'1' || c2 == b'2') && !plain_ones && c3 == b'0' {
            return self.b.put_word(&t.feminine, i32::from(c2) - i32::from(b'1'));
        }
        if (b'1'..=b'9').contains(&c2)
            || (c2 == b'0' && c0 == DIGIT_SLASH && c1 == DIGIT_SLASH)
            || c3 == b':'
            || (c2 == b'0' && c0 == DIGIT_SLASH && c1 == b'0')
        {
            ok = self.b.put_word(&t.units, i32::from(c3) + i32::from(c2) - 0x60);
        }
        ok
    }

    #[expect(clippy::many_single_char_names)]
    fn number(&mut self) -> bool {
        let t = self.t;
        let w = self.w;
        let mut ok = true;
        let n = w.length();
        if n == 7 {
            let triples = [[w.at(1), w.at(2), w.at(3)], [DIGIT_SLASH, w.at(4), w.at(5)], [DIGIT_SLASH, w.at(6), w.at(7)]];
            for triple in triples {
                self.b.context[..3].copy_from_slice(&triple);
                ok = self.hundreds(true);
                self.b.put(JOIN);
            }
            return ok;
        }
        let mut g = (n - 1) / 3;
        self.b.position = low8(g);
        if g < 5 {
            loop {
                g = i32::from(self.b.position);
                let mut k = (n - 3 * g - 2) & 0xff;
                self.set_c(0, if (1..=0x64).contains(&k) { w.at(k) } else { DIGIT_SLASH });
                k = (k + 1) & 0xff;
                self.set_c(1, if k < 1 { DIGIT_SLASH } else { w.at(k) });
                k = (k + 1) & 0xff;
                self.set_c(2, w.at(k));
                if self.c(0) != b'0' || self.c(1) != b'0' || self.c(2) != b'0' {
                    ok = self.hundreds(g != 1);
                    if g > 0 {
                        self.b.put(WORD_GAP);
                        ok = self.b.put_word(&t.scales, g - 1);
                        let (c1, c2) = (self.c(1), self.c(2));
                        if c1 == b'1' || c2 > b'4' {
                            if g > 1 {
                                self.b.put(2);
                                self.b.put(6);
                            }
                        } else {
                            if c2 == b'1' && g == 1 {
                                self.b.put(2);
                            }
                            if c2 > b'1' && g == 1 {
                                self.b.put(5);
                            }
                            if c2 > b'1' && g > 1 {
                                self.b.put(2);
                            }
                        }
                        self.b.put(JOIN);
                    }
                }
                if self.b.position == 0 {
                    break;
                }
                self.b.position -= 1;
            }
        }
        let m = self.b.length;
        if self.b.buffer.at(m - 1) == JOIN && m < CAPACITY - 1 {
            self.b.length = m - 1;
        }
        ok
    }
}
