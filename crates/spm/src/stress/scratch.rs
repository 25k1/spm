use crate::text::cp1251::is_russian_vowel;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fault;

pub(crate) type Checked<T> = Result<T, Fault>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Text(i32);

pub(crate) const BASE: Text = Text(0xf8);
pub(crate) const STEM: Text = Text(0x140);
pub(crate) const FORM: Text = Text(0x308);
pub(crate) const WORD: Text = Text(0x358);
pub(crate) const FIELD: Text = Text(0x3f0);

const SIZE: usize = 0x700;

fn length(s: &[u8]) -> i32 {
    i32::try_from(s.len()).unwrap_or(i32::MAX)
}

#[derive(Debug, Clone)]
pub(crate) struct Scratch {
    bytes: [u8; SIZE],
}

impl Default for Scratch {
    fn default() -> Self {
        Self { bytes: [0; SIZE] }
    }
}

impl Scratch {
    fn slot(address: i32) -> Checked<usize> {
        usize::try_from(address).ok().filter(|&a| a < SIZE).ok_or(Fault)
    }

    fn move_bytes(&mut self, from: i32, to: i32, n: i32) -> Checked<()> {
        if n <= 0 {
            return Ok(());
        }
        let (from, to, n) = (usize::try_from(from).map_err(|_| Fault)?, usize::try_from(to).map_err(|_| Fault)?, usize::try_from(n).map_err(|_| Fault)?);
        if from + n > SIZE || to + n > SIZE {
            return Err(Fault);
        }
        self.bytes.copy_within(from..from + n, to);
        Ok(())
    }

    pub(crate) fn get(&self, t: Text, i: i32) -> Checked<u8> {
        Ok(self.bytes[Self::slot(t.0 + i)?])
    }

    pub(crate) fn set(&mut self, t: Text, i: i32, c: u8) -> Checked<()> {
        self.bytes[Self::slot(t.0 + i)?] = c;
        Ok(())
    }

    pub(crate) fn size(&self, t: Text) -> Checked<i32> {
        let mut n = 0;
        while self.get(t, n)? != 0 {
            n += 1;
        }
        Ok(n)
    }

    pub(crate) fn str(&self, t: Text) -> Checked<Vec<u8>> {
        let mut out = Vec::new();
        let mut i = 0;
        loop {
            let c = self.get(t, i)?;
            if c == 0 {
                return Ok(out);
            }
            out.push(c);
            i += 1;
        }
    }

    pub(crate) fn vowels(&self, t: Text) -> Checked<i32> {
        let mut n = 0;
        let mut i = 0;
        loop {
            let c = self.get(t, i)?;
            if c == 0 {
                return Ok(n);
            }
            n += i32::from(is_russian_vowel(c));
            i += 1;
        }
    }

    pub(crate) fn back(&self, t: Text, k: i32) -> Checked<u8> {
        self.get(t, self.size(t)? - k)
    }

    pub(crate) fn set_back(&mut self, t: Text, k: i32, c: u8) -> Checked<()> {
        let at = self.size(t)? - k;
        self.set(t, at, c)
    }

    pub(crate) fn equals_at(&self, text: Text, at: i32, expected: &[u8]) -> Checked<bool> {
        for offset in 0.. {
            let got = self.get(text, at + offset)?;
            let want = usize::try_from(offset).ok().and_then(|n| expected.get(n)).copied().unwrap_or(0);
            if got != want {
                return Ok(false);
            }
            if got == 0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn matches_at(&self, t: Text, i: i32, s: &[u8]) -> Checked<bool> {
        for (k, &c) in (0..).zip(s) {
            if self.get(t, i + k)? != c {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn ends_with(&self, t: Text, s: &[u8]) -> Checked<bool> {
        self.equals_at(t, self.size(t)? - length(s), s)
    }

    pub(crate) fn starts_with(&self, t: Text, s: &[u8]) -> Checked<bool> {
        self.matches_at(t, 0, s)
    }

    pub(crate) fn same(&self, t: Text, other: Text) -> Checked<bool> {
        let other = self.str(other)?;
        self.equals_at(t, 0, &other)
    }

    pub(crate) fn find(&self, t: Text, s: &[u8]) -> Checked<i32> {
        let n = self.size(t)?;
        let mut i = 0;
        while i + length(s) <= n {
            if self.matches_at(t, i, s)? {
                return Ok(i);
            }
            i += 1;
        }
        Ok(-1)
    }

    pub(crate) fn clear(&mut self, t: Text) -> Checked<()> {
        self.set(t, 0, 0)
    }

    pub(crate) fn cut(&mut self, t: Text, n: i32) -> Checked<()> {
        self.set(t, n, 0)
    }

    pub(crate) fn drop_back(&mut self, t: Text, k: i32) -> Checked<()> {
        let n = self.size(t)? - k;
        self.cut(t, n)
    }

    pub(crate) fn put(&mut self, t: Text, i: i32, s: &[u8]) -> Checked<()> {
        for (k, &c) in (0..).zip(s) {
            self.set(t, i + k, c)?;
        }
        self.set(t, i + length(s), 0)
    }

    pub(crate) fn assign(&mut self, t: Text, s: &[u8]) -> Checked<()> {
        self.put(t, 0, s)
    }

    pub(crate) fn assign_text(&mut self, t: Text, source: Text) -> Checked<()> {
        let n = self.size(source)? + 1;
        self.move_bytes(source.0, t.0, n)
    }

    pub(crate) fn assign_prefix(&mut self, t: Text, source: Text, n: i32) -> Checked<()> {
        if n < 0 {
            return Err(Fault);
        }
        let mut ended = false;
        for i in 0..n {
            let c = if ended { 0 } else { self.get(source, i)? };
            ended = ended || c == 0;
            self.set(t, i, c)?;
        }
        self.set(t, n, 0)
    }

    pub(crate) fn append(&mut self, t: Text, s: &[u8]) -> Checked<()> {
        let n = self.size(t)?;
        self.put(t, n, s)
    }
}

#[cfg(test)]
mod tests {
    use super::{BASE, FORM, Fault, SIZE, STEM, Scratch, Text, WORD};
    use crate::cp;

    #[test]
    fn texts_edit_nul_terminated_strings_in_the_scratch_memory() {
        let mut m = Scratch::default();
        m.assign(WORD, cp!("молоко")).unwrap();
        assert_eq!(m.size(WORD), Ok(6));
        assert_eq!(m.vowels(WORD), Ok(3));
        assert_eq!(m.ends_with(WORD, cp!("ко")), Ok(true));
        assert_eq!(m.starts_with(WORD, cp!("мол")), Ok(true));
        assert_eq!(m.find(WORD, cp!("ло")), Ok(2));
        assert_eq!(m.find(WORD, cp!("ы")), Ok(-1));
        m.drop_back(WORD, 2).unwrap();
        m.append(WORD, cp!("ка")).unwrap();
        assert_eq!(m.str(WORD).unwrap(), cp!("молока"));
        assert_eq!(m.back(WORD, 1), Ok(cp!("а")[0]));
    }

    #[test]
    fn texts_copy_between_buffers_and_truncate_prefixes() {
        let mut m = Scratch::default();
        m.assign(STEM, cp!("читать")).unwrap();
        m.assign_text(FORM, STEM).unwrap();
        assert_eq!(m.same(FORM, STEM), Ok(true));
        m.assign_prefix(FORM, STEM, 3).unwrap();
        assert_eq!(m.str(FORM).unwrap(), cp!("чит"));
        assert_eq!(m.assign_prefix(FORM, STEM, -1), Err(Fault));
    }

    #[test]
    fn a_long_word_overflows_into_the_next_buffer_as_in_the_original() {
        let mut m = Scratch::default();
        m.assign(STEM, b"abc").unwrap();
        m.assign(BASE, &vec![b'x'; usize::try_from(STEM.0 - BASE.0 + 1).unwrap()]).unwrap();
        assert_eq!(m.size(STEM), Ok(1));
        assert_eq!(m.get(STEM, 0), Ok(b'x'));
    }

    #[test]
    fn scratch_access_outside_the_memory_raises_a_fault() {
        let mut m = Scratch::default();
        let size = i32::try_from(SIZE).unwrap();
        assert_eq!(m.get(Text(0), -1), Err(Fault));
        assert_eq!(m.get(Text(size), 0), Err(Fault));
        assert_eq!(m.assign(Text(size - 2), b"abc"), Err(Fault));
    }
}
