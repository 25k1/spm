#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Fault;

pub(super) type Checked<T> = Result<T, Fault>;

pub(super) type Address = i64;

pub(super) const DATA_SEGMENT: Address = 0x00000;
pub(super) const WORD_SEGMENT: Address = 0x10000;
pub(super) const SCRATCH_SEGMENT: Address = 0x30000;
pub(super) const TEXT_SEGMENT: Address = 0x40000;
const SIZE: Address = 0x50000;
const LONGEST_TEXT: usize = 0xfe00;

pub(super) const fn d(offset: u16) -> Address {
    DATA_SEGMENT + offset as Address
}

fn index(a: Address) -> usize {
    usize::try_from(a).unwrap_or(usize::MAX)
}

#[derive(Debug, Clone)]
pub(super) struct Workspace {
    m: Vec<u8>,
}

impl Workspace {
    pub(super) fn new(data: &[u8]) -> Self {
        let mut m = vec![0; index(SIZE) + 0x10100];
        let n = data.len().min(0x10000);
        m[..n].copy_from_slice(&data[..n]);
        Self { m }
    }

    fn slot(a: Address) -> Checked<usize> {
        if (0..SIZE).contains(&a) { Ok(index(a)) } else { Err(Fault) }
    }

    pub(super) fn at(&self, a: Address) -> Checked<u8> {
        Ok(self.m[Self::slot(a)?])
    }

    pub(super) fn set(&mut self, a: Address, v: u8) -> Checked<()> {
        self.m[Self::slot(a)?] = v;
        Ok(())
    }

    pub(super) fn bytes(&self, a: Address, n: usize) -> Checked<&[u8]> {
        let start = Self::slot(a)?;
        self.m.get(start..start + n).ok_or(Fault)
    }

    pub(super) fn word(&self, a: Address) -> Checked<u16> {
        Ok(u16::from_le_bytes([self.at(a)?, self.at(a + 1)?]))
    }

    pub(super) fn signed_word(&self, a: Address) -> Checked<i16> {
        Ok(self.word(a)?.cast_signed())
    }

    pub(super) fn data(&self, offset: u16) -> Checked<u8> {
        self.at(d(offset))
    }

    pub(super) fn set_data(&mut self, offset: u16, v: u8) -> Checked<()> {
        self.set(d(offset), v)
    }

    pub(super) fn far(&self, offset: u16) -> Checked<Address> {
        Ok(DATA_SEGMENT + Address::from(self.word(d(offset))?))
    }

    fn same_segment(start: Address, p: Address) -> Checked<()> {
        if (start >> 16) != (p >> 16) || !(0..SIZE).contains(&p) { Err(Fault) } else { Ok(()) }
    }

    pub(super) fn length(&self, p: Address) -> Checked<u16> {
        let mut q = p;
        Self::same_segment(p, q)?;
        while self.m[index(q)] != 0 {
            q += 1;
            Self::same_segment(p, q)?;
        }
        Ok(u16::try_from(q - p).unwrap_or(u16::MAX))
    }

    pub(super) fn find_byte(&self, p: Address, c: u8) -> Checked<Address> {
        let mut q = p;
        loop {
            Self::same_segment(p, q)?;
            let v = self.m[index(q)];
            if v == c {
                return Ok(q);
            }
            if v == 0 {
                return Ok(0);
            }
            q += 1;
        }
    }

    pub(super) fn find(&self, haystack: Address, needle: Address) -> Checked<Address> {
        let ln = usize::from(self.length(needle)?);
        if ln == 0 {
            return Ok(haystack);
        }
        let lh = usize::from(self.length(haystack)?);
        if ln > lh {
            return Ok(0);
        }
        let n = &self.m[index(needle)..index(needle) + ln];
        let h = &self.m[index(haystack)..index(haystack) + lh];
        Ok(h.windows(ln).position(|w| w == n).map_or(0, |i| haystack + Address::try_from(i).unwrap_or(0)))
    }

    pub(super) fn compare(&self, mut a: Address, mut b: Address) -> Checked<i32> {
        let (sa, sb) = (a, b);
        loop {
            Self::same_segment(sa, a)?;
            Self::same_segment(sb, b)?;
            let (x, y) = (i32::from(self.m[index(a)]), i32::from(self.m[index(b)]));
            if x != y || x == 0 {
                return Ok(x - y);
            }
            a += 1;
            b += 1;
        }
    }

    #[expect(clippy::many_single_char_names)]
    pub(super) fn compare_n(&self, mut a: Address, mut b: Address, n: u16) -> Checked<i32> {
        let (sa, sb) = (a, b);
        for _ in 0..n {
            Self::same_segment(sa, a)?;
            Self::same_segment(sb, b)?;
            let (x, y) = (i32::from(self.m[index(a)]), i32::from(self.m[index(b)]));
            if x != y || x == 0 {
                return Ok(x - y);
            }
            a += 1;
            b += 1;
        }
        Ok(0)
    }

    pub(super) fn move_bytes(&mut self, from: Address, to: Address, n: u16) -> Checked<()> {
        if n == 0 {
            return Ok(());
        }
        let n64 = Address::from(n);
        if from < 0 || to < 0 || (from & 0xffff) + n64 > 0x10000 || from >= SIZE || (to & 0xffff) + n64 > 0x10000 || to >= SIZE {
            return Err(Fault);
        }
        self.m.copy_within(index(from)..index(from + n64), index(to));
        Ok(())
    }

    pub(super) fn copy(&mut self, to: Address, from: Address) -> Checked<()> {
        let n = self.length(from)?.wrapping_add(1);
        self.move_bytes(from, to, n)
    }

    pub(super) fn append(&mut self, to: Address, from: Address) -> Checked<()> {
        let end = to + Address::from(self.length(to)?);
        self.copy(end, from)
    }

    pub(super) fn append_n(&mut self, to: Address, from: Address, n: u16) -> Checked<()> {
        let lt = Address::from(self.length(to)?);
        let lf = self.length(from)?.min(n);
        self.move_bytes(from, to + lt, lf)?;
        self.set(to + lt + Address::from(lf), 0)
    }

    pub(super) fn contains(&self, set: Address, n: i32, c: u8) -> Checked<bool> {
        for i in 0..n {
            if self.at(set + Address::from(i))? == c {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn shift_left(&mut self, a: Address) -> Checked<()> {
        let n = self.length(a)?;
        self.move_bytes(a, a - 1, n)
    }

    pub(super) fn load_text(&mut self, text: &[u8]) {
        let n = text.len().min(LONGEST_TEXT);
        let start = index(TEXT_SEGMENT);
        self.m[start..start + 0x10000].fill(0);
        self.m[start..start + n].copy_from_slice(&text[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, TEXT_SEGMENT, WORD_SEGMENT, Workspace};

    #[test]
    fn strings_stay_inside_their_segment() {
        let mut ws = Workspace::new(b"abc\0bc\0");
        assert_eq!(ws.length(0), Ok(3));
        assert_eq!(ws.find(0, 4), Ok(1));
        assert_eq!(ws.find_byte(0, b'c'), Ok(2));
        assert_eq!(ws.compare(1, 4), Ok(0));
        ws.append(0, 4).unwrap();
        assert_eq!(ws.bytes(0, 6), Ok(&b"abcbc\0"[..]));
        assert_eq!(ws.at(-1), Err(Fault));
        assert_eq!(ws.move_bytes(WORD_SEGMENT - 1, 0, 2), Err(Fault));
        ws.load_text(&vec![1; 0x10000]);
        assert_eq!(ws.length(TEXT_SEGMENT), Ok(0xfe00));
    }
}
