mod analyzer;
mod lexicon;
mod paradigms;
mod scratch;

use std::sync::{Arc, Mutex, PoisonError};

use analyzer::{Analyzer, Verdict};
use lexicon::{Lexicon, Volumes, load_volumes};
use paradigms::Paradigms;
use scratch::Scratch;

use crate::error::DataError;
use crate::pack::ResourcePack;
use crate::text::cp1251::{count_russian_vowels, is_russian_letter, is_russian_vowel, lower_all};

const SHORTEST_WORD: usize = 2;
const LONGEST_WORD: usize = 60;
const LONGEST_INPUT: usize = 250;
const LONGEST_OUTPUT: usize = 70;
const YO: u8 = 0xb8;
const YO_UPPER: u8 = 0xa8;

#[derive(Debug)]
pub(crate) struct Data {
    volumes: Volumes,
    paradigms: Paradigms,
}

impl Data {
    pub(crate) fn new(pack: &ResourcePack) -> Result<Self, DataError> {
        Ok(Self { volumes: load_volumes(pack)?, paradigms: Paradigms::new(pack)? })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lookup {
    pub(crate) found: bool,
    pub(crate) marked: Vec<u8>,
}

#[derive(Debug, Default)]
struct State {
    lexicon: Lexicon,
    scratch: Scratch,
}

#[derive(Debug)]
pub(crate) struct Dictionary {
    data: Arc<Data>,
    state: Mutex<State>,
}

fn is_mark(c: u8) -> bool {
    c == b'\'' || c == b'+'
}

fn mark_vowel(word: &[u8], k: i32) -> Vec<u8> {
    let vowels = i32::try_from(count_russian_vowels(word)).unwrap_or(i32::MAX);
    let k = k.min(vowels).max(1);
    let mut out = Vec::with_capacity(word.len() + 1);
    let mut n = 0;
    for &c in word {
        out.push(c);
        if is_russian_vowel(c) {
            n += 1;
            if n == k {
                out.push(b'\'');
            }
        }
    }
    out
}

fn mark_yo(word: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(word.len() + 1);
    for &c in word {
        out.push(c);
        if c == YO || c == YO_UPPER {
            out.push(b'\'');
        }
    }
    out
}

fn render(verdict: Verdict, word: &[u8]) -> Vec<u8> {
    match verdict {
        Verdict::Stress(k) => mark_vowel(word, k),
        Verdict::Yo => mark_yo(word),
        Verdict::Unchanged | Verdict::Unknown => word.to_vec(),
    }
}

impl Dictionary {
    pub(crate) fn new(data: Arc<Data>) -> Self {
        Self { data, state: Mutex::default() }
    }

    pub(crate) fn lookup(&self, lower_word: &[u8]) -> Lookup {
        let word = lower_word.iter().position(|&c| c == 0).map_or(lower_word, |end| &lower_word[..end]);
        if word.is_empty() || word.len() > LONGEST_INPUT {
            return Lookup { found: false, marked: Vec::new() };
        }
        let verdict = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let State { lexicon, scratch } = &mut *state;
            Analyzer::new(lexicon, &self.data.volumes, &self.data.paradigms, scratch).analyze(word).unwrap_or(Verdict::Unknown)
        };
        let mut marked = render(verdict, word);
        marked.truncate(LONGEST_OUTPUT);
        Lookup { found: verdict != Verdict::Unknown, marked }
    }

    pub(crate) fn mark_text(&self, cp1251: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(cp1251.len() + cp1251.len() / 4);
        let mut i = 0;
        while i < cp1251.len() {
            if !is_russian_letter(cp1251[i]) {
                out.push(cp1251[i]);
                i += 1;
                continue;
            }
            let skip_letters = |mut j: usize| {
                while j < cp1251.len() && is_russian_letter(cp1251[j]) {
                    j += 1;
                }
                j
            };
            let mut j = skip_letters(i);
            while j < cp1251.len() && is_mark(cp1251[j]) {
                j = skip_letters(j + 1);
            }
            let word = &cp1251[i..j];
            i = j;
            if word.iter().any(|&c| is_mark(c)) || word.len() < SHORTEST_WORD || word.len() > LONGEST_WORD {
                out.extend_from_slice(word);
                continue;
            }
            let lower = lower_all(word);
            let marked = self.lookup(&lower).marked;
            let at = marked.iter().position(|&c| c == b'\'');
            let bare = marked.iter().filter(|&&c| c != b'\'').eq(lower.iter());
            match at {
                Some(at) if at != 0 && bare => {
                    out.extend_from_slice(&word[..at]);
                    out.push(b'\'');
                    out.extend_from_slice(&word[at..]);
                }
                _ => out.extend_from_slice(word),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Data, Dictionary};
    use crate::testing::shared_pack;
    use crate::text::cp1251::{from_utf8, to_utf8};

    fn dictionary() -> Dictionary {
        Dictionary::new(Arc::new(Data::new(shared_pack()).unwrap()))
    }

    #[test]
    fn the_stress_corpora_match_the_goldens() {
        let corpus = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/");
        let mut failures = Vec::new();
        let mut rows = 0;
        for name in ["stress.tsv", "stress_forms.tsv"] {
            let d = dictionary();
            let text = std::fs::read_to_string(format!("{corpus}{name}")).unwrap();
            for line in text.lines() {
                let fields: Vec<&str> = line.split('\t').collect();
                let [word, found, expected] = fields[..] else { continue };
                rows += 1;
                let got = d.lookup(&from_utf8(word));
                let marked = to_utf8(&got.marked);
                if got.found != (found == "1") || marked != expected {
                    failures.push(format!("{word} -> {marked} (expected {expected})"));
                }
            }
        }
        assert_eq!(rows, 2000);
        assert!(failures.is_empty(), "{} failures: {:?}", failures.len(), &failures[..failures.len().min(20)]);
    }

    #[test]
    fn text_gets_stress_marks_on_words_the_dictionary_knows() {
        let d = dictionary();
        let mark = |s: &str| to_utf8(&d.mark_text(&from_utf8(s)));
        assert_eq!(mark("Молоко, ДОМА и ёлка."), "Молоко', ДО'МА и ё'лка.");
        assert_eq!(mark("мо'локо ab я"), "мо'локо ab я");
        assert!(!d.lookup(b"").found);
        assert_eq!(d.lookup(&vec![0xe0; 251]).marked, b"");
    }
}
