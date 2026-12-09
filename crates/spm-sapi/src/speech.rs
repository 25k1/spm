#![forbid(unsafe_code)]

use std::ops::Range;

use spm::{Item, Pace, Settings, Utterance, Voice};

const SENTENCE_ENDS: [char; 4] = ['.', '!', '?', '…'];
const RATE_LIMIT: i32 = 10;
const NEUTRAL_TUNE: i32 = 50;
const TUNE_STEP: i32 = 5;
const TOP_TUNE: i32 = 100;
const FULL_VOLUME: u32 = 100;
const FASTEST_FACTOR: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Speak,
    Spell,
    Silence(u32),
    Bookmark,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fragment {
    pub action: Action,
    pub text: String,
    pub offset: u32,
    pub rate: i32,
    pub volume: u32,
    pub pitch: i32,
}

impl Fragment {
    #[must_use]
    pub fn speak(text: &str) -> Self {
        Self { action: Action::Speak, text: text.to_owned(), offset: 0, rate: 0, volume: FULL_VOLUME, pitch: 0 }
    }

    fn spoken(&self) -> bool {
        matches!(self.action, Action::Speak | Action::Spell)
    }

    #[must_use]
    pub fn units(&self, bytes: Range<usize>) -> (u32, u32) {
        let count = |s: &str| u32::try_from(s.encode_utf16().count()).unwrap_or(u32::MAX);
        let start = self.text.get(..bytes.start).map_or(0, count);
        let length = self.text.get(bytes).map_or(0, count);
        (self.offset + start, length)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Position {
    pub fragment: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub start: Position,
    pub end: usize,
}

#[must_use]
pub fn sentences(fragments: &[Fragment]) -> Vec<Sentence> {
    let mut found = Vec::new();
    for (fragment, f) in fragments.iter().enumerate().filter(|(_, f)| f.spoken()) {
        let mut start = None;
        let mut ended = true;
        for (i, c) in f.text.char_indices() {
            if c.is_alphanumeric() {
                if ended {
                    if let Some(s) = start.take() {
                        found.push(Sentence { start: Position { fragment, offset: s }, end: i });
                    }
                    start = Some(i);
                    ended = false;
                }
            } else if SENTENCE_ENDS.contains(&c) {
                ended = true;
            }
        }
        if let Some(s) = start {
            found.push(Sentence { start: Position { fragment, offset: s }, end: f.text.len() });
        }
    }
    for sentence in &mut found {
        let text = &fragments[sentence.start.fragment].text[sentence.start.offset..sentence.end];
        sentence.end = sentence.start.offset + text.trim_end().len();
    }
    found
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Prosody {
    pub site_rate: i32,
    pub preset_timbre: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    pub fragment: usize,
    pub start: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub utterance: Utterance,
    pub sources: Vec<Option<Source>>,
    pub bookmarks: Vec<String>,
}

impl Plan {
    fn add(&mut self, item: Item, source: Option<Source>) {
        self.utterance.add(item);
        self.sources.push(source);
    }

    fn change(&mut self, setting: &str, now: Option<i32>, before: Option<i32>) {
        if now != before {
            self.add(Item::Change { setting: setting.to_owned(), value: now }, None);
        }
    }
}

#[must_use]
pub fn factor(rate: i32) -> f64 {
    FASTEST_FACTOR.powf(f64::from(rate.clamp(-RATE_LIMIT, RATE_LIMIT)) / f64::from(RATE_LIMIT))
}

fn tune(base: Option<i32>, pitch: i32) -> Option<i32> {
    if pitch == 0 {
        return base;
    }
    Some((base.unwrap_or(NEUTRAL_TUNE) + pitch.clamp(-RATE_LIMIT, RATE_LIMIT) * TUNE_STEP).clamp(0, TOP_TUNE))
}

fn dictor_timbre(base: Option<i32>, preset: i32, pitch: i32) -> Option<i32> {
    let steps = (pitch / 2).clamp(0, 9);
    if steps == 0 { base } else { Some((base.unwrap_or(preset) + steps).min(9)) }
}

fn volume(base: i32, volume: u32) -> i32 {
    base * i32::try_from(volume.min(FULL_VOLUME)).unwrap_or(0) / 100
}

#[must_use]
pub fn plan(fragments: &[Fragment], from: Position, base: &Settings, prosody: Prosody, pace: &dyn Fn(&Settings, f64) -> Pace) -> Plan {
    let mut plan = Plan::default();
    let mut current = (base.rate, base.tempo, base.tune, base.timbre, base.volume);
    for (index, f) in fragments.iter().enumerate().skip(from.fragment) {
        let start = if index == from.fragment { from.offset.min(f.text.len()) } else { 0 };
        let text = f.text.get(start..).unwrap_or_default();
        if f.spoken() || matches!(f.action, Action::Silence(_)) {
            let Pace { rate, tempo } = pace(base, factor(prosody.site_rate + f.rate));
            let (tune, timbre) = if base.voice == Voice::Dictor {
                (base.tune, dictor_timbre(base.timbre, prosody.preset_timbre, f.pitch))
            } else {
                (tune(base.tune, f.pitch), base.timbre)
            };
            let wanted = (rate, tempo, tune, timbre, volume(base.volume, f.volume));
            plan.change("rate", wanted.0, current.0);
            plan.change("tempo", Some(wanted.1), Some(current.1));
            plan.change("tune", wanted.2, current.2);
            plan.change("timbre", wanted.3, current.3);
            plan.change("volume", Some(wanted.4), Some(current.4));
            current = wanted;
        }
        let source = Some(Source { fragment: index, start });
        match f.action {
            Action::Speak if !text.trim().is_empty() => plan.add(Item::Text(text.to_owned()), source),
            Action::Spell if !text.trim().is_empty() => plan.add(Item::Spell(text.to_owned()), source),
            Action::Silence(ms) => plan.add(Item::Break(i32::try_from(ms).unwrap_or(i32::MAX).min(Utterance::LONGEST_BREAK)), None),
            Action::Bookmark if index > from.fragment || from.offset == 0 => {
                plan.add(Item::Mark(plan.bookmarks.len().to_string()), None);
                plan.bookmarks.push(f.text.clone());
            }
            _ => {}
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use spm::{Item, Pace, Settings, Utterance, Voice};

    use super::{Action, Fragment, Position, Prosody, factor, plan, sentences};

    fn same(settings: &Settings, factor: f64) -> Pace {
        if (factor - 1.0).abs() < 1e-9 { Pace { rate: settings.rate, tempo: settings.tempo } } else { Pace { rate: Some(70), tempo: 120 } }
    }

    fn fragment(action: Action, text: &str, offset: u32) -> Fragment {
        Fragment { action, offset, ..Fragment::speak(text) }
    }

    #[test]
    fn plain_text_becomes_1_text_item_with_nothing_changed() {
        let p = plan(&[Fragment::speak("Привет, мир.")], Position::default(), &Settings::default(), Prosody::default(), &same);
        assert_eq!(p.utterance, Utterance::from_text("Привет, мир."));
        assert_eq!(p.sources.len(), 1);
    }

    #[test]
    fn fragments_become_items_with_their_prosody_bookmarks_and_silences() {
        let fragments = [
            fragment(Action::Speak, "Раз", 0),
            fragment(Action::Bookmark, "7", 4),
            Fragment { rate: 5, pitch: 2, volume: 50, ..fragment(Action::Speak, "два", 10) },
            fragment(Action::Silence(300), "", 14),
            fragment(Action::Spell, "NVDA", 14),
            fragment(Action::Other, "x", 20),
        ];
        let p = plan(&fragments, Position::default(), &Settings::default(), Prosody::default(), &same);
        let change = |setting: &str, value: Option<i32>| Item::Change { setting: setting.to_owned(), value };
        let expected = vec![
            Item::Text("Раз".to_owned()),
            Item::Mark("0".to_owned()),
            change("rate", Some(70)),
            change("tempo", Some(120)),
            change("tune", Some(60)),
            change("volume", Some(50)),
            Item::Text("два".to_owned()),
            change("rate", None),
            change("tempo", Some(100)),
            change("tune", None),
            change("volume", Some(100)),
            Item::Break(300),
            Item::Spell("NVDA".to_owned()),
        ];
        assert_eq!(p.utterance.items(), expected);
        assert_eq!(p.bookmarks, ["7"]);
        assert!(p.utterance.check(&Settings::default()).is_ok());
        let base = Settings { tune: Some(70), volume: 80, ..Settings::default() };
        let p = plan(&fragments[2..3], Position::default(), &base, Prosody::default(), &same);
        assert_eq!(p.utterance.items()[2..4], [change("tune", Some(80)), change("volume", Some(40))]);
    }

    #[test]
    fn dictor_pitch_uses_timbre_steps_and_restores_the_original_setting() {
        let fragments = [-10, 0, 1, 2, 3, 10, 0].map(|pitch| Fragment { pitch, ..Fragment::speak("Раз.") });
        let prosody = Prosody { preset_timbre: 1, ..Prosody::default() };
        for (timbre, expected) in [(None, [Some(2), Some(6), None]), (Some(7), [Some(8), Some(9), Some(7)])] {
            let base = Settings { voice: Voice::Dictor, tune: Some(60), timbre, ..Settings::default() };
            let p = plan(&fragments, Position::default(), &base, prosody, &same);
            let changes: Vec<_> = p.utterance.items().iter().filter(|item| matches!(item, Item::Change { .. })).cloned().collect();
            assert_eq!(changes, expected.map(|value| Item::Change { setting: "timbre".to_owned(), value }));
        }
    }

    #[test]
    fn sentences_are_found_and_a_plan_can_start_at_one() {
        let fragments = [Fragment::speak("Раз два. Три! "), fragment(Action::Bookmark, "b", 15), fragment(Action::Speak, "… четыре? пять", 16)];
        let found = sentences(&fragments);
        let texts: Vec<&str> = found.iter().map(|s| &fragments[s.start.fragment].text[s.start.offset..s.end]).collect();
        assert_eq!(texts, ["Раз два.", "Три!", "четыре?", "пять"]);
        let p = plan(&fragments, found[1].start, &Settings::default(), Prosody::default(), &same);
        assert_eq!(p.utterance.items(), [Item::Text("Три! ".to_owned()), Item::Mark("0".to_owned()), Item::Text("… четыре? пять".to_owned())]);
        assert_eq!(p.sources[0].unwrap().start, found[1].start.offset);
        let p = plan(&fragments, found[2].start, &Settings::default(), Prosody::default(), &same);
        assert_eq!(p.utterance.items(), [Item::Text("четыре? пять".to_owned())]);
    }

    #[test]
    fn positions_are_counted_in_utf16_units_from_the_fragment_offset() {
        let f = fragment(Action::Speak, "a 😀 мир", 10);
        let start = f.text.find('м').unwrap();
        assert_eq!(f.units(start..f.text.len()), (10 + 5, 3));
        assert!((factor(10) - 3.0).abs() < 1e-9 && (factor(-10) - 1.0 / 3.0).abs() < 1e-9 && (factor(25) - 3.0).abs() < 1e-9);
    }
}
