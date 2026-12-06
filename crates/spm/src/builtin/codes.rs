use super::buffers::{CODE_CAPACITY, CodeBuffer, PhonemeBuffer};
use super::{fixed, index, low8};
use crate::error::DataError;
use crate::pack::ResourcePack;

const LAST_VOWEL: i32 = 5;
const SOFT_VOWEL: i32 = 5;
const WORD_GAP: i32 = 0x2a;
const FIRST_TERMINATOR: i32 = 0x2b;
const STRESS_MARK: i32 = 0x34;
const LAST_STOP: i32 = 0xd;
const UNVOICED_STOP: i32 = 0xa;
const LAST_AFFRICATE: i32 = 0x13;
const LAST_FRICATIVE: i32 = 0x1f;
const LAST_SONORANT: i32 = 0x21;
const GLIDE: i32 = 0x28;
const GAP_CODE: i32 = 0x2bd;
const END_CODE: i32 = 0x2be;

#[derive(Debug, Clone)]
pub(super) struct CodeTables {
    consonant_transition: [u8; 0x24],
    vowel_shade: [u8; 0x24],
    stop_context: [u8; 6],
    fricative_context: [u8; 6],
    glide_context: [u8; 6],
}

impl CodeTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        const DAMAGED: &str = "damaged code tables";
        let name = |part: &str| format!("builtin.codes.{part}");
        Ok(Self {
            consonant_transition: fixed(pack, &name("consonant_transition"), DAMAGED)?,
            vowel_shade: fixed(pack, &name("vowel_shade"), DAMAGED)?,
            stop_context: fixed(pack, &name("stop_context"), DAMAGED)?,
            fricative_context: fixed(pack, &name("fricative_context"), DAMAGED)?,
            glide_context: fixed(pack, &name("glide_context"), DAMAGED)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BuiltCodes {
    pub(super) complete: bool,
    pub(super) kind: u8,
}

struct Builder<'a> {
    ph: &'a PhonemeBuffer,
    codes: &'a mut CodeBuffer,
    t: &'a CodeTables,
    ok: bool,
    tag: u32,
}

fn table(t: &[u8], i: i32) -> i32 {
    i32::from(t[index(i)])
}

impl Builder<'_> {
    fn at(&self, i: i32) -> i32 {
        i32::from(self.ph.at(i))
    }

    fn run(&mut self) -> BuiltCodes {
        self.codes.count = 0;
        let mut prev = WORD_GAP;
        let mut cur = self.at(0);
        let mut position = 0;
        self.tag = self.ph.tag(0);
        while cur < FIRST_TERMINATOR && self.ok {
            while self.at(position + 1) == STRESS_MARK {
                position += 1;
            }
            position += 1;
            let next = self.at(position);
            if cur == WORD_GAP {
                self.add(GAP_CODE);
            } else if cur <= LAST_VOWEL {
                self.vowel(prev, cur, next);
            } else if cur <= LAST_STOP {
                let after_next = self.at(position + 1);
                self.stop(prev, cur, next, after_next);
            } else if cur <= LAST_AFFRICATE {
                self.add(0x277 + cur);
            } else if cur <= LAST_FRICATIVE {
                self.fricative(cur, next);
            } else if cur <= LAST_SONORANT {
                self.add(0x28f + cur);
                self.add(0x391 + cur);
            } else {
                let context = if cur == GLIDE && next <= LAST_VOWEL { table(&self.t.glide_context, next) } else { 0x91 };
                self.add(0x200 + context + cur);
            }
            prev = cur;
            cur = next;
            self.tag = self.ph.tag(position);
        }
        self.tag = 0;
        if !self.ok {
            return BuiltCodes { complete: false, kind: 0 };
        }
        let kind = low8(cur - FIRST_TERMINATOR);
        self.add(END_CODE + i32::from(kind));
        BuiltCodes { complete: self.ok, kind }
    }

    fn add(&mut self, code: i32) {
        if self.codes.count == CODE_CAPACITY {
            self.ok = false;
            return;
        }
        self.codes.element[self.codes.count] = low8(code);
        self.codes.part[self.codes.count] = low8(code >> 8);
        self.codes.tag[self.codes.count] = self.tag;
        self.codes.count += 1;
    }

    fn vowel(&mut self, prev: i32, cur: i32, next: i32) {
        let soften = if cur == SOFT_VOWEL { -1 } else { 0 };
        let after_consonant = prev > LAST_VOWEL && prev < WORD_GAP;
        if after_consonant {
            self.add(0x100 + table(&self.t.consonant_transition, prev - 6) + soften + cur);
            self.add(0x200 + table(&self.t.vowel_shade, prev - 6) + soften + cur);
        } else {
            if prev > LAST_VOWEL {
                self.add(0x100 + 0x5a + soften + cur);
            }
            self.add(0x200 + soften + cur);
        }
        let before_consonant = next > LAST_VOWEL && next < WORD_GAP;
        let mut context = if before_consonant {
            table(&self.t.vowel_shade, next - 6) + soften
        } else if cur == SOFT_VOWEL {
            4
        } else {
            0
        };
        self.add(0x35f + context + cur);
        if next > LAST_VOWEL {
            context = if before_consonant { table(&self.t.consonant_transition, next - 6) + 5 + soften } else { context + 0x5f };
            self.add(0x400 + context + cur);
        }
    }

    fn stop(&mut self, prev: i32, cur: i32, next: i32, after_next: i32) {
        if cur == UNVOICED_STOP && after_next != STRESS_MARK {
            self.add(0x27a);
            return;
        }
        let context = if cur < UNVOICED_STOP && prev <= LAST_VOWEL { table(&self.t.stop_context, prev) } else { 0x63 };
        self.add(0x100 + context + cur);
        self.add(0x275 + cur);
        let context = if cur < UNVOICED_STOP && next <= LAST_VOWEL { table(&self.t.stop_context, next) } else { 0x63 };
        self.add(0x300 + cur + context);
    }

    fn fricative(&mut self, cur: i32, next: i32) {
        self.add(0x28f + cur);
        let shaded = cur < 0x17 || (0x1a..0x1d).contains(&cur);
        let context = if shaded && next <= LAST_VOWEL { table(&self.t.fricative_context, next) } else { 0x77 };
        self.add(0x300 + context + cur);
    }
}

pub(super) fn build_codes(phonemes: &PhonemeBuffer, codes: &mut CodeBuffer, tables: &CodeTables) -> BuiltCodes {
    Builder { ph: phonemes, codes, t: tables, ok: true, tag: 0 }.run()
}
