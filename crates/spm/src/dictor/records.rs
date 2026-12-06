use super::melody::MelodyPlanner;
use super::units::{RECORD_SIZE, Record};
use super::workspace::{Checked, Fault};
use super::{index, low8, s16};
use crate::cp;
use crate::error::DataError;
use crate::pack::ResourcePack;

pub(super) const BOUNDARY: u8 = b'#';
pub(super) const SPACE: u8 = b' ';
const SOFT_QUOTE: u8 = b'\'';
const DOUBLE_QUOTE: u8 = b'"';
const A: u8 = cp!("а")[0];
const I: u8 = cp!("и")[0];
const O: u8 = cp!("о")[0];
const U: u8 = cp!("у")[0];
const Y: u8 = cp!("ы")[0];
const SOFT: u8 = cp!("ь")[0];
const HARD: u8 = cp!("ъ")[0];
const EH: u8 = cp!("э")[0];
const ER: u8 = cp!("р")[0];
const DE: u8 = cp!("д")[0];
const EN: u8 = cp!("н")[0];
const TE: u8 = cp!("т")[0];
const KHA: u8 = cp!("х")[0];
const FINAL_MARK: u8 = 0x32;
const OPEN_MARK: u8 = 0x31;
const STRESS: u8 = 0x2b;
const GLIDE: u8 = 0x28;
const HARD_LETTERS: &[u8] = b"\xe1\xe2\xe3\xe4\xe6\xe7\xea\xeb\xec\xed\xef\xf0\xf1\xf2\xf4\xf5\xf6\xf8hz";
const HARD_CODES: &[u8] = b"0151030224221352414211612112265425235327";
const SOFT_LETTERS: &[u8] = b"\xe1\xe2\xe3\xe4\xe6\xe7\xe9\xea\xeb\xec\xed\xef\xf0\xf1\xf2\xf4\xf5\xf7\xf9j";
const SOFT_CODES: &[u8] = b"0456060536327116574344146231153555343337";
const VOWEL_BASE: [i32; 3] = [50, 40, 45];
const PHRASE_SIZE: i32 = 0x5dc;

pub(super) const LEVEL: i32 = 0;
pub(super) const SYLLABLE_END: i32 = 3000;
pub(super) const MELODY_START: i32 = 6000;
pub(super) const MELODY_END: i32 = 9000;
const PITCH_START: i32 = 12000;
const PITCH_END: i32 = 15000;

pub(super) const VOWEL_INDEX: usize = 8;
pub(super) const DURATION: usize = 9;
pub(super) const WORDS: usize = 10;
pub(super) const STRESSED: usize = 11;
const COUNT: usize = 12;
pub(super) const POSITION: usize = 14;
pub(super) const PITCH_SHIFT: usize = 15;

fn tenth(v: i32) -> i32 {
    i32::from(s16(v)) / 10
}

fn quote(c: u8) -> bool {
    c == SOFT_QUOTE || c == DOUBLE_QUOTE
}

pub(super) fn within(set: &[u8], c: u8) -> bool {
    c == 0 || set.contains(&c)
}

fn words<const N: usize>(b: &[u8]) -> Result<[i16; N], DataError> {
    if b.len() != 2 * N {
        return Err(DataError::new("damaged Диктор record tables"));
    }
    let mut out = [0; N];
    for (o, w) in out.iter_mut().zip(b.as_chunks::<2>().0) {
        *o = i16::from_le_bytes(*w);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub(super) struct RecordTables {
    vowels: Vec<u8>,
    marks: Vec<u8>,
    modifiers: Vec<u8>,
    voiceless: Vec<u8>,
    voiced: Vec<u8>,
    sonorants: Vec<u8>,
    pub(super) sounding: Vec<u8>,
    stressed_durations: [i16; 72],
    pitch_values: [i16; 64],
    fixed_units: [Vec<u8>; 13],
}

impl RecordTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let text = |name: &str| -> Result<Vec<u8>, DataError> {
            let section = format!("dictor.records.{name}");
            pack.strings(&section)?.first().map(|s| s.to_vec()).ok_or_else(|| DataError::new(format!("damaged section {section}")))
        };
        let units: Vec<Vec<u8>> = pack.strings("dictor.records.fixed_units")?.into_iter().map(<[u8]>::to_vec).collect();
        Ok(Self {
            vowels: text("vowels")?,
            marks: text("marks")?,
            modifiers: text("modifiers")?,
            voiceless: text("voiceless")?,
            voiced: text("voiced")?,
            sonorants: text("sonorants")?,
            sounding: text("sounding")?,
            stressed_durations: words(pack.bytes("dictor.records.stressed_durations")?)?,
            pitch_values: words(pack.bytes("dictor.records.pitch_values")?)?,
            fixed_units: units.try_into().map_err(|_| DataError::new("damaged Диктор record tables"))?,
        })
    }
}

#[derive(Debug, Clone)]
pub(super) struct WorkMemory {
    cells: Box<[i16]>,
}

impl WorkMemory {
    fn slot(region: i32, i: i32) -> usize {
        index((region.wrapping_add(i.wrapping_mul(2)) & 0xffff) >> 1)
    }

    pub(super) fn get(&self, region: i32, i: i32) -> i32 {
        i32::from(self.cells[Self::slot(region, i)])
    }

    pub(super) fn set(&mut self, region: i32, i: i32, v: i32) {
        self.cells[Self::slot(region, i)] = s16(v);
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Registers {
    cells: [i16; 32],
}

impl Registers {
    pub(super) fn get(&self, k: usize) -> i32 {
        i32::from(self.cells[k])
    }

    pub(super) fn set(&mut self, k: usize, v: i32) {
        self.cells[k] = s16(v);
    }

    pub(super) fn step(&self, i: i32) -> i32 {
        self.get(index(i & 31))
    }

    fn add_step(&mut self, i: i32) {
        let k = index(i & 31);
        self.set(k, self.get(k) + 1);
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Symbols {
    previous: u8,
    previous_mark: u8,
    next: u8,
    next_mark: u8,
    pub(super) punctuation: u8,
    current: u8,
    current_mark: u8,
}

#[derive(Debug, Clone)]
pub(super) struct RecordBuilder {
    pub(super) work: WorkMemory,
    pub(super) r: Registers,
    pub(super) s: Symbols,
    phrase: Box<[u8]>,
    records: Box<[u8]>,
    speed: i32,
    last_vowel_class: i32,
    last_name: [u8; 4],
    soft_before: bool,
    soft_after: bool,
}

impl RecordBuilder {
    pub(super) fn new() -> Self {
        Self {
            work: WorkMemory { cells: vec![0; 0x8000].into_boxed_slice() },
            r: Registers::default(),
            s: Symbols::default(),
            phrase: vec![0; index(PHRASE_SIZE) + 16].into_boxed_slice(),
            records: vec![0; index(PHRASE_SIZE + 4) * RECORD_SIZE].into_boxed_slice(),
            speed: 0,
            last_vowel_class: 0,
            last_name: *b"0000",
            soft_before: false,
            soft_after: false,
        }
    }

    pub(super) fn build(&mut self, t: &RecordTables, phrase: &[u8], timbre: i32, speed: i32) -> Checked<Vec<Record>> {
        Pass { t, b: self }.build(phrase, timbre, speed)
    }
}

pub(super) struct Pass<'a> {
    pub(super) t: &'a RecordTables,
    pub(super) b: &'a mut RecordBuilder,
}

impl Pass<'_> {
    pub(super) fn at(&self, i: i32) -> u8 {
        match i {
            0.. => self.b.phrase.get(index(i)).copied().unwrap_or(0),
            -1 => SPACE,
            -2 => self.b.s.punctuation,
            -3 => self.b.s.next_mark,
            -4 => self.b.s.next,
            -5 => self.b.s.previous_mark,
            -6 => self.b.s.previous,
            _ => 0,
        }
    }

    pub(super) fn vowel(&self, c: u8) -> bool {
        within(&self.t.vowels, c)
    }

    fn mark(&self, c: u8) -> bool {
        within(&self.t.marks, c)
    }

    fn sounding_index(&self, c: u8) -> i32 {
        if c == 0 {
            return i32::try_from(self.t.sounding.len()).unwrap_or(i32::MAX);
        }
        self.t.sounding.iter().position(|&s| s == c).map_or(-0x2a93, |p| i32::try_from(p).unwrap_or(i32::MAX))
    }

    fn record_at(&self, record: i32, offset: i32) -> Option<usize> {
        usize::try_from(record.wrapping_add(1).wrapping_mul(13).wrapping_add(offset)).ok().filter(|&at| at + 1 < self.b.records.len())
    }

    fn record_word(&self, record: i32, offset: i32) -> u16 {
        self.record_at(record, offset).map_or(0, |at| u16::from_le_bytes([self.b.records[at], self.b.records[at + 1]]))
    }

    fn set_record_word(&mut self, record: i32, offset: i32, v: u16) {
        if let Some(at) = self.record_at(record, offset) {
            self.b.records[at..at + 2].copy_from_slice(&v.to_le_bytes());
        }
    }

    fn duration(&self) -> i32 {
        self.b.r.get(DURATION)
    }

    fn set_duration(&mut self, v: i32) {
        self.b.r.set(DURATION, v);
    }

    fn pos(&self) -> i32 {
        self.b.r.get(POSITION)
    }

    fn set_pos(&mut self, v: i32) {
        self.b.r.set(POSITION, v);
    }

    pub(super) fn distribute(&mut self, mut total: i32, units: i32) {
        for i in 0..units {
            self.b.r.set(index(i & 31), 0);
        }
        while total >= units && units != 0 {
            for i in 0..units {
                self.b.r.add_step(i);
            }
            total -= units;
        }
        for i in 0..total {
            self.b.r.add_step(i);
        }
    }

    fn emit(&mut self, name: &[u8], duration: i32, pitch_a: i32, pitch_b: i32) {
        let n = self.b.r.get(COUNT);
        let d = tenth((15 - i32::from(low8(self.b.speed).cast_signed())) * duration);
        if let Ok(base) = usize::try_from((n + 1) * 13)
            && base + RECORD_SIZE <= self.b.records.len()
        {
            for i in 0..6 {
                self.b.records[base + i] = name.get(i).copied().unwrap_or(0);
            }
            self.b.records[base + 6] = 0;
        }
        let w = self.record_word(n, 7);
        self.set_record_word(n, 7, w.wrapping_add(s16(d).cast_unsigned()));
        self.set_record_word(n, 9, s16(pitch_a).cast_unsigned());
        self.set_record_word(n, 11, s16(pitch_b).cast_unsigned());
        if let Ok(next) = usize::try_from((n + 2) * 13 + 6)
            && next < self.b.records.len()
        {
            self.b.records[next] = 0;
        }
        self.b.r.set(COUNT, n + 1);
    }

    fn mark_levels(&mut self) -> Checked<()> {
        let (mut si, mut di) = (0, 0);
        for i in 0..PHRASE_SIZE {
            self.b.work.set(LEVEL, i, 0);
        }
        while self.at(si) == BOUNDARY || self.at(si) == SPACE {
            si += 1;
        }
        if self.vowel(self.at(si)) {
            self.b.work.set(LEVEL, di, if self.mark(self.at(si + 1)) { 3 } else { 2 });
            self.b.work.set(SYLLABLE_END, di, si);
            di += 1;
        }
        si += 1;
        self.b.r.set(WORDS, 1);
        while self.at(si + 2) != BOUNDARY {
            if self.at(si) == SPACE {
                self.b.r.set(WORDS, self.b.r.get(WORDS) + 1);
            }
            if self.vowel(self.at(si)) {
                let back = if self.at(si - 1) == SPACE { 2 } else { 1 };
                if self.mark(self.at(si + 1)) {
                    self.b.work.set(LEVEL, di, 3);
                    self.b.work.set(SYLLABLE_END, di, si);
                    if self.at(si + 1) != STRESS {
                        self.b.r.set(STRESSED, di);
                    }
                } else {
                    let c = self.at(si);
                    let softened = !self.vowel(self.at(si - back)) && (c == SOFT || c == HARD || (c == U && self.at(si + 1) == OPEN_MARK));
                    self.b.work.set(LEVEL, di, if softened { 1 } else { 2 });
                    self.b.work.set(SYLLABLE_END, di, si);
                }
                di += 1;
            }
            si += 1;
        }
        if self.vowel(self.at(si)) {
            self.b.work.set(LEVEL, di, 2);
            self.b.work.set(SYLLABLE_END, di, si);
        }
        let mut k = di;
        while self.b.work.get(LEVEL, k) != 3 {
            if k == 0 {
                return Err(Fault);
            }
            k -= 1;
        }
        self.b.work.set(LEVEL, k, 4);
        Ok(())
    }

    fn pitch_value(&self, i: i32) -> i32 {
        i32::from(self.t.pitch_values[index(i & 63)])
    }

    fn assign_pitch(&mut self) {
        let (mut si, mut di, mut u) = (2, 0, 0);
        while self.at(si + 1) != BOUNDARY {
            if !within(&self.t.sounding, self.at(si)) {
                si += 1;
                continue;
            }
            self.b.work.set(PITCH_START, di, self.pitch_value(self.b.work.get(MELODY_START, u)));
            let (c, next) = (self.at(si), self.at(si + 1));
            let (units, letters) = if c == GLIDE && next == SOFT_QUOTE {
                (2, 3)
            } else if c == SOFT && self.vowel(next) {
                (2, 2)
            } else {
                (1, 1)
            };
            self.b.work.set(PITCH_END, di, self.pitch_value(self.b.work.get(MELODY_END, u + units - 1)));
            di += 1;
            u += units;
            si += letters;
        }
    }

    #[expect(clippy::too_many_lines)]
    fn syllable_duration(&mut self, si: i32) {
        self.set_duration(0);
        let c = self.at(si);
        if self.vowel(c) {
            match c {
                A | HARD => self.b.last_vowel_class = 0,
                I | U | Y | SOFT => self.b.last_vowel_class = 1,
                O | EH => self.b.last_vowel_class = 2,
                _ => {}
            }
            let base = VOWEL_BASE[index(self.b.last_vowel_class)];
            let cls = self.b.last_vowel_class;
            match self.b.work.get(LEVEL, self.b.r.get(VOWEL_INDEX)) {
                1 => self.set_duration(base),
                2 => self.set_duration(i32::from(s16(base * 3)) / 2),
                3 => self.set_duration(base * 2),
                4 => {
                    let mut di = self.pos() - 2;
                    let mut syllables = 0;
                    while self.at(di + 2) != BOUNDARY {
                        di += 1;
                    }
                    while self.at(di) != SPACE {
                        if self.vowel(self.at(di)) {
                            syllables += 1;
                        }
                        di -= 1;
                    }
                    let syllables = syllables.min(6);
                    if self.b.r.get(WORDS) > 4 {
                        self.b.r.set(WORDS, 4);
                    }
                    let idx = cls * 24 + syllables * 4 + self.b.r.get(WORDS) - 5;
                    self.set_duration(if idx >= 0 { i32::from(self.t.stressed_durations[index(idx) % 72]) } else { 0 });
                }
                _ => {}
            }
            let next = self.at(si + 1);
            let mut ahead = if self.mark(next) || next == FINAL_MARK || next == OPEN_MARK { 2 } else { 1 };
            if self.at(ahead + si) == SPACE && self.at(ahead + si + 1) != BOUNDARY {
                ahead += 1;
            }
            if self.at(ahead + si) == GLIDE && self.at(ahead + si + 1) == SOFT_QUOTE {
                ahead += 2;
            }
            let mut back = if self.at(si - 1) == SPACE { 2 } else { 1 };
            if self.at(si - back - 1) == GLIDE && self.at(si - back) == SOFT_QUOTE {
                back += 2;
            }
            if self.mark(self.at(si - back)) || self.at(si - back) == FINAL_MARK {
                back += 1;
            }
            if self.vowel(self.at(ahead + si)) || self.vowel(self.at(si - back)) {
                self.set_duration(tenth(self.duration() * 12));
            }
            if self.at(ahead + si) == SPACE && self.at(ahead + si + 1) == BOUNDARY {
                self.set_duration(self.duration() + 0x50);
            }
            self.b.r.set(VOWEL_INDEX, self.b.r.get(VOWEL_INDEX) + 1);
            return;
        }
        if c == ER {
            let mut ahead = if quote(self.at(si + 1)) { 2 } else { 1 };
            if self.at(ahead + si) == SPACE {
                ahead += 1;
            }
            if self.vowel(self.b.s.previous) && self.vowel(self.at(ahead + si)) {
                let n = self.b.r.get(COUNT);
                let w = self.record_word(n - 1, 7);
                self.set_record_word(n - 1, 7, w.wrapping_add(0x1e));
                let w = self.record_word(n + 1, 7);
                self.set_record_word(n + 1, 7, w.wrapping_add(0x1e));
            }
        }
        self.set_duration(100);
        let mut ahead = if self.b.s.current_mark == SPACE { 1 } else { 2 };
        if ahead == 2 && self.at(si) == self.at(ahead + si) {
            ahead = 1;
        }
        if within(&self.t.sonorants, c) {
            self.set_duration(100);
        }
        if self.b.s.current_mark == DOUBLE_QUOTE || self.b.s.current_mark == b'^' {
            self.set_duration(0x82);
        }
        let following = self.at(ahead + si);
        let at_end = following == SPACE && self.at(ahead + si + 1) == BOUNDARY;
        let shorten = |p: &mut Self, same_class: bool| {
            if at_end {
                p.set_duration(100);
            } else if same_class {
                p.set_duration(tenth(p.duration() * 6));
            } else if p.duration() == 100 {
                p.set_duration(0x50);
            }
        };
        if within(&self.t.voiceless, c) {
            let same = within(&self.t.voiceless, following);
            shorten(self, same);
        }
        if within(&self.t.voiced, c) {
            let same = within(&self.t.voiced, following) || within(&self.t.sonorants, following);
            shorten(self, same);
        }
    }

    #[expect(clippy::too_many_lines)]
    fn advance(&mut self) {
        let s = &mut self.b.s;
        s.previous = s.current;
        s.previous_mark = s.current_mark;
        s.current = SPACE;
        s.current_mark = SPACE;
        while within(&self.t.modifiers, self.at(self.pos())) {
            self.set_pos(self.pos() + 1);
        }
        self.b.s.current = self.at(self.pos());
        self.set_pos(self.pos() + 1);
        let pos = self.pos();
        if self.b.s.current == SOFT && self.vowel(self.at(pos)) && !self.mark(self.at(pos + 1)) {
            self.syllable_duration(pos - 1);
            let mut pending = self.duration();
            let mut extra = 0;
            let (c, after) = (self.at(pos), self.at(pos + 1));
            let s = &mut self.b.s;
            match c {
                U => {
                    s.current_mark = if after == FINAL_MARK { STRESS } else { FINAL_MARK };
                    s.current = c;
                    extra = 1;
                }
                SOFT => s.current = I,
                I => {
                    s.current = I;
                    s.current_mark = STRESS;
                    pending += 0x1e;
                }
                HARD => s.current = A,
                _ => {
                    s.current = c;
                    s.current_mark = STRESS;
                }
            }
            self.syllable_duration(pos);
            self.set_duration(self.duration() + pending);
            self.set_pos(pos + 1 + extra);
            let pos = self.pos();
            if self.at(pos + extra) == SPACE && self.at(pos + extra + 1) == BOUNDARY {
                self.b.s.next = BOUNDARY;
            }
        } else if self.b.s.current == GLIDE && self.at(pos) == SOFT_QUOTE {
            let pending = 0x1e;
            let mut extra = 0;
            let c = self.at(pos + 1);
            let tail = (self.at(pos + 2), self.at(pos + 3));
            let s = &mut self.b.s;
            match c {
                A => {
                    if tail == (SPACE, BOUNDARY) {
                        s.current = A;
                        s.current_mark = SPACE;
                    } else {
                        s.current = EH;
                        s.current_mark = STRESS;
                    }
                }
                U => {
                    s.current_mark = if tail.0 == FINAL_MARK { STRESS } else { FINAL_MARK };
                    s.current = c;
                    extra = 1;
                }
                SOFT => {
                    s.current = EH;
                    s.current_mark = SPACE;
                }
                _ => {
                    s.current = EH;
                    s.current_mark = STRESS;
                }
            }
            s.previous_mark = SOFT_QUOTE;
            self.syllable_duration(pos + 1);
            self.set_duration(self.duration() + pending);
            self.set_pos(pos + 2 + extra);
            let pos = self.pos();
            if self.at(pos) == SPACE && self.at(pos + 1) == BOUNDARY {
                self.b.s.next = BOUNDARY;
            }
        } else {
            let di = pos - 1;
            let c = self.at(pos);
            if within(&self.t.modifiers, c) || self.mark(c) {
                self.b.s.current_mark = c;
                self.set_pos(pos + 1);
            }
            self.syllable_duration(di);
        }
        if self.at(self.pos()) == SPACE {
            self.set_pos(self.pos() + 1);
        }
        let si = self.pos();
        self.b.s.next = self.at(si);
        self.b.s.next_mark = SPACE;
        if self.b.s.next != BOUNDARY {
            let c = self.at(si + 1);
            if within(&self.t.modifiers, c) || self.mark(c) {
                self.b.s.next_mark = c;
            }
        } else if self.vowel(self.b.s.previous) && self.b.s.current == I {
            self.set_duration(self.duration() + 0x1e);
        }
    }

    fn contains_before_end(&self, c: u8) -> bool {
        self.b.phrase[..index(PHRASE_SIZE)].iter().take_while(|&&p| p != 0).any(|&p| p == c)
    }

    fn build(mut self, phrase: &[u8], timbre: i32, speed: i32) -> Checked<Vec<Record>> {
        self.b.speed = speed;
        self.b.r.set(STRESSED, 0);
        for (i, p) in self.b.phrase[..index(PHRASE_SIZE)].iter_mut().enumerate() {
            *p = phrase.get(i).copied().unwrap_or(0);
        }
        self.b.r.set(COUNT, 0);
        self.b.r.set(POSITION, 0);
        for i in 0..PHRASE_SIZE {
            self.set_record_word(i, 7, 0);
        }
        self.mark_levels()?;
        self.b.r.set(VOWEL_INDEX, 0);
        let mut w = 1;
        while self.at(w) != BOUNDARY {
            w += 1;
        }
        w += 1;
        match self.at(w) {
            b'!' | b'.' | b':' | b';' => self.b.s.punctuation = b'<',
            b',' | b'-' => self.b.s.punctuation = if self.contains_before_end(b'\\') { b'-' } else { b'>' },
            b'~' => self.b.s.punctuation = b'~',
            b'?' => self.b.s.punctuation = if self.at(w + 1) == OPEN_MARK { b'1' } else { b'2' },
            _ => {}
        }
        self.b.r.set(PITCH_SHIFT, i32::from(low8(timbre).cast_signed()) - 9 - 2);
        MelodyPlanner::new(&mut self).run();
        self.assign_pitch();
        self.advance();
        let mut si = 0;
        loop {
            self.advance();
            if self.b.s.current == BOUNDARY {
                break;
            }
            self.unit(si);
            si += 1;
        }
        let count = usize::try_from(self.b.r.get(COUNT)).unwrap_or(0);
        Ok(self.b.records[RECORD_SIZE..].as_chunks::<RECORD_SIZE>().0.iter().take(count).map(|r| Record::parse(r)).collect())
    }

    fn left_context(&mut self, cls: u8, w4: i32) -> (u8, Option<u8>) {
        let s = self.b.s;
        let mut left = None;
        let mut set = |v: u8| left = Some(v);
        let mut a = None;
        match cls {
            b'0' | b'1' | b'4' => set(b'0'),
            b'2' | b'3' => set(if s.previous == BOUNDARY { b'3' } else { b'1' }),
            b'7' => {
                set(b'1');
                if w4 == 0x13 || w4 == 0x14 {
                    set(b'2');
                }
                if s.previous == BOUNDARY {
                    set(b'3');
                }
                if quote(s.previous_mark) || [I, Y, SOFT, HARD, EH].contains(&s.previous) {
                    set(b'4');
                }
            }
            b'5' => {
                set(b'1');
                if w4 == 0x13 || w4 == 0x14 {
                    set(b'2');
                }
                if w4 == 0xf && s.previous_mark != SOFT_QUOTE && s.current == KHA {
                    set(b'2');
                }
                if s.previous == BOUNDARY {
                    set(b'3');
                }
                if s.previous == I || s.previous == Y || (s.previous == SOFT && !self.mark(s.previous_mark)) || (s.previous == EH && self.mark(s.previous_mark))
                {
                    set(b'4');
                }
            }
            b'6' => {
                set(b'1');
                if w4 == 0x13 || w4 == 0x14 {
                    set(b'2');
                }
                if ((0xe..=0x12).contains(&w4) || w4 == 0x1a) && s.previous_mark != SOFT_QUOTE {
                    set(b'2');
                }
                if w4 == 0x1c {
                    set(b'3');
                }
                if (0xb..=0xd).contains(&w4) || (w4 == 0xa && self.mark(s.previous_mark)) {
                    set(b'4');
                }
                if quote(s.previous_mark) {
                    set(b'4');
                }
                self.b.soft_before = !self.vowel(s.previous) || s.previous == BOUNDARY;
            }
            b'8' | b'9' => {
                a = Some(b'1');
                if quote(s.previous_mark) {
                    set(b'6');
                    if w4 == 0x19 {
                        set(b'7');
                    }
                    if w4 == 0x1a {
                        set(b'9');
                    }
                } else {
                    if w4 == 0x1c {
                        set(b'8');
                    }
                    if w4 == 0x19 {
                        set(b'3');
                    }
                    if w4 == 0x1a {
                        set(b'4');
                    }
                    if w4 == 0x1b || w4 == 6 || w4 == 7 {
                        set(b'5');
                    }
                    if (0..=5).contains(&w4) || w4 == 8 {
                        set(b'0');
                    }
                    if (9..=0xd).contains(&w4) {
                        set(b'6');
                    }
                    if (0xe..=0x14).contains(&w4) {
                        set(b'1');
                    }
                    if (0x15..=0x18).contains(&w4) {
                        set(if s.current == U { b'1' } else { b'0' });
                    }
                }
            }
            _ => {}
        }
        (left.unwrap_or(self.b.last_name[2]), a)
    }

    fn right_context(&mut self, cls: u8, variant: u8, previous: u8) -> (u8, Option<u8>) {
        let s = self.b.s;
        let w4 = self.sounding_index(s.next);
        let mut right = previous;
        let mut e = None;
        let common = |right: &mut u8| {
            *right = if w4 == 0x13 || w4 == 0x14 { b'2' } else { b'1' };
        };
        match cls {
            b'0' | b'1' | b'5' => {
                common(&mut right);
                if quote(s.current_mark) {
                    right = b'4';
                }
                if w4 == 0x1c {
                    right = b'3';
                }
            }
            b'2' => {
                common(&mut right);
                let after = self.at(self.pos() + 1);
                if (0x15..=0x17).contains(&w4) && (after == U || after == O) {
                    right = b'2';
                }
                if quote(s.current_mark) {
                    right = b'4';
                }
                if w4 == 0x1c {
                    right = b'3';
                }
            }
            b'3' => {
                right = b'1';
                if quote(s.current_mark) {
                    right = b'4';
                }
                if w4 == 0x1c {
                    right = b'3';
                }
            }
            b'4' => right = if s.next == BOUNDARY { b'3' } else { b'1' },
            b'6' => {
                common(&mut right);
                if ((0xe..=0x12).contains(&w4) || w4 == 0x1a) && s.next_mark != SOFT_QUOTE {
                    right = b'2';
                }
                if variant == b'2' {
                    right = b'4';
                }
                if w4 == 0x1c {
                    right = b'3';
                }
                self.b.soft_after = !self.vowel(s.next);
            }
            b'7' => {
                right = if self.vowel(s.next) { b'4' } else { b'1' };
                if w4 == 0x1c {
                    right = b'3';
                }
            }
            b'8' | b'9' => {
                e = Some(b'1');
                if quote(s.next_mark) || w4 == 0xb || w4 == 0xc {
                    right = b'6';
                } else {
                    if w4 == 0x1c {
                        right = b'8';
                    }
                    if w4 == 0x1b || w4 == 6 || w4 == 7 {
                        right = b'5';
                    }
                    if (0..=5).contains(&w4) || (8..=0xa).contains(&w4) || w4 == 0xd || w4 == 0x19 {
                        right = b'0';
                    }
                    if (0xe..=0x14).contains(&w4) || w4 == 0x1a {
                        right = b'1';
                    }
                    if (0x15..=0x18).contains(&w4) {
                        right = if s.current == U { b'1' } else { b'0' };
                    }
                }
            }
            _ => {}
        }
        (right, e)
    }

    fn unit(&mut self, si: i32) {
        let s = self.b.s;
        let [mut cls, mut variant, _, _] = self.b.last_name;
        if self.vowel(s.current) {
            let w4 = if s.current == 0 { self.t.vowels.len() } else { self.t.vowels.iter().position(|&v| v == s.current).unwrap_or(usize::MAX) };
            let w4 = i32::try_from(w4).unwrap_or(-1);
            cls = if self.mark(s.current_mark) { b'8' } else { b'9' };
            variant = if s.current_mark == OPEN_MARK { b'9' } else { low8(w4 + i32::from(b'1')) };
            if (s.previous == HARD || s.previous == SOFT || (s.previous == U && s.previous_mark == OPEN_MARK))
                && s.next != BOUNDARY
                && (s.current != U || s.current_mark != FINAL_MARK)
            {
                cls = b'8';
            }
        } else {
            let (letters, codes) = if quote(s.current_mark) { (SOFT_LETTERS, SOFT_CODES) } else { (HARD_LETTERS, HARD_CODES) };
            if let Some(k) = letters.iter().position(|&c| c == s.current) {
                cls = codes[2 * k];
                variant = codes[2 * k + 1];
            }
        }
        let mut w4 = self.sounding_index(s.previous);
        let (mut left, a) = self.left_context(cls, w4);
        if (cls == b'8' || cls == b'9') && quote(s.previous_mark) {
            w4 = 0;
        }
        let di = self.sounding_index(s.current);
        if (s.current == O || s.current == EH) && !self.mark(s.current_mark) {
            match left {
                b'2' | b'3' | b'5' | b'8' => left = b'0',
                b'4' => left = b'1',
                b'7' | b'9' => left = b'6',
                _ => {}
            }
        }
        if (di == 0xb || di == 0xc) && (0xb..=0xd).contains(&w4) {
            left = b'6';
        }
        if (di == 0x13 || di == 0x14) && (8..=0xa).contains(&w4) {
            left = b'1';
        }
        let (right, e) = self.right_context(cls, variant, self.b.last_name[3]);
        self.b.last_name = [cls, variant, left, right];
        let name = [cls, variant, a.unwrap_or(b'0'), left, e.unwrap_or(b'0'), right];
        self.emit_unit(si, name);
    }

    fn emit_unit(&mut self, si: i32, name: [u8; 6]) {
        let s = self.b.s;
        let [cls, variant, ..] = name;
        let t = self.t;
        let fixed = &t.fixed_units;
        let pitch_a = |p: &Self| p.b.work.get(PITCH_START, si);
        let pitch_b = |p: &Self| p.b.work.get(PITCH_END, si);
        let clear_pitch = |p: &mut Self| {
            p.b.work.set(PITCH_START, si, 0);
            p.b.work.set(PITCH_END, si, 0);
        };
        if cls == b'0' {
            let unit = &fixed[usize::from(s.previous != BOUNDARY)];
            self.emit(unit, self.duration(), pitch_a(self), pitch_b(self));
            if s.current == DE && s.current_mark == SOFT_QUOTE && s.next == EN && s.next_mark == SOFT_QUOTE {
                self.set_duration(0x14);
            }
            clear_pitch(self);
        }
        if cls == b'1' {
            clear_pitch(self);
            self.emit(&fixed[2], self.duration(), 0, 0);
            if s.current == TE && s.current_mark == SOFT_QUOTE && s.next == EN && s.next_mark == SOFT_QUOTE {
                self.set_duration(0x14);
            }
        }
        if (cls == b'2' && matches!(variant, b'1' | b'3' | b'5' | b'6'))
            || (cls == b'3' && (b'1'..=b'5').contains(&variant) && variant != b'2')
            || (cls == b'5' && (b'4'..=b'5').contains(&variant))
        {
            clear_pitch(self);
        }
        if cls == b'2' && variant == b'5' && s.current_mark == b'^' {
            self.emit(&fixed[3], 0x50, pitch_a(self), pitch_b(self));
            self.set_duration(0x50);
        }
        if cls == b'3' && variant == b'4' && s.current_mark == DOUBLE_QUOTE {
            self.emit(&fixed[4], 0x50, pitch_a(self), pitch_b(self));
            self.set_duration(0x50);
        }
        if cls == b'6' && s.next != BOUNDARY {
            let first = usize::from(variant != b'1');
            let (before, after) = (self.b.soft_before, self.b.soft_after);
            if before && after {
                self.emit(&name, 100, pitch_a(self), pitch_a(self));
                self.emit(&fixed[5 + first], 100, 0, 0);
                self.emit(&name, 100, pitch_b(self), pitch_b(self));
            }
            if before && !after {
                self.emit(&name, 100, pitch_a(self), pitch_b(self));
                self.emit(&fixed[7 + first], 100, 0, 0);
            }
            if !before && after {
                self.emit(&fixed[9 + first], 100, 0, 0);
                self.emit(&name, 100, pitch_a(self), pitch_b(self));
            }
            if !before && !after {
                self.emit(&fixed[11 + first], 100, 0, 0);
            }
        } else {
            if cls == b'6' {
                clear_pitch(self);
            }
            self.emit(&name, self.duration(), pitch_a(self), pitch_b(self));
        }
    }
}
