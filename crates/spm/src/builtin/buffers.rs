pub(super) const PHONEME_SIZE: i32 = 0x190;
pub(super) const WORD_GAP: u8 = 0x2a;
pub(super) const PLAIN_END: u8 = 0x2b;
const LEAD: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PhonemeBuffer {
    data: [u8; (PHONEME_SIZE + LEAD) as usize],
    tags: [u32; (PHONEME_SIZE + LEAD) as usize],
}

impl Default for PhonemeBuffer {
    fn default() -> Self {
        Self { data: [0; (PHONEME_SIZE + LEAD) as usize], tags: [0; (PHONEME_SIZE + LEAD) as usize] }
    }
}

impl PhonemeBuffer {
    fn slot(i: i32) -> Option<usize> {
        (-LEAD..PHONEME_SIZE).contains(&i).then(|| super::index(i + LEAD))
    }

    pub(super) fn at(&self, i: i32) -> u8 {
        Self::slot(i).map_or(PLAIN_END, |s| self.data[s])
    }

    pub(super) fn set(&mut self, i: i32, v: u8) {
        if let Some(s) = Self::slot(i) {
            self.data[s] = v;
        }
    }

    pub(super) fn tag(&self, i: i32) -> u32 {
        Self::slot(i).map_or(0, |s| self.tags[s])
    }

    pub(super) fn set_tagged(&mut self, i: i32, v: u8, tag: u32) {
        if let Some(s) = Self::slot(i) {
            self.data[s] = v;
            self.tags[s] = tag;
        }
    }

    pub(super) fn shift(&mut self, from: i32, to: i32) {
        let n = if from < PHONEME_SIZE { PHONEME_SIZE - from } else { 0 };
        for k in 0..n {
            self.set_tagged(to + k, self.at(from + k), self.tag(from + k));
        }
        for k in to + n..PHONEME_SIZE {
            self.set_tagged(k, WORD_GAP, 0);
        }
    }

    pub(super) fn fill(&mut self, v: u8) {
        self.data.fill(v);
        self.tags.fill(0);
    }
}

pub(super) const CODE_CAPACITY: usize = 0x4b0;
const CODE_GUARD: usize = 8;

#[derive(Debug, Clone)]
pub(super) struct CodeBuffer {
    pub(super) element: [u8; CODE_CAPACITY + CODE_GUARD],
    pub(super) part: [u8; CODE_CAPACITY + CODE_GUARD],
    pub(super) duration: [u16; CODE_CAPACITY + CODE_GUARD],
    pub(super) tag: [u32; CODE_CAPACITY + CODE_GUARD],
    pub(super) count: usize,
}

impl Default for CodeBuffer {
    fn default() -> Self {
        Self {
            element: [0; CODE_CAPACITY + CODE_GUARD],
            part: [0; CODE_CAPACITY + CODE_GUARD],
            duration: [0; CODE_CAPACITY + CODE_GUARD],
            tag: [0; CODE_CAPACITY + CODE_GUARD],
            count: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PLAIN_END, PhonemeBuffer, WORD_GAP};

    #[test]
    fn phoneme_buffers_read_a_plain_end_outside_and_shift_in_word_gaps() {
        let mut b = PhonemeBuffer::default();
        assert_eq!(b.at(-3), PLAIN_END);
        assert_eq!(b.at(0x190), PLAIN_END);
        b.set(-2, 7);
        assert_eq!(b.at(-2), 7);
        b.set(5, 1);
        b.set(6, 2);
        b.shift(5, 0);
        assert_eq!((b.at(0), b.at(1)), (1, 2));
        assert_eq!(b.at(0x18f), WORD_GAP);
    }
}
