use super::scratch::{Checked, Fault};
use crate::cp;
use crate::error::DataError;
use crate::pack::ResourcePack;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Form {
    pub(crate) letters: Vec<u8>,
    pub(crate) shift: i32,
    pub(crate) dashes: i32,
}

impl Form {
    pub(crate) fn ending(&self) -> &[u8] {
        self.letters.get(usize::try_from(self.dashes).unwrap_or(0)..).unwrap_or(&[])
    }
}

fn is_rule_letter(c: u8) -> bool {
    c >= cp!("а")[0] || c == cp!("ё")[0] || c == b'-'
}

fn truncate(s: &mut Vec<u8>, n: isize) {
    if let Ok(n) = usize::try_from(n) {
        s.truncate(n);
    }
}

fn signed(n: usize) -> isize {
    isize::try_from(n).unwrap_or(isize::MAX)
}

#[derive(Debug, Clone)]
pub(crate) struct RuleTable {
    forms: Vec<Form>,
    width: usize,
    rules: usize,
}

impl RuleTable {
    pub(crate) fn new(text: &[u8], width: usize) -> Result<Self, DataError> {
        let mut forms = Vec::new();
        let mut pos = 0;
        while pos < text.len() && text[pos] != 0 {
            let mut form = Form::default();
            loop {
                let &c = text.get(pos).ok_or_else(|| DataError::new("unterminated stress rule"))?;
                if c == b'*' {
                    break;
                }
                if is_rule_letter(c) {
                    form.letters.push(c);
                }
                match c {
                    b'-' => form.dashes += 1,
                    b'<' => form.shift -= 1,
                    b'>' => form.shift += 1,
                    _ => {}
                }
                pos += 1;
            }
            forms.push(form);
            pos += 1;
        }
        let rules = (text.split(|&c| c == b'*').count() - 1) / width;
        Ok(Self { forms, width, rules })
    }

    pub(crate) fn walk(&self) -> impl Iterator<Item = (&Form, usize, &[u8])> {
        self.forms.chunks(self.width).flat_map(|row| row.iter().enumerate().map(move |(index, form)| (form, index, row[0].letters.as_slice())))
    }

    pub(crate) fn rule(&self, index: u8) -> Checked<&[Form]> {
        let index = usize::from(index);
        if index >= self.rules {
            return Err(Fault);
        }
        self.forms.get(index * self.width..(index + 1) * self.width).ok_or(Fault)
    }

    pub(crate) fn matches(&self, word: &[u8], stem: &[u8], index: u8) -> Checked<Option<i32>> {
        let mut root = stem.to_vec();
        let forms = self.rule(index)?;
        if let Some(first) = forms.first() {
            truncate(&mut root, signed(stem.len()) - signed(first.letters.len()) - first.dashes as isize);
        }
        for form in forms.iter().skip(1) {
            let mut candidate = root.clone();
            truncate(&mut candidate, signed(root.len()) - form.dashes as isize);
            candidate.extend_from_slice(form.ending());
            if candidate == word {
                return Ok(Some(form.shift));
            }
        }
        Ok(None)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Paradigms {
    pub(crate) noun: RuleTable,
    pub(crate) adjective: RuleTable,
    pub(crate) numeral: RuleTable,
    pub(crate) verb: RuleTable,
}

impl Paradigms {
    pub(crate) fn new(pack: &ResourcePack) -> Result<Self, DataError> {
        let table = |name: &str, width| RuleTable::new(pack.bytes(&format!("stress.rules.{name}"))?, width);
        Ok(Self { noun: table("NOUN", 12)?, adjective: table("ADJECTIV", 4)?, numeral: table("NUMERAL", 6)?, verb: table("VERB", 7)? })
    }
}

#[cfg(test)]
mod tests {
    use super::super::scratch::Fault;
    use super::RuleTable;

    #[test]
    fn rule_tables_parse_forms_dashes_and_stress_shifts() {
        let table = RuleTable::new(b"\xe0\xe1*-\xe2>*<\xe3*\xe4*", 2).unwrap();
        assert_eq!(table.rules, 2);
        let first = table.rule(0).unwrap();
        assert_eq!(first[0].letters, b"\xe0\xe1");
        assert_eq!(first[1].letters, b"-\xe2");
        assert_eq!(first[1].dashes, 1);
        assert_eq!(first[1].shift, 1);
        assert_eq!(first[1].ending(), b"\xe2");
        assert_eq!(table.rule(1).unwrap()[0].shift, -1);
        assert_eq!(table.rule(2), Err(Fault));
        assert!(RuleTable::new(b"\xe0\xe1", 1).is_err());
    }
}
