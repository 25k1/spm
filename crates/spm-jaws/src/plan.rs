#![forbid(unsafe_code)]

use spm::{Item, Settings, Utterance, Voice};

use crate::config::Config;
#[cfg(test)]
use crate::config::JawsOptions;
use crate::markup::{Command, Piece};

pub const LANGUAGE: &str = "0x419";
pub const LCID: u32 = 0x419;
pub const PRODUCT: &str = "Speaking Mouse";
pub const LOWEST: u32 = 0;
pub const HIGHEST: u32 = 100;
pub const STEP: u32 = 5;
pub const DEFAULT_RATE: u32 = 50;
pub const DEFAULT_PITCH: u32 = 50;
pub const DEFAULT_VOLUME: u32 = 100;
const NORMAL_TEMPO: i32 = 100;
const BOOSTED_TEMPO_SPAN: i32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prosody {
    pub voice: Voice,
    pub rate: Option<u32>,
    pub pitch: Option<u32>,
    pub volume: Option<u32>,
}

impl Default for Prosody {
    fn default() -> Self {
        Self { voice: Settings::default().voice, rate: None, pitch: None, volume: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub utterance: Utterance,
    pub settings: Settings,
}

#[must_use]
pub fn voice_id(voice: Voice) -> String {
    format!("0x{LCID:X}|{PRODUCT}|{}", voice.info().name)
}

#[must_use]
pub fn find_voice(name: &str) -> Option<Voice> {
    Voice::find(name.rsplit('|').next().unwrap_or(name))
}

fn level(value: u32) -> Option<i32> {
    (LOWEST..=HIGHEST).contains(&value).then(|| i32::try_from(value).ok()).flatten()
}

fn boosted(rate: i32) -> i32 {
    NORMAL_TEMPO + rate * BOOSTED_TEMPO_SPAN / i32::try_from(HIGHEST).unwrap_or(1)
}

fn apply(settings: &mut Settings, prosody: &Prosody, rate_boost: bool) {
    settings.voice = prosody.voice;
    settings.rate = prosody.rate.and_then(level);
    if rate_boost && let Some(rate) = settings.rate {
        settings.tempo = boosted(rate);
    }
    settings.tune = prosody.pitch.and_then(level);
    if let Some(volume) = prosody.volume.and_then(level) {
        settings.volume = volume;
    }
}

struct Builder<'a> {
    prosody: &'a mut Prosody,
    rate_boost: bool,
    settings: Settings,
    utterance: Utterance,
    spoken: bool,
}

impl Builder<'_> {
    fn content(&mut self, item: Item) {
        if !self.spoken {
            apply(&mut self.settings, self.prosody, self.rate_boost);
            self.spoken = true;
        }
        self.utterance.add(item);
    }

    fn change(&mut self, setting: &str, value: u32, store: impl FnOnce(&mut Prosody)) {
        let Some(level) = level(value) else {
            log::warn!("{setting} {value} is out of range {LOWEST}..{HIGHEST}");
            return;
        };
        store(self.prosody);
        if self.spoken {
            self.utterance.set(setting, level);
            if self.rate_boost && setting == "rate" {
                self.utterance.set("tempo", boosted(level));
            }
        }
    }

    fn command(&mut self, command: &Command) {
        match command {
            Command::Index(index) => self.content(Item::Mark(index.to_string())),
            Command::Silence(milliseconds) => match i32::try_from(*milliseconds).ok().filter(|m| *m <= Utterance::LONGEST_BREAK) {
                Some(milliseconds) => self.content(Item::Break(milliseconds)),
                None => log::warn!("a silence of {milliseconds} ms is longer than {} ms", Utterance::LONGEST_BREAK),
            },
            Command::Voice(name) => match find_voice(name) {
                Some(voice) => {
                    self.prosody.voice = voice;
                    if self.spoken {
                        self.utterance.add(Item::Change { setting: "voice".into(), value: i32::try_from(voice.index()).ok() });
                    }
                }
                None => log::warn!("unknown voice {name:?}"),
            },
            Command::Rate(rate) => self.change("rate", *rate, |p| p.rate = Some(*rate)),
            Command::Pitch(pitch) => self.change("tune", *pitch, |p| p.pitch = Some(*pitch)),
            Command::Volume(volume) => self.change("volume", *volume, |p| p.volume = Some(*volume)),
            Command::Language(_) | Command::Force => {}
        }
    }
}

fn single_character(utterance: &Utterance) -> Option<String> {
    let mut texts = utterance.items().iter().filter_map(|item| if let Item::Text(text) = item { Some(text.trim()) } else { None }).filter(|t| !t.is_empty());
    let only = texts.next()?;
    (texts.next().is_none() && only.chars().count() == 1).then(|| only.to_owned())
}

fn spelled(utterance: &Utterance, character: &str) -> Utterance {
    let mut out = Utterance::new();
    for item in utterance.items() {
        match item {
            Item::Text(text) if text.trim() == character => out.spell(character),
            Item::Text(text) if text.trim().is_empty() => &mut out,
            other => out.add(other.clone()),
        };
    }
    out
}

#[must_use]
pub fn plan(pieces: &[Piece], prosody: &mut Prosody, config: &Config) -> Option<Job> {
    let mut builder = Builder { prosody, rate_boost: config.options.rate_boost, settings: config.settings.clone(), utterance: Utterance::new(), spoken: false };
    for piece in pieces {
        match piece {
            Piece::Text(text) => builder.content(Item::Text(text.clone())),
            Piece::Command(command) => builder.command(command),
        }
    }
    let Builder { settings, mut utterance, spoken, .. } = builder;
    if config.options.spell_characters
        && let Some(character) = single_character(&utterance)
    {
        utterance = spelled(&utterance, &character);
    }
    spoken.then_some(Job { utterance, settings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markup::parse;

    #[test]
    fn leading_commands_become_the_settings_and_later_ones_items() {
        let mut prosody = Prosody::default();
        let text = [
            Command::Language(LANGUAGE.into()).encode(),
            Command::Voice("Капитан".into()).encode(),
            Command::Rate(70).encode(),
            Command::Volume(80).encode(),
            Command::Pitch(40).encode(),
            "Раз".into(),
            Command::Index(1).encode(),
            Command::Rate(20).encode(),
            Command::Voice("mouse".into()).encode(),
            " два".into(),
            Command::Silence(300).encode(),
            Command::Force.encode(),
            Command::Index(2).encode(),
        ]
        .concat();
        let job = plan(&parse(&text), &mut prosody, &Config::default()).unwrap();
        assert_eq!(job.settings.voice, Voice::Captain);
        assert_eq!((job.settings.rate, job.settings.tune, job.settings.volume), (Some(70), Some(40), 80));
        let mut expected = Utterance::new();
        expected.text("Раз").mark("1").set("rate", 20).add(Item::Change { setting: "voice".into(), value: Some(4) });
        expected.text(" два").pause(300).mark("2");
        assert_eq!(job.utterance, expected);
        assert_eq!(prosody, Prosody { voice: Voice::Mouse, rate: Some(20), pitch: Some(40), volume: Some(80) });
        job.utterance.check(&job.settings).unwrap();
        let next = plan(&parse("три"), &mut prosody, &Config::default()).unwrap();
        assert_eq!((next.settings.voice, next.settings.rate, next.settings.volume), (Voice::Mouse, Some(20), 80));
    }

    #[test]
    fn nothing_to_say_gives_no_job_but_keeps_the_settings() {
        let mut prosody = Prosody::default();
        assert_eq!(plan(&parse(&Command::Rate(10).encode()), &mut prosody, &Config::default()), None);
        assert_eq!(prosody.rate, Some(10));
        assert_eq!(plan(&[], &mut prosody, &Config::default()), None);
    }

    #[test]
    fn values_out_of_range_and_unknown_voices_are_ignored() {
        let mut prosody = Prosody::default();
        let text = [Command::Rate(101).encode(), Command::Voice("Robot".into()).encode(), "ах".into(), Command::Silence(60001).encode()].concat();
        let job = plan(&parse(&text), &mut prosody, &Config::default()).unwrap();
        assert_eq!(job.settings, Settings::default());
        assert_eq!(job.utterance, Utterance::from_text("ах"));
        assert_eq!(prosody, Prosody::default());
    }

    #[test]
    fn a_single_character_is_spelled_unless_switched_off() {
        let mut prosody = Prosody::default();
        let text = format!(" б {}", Command::Index(4).encode());
        let job = plan(&parse(&text), &mut prosody, &Config::default()).unwrap();
        let mut expected = Utterance::new();
        expected.spell("б").mark("4");
        assert_eq!(job.utterance, expected);
        assert_eq!(plan(&parse("бы"), &mut prosody, &Config::default()).unwrap().utterance, Utterance::from_text("бы"));
        let plain = Config { options: JawsOptions { spell_characters: false, ..JawsOptions::default() }, ..Config::default() };
        assert_eq!(plan(&parse("б"), &mut prosody, &plain).unwrap().utterance, Utterance::from_text("б"));
    }

    #[test]
    fn the_rate_boost_stretches_the_tempo_with_the_rate() {
        let mut prosody = Prosody::default();
        let boost = Config { options: JawsOptions { rate_boost: true, ..JawsOptions::default() }, ..Config::default() };
        let text = [Command::Rate(50).encode(), "раз".into(), Command::Rate(100).encode(), "два".into()].concat();
        let job = plan(&parse(&text), &mut prosody, &boost).unwrap();
        assert_eq!((job.settings.rate, job.settings.tempo), (Some(50), 200));
        let mut expected = Utterance::new();
        expected.text("раз").set("rate", 100).set("tempo", 300).text("два");
        assert_eq!(job.utterance, expected);
        job.utterance.check(&job.settings).unwrap();
        let plain = plan(&parse(&text), &mut Prosody::default(), &Config::default()).unwrap();
        assert_eq!(plain.settings.tempo, 100);
    }

    #[test]
    fn voices_are_found_by_name_id_or_full_id() {
        assert_eq!(find_voice("Петрович"), Some(Voice::Petrovich));
        assert_eq!(find_voice("петрович"), Some(Voice::Petrovich));
        assert_eq!(find_voice("KingKong"), Some(Voice::KingKong));
        assert_eq!(find_voice(&voice_id(Voice::Captain)), Some(Voice::Captain));
        assert_eq!(find_voice(&voice_id(Voice::Dictor)), Voice::Dictor.is_built().then_some(Voice::Dictor));
        assert_eq!(voice_id(Voice::Dictor), "0x419|Speaking Mouse|Диктор");
        assert_eq!(find_voice("Robot"), None);
    }
}
