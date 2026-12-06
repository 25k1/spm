use super::buffers::{CodeBuffer, PHONEME_SIZE, PhonemeBuffer, WORD_GAP};
use super::renderer::{Bank, Contour, PitchSegment};
use super::{fixed, low16};
use crate::error::DataError;
use crate::pack::ResourcePack;

const FIRST_TERMINATOR: u8 = 0x2b;
const STRESS_MARK: u8 = 0x34;
const LAST_VOWEL: u8 = 5;
const CLASSES: usize = 15;
const NEUTRAL_PITCH: u8 = 0x65;
const NEUTRAL_PERIOD: u16 = 0x400;
const FLAT_PERIOD: u16 = 0x190;
const ROWS_PER_GROUP: usize = 12;

#[derive(Debug, Clone)]
pub(super) struct ProsodyTables {
    pitch_rows: [Vec<u8>; 2],
    row_group_for_kind: [u8; 16],
}

impl ProsodyTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let rows = |k: usize| pack.bytes(&format!("builtin.bank.{k}.pitch_rows")).map(<[u8]>::to_vec);
        Ok(Self { pitch_rows: [rows(0)?, rows(1)?], row_group_for_kind: fixed(pack, "builtin.pitch_kinds", "damaged pitch tables")? })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct GroupFrame {
    pub(super) continues_phrase: bool,
    pub(super) ends_phrase: bool,
    pub(super) kind: u8,
}

struct Tagger<'a> {
    codes: &'a mut CodeBuffer,
    next: usize,
}

impl Tagger<'_> {
    fn at(&self, i: usize) -> u8 {
        self.codes.part.get(i).copied().unwrap_or(0)
    }

    fn set(&mut self, i: usize, v: u8) {
        if let Some(p) = self.codes.part.get_mut(i) {
            *p = v;
        }
    }

    fn current(&self) -> u8 {
        self.at(self.next)
    }

    fn tag_phoneme(&mut self, value: u8) {
        loop {
            let old = self.current();
            self.set(self.next, value);
            self.next += 1;
            if self.current() <= old {
                return;
            }
        }
    }

    fn tag_stressed(&mut self, base: u8) {
        loop {
            let t = self.current();
            self.set(self.next, if t == 4 { base.wrapping_add(3) } else { t.wrapping_add(base) });
            self.next += 1;
            if self.current() <= t {
                return;
            }
        }
    }
}

fn is_terminator(p: u8) -> bool {
    (FIRST_TERMINATOR..STRESS_MARK).contains(&p)
}

fn assign_classes(ph: &PhonemeBuffer, codes: &mut CodeBuffer, frame: GroupFrame) -> bool {
    let mut tagger = Tagger { codes, next: 0 };
    let (mut look, mut words, mut pos) = (1, 1, 1);
    let mut seen = false;
    while !is_terminator(ph.at(look)) {
        look += 1;
        if ph.at(look) == WORD_GAP {
            words += 1;
        }
    }
    let unterminated = look >= PHONEME_SIZE;
    while words != 0 {
        let base: u8;
        if words >= 3 && !seen {
            seen = true;
            base = if frame.continues_phrase { 4 } else { 0 };
        } else {
            base = if words == 1 && frame.ends_phrase {
                8
            } else if !seen && !frame.continues_phrase {
                0
            } else {
                4
            };
            seen = true;
        }
        look = pos;
        while ph.at(look) < WORD_GAP {
            look += 1;
        }
        let last_word = ph.at(look) >= STRESS_MARK;
        while ph.at(pos) < WORD_GAP && (last_word || ph.at(pos - 1) > LAST_VOWEL) {
            tagger.tag_phoneme(base);
            pos += 1;
        }
        tagger.tag_stressed(base);
        if last_word {
            pos += 1;
        }
        while ph.at(pos) < WORD_GAP {
            tagger.tag_phoneme(base.wrapping_add(3));
            pos += 1;
        }
        if ph.at(pos) == STRESS_MARK {
            pos -= 1;
        }
        pos += 1;
        words = (words - 1) & 0xff;
        if ph.at(pos - 1) > WORD_GAP || words == 0 {
            break;
        }
    }
    if ph.at(pos - 1) <= WORD_GAP {
        while ph.at(pos) <= WORD_GAP {
            tagger.tag_phoneme(0);
            pos += 1;
        }
    }
    unterminated
}

pub(super) fn plan_pitch(
    phonemes: &PhonemeBuffer,
    codes: &mut CodeBuffer,
    frame: GroupFrame,
    bank: &Bank,
    tables: &ProsodyTables,
    bank_index: usize,
) -> Contour {
    let mut contour = [PitchSegment::default(); 16];
    for segment in &mut contour[..CLASSES] {
        *segment = PitchSegment { start: NEUTRAL_PITCH, step: 0, period: NEUTRAL_PERIOD };
    }
    if assign_classes(phonemes, codes, frame) {
        for d in &mut codes.duration[..codes.count] {
            *d &= 0x00ff;
        }
    }
    let n = codes.count;
    let short_length = i32::from(bank.short_length) + 7;
    let is_short = |codes: &CodeBuffer, e: usize| i32::from(bank.lengths[usize::from(codes.element[e])]) < short_length;
    let mut longest = [0i64; CLASSES];
    let mut total = 0i64;
    for e in 0..n {
        let c = codes.part[e];
        if is_short(codes, e) {
            total += i64::from(codes.duration[e] / 10);
        }
        if codes.part[e + 1] != c || e + 1 >= n {
            if let Some(l) = longest.get_mut(usize::from(c)) {
                *l = if total > 0xffff { 0xffff } else { (*l).max(total) };
            }
            total = 0;
        }
    }
    let rows = &tables.pitch_rows[bank_index];
    let group = usize::from(tables.row_group_for_kind[usize::from(frame.kind & 15)]);
    let mut e = 0;
    while e < n {
        if !is_short(codes, e) {
            e += 1;
            continue;
        }
        let c = codes.part[e];
        let len = longest.get(usize::from(c)).copied().unwrap_or(0);
        let row = (group * ROWS_PER_GROUP + usize::from(c)) * 2;
        let start = rows.get(row).copied().unwrap_or(0);
        let end = rows.get(row + 1).copied().unwrap_or(0);
        let narrow = |v: i64| low16(i32::try_from(v & 0xffff).unwrap_or(0));
        contour[usize::from(c & 15)] = match end.cmp(&start) {
            std::cmp::Ordering::Equal => PitchSegment { start, step: 0, period: FLAT_PERIOD },
            std::cmp::Ordering::Greater => PitchSegment { start, step: 1, period: narrow(len * 10 / i64::from(end - start)) },
            std::cmp::Ordering::Less => PitchSegment { start, step: 0xff, period: narrow(len * 10 / i64::from(start - end)) },
        };
        while codes.part[e + 1] == c && e < n {
            e += 1;
        }
        e += 1;
    }
    contour
}
