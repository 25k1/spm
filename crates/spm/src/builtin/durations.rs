use super::buffers::{CodeBuffer, PhonemeBuffer};
use super::{FULL_PERCENT, Pace, first_string, index, low8, low16, s16};
use crate::bytes::ByteReader;
use crate::error::DataError;
use crate::pack::ResourcePack;

const MEMORY_BASE: i32 = 0x6656;
const MEMORY_SIZE: usize = 0x770;
const STRUCTURE: i32 = 0x6657;
const SYLLABLE_STRESS: i32 = STRUCTURE;
const WORD_STRESS: i32 = STRUCTURE + 0x32;
const SYLLABLE_SIZE: i32 = STRUCTURE + 0x64;
const WORD_SIZE: i32 = STRUCTURE + 0xc8;
const PART_SIZE: i32 = STRUCTURE + 0xfa;
const STRUCTURE_SPAN: i32 = 0x12c;
const ROW_PHONEME: i32 = 0x6784;
const ROW_CLASS: i32 = 0x67e8;
const ROW_PREVIOUS_CLASS: i32 = 0x684c;
const ROW_NEXT_CLASS: i32 = 0x68b0;
const ROW_IN_SYLLABLE: i32 = 0x6914;
const ROW_SYLLABLE_IN_WORD: i32 = 0x6978;
const ROW_WORD_IN_PART: i32 = 0x69dc;
const ROW_PART_IN_PHRASE: i32 = 0x6a40;
const ROW_SYLLABLE_STRESS: i32 = 0x6aa4;
const ROW_WORD_STRESS: i32 = 0x6b08;
const ROW_SYLLABLE_SIZE: i32 = 0x6b6c;
const ROW_WORD_SIZE: i32 = 0x6bd0;
const ROW_PART_SIZE: i32 = 0x6c34;
const ROW_PARTS: i32 = 0x6c98;
const ROW_PHRASE_TYPE: i32 = 0x6cfc;
const ROW_VOICED: i32 = 0x6d60;
const PHRASE_TYPE: i32 = ROW_PHRASE_TYPE + 1;
const WORD_GAP: u8 = 0x2a;
const FIRST_TERMINATOR: u8 = 0x2b;
const LAST_TERMINATOR: u8 = 0x33;
const STRESS_MARK: u8 = 0x34;
const SECONDARY_MARK: u8 = 0x35;
const LAST_VOWEL: u8 = 5;
const FIRST_PAUSE_ELEMENT: u8 = 0xbd;
const LONGEST_PAUSE: i32 = 0x3fff;
const CLASSIC_TOP_SPEED: i32 = 9;
const FAST_DURATIONS: [i32; 5] = [76, 58, 44, 33, 25];

fn duration_percent(speed: i32) -> i32 {
    if speed > CLASSIC_TOP_SPEED { FAST_DURATIONS[index(speed - CLASSIC_TOP_SPEED - 1)] } else { FULL_PERCENT }
}

fn terminator(p: u8) -> bool {
    (FIRST_TERMINATOR..=LAST_TERMINATOR).contains(&p)
}

#[derive(Debug, Clone)]
struct Factor {
    row: u16,
    weight: u8,
    values: [u8; 256],
}

#[derive(Debug, Clone)]
pub(super) struct DurationTables {
    articulation: [Vec<u8>; 5],
    merge_sets: [Vec<u8>; 6],
    factors: Vec<Factor>,
    shortest: [u8; 256],
    longest: [u8; 256],
    default_pause: u8,
    initial_memory: [u8; MEMORY_SIZE],
    initial_previous_class: u8,
    initial_current_class: u8,
}

impl DurationTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let strings =
            |kind: &str, count: usize| (0..count).map(|i| first_string(pack, &format!("builtin.durations.{kind}.{i}"))).collect::<Result<Vec<_>, _>>();
        let damaged = |_| DataError::new("damaged duration tables");
        let articulation = strings("articulation", 5)?.try_into().map_err(damaged)?;
        let merge_sets = strings("merge", 6)?.try_into().map_err(damaged)?;
        let mut factors = Vec::with_capacity(14);
        for k in 0..14 {
            let mut r = ByteReader::new(pack.bytes(&format!("builtin.durations.factor.{k}"))?);
            factors.push(Factor { row: r.u16()?, weight: r.u8()?, values: r.array()? });
        }
        let mut r = ByteReader::new(pack.bytes("builtin.durations")?);
        Ok(Self {
            articulation,
            merge_sets,
            factors,
            shortest: r.array()?,
            longest: r.array()?,
            default_pause: r.u8()?,
            initial_previous_class: r.u8()?,
            initial_current_class: r.u8()?,
            initial_memory: r.array()?,
        })
    }
}

#[derive(Debug, Clone)]
pub(super) struct DurationModel {
    memory: [u8; MEMORY_SIZE],
    previous_class: u8,
    current_class: u8,
}

impl DurationModel {
    pub(super) fn new(tables: &DurationTables) -> Self {
        Self { memory: tables.initial_memory, previous_class: tables.initial_previous_class, current_class: tables.initial_current_class }
    }

    fn slot(address: i32) -> usize {
        isize::try_from(address - MEMORY_BASE).unwrap_or(0).cast_unsigned() % MEMORY_SIZE
    }

    fn get(&self, address: i32) -> u8 {
        self.memory[Self::slot(address)]
    }

    fn set(&mut self, address: i32, v: u8) {
        self.memory[Self::slot(address)] = v;
    }

    pub(super) fn assign(&mut self, t: &DurationTables, phonemes: &PhonemeBuffer, codes: &mut CodeBuffer, pace: Pace, ends_phrase: bool) -> bool {
        if !Pass::new(self, t, phonemes).fill_rows() {
            return false;
        }
        let mut phoneme: u16 = 1;
        let fast = duration_percent(pace.speed);
        let slow = 10 - pace.speed.min(CLASSIC_TOP_SPEED);
        for e in 0..codes.count {
            let el = codes.element[e];
            if el >= FIRST_PAUSE_ELEMENT {
                let src = i32::from(if ends_phrase || el == FIRST_PAUSE_ELEMENT { t.longest[usize::from(el)] } else { t.default_pause });
                let v = s16(((src * 25) & 0xffff) * slow);
                let mut q = v / 5;
                if pace.pauses != FULL_PERCENT || fast != FULL_PERCENT {
                    q = (q * pace.pauses / FULL_PERCENT * fast / FULL_PERCENT).min(LONGEST_PAUSE);
                }
                codes.duration[e] = low16(q << 2);
                continue;
            }
            let mut acc = 0;
            for f in &t.factors {
                let value = self.get(i32::from(f.row) + i32::from(phoneme));
                let v = (i32::from(f.values[usize::from(value)]) * i32::from(f.weight)) & 0xffff;
                acc = (acc + ((v + 0x32) & 0xffff) / 100) & 0xff;
            }
            let lo = i32::from(t.shortest[usize::from(el)]);
            let hi = i32::from(t.longest[usize::from(el)]);
            let mut v = (acc * ((hi - lo) & 0xffff)) & 0xffff;
            v = ((v + 0x32) & 0xffff) / 100;
            v = (((slow & 0xffff) * v) & 0xffff) >> 3;
            v = ((lo + v) * 9) & 0xffff;
            if fast != FULL_PERCENT {
                v = v * fast / FULL_PERCENT;
            }
            codes.duration[e] = low16(if v == 0 { 1 } else { v });
            if codes.part[e + 1] <= codes.part[e] {
                phoneme = phoneme.wrapping_add(1);
            }
        }
        true
    }
}

struct Pass<'a> {
    m: &'a mut DurationModel,
    t: &'a DurationTables,
    ph: &'a PhonemeBuffer,
    syllables: u8,
    words: u8,
    consonants: u8,
    word_start: u8,
    onset: u8,
    syllable: u8,
    word: u8,
    part: u8,
    after_consonant: u8,
    position: u16,
}

fn in_set(set: &[u8], c: u8) -> bool {
    set.contains(&c)
}

impl<'a> Pass<'a> {
    fn new(m: &'a mut DurationModel, t: &'a DurationTables, ph: &'a PhonemeBuffer) -> Self {
        Self { m, t, ph, syllables: 0, words: 0, consonants: 0, word_start: 0, onset: 0, syllable: 0, word: 0, part: 0, after_consonant: 0, position: 0 }
    }

    fn at(&self, address: i32) -> u8 {
        self.m.get(address)
    }

    fn put(&mut self, address: i32, v: u8) {
        self.m.set(address, v);
    }

    fn articulation_class(&self, p: u8) -> u8 {
        (1..).zip(&self.t.articulation).find(|(_, set)| in_set(set, p)).map_or(0, |(k, _)| k)
    }

    fn ph_at(&self, i: u16) -> u8 {
        self.ph.at(i32::from(i))
    }

    fn end_word(&mut self) {
        self.word = self.word.wrapping_add(1);
        if self.syllables == 0 && self.consonants > 1 {
            self.syllables = self.syllables.wrapping_add(1);
            self.syllable = self.syllable.wrapping_add(1);
        }
        self.put(WORD_SIZE + i32::from(self.word), self.syllables);
        self.syllables = 0;
        if self.after_consonant == 1 {
            let a = SYLLABLE_SIZE + i32::from(self.syllable);
            self.put(a, self.at(a).wrapping_add(self.consonants));
        }
        self.consonants = 0;
        self.words = self.words.wrapping_add(1);
    }

    fn build_structure(&mut self) {
        for o in 0..STRUCTURE_SPAN {
            self.put(MEMORY_BASE + o, 0);
        }
        self.syllables = 0;
        self.words = 0;
        self.consonants = 0;
        self.word_start = 0;
        self.onset = 0;
        self.syllable = 0;
        self.word = 0;
        self.part = 0;
        self.after_consonant = 0;
        let mut first_stress = 1u8;
        self.position = 0;
        let mut prev = WORD_GAP;
        let mut cur = self.ph.at(0);
        let mut next = self.ph.at(1);
        while !terminator(cur) {
            if cur <= LAST_VOWEL {
                self.consonants = self.consonants.wrapping_add(1);
                self.after_consonant = 0;
                self.syllable = self.syllable.wrapping_add(1);
                self.put(SYLLABLE_SIZE + i32::from(self.syllable), self.consonants);
                if next == STRESS_MARK {
                    self.put(SYLLABLE_STRESS + i32::from(self.syllable), 1);
                    if first_stress == 0 {
                        self.part = self.part.wrapping_add(1);
                        self.put(PART_SIZE + i32::from(self.part), self.words);
                        self.words = 0;
                    } else {
                        first_stress = 0;
                    }
                    self.position = self.position.wrapping_add(1);
                    next = self.ph.at(i32::from(self.position) + 1);
                } else if next == SECONDARY_MARK {
                    self.put(SYLLABLE_STRESS + i32::from(self.syllable), 0xff);
                    self.position = self.position.wrapping_add(1);
                } else {
                    self.put(SYLLABLE_STRESS + i32::from(self.syllable), 0);
                }
                self.consonants = 0;
                self.syllables = self.syllables.wrapping_add(1);
                self.word_start = 1;
                self.onset = 0;
            } else if cur == WORD_GAP {
                self.end_word();
                self.word_start = 1;
                self.onset = 0;
            } else {
                self.after_consonant = 1;
                if self.onset == 1 && prev != WORD_GAP {
                    self.onset = 0;
                    let a = self.articulation_class(prev);
                    if a != 0 {
                        self.m.previous_class = a;
                    }
                    let b = if a != 0 { 0 } else { self.articulation_class(cur) };
                    if a == 0 && b != 0 {
                        self.m.current_class = b;
                    }
                    if a == 0 && b == 0 && self.m.previous_class >= self.m.current_class {
                        let address = SYLLABLE_SIZE + i32::from(self.syllable);
                        self.put(address, self.at(address).wrapping_add(1));
                        self.consonants = self.consonants.wrapping_sub(1);
                    }
                } else if self.word_start == 1 {
                    self.onset = 1;
                    self.word_start = 0;
                }
                self.consonants = self.consonants.wrapping_add(1);
            }
            self.position = self.position.wrapping_add(1);
            prev = cur;
            cur = next;
            next = self.ph.at(i32::from(self.position) + 1);
        }
        let kind = match cur {
            0x2d => 2,
            0x2c => 3,
            0x2e => 4,
            _ => 1,
        };
        self.put(PHRASE_TYPE, kind);
        self.end_word();
        self.part = self.part.wrapping_add(1);
        self.put(PART_SIZE + i32::from(self.part), self.words);
    }

    fn mark_stress(&mut self) {
        let mut syl: u8 = 0;
        let mut word: u8 = 0;
        let mut part: u8 = 1;
        while part <= self.part {
            let part_first_word = word;
            let mut w: u8 = 1;
            while self.at(PART_SIZE + i32::from(part)) >= w {
                word = word.wrapping_add(1);
                let mut s: u8 = 1;
                while self.at(WORD_SIZE + i32::from(word)) >= s {
                    syl = syl.wrapping_add(1);
                    let v = self.at(SYLLABLE_STRESS + i32::from(syl));
                    if v == 1 {
                        self.put(WORD_STRESS + i32::from(word), 1);
                    }
                    if v == 1 || v == 0xff {
                        let mut k = syl.wrapping_add(1).wrapping_sub(s);
                        while i32::from(k) <= i32::from(syl) - 2 {
                            self.put(SYLLABLE_STRESS + i32::from(k), 3);
                            k = k.wrapping_add(1);
                        }
                        if s != 1 {
                            self.put(SYLLABLE_STRESS + i32::from(syl) - 1, 2);
                        }
                        let last = low8(i32::from(self.at(WORD_SIZE + i32::from(word))) + i32::from(syl) - i32::from(s));
                        let mut k = syl.wrapping_add(2);
                        while k <= last {
                            self.put(SYLLABLE_STRESS + i32::from(k), 5);
                            k = k.wrapping_add(1);
                        }
                        if self.at(WORD_SIZE + i32::from(word)) != s {
                            self.put(SYLLABLE_STRESS + i32::from(syl) + 1, 4);
                        }
                        self.put(SYLLABLE_STRESS + i32::from(syl), 1);
                    }
                    s = s.wrapping_add(1);
                }
                w = w.wrapping_add(1);
            }
            word = part_first_word;
            let words_here = self.at(PART_SIZE + i32::from(part));
            let mut w: u8 = 1;
            while w <= words_here {
                word = word.wrapping_add(1);
                if self.at(WORD_STRESS + i32::from(word)) == 1 {
                    let mut k = word.wrapping_add(2).wrapping_sub(w);
                    while k <= word {
                        self.put(WORD_STRESS + i32::from(k) - 1, 2);
                        k = k.wrapping_add(1);
                    }
                    let mut k = i32::from(word) + 1;
                    while k <= i32::from(self.at(PART_SIZE + i32::from(part))) + i32::from(word) - i32::from(w) {
                        self.put(WORD_STRESS + k, 3);
                        k += 1;
                    }
                    self.put(WORD_STRESS + i32::from(word), 1);
                }
                w = w.wrapping_add(1);
            }
            part = part.wrapping_add(1);
        }
    }

    #[expect(clippy::too_many_lines, clippy::many_single_char_names)]
    fn fill_rows(&mut self) -> bool {
        self.build_structure();
        self.mark_stress();
        let (mut phoneme_rows, mut cur_class, mut next_class, mut cur) = (0i32, 0i32, 0i32, 0i32);
        let mut prev_class: i32;
        let mut next: i32;
        let mut restart = false;
        let (mut syl, mut word, mut syl_row, mut word_row) = (0u8, 0u8, 1u8, 1u8);
        let parts = if self.part > 3 { 4 } else { i32::from(self.part) };
        let mut pos: u16 = 0xffff;
        let mut part: u8 = 1;
        while part <= self.part {
            let part_pos = if part == 1 {
                2
            } else if part == self.part {
                1
            } else {
                3
            };
            let words_here = self.at(PART_SIZE + i32::from(part));
            let part_words = if words_here > 2 { 3 } else { i32::from(words_here) };
            let mut w: u8 = 1;
            while self.at(PART_SIZE + i32::from(part)) >= w {
                word = word.wrapping_add(1);
                let word_pos = if self.at(PART_SIZE + i32::from(part)) == w {
                    1
                } else if w == 1 {
                    2
                } else {
                    3
                };
                let syls = self.at(WORD_SIZE + i32::from(word_row));
                let word_len = if syls > 3 { 4 } else { i32::from(syls) };
                let mut s: u8 = 1;
                while self.at(WORD_SIZE + i32::from(word_row)) >= s {
                    syl = syl.wrapping_add(1);
                    let syl_pos = if self.at(WORD_SIZE + i32::from(word_row)) == s {
                        1
                    } else if s == 1 {
                        2
                    } else {
                        3
                    };
                    let count = self.at(SYLLABLE_SIZE + i32::from(syl_row));
                    let syl_len = if count > 3 { 4 } else { i32::from(count) };
                    let mut k: u8 = 1;
                    while self.at(SYLLABLE_SIZE + i32::from(syl_row)) >= k {
                        let in_syl = if self.at(SYLLABLE_SIZE + i32::from(syl_row)) == k {
                            1
                        } else if k == 1 {
                            2
                        } else {
                            3
                        };
                        loop {
                            pos = pos.wrapping_add(1);
                            next = i32::from(self.ph_at(pos));
                            if terminator(low8(next)) {
                                pos = 0;
                                restart = true;
                                prev_class = cur_class;
                                cur_class = next_class;
                                next_class = 1;
                                break;
                            }
                            if next > i32::from(LAST_TERMINATOR) {
                                continue;
                            }
                            let a = self.articulation_class(low8(next));
                            let candidate = if a != 0 {
                                match a {
                                    5 => 4,
                                    1 | 2 => i32::from(a) + 1,
                                    _ => i32::from(a),
                                }
                            } else if next <= i32::from(LAST_VOWEL) {
                                1
                            } else if next == i32::from(WORD_GAP) {
                                continue;
                            } else {
                                return false;
                            };
                            prev_class = cur_class;
                            if restart {
                                cur_class = 0;
                                restart = false;
                            } else {
                                cur_class = next_class;
                            }
                            next_class = candidate;
                            if cur_class == 0 {
                                cur = next;
                                continue;
                            }
                            break;
                        }
                        phoneme_rows = (phoneme_rows + 1) & 0xff;
                        let i = phoneme_rows;
                        let (c, n) = (low8(cur), low8(next));
                        self.put(ROW_PHONEME + i, c);
                        self.put(ROW_CLASS + i, low8(cur_class));
                        self.put(ROW_VOICED + i, u8::from((0x14..=0x1f).contains(&c)));
                        self.put(ROW_PREVIOUS_CLASS + i, low8(if prev_class == 0 { 4 } else { prev_class }));
                        self.put(ROW_NEXT_CLASS + i, low8(next_class));
                        let ms = &self.t.merge_sets;
                        if (in_set(&ms[1], c) && in_set(&ms[0], n)) || (in_set(&ms[3], c) && in_set(&ms[2], n)) || (in_set(&ms[4], c) && in_set(&ms[5], n)) {
                            self.put(ROW_NEXT_CLASS + i, 5);
                        }
                        if c < 5 && c == n {
                            self.put(ROW_NEXT_CLASS + i, 6);
                        }
                        self.put(ROW_IN_SYLLABLE + i, in_syl);
                        let ss = self.at(SYLLABLE_STRESS + i32::from(syl));
                        self.put(ROW_SYLLABLE_STRESS + i, if ss == 0 { 1 } else { ss });
                        self.put(ROW_SYLLABLE_IN_WORD + i, syl_pos);
                        self.put(ROW_SYLLABLE_SIZE + i, low8(syl_len));
                        let ws = self.at(WORD_STRESS + i32::from(word));
                        self.put(ROW_WORD_STRESS + i, if ws == 0 { 1 } else { ws });
                        self.put(ROW_WORD_IN_PART + i, word_pos);
                        self.put(ROW_WORD_SIZE + i, low8(word_len));
                        self.put(ROW_PART_IN_PHRASE + i, part_pos);
                        self.put(ROW_PART_SIZE + i, low8(part_words));
                        self.put(ROW_PARTS + i, low8(parts));
                        self.put(ROW_PHRASE_TYPE + i, self.at(PHRASE_TYPE));
                        cur = next;
                        k = k.wrapping_add(1);
                    }
                    syl_row = syl_row.wrapping_add(1);
                    s = s.wrapping_add(1);
                }
                word_row = word_row.wrapping_add(1);
                w = w.wrapping_add(1);
            }
            part = part.wrapping_add(1);
        }
        true
    }
}
