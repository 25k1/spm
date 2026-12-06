use super::scratch::{Checked, Fault};
use crate::error::DataError;
use crate::pack::ResourcePack;

const BLOCK_LIMIT: i32 = 6000;
const CLEARED_BLOCK: usize = 7000;
const LETTER_LIMIT: usize = 70;
const KEY_PREFIX: usize = 8;
const PADDING: usize = 9;
const BLOCK_SIZE: usize = 7256;
const FRONT_SIZE: usize = 160;
const VOLUME_NAMES: [&str; 6] = ["NOUN", "ADJECTIV", "VERB", "ADVERB", "NUMERAL", "OTHER"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Noun,
    Adjective,
    Verb,
    Adverb,
    Numeral,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) flags: u8,
    pub(crate) stress: u8,
    pub(crate) paradigm: u8,
}

impl Entry {
    pub(crate) fn vowel(self) -> i32 {
        i32::from(self.stress & 0x0f)
    }

    pub(crate) fn shift(self) -> i32 {
        match (self.stress & 0x10 != 0, self.stress & 0x80 != 0) {
            (false, _) => 0,
            (true, true) => -1,
            (true, false) => 1,
        }
    }

    pub(crate) fn has_paradigm(self) -> bool {
        self.flags & 0x20 != 0
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Volume {
    index: Vec<u8>,
    entries: Vec<u8>,
    index_size: i32,
    entries_size: i32,
}

pub(crate) type Volumes = [Volume; 6];

fn signed(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

pub(crate) fn load_volumes(pack: &ResourcePack) -> Result<Volumes, DataError> {
    let volume = |name: &str| -> Result<Volume, DataError> {
        let padded = |kind: &str| -> Result<(Vec<u8>, i32), DataError> {
            let data = pack.bytes(&format!("stress.dict.{name}.{kind}"))?;
            let mut out = data.to_vec();
            out.resize(data.len() + PADDING, 0);
            Ok((out, signed(data.len())))
        };
        let (index, index_size) = padded("IND")?;
        let (entries, entries_size) = padded("DIC")?;
        Ok(Volume { index, entries, index_size, entries_size })
    };
    let [noun, adjective, verb, adverb, numeral, other] = VOLUME_NAMES.map(volume);
    Ok([noun?, adjective?, verb?, adverb?, numeral?, other?])
}

fn first_letter(key: &[u8]) -> u8 {
    key.first().copied().unwrap_or(0)
}

fn order(a: u8, b: u8) -> i32 {
    match a.cmp(&b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

fn tail(bytes: &[u8], offset: usize) -> Checked<&[u8]> {
    bytes.get(offset..).ok_or(Fault)
}

fn compare_prefix(key: &[u8], bytes: &[u8]) -> Checked<i32> {
    for (i, &k) in key.iter().take(KEY_PREFIX).enumerate() {
        let o = order(k, *bytes.get(i).ok_or(Fault)?);
        if o != 0 {
            return Ok(o);
        }
    }
    Ok(0)
}

fn compare_text(key: &[u8], bytes: &[u8]) -> Checked<i32> {
    for (i, &b) in bytes.iter().enumerate() {
        let a = key.get(i).copied().unwrap_or(0);
        let o = order(a, b);
        if o != 0 {
            return Ok(o);
        }
        if a == 0 {
            return Ok(0);
        }
    }
    Err(Fault)
}

type Record = [u8; 12];

fn offset_of(record: &Record) -> i32 {
    i32::from_le_bytes([record[8], record[9], record[10], record[11]])
}

fn copy_range(from: &[u8], start: i32, size: i32, to: &mut [u8]) -> Checked<()> {
    let start = usize::try_from(start).map_err(|_| Fault)?;
    let size = usize::try_from(size).map_err(|_| Fault)?;
    let source = from.get(start..start.checked_add(size).ok_or(Fault)?).ok_or(Fault)?;
    to.get_mut(..size).ok_or(Fault)?.copy_from_slice(source);
    Ok(())
}

#[derive(Debug, Clone, Copy)]
struct Range {
    start: i32,
    end: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct Lexicon {
    block: Box<[u8; BLOCK_SIZE]>,
    front: [u8; FRONT_SIZE],
    current: Record,
    next: Record,
    previous: Record,
}

impl Default for Lexicon {
    fn default() -> Self {
        Self { block: Box::new([0; BLOCK_SIZE]), front: [0; FRONT_SIZE], current: [0; 12], next: [0; 12], previous: [0; 12] }
    }
}

impl Lexicon {
    fn block(&self, i: i32) -> Checked<u8> {
        usize::try_from(i).ok().and_then(|i| self.block.get(i)).copied().ok_or(Fault)
    }

    fn record(&self, at: i32) -> Checked<Record> {
        let mut record = [0; 12];
        for (i, r) in (0..).zip(record.iter_mut()) {
            *r = self.block(at + i)?;
        }
        Ok(record)
    }

    fn load_block(&mut self, volume: &Volume, key: &[u8]) -> Checked<Range> {
        let count = i32::from(volume.index[0]);
        let n = if count > 2 { count / 10 } else { 0 };
        let entry = |i: i32| 2 + 10 * usize::try_from(i).unwrap_or(0);
        let mut range = Range { start: count, end: volume.index_size };
        if n > 0 {
            let mut i = 0;
            while i < n && compare_prefix(key, tail(&volume.index, entry(i))?)? > 0 {
                i += 1;
            }
            let chosen = entry(i.max(1) - 1);
            let bytes = volume.index.get(chosen + 8..chosen + 10).ok_or(Fault)?;
            range.start += i32::from(i16::from_le_bytes([bytes[0], bytes[1]]));
        }
        range.end = range.end.min(range.start + BLOCK_LIMIT);
        copy_range(&volume.index, range.start, range.end - range.start, &mut self.block[..])?;
        Ok(range)
    }

    fn locate(&mut self, key: &[u8], block: Range) -> Checked<Option<Range>> {
        let non_empty = |r: Range| (r.start != r.end).then_some(r);
        let n = (block.end - block.start) / 12;
        for i in 0..n {
            let at = 12 * i;
            self.current = self.record(at)?;
            if i < n - 1 {
                self.next = self.record(at + 12)?;
            }
            let o = compare_prefix(key, &self.current)?;
            if o > 0 {
                continue;
            }
            let mut found = Range { start: offset_of(&self.current), end: offset_of(&self.next) };
            if i >= 1 && o == 0 {
                self.previous = self.record(at - 12)?;
                if first_letter(key) == self.previous[0] {
                    found.start = offset_of(&self.previous);
                }
            } else if i >= 1 {
                self.next = self.record(at - 12)?;
                if first_letter(key) != self.next[0] {
                    return Ok(None);
                }
                found = Range { start: offset_of(&self.next), end: offset_of(&self.current) };
            }
            return Ok(non_empty(found));
        }
        Ok(non_empty(Range { start: offset_of(&self.current), end: 0 }))
    }

    fn scan(&mut self, part: Part, key: &[u8], size: i32) -> Checked<Option<i32>> {
        let paradigm_byte = matches!(part, Part::Noun | Part::Verb);
        let (mut pos, mut o, mut at) = (0, 0, 0);
        while pos < size {
            let mut letters = [0u8; 72];
            let mut k = 0;
            while k < LETTER_LIMIT && self.block(pos + signed(k))? >= 0x41 {
                letters[k] = self.block(pos + signed(k))?;
                k += 1;
            }
            let flags = self.block(pos + signed(k))?;
            let shared = usize::from(flags & 0x1f);
            let stress = self.block(pos + signed(k) + 1)?;
            let extra = usize::from(paradigm_byte && flags & 0x20 != 0);
            let total = extra + shared + k;
            self.front[shared..total].copy_from_slice(&letters[..total - shared]);
            if total < LETTER_LIMIT {
                self.front[total..LETTER_LIMIT].fill(0);
            }
            o = compare_text(key, &self.front)?;
            at = pos;
            if o < 1 {
                break;
            }
            self.front[k + shared + 1] = stress;
            pos += 2 + signed(extra + k);
            at = pos;
        }
        Ok((o == 0).then_some(at))
    }

    fn entry_at(&self, mut at: i32) -> Checked<Entry> {
        while self.block(at)? > 0x40 {
            at += 1;
        }
        Ok(Entry { flags: self.block(at)?, stress: self.block(at + 1)?, paradigm: self.block(at + 2)? })
    }

    pub(crate) fn find(&mut self, volumes: &Volumes, word: &[u8], part: Part) -> Checked<Option<Entry>> {
        let key = word.iter().position(|&c| c == 0).map_or(word, |end| &word[..end]);
        let volume = &volumes[part as usize];
        let block = self.load_block(volume, key)?;
        let Some(range) = self.locate(key, block)? else { return Ok(None) };
        let to = if range.end == 0 { volume.entries_size } else { range.end };
        self.block[..CLEARED_BLOCK].fill(0);
        copy_range(&volume.entries, range.start, to - range.start, &mut self.block[..])?;
        let Some(at) = self.scan(part, key, to - range.start)? else { return Ok(None) };
        self.entry_at(at).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Lexicon, Part, load_volumes};
    use crate::cp;
    use crate::testing::shared_pack;

    #[test]
    fn entries_decode_the_stressed_vowel_and_its_shift() {
        let e = Entry { flags: 0x20, stress: 0x93, paradigm: 4 };
        assert_eq!((e.vowel(), e.shift(), e.has_paradigm()), (3, -1, true));
        assert_eq!(Entry { flags: 0, stress: 0x12, paradigm: 0 }.shift(), 1);
        assert_eq!(Entry::default().shift(), 0);
    }

    #[test]
    fn words_are_found_in_their_volume() {
        let volumes = load_volumes(shared_pack()).unwrap();
        let mut lexicon = Lexicon::default();
        let found = lexicon.find(&volumes, cp!("молоко"), Part::Noun).unwrap().unwrap();
        assert_eq!(found.vowel(), 3);
        assert_eq!(lexicon.find(&volumes, cp!("ъъъъ"), Part::Noun), Ok(None));
    }
}
