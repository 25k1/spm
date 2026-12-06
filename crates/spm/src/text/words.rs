use std::ops::Range;

use super::cp1251::lower;
use super::unicode::to_cp1251;

const LOOKAHEAD: usize = 8;
const YO: u8 = 0xb8;
const YE: u8 = 0xe5;
const MARKS: [u8; 3] = *b"'+\\";

fn key_byte(c: u8) -> Option<u8> {
    match lower(c) {
        YO => Some(YE),
        c @ (b'a'..=b'z' | b'0'..=b'9' | 0xe0..=0xff) => Some(c),
        _ => None,
    }
}

struct Spoken {
    start: usize,
    key: Vec<u8>,
}

fn spoken_words(text: &[u8]) -> Vec<Spoken> {
    let mut words = Vec::new();
    let mut current: Option<Spoken> = None;
    for (i, &c) in text.iter().enumerate() {
        if let Some(k) = key_byte(c) {
            current.get_or_insert_with(|| Spoken { start: i, key: Vec::new() }).key.push(k);
        } else if !MARKS.contains(&c) {
            words.extend(current.take());
        }
    }
    words.extend(current);
    words
}

#[cfg(feature = "dictor")]
pub(crate) fn word_starts(text: &[u8]) -> Vec<usize> {
    spoken_words(text).into_iter().map(|w| w.start).collect()
}

struct Written {
    range: Range<usize>,
    key: Vec<u8>,
    digits: bool,
}

fn written_words(text: &str) -> Vec<Written> {
    let mut words = Vec::new();
    let mut start = None;
    let mut close = |start: &mut Option<usize>, end: usize| {
        if let Some(s) = start.take() {
            let key: Vec<u8> = to_cp1251(&text[s..end]).into_iter().filter_map(key_byte).collect();
            let digits = key.iter().all(u8::is_ascii_digit);
            words.push(Written { range: s..end, key, digits });
        }
    };
    for (i, c) in text.char_indices() {
        if c.is_alphanumeric() {
            start.get_or_insert(i);
        } else {
            close(&mut start, i);
        }
    }
    close(&mut start, text.len());
    words
}

fn shares(spoken: usize, digits: &[bool]) -> Vec<usize> {
    if spoken <= digits.len() {
        return (0..spoken).collect();
    }
    let plain = digits.iter().filter(|d| !**d).count();
    let numbers = digits.len() - plain;
    let (pool, sharing) = if numbers == 0 { (spoken, digits.len()) } else { (spoken - plain, numbers) };
    let mut out = Vec::with_capacity(spoken);
    let mut given = 0;
    for (i, &digit) in digits.iter().enumerate() {
        let count = if numbers > 0 && !digit {
            1
        } else {
            let share = pool / sharing + usize::from(given < pool % sharing);
            given += 1;
            share
        };
        out.extend(std::iter::repeat_n(i, count));
    }
    out
}

#[derive(Debug, Clone, Default)]
pub(crate) struct WordMap {
    source: Vec<Range<usize>>,
    starts: Vec<usize>,
    targets: Vec<usize>,
}

impl WordMap {
    pub(crate) fn new(source: &str, spoken: &[u8]) -> Self {
        let written = written_words(source);
        let spoken = spoken_words(spoken);
        let mut anchors: Vec<Option<usize>> = vec![None; spoken.len()];
        let mut next = 0;
        for (j, word) in spoken.iter().enumerate() {
            if let Some(i) = (next..written.len().min(next + LOOKAHEAD)).find(|&i| written[i].key == word.key) {
                anchors[j] = Some(i);
                next = i + 1;
            }
        }
        let mut targets = vec![0; spoken.len()];
        let mut j = 0;
        let mut after = 0;
        while j < spoken.len() {
            if let Some(i) = anchors[j] {
                targets[j] = i;
                after = i + 1;
                j += 1;
                continue;
            }
            let end = (j..spoken.len()).find(|&k| anchors[k].is_some()).unwrap_or(spoken.len());
            let before = anchors.get(end).copied().flatten().unwrap_or(written.len());
            if after < before {
                let digits: Vec<bool> = written[after..before].iter().map(|w| w.digits).collect();
                for (target, share) in targets[j..end].iter_mut().zip(shares(end - j, &digits)) {
                    *target = after + share;
                }
            } else {
                targets[j..end].fill(after.saturating_sub(1).min(written.len().saturating_sub(1)));
            }
            j = end;
        }
        Self { source: written.into_iter().map(|w| w.range).collect(), starts: spoken.iter().map(|w| w.start).collect(), targets }
    }

    pub(crate) fn whole(source: &str) -> Self {
        let trimmed = source.trim_start();
        let start = source.len() - trimmed.len();
        let range = start..start + trimmed.trim_end().len();
        if range.is_empty() {
            return Self::default();
        }
        Self { source: vec![range], starts: vec![0], targets: vec![0] }
    }

    pub(crate) fn find(&self, offset: usize) -> Option<(usize, Range<usize>)> {
        let j = self.starts.partition_point(|&s| s <= offset).saturating_sub(1);
        let target = *self.targets.get(j)?;
        Some((target, self.source.get(target)?.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::WordMap;
    use crate::text::unicode::to_cp1251;

    fn mapped(source: &str, spoken: &str) -> Vec<String> {
        let spoken = to_cp1251(spoken);
        let map = WordMap::new(source, &spoken);
        map.starts.iter().map(|&s| source[map.find(s).unwrap().1].to_owned()).collect()
    }

    #[test]
    fn spoken_words_are_traced_back_to_the_written_words() {
        assert_eq!(mapped("Мама мыла раму.", "ма'ма мы'ла ра'му."), ["Мама", "мыла", "раму"]);
        assert_eq!(mapped("Ёлка, ёж!", "е'лка, ё'ж!"), ["Ёлка", "ёж"]);
        assert_eq!(mapped("у меня 25 кошек", "у меня' два'дцать пять ко'шек"), ["у", "меня", "25", "25", "кошек"]);
        assert_eq!(mapped("Windows 10", "виндоус десять"), ["Windows", "10"]);
        assert_eq!(mapped("21 22", "двадцать один двадцать два"), ["21", "21", "22", "22"]);
        assert_eq!(mapped("NVDA рулит", "эн вэ дэ а рулит"), ["NVDA", "NVDA", "NVDA", "NVDA", "рулит"]);
        assert_eq!(mapped("50% и 3 кг", "пятьдесят процентов и три килограмма"), ["50", "50", "и", "3", "кг"]);
        assert_eq!(mapped("т.е. так", "то есть так"), ["т", "е", "так"]);
    }

    #[test]
    fn text_without_words_maps_nothing_and_spelling_maps_the_whole_item() {
        assert_eq!(WordMap::new("...", &to_cp1251("точка")).find(0), None);
        assert_eq!(WordMap::whole("  NVDA ").find(5), Some((0, 2..6)));
        assert_eq!(WordMap::whole("   ").find(0), None);
    }
}
