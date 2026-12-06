use super::lexicon::{Entry, Lexicon, Part, Volumes};
use super::paradigms::{Form, Paradigms, RuleTable};
use super::scratch::{BASE, Checked, FIELD, FORM, STEM, Scratch, Text, WORD};
use crate::cp;
use crate::text::cp1251::{count_russian_vowels, is_russian_vowel, lower};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Stress(i32),
    Unchanged,
    Yo,
    Unknown,
}

type Outcome = Checked<Option<Verdict>>;

const EXCEPTIONS: [&[u8]; 26] = [
    cp!("за"),
    cp!("на"),
    cp!("во"),
    cp!("до"),
    cp!("ко"),
    cp!("по"),
    cp!("со"),
    cp!("у"),
    cp!("при"),
    cp!("про"),
    cp!("об"),
    cp!("о"),
    cp!("и"),
    cp!("а"),
    cp!("не"),
    cp!("ни"),
    cp!("вне"),
    cp!("без"),
    cp!("же"),
    cp!("под"),
    cp!("то"),
    cp!("из"),
    cp!("от"),
    cp!("для"),
    cp!("но"),
    cp!("изо"),
];

const NOUN_ENDINGS: [&[u8]; 31] = [
    cp!("ов"),
    cp!("ом"),
    cp!("а"),
    cp!("у"),
    cp!("ами"),
    cp!("ах"),
    cp!("ьми"),
    cp!("ок"),
    cp!("ек"),
    cp!("ии"),
    cp!("ей"),
    cp!("ле"),
    cp!("ы"),
    cp!("ой"),
    cp!("ий"),
    cp!("ени"),
    cp!("ки"),
    cp!("ия"),
    cp!("й"),
    cp!("е"),
    cp!("ню"),
    cp!("ень"),
    cp!("он"),
    cp!("ях"),
    cp!("цев"),
    cp!("ю"),
    cp!("енем"),
    cp!("ем"),
    cp!("ями"),
    cp!("и"),
    cp!("я"),
];

const VERBAL_NOUN_ENDINGS: [&[u8]; 9] = [cp!("ние"), cp!("ния"), cp!("нию"), cp!("нием"), cp!("нии"), cp!("ний"), cp!("ниям"), cp!("ниями"), cp!("ниях")];

const FULL_ADJECTIVE_ENDINGS: [&[u8]; 4] = [cp!("ий"), cp!("ой"), cp!("ый"), cp!("ный")];

const ABSTRACT_ENDINGS: [&[u8]; 7] = [cp!("ость"), cp!("ости"), cp!("остью"), cp!("остей"), cp!("остям"), cp!("остями"), cp!("остях")];

const INFLECTED_ADJECTIVE_ENDINGS: [&[u8]; 39] = [
    cp!("ый"),
    cp!("ого"),
    cp!("ому"),
    cp!("ым"),
    cp!("ом"),
    cp!("ий"),
    cp!("его"),
    cp!("ему"),
    cp!("им"),
    cp!("ем"),
    cp!("ая"),
    cp!("ой"),
    cp!("ую"),
    cp!("ой"),
    cp!("яя"),
    cp!("ей"),
    cp!("юю"),
    cp!("ое"),
    cp!("ее"),
    cp!("ые"),
    cp!("ых"),
    cp!("ым"),
    cp!("ыми"),
    cp!("ие"),
    cp!("их"),
    cp!("ими"),
    cp!("м"),
    cp!("а"),
    cp!("ов"),
    cp!("о"),
    cp!("е"),
    cp!("ы"),
    cp!("ьи"),
    cp!("ою"),
    cp!("ья"),
    cp!("ью"),
    cp!("ьим"),
    cp!("ьих"),
    cp!("ьими"),
];

const SHORT_ADJECTIVE_ENDINGS: [&[u8]; 5] = [cp!("на"), cp!("но"), cp!("ны"), cp!("ен"), cp!("н")];

const PRESENT_ENDINGS: [[&[u8]; 7]; 2] = [
    [cp!("у"), cp!("ешь"), cp!("ет"), cp!("ем"), cp!("ете"), cp!("ут"), cp!("ют")],
    [cp!("ю"), cp!("ишь"), cp!("ит"), cp!("им"), cp!("ите"), cp!("ат"), cp!("ят")],
];

const PAST_ENDINGS: [&[u8]; 5] = [cp!("ел"), cp!("ла"), cp!("ло"), cp!("ли"), cp!("л")];

const fn letter(s: &[u8]) -> u8 {
    s[0]
}

const A: u8 = letter(cp!("а"));
const B: u8 = letter(cp!("б"));
const V: u8 = letter(cp!("в"));
const G: u8 = letter(cp!("г"));
const D: u8 = letter(cp!("д"));
const E: u8 = letter(cp!("е"));
const ZH: u8 = letter(cp!("ж"));
const Z: u8 = letter(cp!("з"));
const I: u8 = letter(cp!("и"));
const I_SHORT: u8 = letter(cp!("й"));
const K: u8 = letter(cp!("к"));
const L: u8 = letter(cp!("л"));
const N: u8 = letter(cp!("н"));
const O: u8 = letter(cp!("о"));
const P: u8 = letter(cp!("п"));
const R: u8 = letter(cp!("р"));
const S: u8 = letter(cp!("с"));
const T: u8 = letter(cp!("т"));
const U: u8 = letter(cp!("у"));
const KH: u8 = letter(cp!("х"));
const TS: u8 = letter(cp!("ц"));
const CH: u8 = letter(cp!("ч"));
const SH: u8 = letter(cp!("ш"));
const Y: u8 = letter(cp!("ы"));
const SOFT: u8 = letter(cp!("ь"));
const YU: u8 = letter(cp!("ю"));
const YA: u8 = letter(cp!("я"));
const YO: u8 = letter(cp!("ё"));
const YO_UPPER: u8 = letter(cp!("Ё"));
const UPPER_A: u8 = letter(cp!("А"));
const UPPER_YA: u8 = letter(cp!("Я"));

fn is_vowel(c: u8) -> bool {
    is_russian_vowel(c)
}

fn is_lower_letter(c: u8) -> bool {
    c >= A || c == YO
}

fn is_upper_letter(c: u8) -> bool {
    (UPPER_A..=UPPER_YA).contains(&c) || c == YO_UPPER
}

fn size_of(s: &[u8]) -> i32 {
    i32::try_from(s.len()).unwrap_or(i32::MAX)
}

#[expect(clippy::struct_excessive_bools)]
pub(crate) struct Analyzer<'a> {
    lexicon: &'a mut Lexicon,
    volumes: &'a Volumes,
    paradigms: &'a Paradigms,
    m: &'a mut Scratch,
    reflexive: bool,
    rebuilt: bool,
    imperative: bool,
    first_person: bool,
    second_person: bool,
}

impl<'a> Analyzer<'a> {
    pub(crate) fn new(lexicon: &'a mut Lexicon, volumes: &'a Volumes, paradigms: &'a Paradigms, m: &'a mut Scratch) -> Self {
        Self { lexicon, volumes, paradigms, m, reflexive: false, rebuilt: false, imperative: false, first_person: false, second_person: false }
    }

    fn find(&mut self, t: Text, part: Part) -> Checked<Option<Entry>> {
        let word = self.m.str(t)?;
        self.lexicon.find(self.volumes, &word, part)
    }

    fn capped(&self, entry: Entry, by: Text) -> Outcome {
        let mut k = entry.vowel();
        if self.m.vowels(by)? < k {
            k -= 1;
        }
        Ok(Some(Verdict::Stress(k)))
    }

    fn derive(&mut self, target: Text, source: Text, dashes: i32, first: &[u8]) -> Checked<()> {
        self.m.assign_text(target, source)?;
        let n = self.m.size(source)? - self.m.size(FIELD)? + dashes;
        self.m.cut(target, n)?;
        self.m.append(target, first)
    }

    fn find_form(&mut self, suffix: &[u8]) -> Checked<Option<Entry>> {
        self.m.assign_text(FORM, STEM)?;
        self.m.append(FORM, suffix)?;
        self.find(FORM, Part::Verb)
    }

    fn find_reflexive(&mut self, t: Text) -> Checked<Option<Entry>> {
        let suffix = if self.m.back(t, 1)? == I { cp!("сь") } else { cp!("ся") };
        self.m.append(t, suffix)?;
        self.find(t, Part::Verb)
    }

    fn ends(&self, t: Text, s: &[u8]) -> Checked<bool> {
        self.m.ends_with(t, s)
    }

    fn ends_any(&self, t: Text, endings: &[&[u8]]) -> Checked<bool> {
        for e in endings {
            if self.m.ends_with(t, e)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn back(&self, t: Text, k: i32) -> Checked<u8> {
        self.m.back(t, k)
    }

    pub(crate) fn analyze(&mut self, input: &[u8]) -> Checked<Verdict> {
        self.m.assign(WORD, input)?;
        let mut i = 0;
        loop {
            let c = self.m.get(WORD, i)?;
            if c == 0 {
                break;
            }
            if is_upper_letter(c) {
                self.m.set(WORD, i, lower(c))?;
            } else if !is_lower_letter(c) && c != b'-' && c != b'>' && c != b'<' {
                break;
            }
            i += 1;
        }
        let vowels = count_russian_vowels(input);
        if vowels == 0 {
            return Ok(Verdict::Unchanged);
        }
        for exception in EXCEPTIONS {
            if self.m.equals_at(WORD, 0, exception)? {
                return Ok(Verdict::Unchanged);
            }
        }
        if vowels == 1 {
            return Ok(Verdict::Stress(1));
        }
        if input.iter().any(|&c| c == YO || c == YO_UPPER) {
            return Ok(Verdict::Yo);
        }
        let phases: [fn(&mut Self) -> Outcome; 6] =
            [Self::dictionary_forms, Self::nouns, Self::verbal_nouns, Self::adjectives, Self::adjective_endings, Self::short_adjectives];
        for phase in phases {
            if let Some(v) = phase(self)? {
                return Ok(v);
            }
        }
        self.verbs()
    }

    fn dictionary_forms(&mut self) -> Outcome {
        for part in [Part::Other, Part::Adverb, Part::Adjective, Part::Noun, Part::Verb] {
            if let Some(e) = self.find(WORD, part)? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
        }
        if self.ends(WORD, cp!("ся"))? || self.ends(WORD, cp!("сь"))? {
            self.m.assign_text(STEM, WORD)?;
            let n = self.m.size(WORD)? - 2;
            self.m.cut(STEM, n)?;
            for part in [Part::Adverb, Part::Adjective, Part::Verb] {
                if let Some(e) = self.find(STEM, part)? {
                    return Ok(Some(Verdict::Stress(e.vowel())));
                }
            }
        }
        if let Some(e) = self.find(WORD, Part::Numeral)? {
            return Ok(Some(Verdict::Stress(e.vowel())));
        }
        Ok(None)
    }

    fn noun_entry(&mut self, stem: Text) -> Outcome {
        let Some(e) = self.find(stem, Part::Noun)? else { return Ok(None) };
        if !e.has_paradigm() {
            return Ok(Some(Verdict::Stress(e.vowel() + e.shift())));
        }
        let (word, stem) = (self.m.str(WORD)?, self.m.str(stem)?);
        Ok(self.paradigms.noun.matches(&word, &stem, e.paradigm)?.map(|shift| Verdict::Stress(e.vowel() + shift)))
    }

    fn nouns(&mut self) -> Outcome {
        let mut ending = 0;
        while ending < NOUN_ENDINGS.len() && !self.ends(WORD, NOUN_ENDINGS[ending])? {
            ending += 1;
        }
        if ending == NOUN_ENDINGS.len() {
            return Ok(None);
        }
        let i = ending;
        let n = self.m.size(WORD)? - size_of(NOUN_ENDINGS[ending]);
        self.m.assign_prefix(STEM, WORD, n)?;
        let direct = i < 6 || (i == 29 && self.back(STEM, 1)? != R) || i == 27 || i == 25 || (i == 19 && self.back(STEM, 1)? != O);
        if direct && let Some(v) = self.noun_entry(STEM)? {
            return Ok(Some(v));
        }
        if self.back(STEM, 1)? == TS && i != 9 && i != 14 {
            self.m.drop_back(STEM, 1)?;
            self.m.append(STEM, cp!("ец"))?;
        } else {
            match i {
                1..=5 | 23 => self.m.append(STEM, cp!("о"))?,
                6 => self.m.append(STEM, cp!("и"))?,
                7 | 8 => self.m.append(STEM, cp!("ка"))?,
                9 | 14 => self.m.append(STEM, cp!("ия"))?,
                10 | 15 | 25 | 26 => self.m.append(STEM, cp!("я"))?,
                11 => self.m.append(STEM, cp!("ло"))?,
                12 | 13 | 19 => self.m.append(STEM, cp!("а"))?,
                16 => self.m.append(STEM, cp!("ок"))?,
                17 => self.m.append(STEM, cp!("ие"))?,
                18 => {
                    self.m.drop_back(STEM, 1)?;
                    self.m.append(STEM, cp!("ь"))?;
                }
                20 => self.m.append(STEM, cp!("ень"))?,
                21 => self.m.append(STEM, cp!("ня"))?,
                22 => self.m.append(STEM, cp!("но"))?,
                24 => {
                    let last = self.back(STEM, 1)?;
                    if last == SOFT || last == I_SHORT {
                        self.m.drop_back(STEM, 1)?;
                    }
                    self.m.append(STEM, cp!("ец"))?;
                }
                27 | 28 => self.m.append(STEM, cp!("е"))?,
                29 => {
                    let last = self.back(STEM, 1)?;
                    if is_vowel(last) {
                        self.m.append(STEM, cp!("й"))?;
                    } else {
                        self.m.append(STEM, if last == R { cp!("я") } else { cp!("а") })?;
                    }
                }
                30 => self.m.append(STEM, cp!("ь"))?,
                _ => {}
            }
        }
        if let Some(v) = self.noun_entry(STEM)? {
            return Ok(Some(v));
        }
        match i {
            1 => self.m.append(STEM, cp!("ова"))?,
            3 => self.m.set_back(STEM, 1, A)?,
            8 => self.m.set_back(STEM, 1, O)?,
            9 | 14 => self.m.set_back(STEM, 1, E)?,
            10 => {
                self.m.drop_back(STEM, 1)?;
                self.m.append(STEM, cp!("ья"))?;
            }
            12 => self.m.drop_back(STEM, 1)?,
            27 => {
                if self.back(STEM, 2)? != D {
                    self.m.set_back(STEM, 1, SOFT)?;
                }
            }
            29 => self.m.set_back(STEM, 1, SOFT)?,
            30 => self.m.set_back(STEM, 1, I_SHORT)?,
            _ => {}
        }
        self.noun_entry(STEM)
    }

    fn verbal_nouns(&mut self) -> Outcome {
        self.m.assign_text(STEM, WORD)?;
        for ending in VERBAL_NOUN_ENDINGS {
            let at = self.m.size(STEM)? - size_of(ending);
            if !self.ends(STEM, ending)? || !is_vowel(self.m.get(STEM, at - 1)?) {
                continue;
            }
            self.m.cut(STEM, at)?;
            self.m.append(STEM, cp!("ть"))?;
            if let Some(e) = self.find(STEM, Part::Verb)? {
                return self.capped(e, WORD);
            }
            if self.back(STEM, 3)? == E {
                self.m.set_back(STEM, 3, YA)?;
                if let Some(e) = self.find(STEM, Part::Verb)? {
                    return self.capped(e, WORD);
                }
            }
            if self.back(STEM, 3)? == YA {
                self.m.set_back(STEM, 3, A)?;
            }
            if let Some(e) = self.find(STEM, Part::Verb)? {
                return self.capped(e, WORD);
            }
            return Ok(None);
        }
        Ok(None)
    }

    fn adjectives(&mut self) -> Outcome {
        if self.ends(WORD, cp!("лен"))? {
            self.m.assign_text(STEM, WORD)?;
            self.m.drop_back(STEM, 2)?;
            self.m.append(STEM, cp!("ьный"))?;
            if let Some(e) = self.find(STEM, Part::Adjective)? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
        }
        if !is_vowel(self.back(WORD, 1)?) {
            self.m.assign_text(BASE, WORD)?;
            if self.ends(BASE, cp!("ок"))? {
                self.m.drop_back(BASE, 2)?;
                self.m.append(BASE, cp!("к"))?;
            }
            for ending in FULL_ADJECTIVE_ENDINGS {
                self.m.assign_text(STEM, BASE)?;
                self.m.append(STEM, ending)?;
                if let Some(e) = self.find(STEM, Part::Adjective)? {
                    return self.capped(e, WORD);
                }
            }
        }
        if self.back(WORD, 1)? == I || self.back(WORD, 1)? == Y {
            self.m.assign_text(STEM, WORD)?;
            self.m.append(STEM, cp!("й"))?;
            if let Some(e) = self.find(STEM, Part::Adjective)? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
        }
        self.m.assign_text(BASE, WORD)?;
        for ending in ABSTRACT_ENDINGS {
            if !self.ends(WORD, ending)? {
                continue;
            }
            let at = self.m.size(WORD)? - size_of(ending);
            self.m.put(BASE, at, cp!("ый"))?;
            if let Some(e) = self.find(BASE, Part::Adjective)? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
            break;
        }
        Ok(None)
    }

    fn adjective_endings(&mut self) -> Outcome {
        let length = self.m.size(WORD)?;
        let reflexive = self.ends(WORD, cp!("ся"))?;
        if reflexive {
            self.m.assign_prefix(BASE, WORD, length - 2)?;
        }
        if self.ends(BASE, cp!("нем"))? {
            self.m.drop_back(BASE, 2)?;
            self.m.append(BASE, cp!("уть"))?;
            if let Some(e) = self.find(BASE, Part::Verb)? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
        }
        if reflexive {
            self.m.assign_prefix(BASE, WORD, length - 2)?;
        } else {
            self.m.assign_text(BASE, WORD)?;
        }
        for ending in INFLECTED_ADJECTIVE_ENDINGS {
            let mut at = self.m.size(BASE)? - size_of(ending);
            if !self.ends(BASE, ending)? {
                continue;
            }
            let mut tries = FULL_ADJECTIVE_ENDINGS.len() - 1;
            if self.m.get(BASE, at - 1)? == SOFT {
                tries = 1;
                at -= 1;
            }
            for full in &FULL_ADJECTIVE_ENDINGS[..tries] {
                self.m.assign_prefix(STEM, BASE, at)?;
                self.m.append(STEM, full)?;
                if let Some(e) = self.find(STEM, Part::Adjective)? {
                    return Ok(Some(Verdict::Stress(e.vowel())));
                }
                if self.back(STEM, 3)? == N {
                    self.m.drop_back(STEM, 2)?;
                    if let Some(e) = self.find(STEM, Part::Adjective)? {
                        return Ok(Some(Verdict::Stress(e.vowel())));
                    }
                }
                if reflexive {
                    self.m.append(STEM, cp!("ся"))?;
                }
                if let Some(e) = self.find(STEM, Part::Adjective)? {
                    return Ok(Some(Verdict::Stress(e.vowel())));
                }
            }
        }
        Ok(None)
    }

    fn short_adjectives(&mut self) -> Outcome {
        let length = self.m.size(WORD)?;
        for (j, ending) in SHORT_ADJECTIVE_ENDINGS.iter().enumerate() {
            if !self.ends(WORD, ending)? {
                continue;
            }
            let mut cut = 0;
            if j == SHORT_ADJECTIVE_ENDINGS.len() - 1 {
                self.m.assign_text(STEM, WORD)?;
            } else {
                let before = self.m.get(WORD, length - 3)?;
                cut = if before == N { 2 } else { 1 };
                self.m.assign_prefix(STEM, WORD, length - cut)?;
                if j < 3 && before == E {
                    cut = 2;
                }
                if before == S {
                    self.m.assign_prefix(STEM, WORD, length - 2)?;
                }
                if before == O && j == 3 {
                    self.m.assign_text(STEM, WORD)?;
                    self.m.cut(STEM, length - 2)?;
                    self.m.append(STEM, cp!("й"))?;
                }
            }
            self.m.append(STEM, cp!("ный"))?;
            if let Some(e) = self.find(STEM, Part::Adjective)? {
                let mut k = e.vowel();
                if k == self.m.vowels(STEM)? - 1 && cut == 2 {
                    k += 1;
                }
                if self.m.vowels(WORD)? < k {
                    k -= 1;
                }
                return Ok(Some(Verdict::Stress(k)));
            }
            self.m.cut(STEM, length - 1 - cut)?;
            self.m.append(STEM, cp!("ный"))?;
            if let Some(e) = self.find(STEM, Part::Adjective)? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
        }
        Ok(None)
    }

    fn verbs(&mut self) -> Checked<Verdict> {
        let phases: [fn(&mut Self) -> Outcome; 4] = [Self::normalize_verb, Self::restore_infinitive, Self::strip_imperative, Self::adjust_stem];
        for phase in phases {
            if let Some(v) = phase(self)? {
                return Ok(v);
            }
        }
        self.personal_endings()?;
        if !self.first_person && !self.second_person {
            if let Some(v) = self.past_tense()? {
                return Ok(v);
            }
            if !self.rebuilt
                && let Some(v) = self.imperative()?
            {
                return Ok(v);
            }
        }
        if self.rebuilt
            && let Some(v) = self.infinitive()?
        {
            return Ok(v);
        }
        if (self.first_person || self.second_person)
            && let Some(v) = self.verb_rules()?
        {
            return Ok(v);
        }
        self.fallback_rules()
    }

    fn rebuild(&mut self, changed: &mut bool, drop: i32, suffix: &[u8]) -> Checked<()> {
        if drop != 0 {
            self.m.drop_back(STEM, drop)?;
        }
        self.m.append(STEM, suffix)?;
        *changed = true;
        self.rebuilt = true;
        Ok(())
    }

    fn normalize_verb(&mut self) -> Outcome {
        self.m.assign_text(STEM, WORD)?;
        let mut changed = false;
        if self.ends(STEM, cp!("весь"))? {
            self.rebuild(&mut changed, 1, cp!("ить"))?;
        }
        if self.ends(STEM, cp!("ся"))? || self.ends(STEM, cp!("сь"))? {
            self.reflexive = true;
            self.m.drop_back(STEM, 2)?;
        }
        if self.ends(STEM, cp!("пиши"))? {
            self.rebuild(&mut changed, 2, cp!("сать"))?;
        }
        if self.ends(STEM, cp!("смотри"))? {
            self.rebuild(&mut changed, 1, cp!("еть"))?;
        }
        if self.ends(STEM, cp!("дейте"))? {
            self.imperative = true;
            self.m.drop_back(STEM, 3)?;
            self.m.append(STEM, cp!("ит"))?;
        }
        if self.ends(STEM, cp!("рг"))? {
            self.rebuild(&mut changed, 0, cp!("нуть"))?;
        }
        if self.ends(STEM, cp!("ест"))? {
            self.rebuild(&mut changed, 0, cp!("ь"))?;
        }
        if self.ends(STEM, cp!("весь"))? {
            self.rebuild(&mut changed, 1, cp!("ить"))?;
        }
        if self.ends(STEM, cp!("ой"))? {
            self.rebuild(&mut changed, 2, cp!("ыть"))?;
        }
        if self.ends(STEM, cp!("дадим"))? {
            self.rebuild(&mut changed, 3, cp!("вать"))?;
        }
        if self.ends(STEM, cp!("дадут"))? {
            self.rebuild(&mut changed, 3, cp!("вать"))?;
        }
        if self.ends(STEM, cp!("шь"))? && self.back(STEM, 3)? != E && self.back(STEM, 3)? != I {
            if self.back(STEM, 3)? == U {
                self.rebuild(&mut changed, 1, cp!("ить"))?;
            } else {
                self.m.set_back(STEM, 2, T)?;
                changed = true;
                self.rebuilt = true;
            }
        }
        if changed && let Some(e) = self.find(STEM, Part::Verb)? {
            return self.capped(e, WORD);
        }
        Ok(None)
    }

    fn attempt(&mut self, t: Text, drop: i32, suffix: &[u8]) -> Outcome {
        if drop != 0 {
            self.m.drop_back(t, drop)?;
        }
        self.m.append(t, suffix)?;
        match self.find(t, Part::Verb)? {
            Some(e) => self.capped(e, WORD),
            None => Ok(None),
        }
    }

    fn restore_infinitive(&mut self) -> Outcome {
        if !self.imperative {
            self.m.assign_text(STEM, WORD)?;
            if self.ends(WORD, cp!("ся"))? || self.ends(WORD, cp!("сь"))? {
                self.reflexive = true;
                let n = self.m.size(WORD)? - 2;
                self.m.cut(STEM, n)?;
                if self.m.vowels(STEM)? == 1 {
                    return Ok(Some(Verdict::Stress(1)));
                }
            }
        }
        if self.ends(STEM, cp!("коли"))?
            && let Some(v) = self.attempt(STEM, 1, cp!("оть"))?
        {
            return Ok(Some(v));
        }
        if self.ends(STEM, cp!("моли"))?
            && let Some(v) = self.attempt(STEM, 0, cp!("ть"))?
        {
            return Ok(Some(v));
        }
        if self.ends(STEM, cp!("даст"))?
            && let Some(v) = self.attempt(STEM, 2, cp!("ть"))?
        {
            return Ok(Some(v));
        }
        if self.ends(STEM, cp!("рос"))?
            && let Some(v) = self.attempt(STEM, 2, cp!("асти"))?
        {
            return Ok(Some(v));
        }
        if self.ends(STEM, cp!("ей"))? {
            if let Some(v) = self.attempt(STEM, 2, cp!("ить"))? {
                return Ok(Some(v));
            }
            self.imperative = true;
            self.m.drop_back(STEM, 3)?;
            self.m.append(STEM, cp!("еит"))?;
        }
        if self.back(STEM, 1)? == V || self.back(STEM, 1)? == I_SHORT {
            self.m.drop_back(STEM, 1)?;
            if self.back(STEM, 1)? == U {
                self.m.drop_back(STEM, 1)?;
                self.m.append(STEM, cp!("ова"))?;
            }
            if self.back(STEM, 1)? == O {
                self.m.append(STEM, cp!("и"))?;
            }
            if let Some(v) = self.attempt(STEM, 0, cp!("ть"))? {
                return Ok(Some(v));
            }
        }
        if self.back(STEM, 1)? == I {
            if self.back(STEM, 2)? == G {
                self.imperative = true;
                self.m.drop_back(STEM, 2)?;
                self.m.append(STEM, cp!("жит"))?;
            } else if let Some(e) = self.find_form(cp!("ть"))? {
                return self.capped(e, WORD);
            }
        }
        Ok(None)
    }

    fn take(&mut self, n: i32, suffix: &[u8]) -> Checked<()> {
        self.m.assign_prefix(STEM, WORD, n)?;
        if !suffix.is_empty() {
            self.m.append(STEM, suffix)?;
        }
        Ok(())
    }

    fn soft_imperative(&mut self, at: i32) -> Outcome {
        if self.m.starts_with(WORD, cp!("вы"))? {
            return Ok(Some(Verdict::Stress(1)));
        }
        if self.m.get(WORD, at)? == E {
            self.rebuilt = true;
            self.take(at, cp!("ить"))?;
        } else {
            self.imperative = true;
            self.take(at + 1, cp!("ит"))?;
        }
        Ok(None)
    }

    fn strip_imperative(&mut self) -> Outcome {
        if self.imperative {
            return Ok(None);
        }
        let length = self.m.size(WORD)?;
        if self.ends(WORD, cp!("тесь"))? {
            self.reflexive = true;
            let c = self.m.get(WORD, length - 5)?;
            if c == I {
                self.imperative = true;
                self.take(length - 2, b"")?;
                if self.m.get(WORD, length - 6)? == G {
                    self.m.set(STEM, length - 6, ZH)?;
                }
            } else if c == E {
                self.take(length - 2, b"")?;
            } else if c == I_SHORT || c == SOFT {
                return self.soft_imperative(length - 6);
            } else {
                self.take(length - 4, b"")?;
            }
        } else if self.ends(WORD, cp!("ся"))? || self.ends(WORD, cp!("сь"))? {
            self.reflexive = true;
            self.take(length - 2, b"")?;
        } else if self.ends(WORD, cp!("те"))? {
            let c = self.m.get(WORD, length - 3)?;
            if c == I {
                self.imperative = true;
                self.m.assign_text(STEM, WORD)?;
                if self.m.get(WORD, length - 4)? == G {
                    self.m.set(STEM, length - 4, ZH)?;
                }
                if self.m.get(WORD, length - 4)? == K {
                    self.m.set(STEM, length - 4, CH)?;
                }
            } else if c == E {
                self.m.assign_text(STEM, WORD)?;
            } else {
                if self.m.vowels(WORD)? == 2 {
                    return Ok(Some(Verdict::Stress(1)));
                }
                if c != I_SHORT && c != SOFT {
                    self.take(length - 2, b"")?;
                } else {
                    return self.soft_imperative(length - 4);
                }
            }
        }
        Ok(None)
    }

    fn adjust_stem(&mut self) -> Outcome {
        if self.ends(STEM, cp!("гони"))? {
            self.m.drop_back(STEM, 3)?;
            self.m.append(STEM, cp!("нать"))?;
            let prefixed = i32::from(!self.m.starts_with(STEM, cp!("вы"))?);
            if let Some(e) = self.find(STEM, Part::Verb)? {
                return Ok(Some(Verdict::Stress(e.vowel() + prefixed)));
            }
        }
        if self.ends(STEM, cp!("стань"))? {
            self.rebuilt = true;
            self.m.drop_back(STEM, 2)?;
            self.m.append(STEM, cp!("ть"))?;
        }
        if self.back(STEM, 1)? == I && self.back(STEM, 2)? != L {
            self.imperative = true;
            self.m.append(STEM, cp!("шь"))?;
        }
        if self.back(STEM, 1)? == SOFT && self.back(STEM, 2)? != SH && self.back(STEM, 2)? != T {
            self.imperative = true;
            self.m.drop_back(STEM, 1)?;
            self.m.append(STEM, cp!("ишь"))?;
        }
        if self.ends(STEM, cp!("пер"))? {
            self.m.drop_back(STEM, 3)?;
            self.m.append(STEM, cp!("пру"))?;
        }
        if self.ends(STEM, cp!("дам"))? {
            self.rebuilt = true;
            self.m.drop_back(STEM, 1)?;
            self.m.append(STEM, cp!("ть"))?;
        }
        if self.ends(STEM, cp!("хотят"))? {
            self.rebuilt = true;
            self.m.drop_back(STEM, 2)?;
            self.m.append(STEM, cp!("еть"))?;
        }
        Ok(None)
    }

    fn personal_endings(&mut self) -> Checked<()> {
        for group in &PRESENT_ENDINGS {
            for (i, ending) in group.iter().enumerate() {
                if !self.ends(STEM, ending)? {
                    continue;
                }
                if i == 0 {
                    self.first_person = true;
                    return Ok(());
                }
                if i > 1 {
                    let n = self.m.size(STEM)? - size_of(ending);
                    self.m.cut(STEM, n)?;
                    self.m.append(STEM, group[1])?;
                }
                self.second_person = true;
                return Ok(());
            }
        }
        Ok(())
    }

    fn past_tense(&mut self) -> Outcome {
        for (form, ending) in (0..).zip(PAST_ENDINGS) {
            if !self.ends(STEM, ending)? {
                continue;
            }
            let n = self.m.size(STEM)? - size_of(ending);
            self.m.cut(STEM, n)?;
            return self.past_stem(form);
        }
        Ok(None)
    }

    fn consonant_past_suffix(&self, form: i32) -> Checked<&'static [u8]> {
        let last = self.back(STEM, 1)?;
        if self.ends(STEM, cp!("ик"))? || self.ends(STEM, cp!("як"))? {
            return Ok(cp!("нуть"));
        }
        if last == Z || last == B || (last == P && form != 0) || last == S {
            return Ok(cp!("нуть"));
        }
        if last == K {
            let before = self.back(STEM, 2)?;
            if !is_vowel(before) || before == O || before == E || before == Y {
                return Ok(cp!("нуть"));
            }
        }
        if last == KH {
            return Ok(cp!("нуть"));
        }
        if self.ends(STEM, cp!("ек"))? {
            return Ok(cp!("ать"));
        }
        if form != 0 {
            return Ok(cp!("ти"));
        }
        Ok(if last != V && !self.ends(STEM, cp!("бр"))? { cp!("еть") } else { cp!("ести") })
    }

    fn rebuilt_with(&mut self, suffix: &[u8]) -> Outcome {
        self.m.append(STEM, suffix)?;
        self.rebuilt = true;
        Ok(None)
    }

    fn past_stem(&mut self, form: i32) -> Outcome {
        if !is_vowel(self.back(STEM, 1)?) {
            if self.back(STEM, 1)? == SH && !self.m.matches_at(STEM, self.m.size(STEM)? - 3, cp!("ки"))? {
                self.m.drop_back(STEM, 1)?;
                return self.rebuilt_with(cp!("йти"));
            }
            if self.m.vowels(STEM)? == 2 && self.ends(STEM, cp!("мер"))? {
                return Ok(Some(Verdict::Stress(1)));
            }
            if self.back(STEM, 1)? == CH {
                return self.rebuilt_with(cp!("есть"));
            }
            if self.ends(STEM, cp!("рос"))? {
                self.m.drop_back(STEM, 2)?;
                return self.rebuilt_with(cp!("асти"));
            }
            if self.back(STEM, 1)? == S && form == 0 {
                return self.rebuilt_with(cp!("есть"));
            }
            if self.ends_any(STEM, &[cp!("мог"), cp!("пряг")])? {
                return self.rebuilt_with(cp!("ать"));
            }
            if self.ends(STEM, cp!("стер"))? {
                return Ok(Some(Verdict::Stress(self.m.vowels(STEM)?)));
            }
            if self.back(STEM, 1)? == G {
                self.m.drop_back(STEM, 1)?;
                if form != 1 && form != 2 && is_vowel(self.back(STEM, 1)?) {
                    return self.rebuilt_with(cp!("чь"));
                }
                if self.ends(STEM, cp!("ож"))? {
                    return Ok(Some(Verdict::Stress(self.m.vowels(STEM)? + 1)));
                }
                let suffix = if self.back(STEM, 1)? == ZH { cp!("ечь") } else { cp!("гнуть") };
                return self.rebuilt_with(suffix);
            }
            let suffix = self.consonant_past_suffix(form)?;
            return self.rebuilt_with(suffix);
        }
        let past_suffix = if form == 0 { cp!("есть") } else { cp!("сть") };
        if self.ends_any(STEM, &[cp!("ве"), cp!("бре"), cp!("ме"), cp!("гре")])? {
            return self.rebuilt_with(cp!("сти"));
        }
        if self.ends_any(STEM, &[cp!("па"), cp!("ое"), cp!("ъе")])? {
            return self.rebuilt_with(past_suffix);
        }
        if self.back(STEM, 1)? == O && form == 0 {
            return self.rebuilt_with(past_suffix);
        }
        if self.ends_any(STEM, &[cp!("ие"), cp!("се"), cp!("кра"), cp!("кла"), cp!("пря"), cp!("кля")])? {
            return self.rebuilt_with(past_suffix);
        }
        if form != 1 {
            if self.ends(STEM, cp!("ня"))? {
                let at = self.m.find(STEM, cp!("за"))?;
                if at >= 0 {
                    self.m.cut(STEM, at)?;
                    return Ok(Some(Verdict::Stress(self.m.vowels(STEM)? + 1)));
                }
            }
            if self.ends_any(STEM, &[cp!("приня"), cp!("прибы")])? {
                return Ok(Some(Verdict::Stress(self.m.vowels(STEM)? - 1)));
            }
        }
        if self.ends(STEM, cp!("слоня"))? {
            return Ok(Some(Verdict::Stress(self.m.vowels(STEM)?)));
        }
        if form == 1 && self.ends(STEM, cp!("ня"))? {
            let c = self.back(STEM, 3)?;
            if c != E && c != I && c != V && c != S && c != L {
                self.m.drop_back(STEM, 1)?;
                return self.rebuilt_with(cp!("имать"));
            }
        }
        if form == 1 || form == 2 {
            if self.ends_any(STEM, &[cp!("бра"), cp!("нача"), cp!("приня"), cp!("гна"), cp!("взя"), cp!("сня"), cp!("вра")])?
                || (self.ends(STEM, cp!("жи"))? && self.m.vowels(STEM)? == 1)
                || self.ends_any(STEM, &[cp!("разли"), cp!("рва"), cp!("да")])?
            {
                return Ok(Some(Verdict::Stress(self.m.vowels(STEM)? + 1)));
            }
        } else if self.m.vowels(STEM)? == 1 {
            return Ok(Some(Verdict::Stress(1)));
        }
        self.rebuilt_with(cp!("ть"))
    }

    fn imperative(&mut self) -> Outcome {
        let last = self.back(STEM, 1)?;
        if last == S || last == B || last == P || last == Z {
            if let Some(e) = self.find_form(cp!("ти"))? {
                return Ok(Some(Verdict::Stress(e.vowel() - 1)));
            }
            if let Some(e) = self.find_form(cp!("нуть"))? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
            if let Some(e) = self.find_form(cp!("ть"))? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
        }
        if self.back(STEM, 1)? == K {
            if let Some(e) = self.find_form(cp!("ать"))? {
                return Ok(Some(Verdict::Stress(e.vowel() - 1)));
            }
            if let Some(e) = self.find_form(cp!("нуть"))? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
        }
        if self.back(STEM, 1)? == R {
            if let Some(e) = self.find_form(cp!("еть"))? {
                return self.capped(e, STEM);
            }
            if let Some(e) = self.find_form(cp!("нуть"))? {
                return self.capped(e, STEM);
            }
        }
        if self.back(STEM, 1)? == G || self.back(STEM, 1)? == KH {
            if let Some(e) = self.find_form(cp!("ать"))? {
                return self.capped(e, WORD);
            }
            if let Some(e) = self.find_form(cp!("нуть"))? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
            if self.back(STEM, 1)? == G {
                self.m.assign_text(FORM, STEM)?;
                self.m.drop_back(FORM, 1)?;
                self.m.append(FORM, cp!("чь"))?;
                if let Some(e) = self.find(FORM, Part::Verb)? {
                    return Ok(Some(Verdict::Stress(e.vowel())));
                }
            }
        }
        if self.back(STEM, 1)? == YA {
            self.m.assign_text(FORM, STEM)?;
            self.m.drop_back(FORM, 1)?;
            if self.back(FORM, 1)? == U {
                self.m.drop_back(FORM, 1)?;
                self.m.append(FORM, cp!("ова"))?;
            }
            if self.back(FORM, 1)? == YU {
                self.m.drop_back(FORM, 1)?;
                self.m.append(FORM, cp!("ева"))?;
            }
            if self.ends(FORM, cp!("вед"))? {
                self.m.drop_back(FORM, 3)?;
                self.m.append(FORM, cp!("вести"))?;
            } else {
                self.m.append(FORM, cp!("ть"))?;
            }
            if let Some(e) = self.find(FORM, Part::Verb)? {
                return Ok(Some(Verdict::Stress(e.vowel())));
            }
            for suffix in [cp!("еть"), cp!("ить")] {
                self.m.assign_text(FORM, STEM)?;
                self.m.drop_back(FORM, 1)?;
                self.m.append(FORM, suffix)?;
                if let Some(e) = self.find(FORM, Part::Verb)? {
                    return Ok(Some(Verdict::Stress(e.vowel())));
                }
            }
        }
        if self.reflexive
            && let Some(e) = self.find_reflexive(FORM)?
        {
            return Ok(Some(Verdict::Stress(e.vowel())));
        }
        Ok(None)
    }

    fn infinitive(&mut self) -> Outcome {
        if let Some(e) = self.find(STEM, Part::Verb)? {
            return self.capped(e, WORD);
        }
        if self.ends(STEM, cp!("ть"))? || self.ends(STEM, cp!("чь"))? {
            self.m.assign_text(BASE, STEM)?;
            let length = self.m.size(STEM)?;
            let mut suffix = cp!("ти");
            if self.ends(STEM, cp!("пасть"))? {
                self.m.cut(BASE, length - 3)?;
                suffix = cp!("ть");
            } else if self.ends(STEM, cp!("сесть"))? || self.ends(STEM, cp!("знуть"))? || self.ends(STEM, cp!("снуть"))? {
                self.m.cut(BASE, length - 4)?;
            } else if self.ends(STEM, cp!("чь"))? {
                self.m.cut(BASE, length - 2)?;
                suffix = cp!("гнуть");
            } else if self.ends(STEM, cp!("дать"))? {
                self.m.cut(BASE, length - 2)?;
                suffix = cp!("вать");
            } else {
                self.m.cut(BASE, length - 2)?;
            }
            if let Some(v) = self.attempt(BASE, 0, suffix)? {
                return Ok(Some(v));
            }
            if let Some(v) = self.attempt(BASE, 2, cp!("еть"))? {
                return Ok(Some(v));
            }
            if let Some(v) = self.attempt(BASE, 3, cp!("ть"))? {
                return Ok(Some(v));
            }
        } else if self.ends(STEM, cp!("сти"))? {
            self.m.assign_text(BASE, STEM)?;
            let n = self.m.size(STEM)? - 3;
            self.m.cut(BASE, n)?;
            if let Some(v) = self.attempt(BASE, 0, cp!("ть"))? {
                return Ok(Some(v));
            }
        } else {
            self.m.assign_text(BASE, STEM)?;
            if let Some(v) = self.attempt(BASE, 2, cp!("еть"))? {
                return Ok(Some(v));
            }
        }
        if self.reflexive
            && let Some(e) = self.find_reflexive(STEM)?
        {
            return Ok(Some(Verdict::Stress(e.vowel())));
        }
        Ok(None)
    }

    fn selected(&self, index: usize) -> bool {
        (self.first_person && index == 1) || (self.second_person && index == 2)
    }

    fn verb_form(&mut self, form: &Form, index: usize, first: &[u8], pass: usize, carried: &mut i32) -> Outcome {
        let table: &RuleTable = &self.paradigms.verb;
        if index == 1 && self.imperative {
            *carried = form.shift;
        }
        if !self.selected(index) || !self.ends(STEM, form.ending())? {
            return Ok(None);
        }
        self.derive(FORM, STEM, -form.dashes, first)?;
        if self.m.same(FORM, BASE)? {
            return Ok(None);
        }
        self.m.assign_text(BASE, FORM)?;
        let mut shift = form.shift;
        if let Some(e) = self.find(FORM, Part::Verb)? {
            let mut accepted = true;
            if e.has_paradigm() {
                let mut root = Vec::new();
                for (i, f) in table.rule(e.paradigm)?.iter().enumerate() {
                    self.m.assign(FIELD, &f.letters)?;
                    shift = f.shift;
                    if i == 0 {
                        root = self.m.str(FORM)?;
                        if let Ok(cut) = usize::try_from(size_of(&root) - size_of(&f.letters) - f.dashes) {
                            root.truncate(cut);
                        }
                    }
                    if pass == 1 && self.imperative {
                        *carried = f.shift;
                    }
                    if self.selected(i) {
                        let mut candidate = root.clone();
                        candidate.extend_from_slice(f.ending());
                        accepted = candidate == self.m.str(STEM)?;
                        break;
                    }
                }
            }
            if accepted {
                return Ok(Some(Verdict::Stress(e.vowel() + if self.imperative { *carried } else { shift })));
            }
        }
        if self.reflexive
            && let Some(e) = self.find_reflexive(FORM)?
        {
            return Ok(Some(Verdict::Stress(e.vowel() + shift)));
        }
        Ok(None)
    }

    fn verb_rules(&mut self) -> Outcome {
        if self.ends(STEM, cp!("бегешь"))? {
            self.m.drop_back(STEM, 4)?;
            self.m.append(STEM, cp!("жишь"))?;
        }
        if self.ends(STEM, cp!("гешь"))? {
            self.m.set_back(STEM, 4, ZH)?;
        }
        if self.ends(STEM, cp!("екешь"))? {
            self.m.set_back(STEM, 4, CH)?;
        }
        self.m.clear(BASE)?;
        let mut carried = 0;
        let passes = if self.imperative { 2 } else { 1 };
        let table: &RuleTable = &self.paradigms.verb;
        for pass in 0..passes {
            if self.second_person && pass == 1 && self.back(STEM, 3)? == I {
                self.m.set_back(STEM, 3, E)?;
            }
            for (form, index, first) in table.walk() {
                self.m.assign(FIELD, &form.letters)?;
                if let Some(v) = self.verb_form(form, index, first, pass, &mut carried)? {
                    return Ok(Some(v));
                }
            }
        }
        Ok(None)
    }

    fn noun_form(&mut self, form: &Form, index: usize, first: &[u8]) -> Outcome {
        if index == 0 || !self.ends(STEM, form.ending())? {
            return Ok(None);
        }
        self.derive(FORM, STEM, -form.dashes, first)?;
        if self.m.same(FORM, BASE)? {
            return Ok(None);
        }
        self.m.assign_text(BASE, FORM)?;
        let Some(e) = self.find(FORM, Part::Noun)? else { return Ok(None) };
        if !e.has_paradigm() {
            return Ok(Some(Verdict::Stress(form.shift + e.vowel() + e.shift())));
        }
        let (word, stem) = (self.m.str(WORD)?, self.m.str(FORM)?);
        Ok(self.paradigms.noun.matches(&word, &stem, e.paradigm)?.map(|shift| Verdict::Stress(e.vowel() + shift)))
    }

    fn word_pass(&mut self, table: &RuleTable, part: Part, dash_sign: i32) -> Outcome {
        self.m.clear(BASE)?;
        for (form, _, first) in table.walk() {
            self.m.assign(FIELD, &form.letters)?;
            if !self.ends(WORD, form.ending())? {
                continue;
            }
            self.derive(STEM, WORD, dash_sign * form.dashes, first)?;
            if self.m.same(STEM, BASE)? {
                continue;
            }
            self.m.assign_text(BASE, STEM)?;
            if let Some(e) = self.find(STEM, part)? {
                return Ok(Some(Verdict::Stress(e.vowel() + form.shift)));
            }
        }
        Ok(None)
    }

    fn fallback_rules(&mut self) -> Checked<Verdict> {
        self.m.assign_text(STEM, WORD)?;
        self.m.clear(BASE)?;
        let paradigms = self.paradigms;
        for (form, index, first) in paradigms.noun.walk() {
            self.m.assign(FIELD, &form.letters)?;
            if let Some(v) = self.noun_form(form, index, first)? {
                return Ok(v);
            }
        }
        if let Some(v) = self.word_pass(&paradigms.adjective, Part::Adjective, -1)? {
            return Ok(v);
        }
        if let Some(v) = self.word_pass(&paradigms.numeral, Part::Numeral, 1)? {
            return Ok(v);
        }
        Ok(Verdict::Unknown)
    }
}
