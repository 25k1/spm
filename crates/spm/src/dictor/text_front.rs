use super::layout as l;
use super::workspace::{Address, Checked, Fault, TEXT_SEGMENT, WORD_SEGMENT, Workspace, d};
use crate::cp;

const KHA: u8 = cp!("х")[0];
const I: u8 = cp!("и")[0];
const Y: u8 = cp!("ы")[0];
const SLOT_SIZE: i32 = 0x32;

pub(super) const PHRASE_BYTES: usize = 0x5dc;
pub(super) const WORD_LIMIT: usize = 0x600;

pub(super) type Words = [Address; WORD_LIMIT];

fn digit(c: i32) -> bool {
    c > 0x2f && c < 0x3a
}

pub(super) fn s8(c: u8) -> i32 {
    i32::from(c.cast_signed())
}

pub(super) fn low16(v: i64) -> u16 {
    let b = v.to_le_bytes();
    u16::from_le_bytes([b[0], b[1]])
}

pub(super) fn far_entry(base: u16, i: i32) -> u16 {
    low16(i64::from(base) + 4 * i64::from(i))
}

fn word(words: &Words, i: i32) -> Address {
    words[usize::try_from(i).unwrap_or(usize::MAX)]
}

fn slot(words: &mut Words, i: i32) -> &mut Address {
    &mut words[usize::try_from(i).unwrap_or(usize::MAX)]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scan {
    EndOfText,
    Phrase,
}

pub(super) enum Piece<'a> {
    Phrase(&'a [u8]),
    Fixed(&'a [u8], usize),
}

#[derive(Debug, Clone)]
#[expect(clippy::struct_excessive_bools)]
pub(super) struct TextFront {
    pub(super) ws: Workspace,
    read: i32,
    out: i32,
    punctuation: u8,
    question: u8,
    emphasis: bool,
    pub(super) failed: bool,
    any_capitals: bool,
    expanded: bool,
    fixed_phrase: bool,
    mark_written: bool,
    pub(super) particle_kinds: Box<[i16]>,
}

impl TextFront {
    pub(super) fn new(data: &[u8]) -> Self {
        Self {
            ws: Workspace::new(data),
            read: 0,
            out: 0,
            punctuation: 0,
            question: 0,
            emphasis: false,
            failed: false,
            any_capitals: false,
            expanded: false,
            fixed_phrase: false,
            mark_written: false,
            particle_kinds: vec![0; WORD_LIMIT].into_boxed_slice(),
        }
    }

    fn input(i: i32) -> Address {
        Address::from(l::PHRASE_INPUT) + Address::from(i)
    }

    fn get(&self, i: i32) -> Checked<u8> {
        self.ws.at(Self::input(i))
    }

    fn set(&mut self, i: i32, v: u8) -> Checked<()> {
        self.ws.set(Self::input(i), v)
    }

    fn put(&mut self, c: u8) -> Checked<()> {
        self.set(self.out, c)?;
        self.out += 1;
        Ok(())
    }

    fn next_char(&mut self) -> Checked<u8> {
        let c = self.ws.at(TEXT_SEGMENT + Address::from(low16(i64::from(self.read))))?;
        self.read += 1;
        Ok(c)
    }

    fn far(&self, offset: u16) -> Checked<Address> {
        self.ws.far(offset)
    }

    fn expand_abbreviation(&mut self) -> Checked<()> {
        let mut q = Self::input(self.out);
        let mut si = self.out;
        while self.ws.at(q - 1)? == b' ' {
            q -= 1;
            self.out -= 1;
        }
        while self.ws.at(q - 1)? != b' ' && si > 0 {
            q -= 1;
            si -= 1;
        }
        let word_start = si;
        let length = low16(i64::from(self.out - si));
        let mut known = false;
        let mut wc = 0;
        while wc < 6 {
            if self.ws.compare_n(q, self.far(far_entry(0x302e, wc))?, length)? == 0 {
                known = true;
                break;
            }
            wc += 1;
        }
        let write = |me: &mut Self, mut q: Address, t: Address| -> Checked<()> {
            let n = me.ws.length(t)?;
            me.out = word_start;
            for i in 0..n {
                let v = me.ws.at(t + Address::from(i))?;
                me.ws.set(q, v)?;
                q += 1;
                me.out += 1;
            }
            me.expanded = true;
            Ok(())
        };
        if wc == 0 {
            let which = match self.next_char()? {
                c if c == cp!("д")[0] => 0,
                c if c == cp!("п")[0] => 1,
                c if c == cp!("е")[0] => 2,
                c if c == cp!("к")[0] => 3,
                _ => 4,
            };
            if which < 4 {
                if self.next_char()? == b'.' {
                    let t = self.far(far_entry(0x305e, which))?;
                    write(self, q, t)?;
                }
                self.expanded = true;
                return Ok(());
            }
        }
        if known {
            let t = self.far(far_entry(0x3046, wc))?;
            return write(self, q, t);
        }
        self.expanded = false;
        Ok(())
    }

    fn end_phrase(&mut self, mark: u8) -> Checked<Scan> {
        self.set(self.out, b'.')?;
        self.punctuation = mark;
        self.out += 1;
        Ok(Scan::Phrase)
    }

    fn in_set(&self, set: u16, c: u8) -> Checked<bool> {
        Ok(self.ws.find_byte(self.far(set)?, c)? != 0)
    }

    #[expect(clippy::too_many_lines)]
    fn scan(&mut self) -> Checked<Scan> {
        loop {
            let mut c = self.next_char()?;
            if c == 0 {
                return Ok(Scan::EndOfText);
            }
            let mut b = c;
            let mut w = s8(c);
            if b == cp!("ё")[0] || b == cp!("Ё")[0] {
                b = b'|';
                w = i32::from(b'|');
            }
            let mut handled = false;
            let mut again = true;
            while again {
                again = false;
                let Ok(ch) = u8::try_from(w) else { break };
                match ch {
                    b'"' | b'\'' | b'(' | b')' | b'[' | b']' | b'{' | b'}' => {
                        self.put(b' ')?;
                        self.put(b'-')?;
                        b = b' ';
                        w = i32::from(b' ');
                        again = true;
                    }
                    b'!' | b':' | b';' | b'?' | b'~' => return self.end_phrase(b),
                    b'.' => {
                        if self.out == 0 || self.in_set(l::UPPER_LETTERS, self.get(self.out - 1)?)? {
                            return self.end_phrase(b);
                        }
                        self.expand_abbreviation()?;
                        if !self.expanded {
                            return self.end_phrase(b);
                        }
                        handled = true;
                    }
                    b'>' => {
                        self.set(self.out, b' ')?;
                        self.expand_abbreviation()?;
                        self.out += 1;
                        handled = true;
                    }
                    b',' => {
                        if digit(s8(self.get(self.out - 1)?)) {
                            self.put(b',')?;
                            c = self.next_char()?;
                            if c == 0 {
                                return Ok(Scan::EndOfText);
                            }
                            b = c;
                            w = s8(c);
                            if !digit(w) {
                                self.set(self.out - 1, b'.')?;
                                self.punctuation = b',';
                                return Ok(Scan::Phrase);
                            }
                            again = true;
                        } else {
                            return self.end_phrase(b);
                        }
                    }
                    b' ' => {
                        if self.out >= 2 && self.get(self.out - 2)? == b' ' && self.get(self.out - 1)? == b'-' {
                            self.set(self.out - 1, b'.')?;
                            self.punctuation = b'-';
                            return Ok(Scan::Phrase);
                        }
                        self.put(b' ')?;
                        self.mark_written = false;
                        if self.out >= 5
                            && self.get(self.out - 5)? == b' '
                            && self.get(self.out - 4)? == cp!("к")[0]
                            && self.get(self.out - 3)? == cp!("г")[0]
                            && self.get(self.out - 2)? == cp!("т")[0]
                        {
                            self.fixed_phrase = true;
                        }
                        handled = true;
                    }
                    b'\n' => {
                        if self.out > 0 {
                            if self.get(self.out - 1)? == b'-' {
                                self.out -= 1;
                            } else {
                                self.put(b' ')?;
                            }
                        }
                        handled = true;
                    }
                    b'+' | b'/' | b'\\' => {
                        if self.out > 0 && self.in_set(l::VOWEL_LETTERS, self.get(self.out - 1)?)? && !self.mark_written {
                            self.put(b)?;
                            self.mark_written = true;
                        }
                        handled = true;
                    }
                    b'-' if digit(s8(self.get(self.out - 1)?)) => return self.end_phrase(b),
                    _ => {}
                }
            }
            if handled {
                continue;
            }
            if self.in_set(l::LOWER_LETTERS, b)? || self.in_set(l::UPPER_LETTERS, b)? || digit(w) || b == b'+' || b == b'-' || b == b'=' {
                self.put(b)?;
            }
        }
    }

    fn consumed(&self) -> usize {
        usize::try_from(self.read).unwrap_or(0)
    }

    pub(super) fn read(&mut self, notation: &[u8], piece: &mut dyn FnMut(Piece<'_>, usize) -> Checked<()>) -> Checked<()> {
        self.ws.load_text(notation);
        for i in 0..100 {
            self.set(i, b' ')?;
        }
        self.read = 0;
        loop {
            self.failed = false;
            for i in 0..200 {
                self.set(i, 0)?;
            }
            self.out = 0;
            let mut q = Self::input(0);
            loop {
                if self.ws.at(q)? == 0 {
                    self.ws.set(q, b' ')?;
                    break;
                }
                self.ws.set(q, b' ')?;
                q += 1;
            }
            self.fixed_phrase = false;
            if self.scan()? == Scan::EndOfText {
                return Ok(());
            }
            self.mark_written = false;
            if self.out == 1 {
                continue;
            }
            self.set(self.out, 0)?;
            self.build_phrase()?;
            if self.fixed_phrase {
                let count = usize::try_from(l::FIXED_RECORD_COUNT).unwrap_or(0);
                piece(Piece::Fixed(self.ws.bytes(d(l::FIXED_RECORDS), count * 13)?, count), self.consumed())?;
                continue;
            }
            if self.failed {
                continue;
            }
            let mut di = 1;
            while self.get(di)? != b'#' {
                di += 1;
            }
            let mut w = 1;
            self.set(di + 1, self.punctuation)?;
            if self.punctuation == b'?' {
                w += 1;
                self.set(di + w, if self.question == 0 { b'1' } else { b'2' })?;
            }
            if self.emphasis {
                w += 1;
                self.set(di + w, b'\\')?;
            }
            self.set(di + w + 1, 0)?;
            piece(Piece::Phrase(self.ws.bytes(Self::input(0), PHRASE_BYTES)?), self.consumed())?;
        }
    }

    fn spell_capitals(&mut self, p: Address) -> Checked<()> {
        let mut q = p;
        let mut spelling = false;
        while self.ws.at(q)? == b' ' {
            q += 1;
        }
        self.particle_kinds[..15].fill(0);
        while self.ws.at(q)? != 0 {
            let upper = self.far(l::UPPER_LETTERS)?;
            let x = self.ws.find_byte(upper, self.ws.at(q)?)?;
            if x == 0 {
                spelling = false;
            } else {
                self.any_capitals = true;
                let index = i32::from(self.ws.length(upper)?) - i32::from(self.ws.length(x)?);
                let lower = self.ws.at(self.far(l::LOWER_LETTERS)? + Address::from(index))?;
                let next = s8(self.ws.at(q + 1)?);
                let mut spell = spelling || self.ws.find_byte(upper, self.ws.at(q + 1)?)? != 0 || digit(next);
                if spell && self.ws.at(q + 1)? == 0x7c {
                    spell = false;
                }
                if !spell && next == i32::from(b'.') {
                    spell = true;
                    let v = if self.ws.at(q + 2)? == 0 { b'.' } else { b' ' };
                    self.ws.set(q + 1, v)?;
                }
                if spell {
                    let name = self.far(far_entry(l::CAPITAL_NAMES, index))?;
                    spelling = true;
                    let extra = i32::from(self.ws.length(name)?) - 1;
                    let rest = self.ws.length(q)?;
                    for _ in 0..extra {
                        self.ws.append(p, d(l::SPACE))?;
                    }
                    self.ws.move_bytes(q, q + Address::from(extra), rest)?;
                    self.ws.move_bytes(name, q, low16(i64::from(extra + 1)))?;
                    q += Address::from(extra);
                } else {
                    self.ws.set(q, lower)?;
                }
            }
            q += 1;
        }
        Ok(())
    }

    fn expand_symbols(&mut self, p: Address) -> Checked<()> {
        let mut q = p;
        while self.ws.at(q)? != 0 {
            if self.ws.at(q)? == b'=' {
                self.ws.set(q, b' ')?;
                let n = self.ws.length(q)?;
                self.ws.append(q, d(l::EQUALS_PADDING))?;
                self.ws.move_bytes(q, q + 7, n)?;
                self.ws.move_bytes(self.far(l::EQUALS_WORD)?, q, 7)?;
            }
            let before = s8(self.ws.at(q - 1)?);
            let after = s8(self.ws.at(q + 1)?);
            if self.ws.at(q)? == b'+' && (self.ws.at(q - 1)? == b' ' || digit(before) || digit(after)) {
                self.ws.set(q, b' ')?;
                let n = self.ws.length(q)?;
                self.ws.append(q, d(l::PLUS_PADDING))?;
                self.ws.move_bytes(q, q + 6, n)?;
                self.ws.move_bytes(self.far(l::PLUS_WORD)?, q, 6)?;
            }
            q += 1;
        }
        Ok(())
    }

    fn mark_foreign_words(&mut self, p: Address) -> Checked<()> {
        let eh = cp!("э")[0];
        for i in 0..l::FOREIGN_WORD_COUNT {
            let mut a = self.ws.find(p, self.far(far_entry(l::FOREIGN_WORDS, i))?)?;
            if a == 0 {
                continue;
            }
            let b = a;
            a += Address::from(self.ws.signed_word(d(far_entry(l::FOREIGN_WORD_OFFSETS, i)))?);
            self.ws.set(a, eh)?;
            a += Address::from(self.ws.signed_word(d(far_entry(l::FOREIGN_WORD_OFFSETS, i).wrapping_add(2)))?);
            self.ws.set(a, eh)?;
            a = self.ws.find(b, d(l::HYPHEN))?;
            if a != 0 {
                self.ws.set(a, b' ')?;
                a = self.ws.find(a, d(l::SECOND_HYPHEN))?;
                if a != 0 {
                    self.ws.set(a, b' ')?;
                }
            }
        }
        Ok(())
    }

    fn split_words(&mut self, p: Address, words: &mut Words) -> Checked<i32> {
        let at = |me: &Self, i: i32| me.ws.at(p + Address::from(i));
        let (mut di, mut count) = (0, 0);
        while at(self, di)? == b' ' {
            di += 1;
        }
        while at(self, di)? != b'.' {
            if usize::try_from(count).unwrap_or(0) >= WORD_LIMIT {
                return Err(Fault);
            }
            let slot_at = WORD_SEGMENT + Address::from(low16(i64::from(count * SLOT_SIZE)));
            let mut n: Address = 0;
            if di > 0 && at(self, di - 1)? == b'-' {
                self.ws.set(slot_at + n, b'-')?;
                n += 1;
            }
            let mut marked = false;
            loop {
                let c = at(self, di)?;
                if c == b' ' || c == b'.' || (marked && c == b'-') {
                    break;
                }
                if c == b'+' || c == b'\\' {
                    marked = true;
                }
                if c != b'-' {
                    self.ws.set(slot_at + n, c)?;
                    n += 1;
                }
                di += 1;
            }
            self.ws.set(slot_at + n, 0)?;
            *slot(words, count) = slot_at;
            count += 1;
            while matches!(at(self, di)?, b' ' | b'-') {
                di += 1;
            }
        }
        Ok(count)
    }

    fn matches_entry(&self, w: Address, base: u16, k: i32) -> Checked<bool> {
        Ok(self.ws.compare(w, self.far(far_entry(base, k))?)? == 0)
    }

    fn prepare_words(&mut self, words: &Words, count: i32) -> Checked<bool> {
        for di in 0..count {
            let w = word(words, di);
            if self.ws.find_byte(w, b'+')? != 0 || self.ws.find(w, d(l::EMPHASIS))? != 0 {
                continue;
            }
            let mut q = w;
            while self.ws.find_byte(d(l::WORD_VOWELS), self.ws.at(q)?)? == 0 {
                q += 1;
            }
            if self.ws.at(q)? != 0 {
                let n = self.ws.length(q)?;
                self.ws.append(q, d(l::WORD_START))?;
                self.ws.move_bytes(q, q + 1, n)?;
                q += 1;
                self.ws.set(q, b'+')?;
                continue;
            }
            let mut function_word = false;
            if count - 1 != di {
                let mut k = l::FIRST_SINGLE_LETTER_PREPOSITION;
                while k < l::FIRST_SINGLE_LETTER_PREPOSITION + 3 && !function_word {
                    function_word = self.matches_entry(w, l::PREPOSITIONS, k)?;
                    k += 1;
                }
            }
            if !function_word && di != 0 {
                let mut k = 3;
                while k < l::ENCLITIC_COUNT && !function_word {
                    function_word = self.matches_entry(w, l::ENCLITICS, k)?;
                    k += 1;
                }
            }
            if function_word {
                continue;
            }
            let first = self.ws.at(w)?;
            let spelled = self.far(l::SPELLED_LETTERS)?;
            if first < 0x61 || self.ws.find_byte(spelled, first)? == 0 {
                self.failed = true;
                return Ok(false);
            }
            let index = i32::from(self.ws.length(spelled)?) - i32::from(self.ws.length(self.ws.find_byte(spelled, first)?)?);
            let name = self.far(far_entry(l::LETTER_NAMES, index & 0xff))?;
            let name_length = self.ws.length(name)?;
            let n = self.ws.length(w)?.wrapping_add(1);
            self.ws.move_bytes(w, w + Address::from(name_length) - 1, n)?;
            self.ws.move_bytes(name, w, name_length)?;
        }
        Ok(true)
    }

    fn choose_stressed_word(&mut self, words: &Words, count: i32, any_capitals: bool) -> Checked<i32> {
        if self.punctuation == b'?' && (self.ws.compare(word(words, 0), d(l::ANSWER_A))? == 0 || self.ws.compare(word(words, 0), d(l::ANSWER_A_STRESSED))? == 0)
        {
            self.punctuation = b'~';
        }
        self.emphasis = self.ws.find(Self::input(0), d(l::EMPHASIS_MARK))? != 0;
        if self.punctuation == b'?' && !self.emphasis {
            for i in 0..count {
                if self.ws.compare(word(words, i), d(l::LI))? == 0 {
                    return Ok(i - 1);
                }
            }
        }
        self.question = 0;
        let mut stressed;
        if self.punctuation == b'?' && !self.emphasis && any_capitals {
            let mut found = false;
            let mut i = 0;
            while i < count && !found {
                for k in 0..l::QUESTION_WORD_COUNT {
                    if self.matches_entry(word(words, i), l::QUESTION_WORDS, k)? {
                        found = true;
                        self.question = 1;
                        break;
                    }
                }
                i += 1;
            }
            if found {
                i -= 1;
            }
            if found && count - 1 == i {
                found = false;
            }
            stressed = if found { i } else { count - 1 };
        } else {
            stressed = count - 1;
            for i in 0..count {
                let a = self.ws.find(word(words, i), d(l::EMPHASIS_IN_WORD))?;
                if a != 0 {
                    stressed = i;
                    self.ws.set(a, b'+')?;
                }
            }
        }
        if count == 1 && self.ws.find_byte(word(words, 0), b'+')? != 0 {
            stressed = 0;
            self.emphasis = true;
        }
        Ok(stressed)
    }

    fn drop_first(&mut self, q: Address) -> Checked<()> {
        let n = self.ws.length(q + 1)?;
        self.ws.move_bytes(q + 1, q, n)?;
        let end = q + Address::from(self.ws.length(q)?) - 1;
        self.ws.set(end, 0)
    }

    fn join_suffixes(&mut self, words: &Words, count: i32, stressed: &mut i32) -> Checked<()> {
        for di in 0..count {
            let w = word(words, di);
            if self.ws.at(w)? == b'-' {
                self.drop_first(w)?;
                let mut suffix = false;
                let mut k = 0;
                while k < l::HYPHEN_SUFFIX_COUNT && !suffix {
                    suffix = self.matches_entry(w, l::HYPHEN_SUFFIXES, k)?;
                    k += 1;
                }
                if suffix {
                    if di == 0 {
                        return Err(Fault);
                    }
                    let q = self.ws.find(w, d(l::STRESS_IN_SUFFIX))?;
                    let mut cut = 1;
                    if q == 0 {
                        cut = 0;
                    } else {
                        let n = self.ws.length(q + 1)?;
                        self.ws.move_bytes(q + 1, q, n)?;
                    }
                    let n = low16(i64::from(self.ws.length(w)?) - cut);
                    self.ws.append_n(word(words, di - 1), w, n)?;
                    self.ws.set(w, b'*')?;
                    if di == *stressed {
                        *stressed -= 1;
                    }
                }
            }
            while self.ws.at(w)? == b' ' {
                self.drop_first(w)?;
            }
        }
        for di in 1..count {
            let q = word(words, di);
            if self.ws.at(q)? != I {
                continue;
            }
            let mut r = word(words, di - 1);
            while self.ws.at(r + 1)? != 0 {
                r += 1;
            }
            if self.ws.contains(d(l::HARD_FINALS), 0x12, self.ws.at(r)?)? {
                self.ws.set(q, Y)?;
            }
        }
        Ok(())
    }

    #[expect(clippy::many_single_char_names)]
    fn join_prepositions(&mut self, words: &Words, count: i32, stressed: i32) -> Checked<()> {
        let mut preposition = false;
        let mut k;
        for di in 0..count {
            let w = word(words, di);
            let mut enclitic = false;
            k = 0;
            while k < l::ENCLITIC_COUNT {
                if self.matches_entry(w, l::ENCLITICS, k)? && di != 0 {
                    enclitic = true;
                    break;
                }
                k += 1;
            }
            if !enclitic {
                preposition = false;
                k = 0;
                while k < l::PREPOSITION_COUNT {
                    if self.matches_entry(w, l::PREPOSITIONS, k)? {
                        preposition = true;
                        break;
                    }
                    k += 1;
                }
            }
            if preposition && di == stressed {
                preposition = false;
            }
            if enclitic && self.emphasis && stressed == di {
                enclitic = false;
            }
            if enclitic {
                let n = if k >= 4 { 1 } else { 2 };
                self.ws.move_bytes(w, d(l::WORD_END), n)?;
                self.ws.append_n(d(l::WORD_END), d(l::ENCLITIC_END), 2)?;
                self.ws.append_n(word(words, di - 1), w, n)?;
                self.ws.set(w, b'*')?;
            }
            if self.ws.compare(w, self.far(l::PARTICLES)?)? == 0 && count - 1 == di && di > 0 {
                self.ws.append_n(word(words, di - 1), d(l::VIT), 4)?;
                self.ws.set(w, b'*')?;
            }
            if preposition && k == 0x13 {
                let next = word(words, di + 1);
                let mut a = self.ws.find(next, d(l::MNOY))?;
                if a == 0 {
                    a = self.ws.find(next, d(l::MNOYU))?;
                }
                if a == 0 {
                    preposition = false;
                }
            }
            if enclitic || !preposition || count - 1 == di {
                continue;
            }
            let next = word(words, di + 1);
            let iotated_next = self.ws.contains(d(l::IOTATED_VOWELS), 4, self.ws.at(next)?)?;
            let mut takes_hard_sign = false;
            let mut j = 0;
            while j < l::HARD_SIGN_PREPOSITION_COUNT && !takes_hard_sign {
                takes_hard_sign = i32::from(self.ws.signed_word(d(low16(i64::from(l::HARD_SIGN_PREPOSITIONS) + 2 * i64::from(j))))?) == k;
                j += 1;
            }
            if iotated_next && takes_hard_sign {
                self.ws.append(w, d(l::HARD_SIGN))?;
            }
            if k >= l::FIRST_SINGLE_LETTER_PREPOSITION {
                self.ws.append(w, d(l::STRESS))?;
            }
            let padding = i32::from(self.ws.length(w)?) - 1;
            self.ws.append(w, next)?;
            let mut a = self.ws.find(w, d(l::JOINED_STRESS))?;
            let n = self.ws.length(a + 1)?;
            self.ws.move_bytes(a + 1, a, n)?;
            while self.ws.at(a + 1)? != 0 {
                a += 1;
            }
            self.ws.set(a, 0)?;
            for _ in 0..padding {
                self.ws.append(next, d(l::PADDING_STAR))?;
            }
            let n = self.ws.length(w)?;
            self.ws.move_bytes(w, next, n)?;
            self.ws.set(w, b'*')?;
        }
        Ok(())
    }

    fn transcribe_words(&mut self, words: &mut Words, count: i32, stressed: &mut i32) -> Checked<i32> {
        const FIXED: [(u16, u16); 3] = [(l::PARTICLE_END, l::VIT_WORD), (l::NI_END, l::NI_WORD), (l::NU_END, l::NU_WORD)];
        let (mut out, mut skipped) = (0, 0);
        for di in 0..count {
            let q = word(words, di);
            if self.ws.at(q)? == b'*' && di < *stressed {
                skipped += 1;
            }
            if self.ws.at(q)? == b'*' {
                continue;
            }
            let mut k = 0;
            let mut particle = false;
            while k < l::PARTICLE_COUNT {
                if self.ws.compare(self.far(far_entry(l::PARTICLES, k))?, q)? == 0 {
                    particle = true;
                    self.particle_kinds[usize::try_from(out).unwrap_or(usize::MAX)] = 2;
                    break;
                }
                k += 1;
            }
            if particle && count - 1 != di && di != *stressed && k < 3 {
                let (end, replacement) = FIXED[usize::try_from(k).unwrap_or(0)];
                self.ws.append(word(words, out), d(end))?;
                *slot(words, out) = d(replacement);
                out += 1;
            } else if particle && count - 1 != di && di != *stressed {
                self.transcribe(q)?;
                *slot(words, out) = q;
                out += 1;
                let a = self.ws.find(word(words, di), d(l::PARTICLE_STRESS))?;
                let n = self.ws.length(a + 1)?;
                self.ws.move_bytes(a + 1, a, n)?;
            } else {
                self.transcribe(q)?;
                *slot(words, out) = q;
                out += 1;
            }
        }
        *stressed -= skipped;
        Ok(out)
    }

    fn assimilate_across(&mut self, words: &Words, count: i32) -> Checked<()> {
        let mut di = 0;
        while count - 1 > di {
            let mut q = word(words, di);
            while self.ws.at(q + 1)? != b'*' {
                q += 1;
            }
            let mut r = word(words, di + 1) + 1;
            if self.ws.at(q)? == b'\'' {
                q -= 1;
            }
            let mut voicing = false;
            for k in 0..10u16 {
                if k != 5 && self.ws.data(l::VOICED_PAIRS + k)? == self.ws.at(r)? {
                    voicing = true;
                    break;
                }
            }
            while voicing {
                let mut k = 0u16;
                while k < 10 {
                    if self.ws.data(l::VOICELESS_PAIRS + k)? == self.ws.at(q)? {
                        break;
                    }
                    k += 1;
                }
                if k == 10 {
                    break;
                }
                let v = self.ws.data(l::VOICED_PAIRS + k)?;
                self.ws.set(q, v)?;
                q -= 1;
                if self.ws.at(q)? == b'\'' {
                    q -= 1;
                }
                if k == 5 {
                    voicing = false;
                }
                if self.ws.at(q)? == b'*' {
                    break;
                }
            }
            q = word(words, di);
            while self.ws.at(q + 1)? != b'*' {
                q += 1;
            }
            r = word(words, di + 1) + 1;
            if self.ws.at(q)? == b'2' {
                q -= 1;
            }
            let mut reducible =
                self.particle_kinds[usize::try_from(di).unwrap_or(usize::MAX)] != 2 && self.ws.contains(d(l::REDUCIBLE_VOWELS), 6, self.ws.at(q)?)?;
            let back = if self.ws.at(q - 1)? == b'+' { 2 } else { 1 };
            if self.ws.contains(d(l::REDUCIBLE_VOWELS), 8, self.ws.at(q - back)?)? {
                reducible = false;
            }
            if !reducible || count - 1 == di {
                di += 1;
                continue;
            }
            while !self.ws.contains(d(l::REDUCIBLE_VOWELS), 8, self.ws.at(r)?)? {
                r += 1;
            }
            if self.ws.at(r + 1)? == b'+' {
                di += 1;
                continue;
            }
            if self.ws.at(q)? == cp!("у")[0] {
                self.ws.set(q + 1, b'1')?;
            } else {
                let was_i = self.ws.at(q)? == I;
                let before = self.ws.at(q - 1)?;
                self.ws.set(q, if before == b'\'' || before == b'"' { cp!("ь")[0] } else { cp!("ъ")[0] })?;
                if was_i && self.ws.at(q - 1)? == b'+' {
                    self.ws.set(q, cp!("ь")[0])?;
                }
            }
            di += 1;
        }
        Ok(())
    }

    fn write_phrase(&mut self, p: Address, words: &Words, count: i32) -> Checked<()> {
        for i in 0..200 {
            self.ws.set(p + i, b' ')?;
        }
        self.ws.set(p + 1, b' ')?;
        self.ws.set(p, b'#')?;
        let mut w: Address = 2;
        for di in 0..count {
            let mut q = word(words, di);
            loop {
                q += 1;
                let c = self.ws.at(q)?;
                if c == b'*' || c == b'\n' {
                    break;
                }
                self.ws.set(p + w, c)?;
                w += 1;
            }
            self.ws.set(p + w, b' ')?;
            w += 1;
            if count - 1 == di {
                self.ws.set(p + w, b'#')?;
            }
        }
        self.ws.set(p + w + 1, 0)
    }

    fn build_phrase(&mut self) -> Checked<bool> {
        let p = Self::input(0);
        let mut words: Words = [0; WORD_LIMIT];
        self.ws.set_data(l::WORD_END, b'*')?;
        self.ws.set_data(l::WORD_END + 1, 0)?;
        let mut q = p;
        loop {
            let a = self.ws.find(q, d(l::GOD))?;
            if a == 0 {
                break;
            }
            if (p >> 16) != ((a + 3) >> 16) {
                return Err(Fault);
            }
            let c = self.ws.at(a + 3)?;
            self.ws.set(a + 2, if c == b' ' || c == b'.' { KHA } else { b'h' })?;
            q = a + 1;
        }
        self.any_capitals = false;
        self.spell_capitals(p)?;
        self.expand_symbols(p)?;
        self.mark_foreign_words(p)?;
        let count = self.split_words(p, &mut words)?;
        if !self.prepare_words(&words, count)? {
            return Ok(false);
        }
        let mut stressed = self.choose_stressed_word(&words, count, self.any_capitals)?;
        self.join_suffixes(&words, count, &mut stressed)?;
        self.join_prepositions(&words, count, stressed)?;
        let count = self.transcribe_words(&mut words, count, &mut stressed)?;
        self.assimilate_across(&words, count)?;
        loop {
            if stressed < 0 {
                self.failed = true;
                return Ok(false);
            }
            let a = self.ws.find(word(&words, stressed), d(l::WORD_STRESS))?;
            if a != 0 {
                let mark = match self.punctuation {
                    b'!' | b'.' | b':' | b';' => Some(b'<'),
                    b',' | b'-' => Some(if self.emphasis { b'-' } else { b'>' }),
                    b'?' => Some(b'?'),
                    b'~' => Some(b'~'),
                    _ => None,
                };
                if let Some(m) = mark {
                    self.ws.set(a, m)?;
                }
                break;
            }
            if stressed > 0 {
                stressed -= 1;
            } else {
                self.failed = true;
                return Ok(false);
            }
        }
        self.write_phrase(p, &words, count)?;
        Ok(true)
    }
}
