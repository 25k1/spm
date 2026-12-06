use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use thiserror::Error;

use super::regex::Regex;
use super::unicode::{case_folded, composed, is_word_character};

const REGEX_PREFIX: &str = "re:";
const BYTE_ORDER_MARK: char = '\u{feff}';

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DictionaryError {
    #[error("cannot open {0}")]
    Open(String),
    #[error("line {0}: expected word=replacement")]
    ExpectedWord(usize),
    #[error("line {0}: expected re:pattern=replacement")]
    ExpectedPattern(usize),
    #[error("line {line}: bad regular expression: {message}")]
    BadPattern { line: usize, message: String },
    #[error("{file}: {error}")]
    InFile { file: String, error: Box<DictionaryError> },
}

#[derive(Debug)]
struct Rule {
    pattern: Regex,
    replacement: Vec<char>,
}

#[derive(Debug, Default)]
struct Entries {
    words: HashMap<Vec<char>, Vec<char>>,
    keys_by_first: HashMap<char, Vec<Vec<char>>>,
    rules: Vec<Rule>,
}

#[derive(Debug, Clone)]
pub struct UserDictionary {
    entries: Arc<Entries>,
}

fn folded(text: &[char]) -> Vec<char> {
    case_folded(&text.iter().collect::<String>()).chars().collect()
}

fn trimmed(s: &str) -> &str {
    s.trim_start_matches([' ', '\t']).trim_end_matches([' ', '\t', '\r'])
}

fn unescaped_equals(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if bytes.get(i + 1) == Some(&b'=') => i += 2,
            b'=' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

impl Entries {
    fn add_word(&mut self, key: &[char], replacement: Vec<char>) {
        let key = folded(key);
        let Some(&first) = key.first() else { return };
        if self.words.insert(key.clone(), replacement).is_some() {
            return;
        }
        let keys = self.keys_by_first.entry(first).or_default();
        keys.push(key);
        keys.sort_by_key(|k| Reverse(k.len()));
    }

    fn replace_words(&self, text: &[char]) -> Vec<char> {
        if self.words.is_empty() {
            return text.to_vec();
        }
        let mut fold = Vec::with_capacity(text.len());
        let mut origin = Vec::with_capacity(text.len() + 1);
        for (i, c) in text.iter().enumerate() {
            let piece = folded(std::slice::from_ref(c));
            origin.extend(std::iter::repeat_n(i, piece.len()));
            fold.extend(piece);
        }
        origin.push(text.len());
        let starts_code_point = |p: usize| p == 0 || p == fold.len() || origin[p] != origin[p - 1];
        let mut out = Vec::with_capacity(text.len());
        let mut copied = 0;
        let mut p = 0;
        while p < fold.len() {
            let at = origin[p];
            let found = self.keys_by_first.get(&fold[p]).filter(|_| starts_code_point(p)).and_then(|keys| {
                keys.iter().find(|key| {
                    let end = p + key.len();
                    if end > fold.len() || !starts_code_point(end) || fold[p..end] != key[..] {
                        return false;
                    }
                    let after = origin[end];
                    let open_before = at == 0 || !is_word_character(key[0]) || !is_word_character(text[at - 1]);
                    let open_after = after == text.len() || !is_word_character(key[key.len() - 1]) || !is_word_character(text[after]);
                    open_before && open_after
                })
            });
            let Some(key) = found else {
                p += 1;
                continue;
            };
            out.extend_from_slice(&text[copied..at]);
            out.extend_from_slice(&self.words[key]);
            p += key.len();
            copied = origin[p];
        }
        out.extend_from_slice(&text[copied..]);
        out
    }
}

impl UserDictionary {
    pub fn parse(utf8: &str) -> Result<Self, DictionaryError> {
        let utf8 = utf8.strip_prefix(BYTE_ORDER_MARK).unwrap_or(utf8);
        let mut entries = Entries::default();
        for (index, raw) in utf8.split('\n').enumerate() {
            let number = index + 1;
            let line = trimmed(raw);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(body) = line.strip_prefix(REGEX_PREFIX) {
                let equals = unescaped_equals(body).filter(|&e| e > 0).ok_or(DictionaryError::ExpectedPattern(number))?;
                let source = composed(&body[..equals].replace("\\=", "="));
                let pattern = Regex::new(&source).map_err(|e| DictionaryError::BadPattern { line: number, message: e.to_string() })?;
                entries.rules.push(Rule { pattern, replacement: composed(&body[equals + 1..]).chars().collect() });
                continue;
            }
            let (key, replacement) = line.split_once('=').filter(|(key, _)| !trimmed(key).is_empty()).ok_or(DictionaryError::ExpectedWord(number))?;
            let key: Vec<char> = composed(trimmed(key)).chars().collect();
            entries.add_word(&key, composed(trimmed(replacement)).chars().collect());
        }
        Ok(Self { entries: Arc::new(entries) })
    }

    pub fn load(path: &Path) -> Result<Self, DictionaryError> {
        let content = std::fs::read(path).map_err(|_| DictionaryError::Open(path.display().to_string()))?;
        Self::parse(&super::decode_text(&content)).map_err(|error| DictionaryError::InFile {
            file: path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned()),
            error: Box::new(error),
        })
    }

    #[must_use]
    pub fn apply(&self, utf8: &str) -> String {
        let text: Vec<char> = composed(utf8).chars().collect();
        let mut out = self.entries.replace_words(&text);
        for rule in &self.entries.rules {
            if let Ok(replaced) = rule.pattern.replace(&out, &rule.replacement) {
                out = replaced;
            }
        }
        out.into_iter().collect()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.words.len() + self.entries.rules.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::{DictionaryError, UserDictionary};

    fn dictionary(source: &str) -> UserDictionary {
        UserDictionary::parse(source).unwrap()
    }

    #[test]
    fn replaces_whole_words_without_regard_to_case() {
        let d = dictionary("\u{feff}# comment\n\nNVDA = эн вэ дэ а\r\nт.е.=то есть\nкот=кошка\nКОТ=котик\n");
        assert_eq!(d.len(), 3);
        assert_eq!(d.apply("nvda и Nvda"), "эн вэ дэ а и эн вэ дэ а");
        assert_eq!(d.apply("кот, котёнок, Кот"), "котик, котёнок, котик");
        assert_eq!(d.apply("т.е. так"), "то есть так");
        assert_eq!(d.apply("скот"), "скот");
        assert_eq!(d.apply(""), "");
    }

    #[test]
    fn prefers_the_longest_key_and_works_on_composed_text() {
        let d = dictionary("New York=Нью-Йорк\nnew=новый\nйод=иод\n");
        assert_eq!(d.apply("new york is new"), "Нью-Йорк is новый");
        assert_eq!(d.apply("и\u{306}од"), "иод");
        assert_eq!(dictionary("strasse=улица").apply("Straße!"), "улица!");
    }

    #[test]
    fn applies_regular_expressions_after_the_words_in_order() {
        let d = dictionary("re:(\\d+)\\s*руб\\.=$1 рублей\nre:рублей=₽\nre:a\\=b=равенство\n");
        assert_eq!(d.apply("10 руб."), "10 ₽");
        assert_eq!(d.apply("a=b"), "равенство");
        assert_eq!(dictionary("re:(\\d+) руб\\.=$1 рублей\nруб=рубль").apply("10 руб."), "10 рубль.");
        assert_eq!(d.apply("Ж😀ж"), "Ж😀ж");
        assert_eq!(dictionary("re:😀=смайлик").apply("x😀y"), "xсмайликy");
    }

    #[test]
    fn replacements_follow_ecmascript() {
        let d = dictionary("re:(a)(b)=[$2$1|$&|$`|$'|$$|$3|$10|$0]");
        assert_eq!(d.apply("xaby"), "x[ba|ab|x|y|$|||ab]y");
        assert_eq!(dictionary("re:b=$x$").apply("abc"), "a$x$c");
        assert_eq!(dictionary("re:(?<\\=к)от=ит").apply("кот от"), "кит от");
        assert_eq!(dictionary("re:(\\w)\\1=$1").apply("ммама"), "мама");
    }

    #[test]
    fn reports_the_line_of_a_bad_entry() {
        assert_eq!(UserDictionary::parse("кот=кошка\nбез знака").unwrap_err(), DictionaryError::ExpectedWord(2));
        assert_eq!(UserDictionary::parse("re:=x").unwrap_err().to_string(), "line 1: expected re:pattern=replacement");
        assert!(UserDictionary::parse("\nre:(=x").unwrap_err().to_string().starts_with("line 2: bad regular expression"));
        assert_eq!(UserDictionary::load(std::path::Path::new("missing.dic")).unwrap_err().to_string(), "cannot open missing.dic");
    }
}
