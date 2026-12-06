use thiserror::Error;

use crate::synthesis::levels::{LEVEL_COUNT, SPEED_COUNT};
use crate::synthesis::rate::TOP_RATE;
use crate::voice::{FIRST_BUILT, LAST_BUILT, Voice};

#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools)]
pub struct Settings {
    pub voice: Voice,
    pub speed: Option<i32>,
    pub rate: Option<i32>,
    pub timbre: Option<i32>,
    pub melody: Option<i32>,
    pub tune: Option<i32>,
    pub volume: i32,
    pub tempo: i32,
    pub pauses: i32,
    pub stress: bool,
    pub trim: bool,
    pub trim_threshold: i32,
    pub trim_silence: i32,
    pub numbers: bool,
    pub latin: bool,
    pub markup: bool,
    pub fresh: bool,
    pub dictionary: bool,
}

const DEFAULTS: Settings = Settings {
    voice: Voice::DEFAULT,
    speed: None,
    rate: None,
    timbre: None,
    melody: None,
    tune: None,
    volume: 100,
    tempo: 100,
    pauses: 100,
    stress: true,
    trim: true,
    trim_threshold: 300,
    trim_silence: 80,
    numbers: true,
    latin: true,
    markup: false,
    fresh: false,
    dictionary: true,
};

impl Default for Settings {
    fn default() -> Self {
        DEFAULTS
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    Integer,
    Boolean,
    Voice,
}

impl SettingKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Integer => "integer",
            Self::Boolean => "boolean",
            Self::Voice => "voice",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingInfo {
    pub name: &'static str,
    pub description: &'static str,
    pub kind: SettingKind,
    pub minimum: i32,
    pub maximum: i32,
    pub fallback: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SettingError {
    #[error("unknown setting")]
    UnknownName,
    #[error("setting value out of range")]
    OutOfRange,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("setting {name} is {value}, outside {minimum}..{maximum}")]
pub struct InvalidSetting {
    pub name: &'static str,
    pub value: i32,
    pub minimum: i32,
    pub maximum: i32,
}

struct Entry {
    info: SettingInfo,
    get: fn(&Settings) -> Option<i32>,
    set: fn(&mut Settings, Option<i32>),
}

const FULL_VOLUME: i32 = 100;
const TOP_LEVEL: i32 = LEVEL_COUNT - 1;
const TOP_SPEED: i32 = SPEED_COUNT - 1;
const TOP_TUNE: i32 = 100;
const LOUDEST_SAMPLE: i32 = 32767;
const SLOWEST_TEMPO: i32 = 50;
const FASTEST_TEMPO: i32 = 300;
const LONGEST_PAUSES: i32 = 300;
const LONGEST_KEPT_SILENCE: i32 = 1000;
#[expect(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
const FIRST_VOICE: i32 = FIRST_BUILT as i32;
#[expect(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
const LAST_VOICE: i32 = LAST_BUILT as i32;
#[cfg(all(feature = "builtin", feature = "dictor"))]
const VOICE_DESCRIPTION: &str = "Voice, from 0 (КингКонг) to 10 (Диктор)";
#[cfg(all(feature = "builtin", not(feature = "dictor")))]
const VOICE_DESCRIPTION: &str = "Voice, from 0 (КингКонг) to 9 (Капитан)";
#[cfg(not(feature = "builtin"))]
const VOICE_DESCRIPTION: &str = "Voice, 10 (Диктор)";

macro_rules! entry {
    (optional $field:ident, $description:literal, $minimum:expr, $maximum:expr) => {
        Entry {
            info: SettingInfo {
                name: stringify!($field),
                description: $description,
                kind: SettingKind::Integer,
                minimum: $minimum,
                maximum: $maximum,
                fallback: DEFAULTS.$field,
            },
            get: |s| s.$field,
            set: |s, v| s.$field = v,
        }
    };
    (integer $field:ident, $description:literal, $minimum:expr, $maximum:expr) => {
        Entry {
            info: SettingInfo {
                name: stringify!($field),
                description: $description,
                kind: SettingKind::Integer,
                minimum: $minimum,
                maximum: $maximum,
                fallback: Some(DEFAULTS.$field),
            },
            get: |s| Some(s.$field),
            set: |s, v| s.$field = v.unwrap_or(DEFAULTS.$field),
        }
    };
    (boolean $field:ident, $description:literal) => {
        Entry {
            info: SettingInfo {
                name: stringify!($field),
                description: $description,
                kind: SettingKind::Boolean,
                minimum: 0,
                maximum: 1,
                fallback: Some(DEFAULTS.$field as i32),
            },
            get: |s| Some(i32::from(s.$field)),
            set: |s, v| s.$field = v.map_or(DEFAULTS.$field, |v| v != 0),
        }
    };
}

const ENTRIES: [Entry; 18] = [
    Entry {
        info: SettingInfo {
            name: "voice",
            description: VOICE_DESCRIPTION,
            kind: SettingKind::Voice,
            minimum: FIRST_VOICE,
            maximum: LAST_VOICE,
            fallback: Some(DEFAULTS.voice as i32),
        },
        get: |s| i32::try_from(s.voice.index()).ok(),
        set: |s, v| s.voice = v.and_then(Voice::from_index).unwrap_or(DEFAULTS.voice),
    },
    entry!(optional speed, "Speaking rate level; unset uses the voice's own", 0, TOP_SPEED),
    entry!(
        optional rate,
        "Fine speaking rate from the slowest to the fastest speed level, by the nearest level and time stretching; unset uses speed",
        0,
        TOP_RATE
    ),
    entry!(optional timbre, "Timbre level; unset uses the voice's own", 0, TOP_LEVEL),
    entry!(optional melody, "Intonation level of the built-in voices; unset uses the voice's own; Диктор ignores it", 0, TOP_LEVEL),
    entry!(optional tune, "Pitch tuning, 50 is neutral; unset uses the voice's own", 0, TOP_TUNE),
    entry!(integer volume, "Volume in percent", 0, FULL_VOLUME),
    entry!(
        integer tempo,
        "Tempo in percent, changed by time stretching without changing the pitch; above 100 boosts the rate",
        SLOWEST_TEMPO,
        FASTEST_TEMPO
    ),
    entry!(integer pauses, "Length of the pauses after punctuation and between phrases, in percent of the voice's own", 0, LONGEST_PAUSES),
    entry!(boolean stress, "Mark stress from the dictionary before speaking"),
    entry!(boolean trim, "Trim leading and trailing silence to trim_silence"),
    entry!(integer trim_threshold, "Samples quieter than this count as silence when trimming", 0, LOUDEST_SAMPLE),
    entry!(integer trim_silence, "Milliseconds of silence kept before and after the speech when trimming", 0, LONGEST_KEPT_SILENCE),
    entry!(boolean numbers, "Read numbers as words; off reads them digit by digit"),
    entry!(boolean latin, "Read Latin words letter by letter as written; off spells them"),
    entry!(boolean markup, "Read the characters { } < > by name; off reads them as spaces, like the original"),
    entry!(boolean fresh, "Start every utterance from a new engine state; off keeps the original's carry-over between utterances"),
    entry!(boolean dictionary, "Apply the user dictionaries added to the engine"),
];

static CATALOG: [SettingInfo; ENTRIES.len()] = {
    let mut out = [ENTRIES[0].info; ENTRIES.len()];
    let mut i = 0;
    while i < ENTRIES.len() {
        out[i] = ENTRIES[i].info;
        i += 1;
    }
    out
};

fn find_entry(name: &str) -> Result<&'static Entry, SettingError> {
    ENTRIES.iter().find(|e| e.info.name == name).ok_or(SettingError::UnknownName)
}

fn in_range(info: &SettingInfo, value: i32) -> bool {
    (info.minimum..=info.maximum).contains(&value)
}

#[must_use]
pub fn setting_catalog() -> &'static [SettingInfo] {
    &CATALOG
}

#[must_use]
pub fn find_setting(name: &str) -> Option<&'static SettingInfo> {
    CATALOG.iter().find(|info| info.name == name)
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AssignError {
    #[error("expected name=value, not {0:?}")]
    NotAnAssignment(String),
    #[error("unknown setting {0}")]
    UnknownSetting(String),
    #[error("unknown voice {0:?}")]
    UnknownVoice(String),
    #[error("setting {name} takes {expected}, not {text:?}")]
    NotAValue { name: String, expected: &'static str, text: String },
    #[error("setting {name} is {value}, outside {minimum}..{maximum}")]
    OutOfRange { name: String, value: i64, minimum: i32, maximum: i32 },
}

#[must_use]
pub fn parse_switch(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "1" => Some(true),
        "off" | "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

impl Settings {
    pub fn assign(&mut self, name: &str, text: &str) -> Result<(), AssignError> {
        let info = find_setting(name).ok_or_else(|| AssignError::UnknownSetting(name.to_owned()))?;
        let text = text.trim();
        if text.is_empty() || text.eq_ignore_ascii_case("default") {
            (find_entry(name).map_err(|_| AssignError::UnknownSetting(name.to_owned()))?.set)(self, None);
            return Ok(());
        }
        let not_a_value = |expected| AssignError::NotAValue { name: name.to_owned(), expected, text: text.to_owned() };
        let value: i64 = match info.kind {
            SettingKind::Voice => Voice::find(text).and_then(|v| i64::try_from(v.index()).ok()).ok_or_else(|| AssignError::UnknownVoice(text.to_owned()))?,
            SettingKind::Boolean => parse_switch(text).map(i64::from).or_else(|| text.parse().ok()).ok_or_else(|| not_a_value("on, off or an integer"))?,
            SettingKind::Integer => text.parse().map_err(|_| not_a_value("an integer"))?,
        };
        let out_of_range = || AssignError::OutOfRange { name: name.to_owned(), value, minimum: info.minimum, maximum: info.maximum };
        let value = i32::try_from(value).map_err(|_| out_of_range())?;
        self.set(name, value).map_err(|_| out_of_range())
    }

    pub fn apply(&mut self, assignment: &str) -> Result<(), AssignError> {
        let (name, text) = assignment.split_once('=').ok_or_else(|| AssignError::NotAnAssignment(assignment.trim().to_owned()))?;
        self.assign(name.trim(), text)
    }

    pub fn set(&mut self, name: &str, value: i32) -> Result<(), SettingError> {
        let entry = find_entry(name)?;
        if !in_range(&entry.info, value) {
            return Err(SettingError::OutOfRange);
        }
        (entry.set)(self, Some(value));
        Ok(())
    }

    pub fn reset(&mut self, name: &str) -> Result<(), SettingError> {
        (find_entry(name)?.set)(self, None);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Result<Option<i32>, SettingError> {
        Ok((find_entry(name)?.get)(self))
    }

    pub fn validate(&self) -> Result<(), InvalidSetting> {
        for entry in &ENTRIES {
            if let Some(value) = (entry.get)(self).filter(|&v| !in_range(&entry.info, v)) {
                return Err(InvalidSetting { name: entry.info.name, value, minimum: entry.info.minimum, maximum: entry.info.maximum });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{SettingError, Settings, find_setting, parse_switch, setting_catalog};
    use crate::voice::Voice;

    #[test]
    fn the_setting_catalog_is_consistent_with_the_defaults() {
        let defaults = Settings::default();
        let catalog = setting_catalog();
        for (i, info) in catalog.iter().enumerate() {
            assert!(catalog[..i].iter().all(|other| other.name != info.name), "{}", info.name);
            assert!(info.minimum <= info.maximum);
            assert_ne!(info.description, "");
            assert_eq!(find_setting(info.name), Some(info));
            assert_eq!(defaults.get(info.name), Ok(info.fallback), "{}", info.name);
            if let Some(fallback) = info.fallback {
                assert!((info.minimum..=info.maximum).contains(&fallback), "{}", info.name);
            }
        }
        assert_eq!(catalog.len(), 18);
        assert_eq!(find_setting("pitch"), None);
    }

    #[test]
    fn settings_are_set_by_name_and_out_of_range_values_are_rejected() {
        let mut s = Settings::default();
        assert_eq!(s.set("speed", 7), Ok(()));
        assert_eq!(s.speed, Some(7));
        let other = Voice::all().iter().map(|info| info.voice).find(|&v| v != Voice::DEFAULT).unwrap_or(Voice::DEFAULT);
        assert_eq!(s.set("voice", i32::try_from(other.index()).unwrap()), Ok(()));
        assert_eq!(s.voice, other);
        for voice in [Voice::KingKong, Voice::Captain, Voice::Dictor] {
            let expected = if voice.is_built() { Ok(()) } else { Err(SettingError::OutOfRange) };
            assert_eq!(s.clone().set("voice", i32::try_from(voice.index()).unwrap()), expected);
        }
        assert_eq!(s.set("stress", 0), Ok(()));
        assert!(!s.stress);
        assert_eq!(s.set("speed", 14), Ok(()));
        assert_eq!(s.set("speed", 15), Err(SettingError::OutOfRange));
        assert_eq!(s.set("volume", -1), Err(SettingError::OutOfRange));
        assert_eq!(s.set("pitch", 1), Err(SettingError::UnknownName));
        assert_eq!(s.speed, Some(14));
        assert_eq!(s.reset("speed"), Ok(()));
        assert_eq!(s.speed, None);
        assert_eq!(s.reset("voice"), Ok(()));
        assert_eq!(s.voice, Settings::default().voice);
        assert_eq!(s.reset("stress"), Ok(()));
        assert!(s.stress);
        assert_eq!(s.get("nothing"), Err(SettingError::UnknownName));
    }

    #[test]
    fn settings_are_assigned_from_text() {
        let mut s = Settings::default();
        let last = Voice::all().last().unwrap();
        for line in [" rate = 70 ", "stress=off", "trim=0", "numbers=Yes", "timbre=3", &format!("voice = {}", last.name)] {
            s.apply(line).unwrap();
        }
        assert_eq!((s.voice, s.rate, s.stress, s.trim, s.numbers, s.timbre), (last.voice, Some(70), false, false, true, Some(3)));
        if Voice::Mouse.is_built() {
            s.clone().apply("voice=mouse").unwrap();
        }
        if !Voice::Dictor.is_built() {
            assert_eq!(s.clone().apply("voice=dictor").unwrap_err().to_string(), "unknown voice \"dictor\"");
        }
        s.apply("rate=default").unwrap();
        s.apply("timbre=").unwrap();
        assert_eq!((s.rate, s.timbre), (None, None));
        for (line, message) in [
            ("pitch=1", "unknown setting pitch"),
            ("rate=101", "setting rate is 101, outside 0..100"),
            ("rate=fast", "setting rate takes an integer, not \"fast\""),
            ("rate=99999999999", "setting rate is 99999999999, outside 0..100"),
            ("stress=maybe", "setting stress takes on, off or an integer, not \"maybe\""),
            ("stress=2", "setting stress is 2, outside 0..1"),
            ("voice=nobody", "unknown voice \"nobody\""),
            ("voice=11", "unknown voice \"11\""),
            ("rate", "expected name=value, not \"rate\""),
        ] {
            assert_eq!(s.apply(line).unwrap_err().to_string(), message, "{line}");
        }
        assert_eq!(s.voice, last.voice);
        assert_eq!((parse_switch("ON"), parse_switch("no"), parse_switch("2")), (Some(true), Some(false), None));
    }

    #[test]
    fn validation_names_the_first_setting_out_of_range() {
        let mut s = Settings::default();
        assert_eq!(s.validate(), Ok(()));
        s.timbre = Some(12);
        assert_eq!(s.validate().unwrap_err().to_string(), "setting timbre is 12, outside 0..9");
        s.timbre = Some(3);
        assert_eq!(s.validate(), Ok(()));
    }
}
