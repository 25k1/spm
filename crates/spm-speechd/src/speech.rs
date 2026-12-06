use spm::{Engine, Item, Settings, Utterance, Voice, find_setting, parse_ssml};

use crate::config::{Config, VOICE_TYPES};
use crate::keys;

pub const CAPITAL_ICON: &str = "capital";
const LOWEST: i32 = -100;
const HIGHEST: i32 = 100;
const SPAN: i32 = HIGHEST - LOWEST;
const FASTEST_FACTOR: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Char,
    Key,
    SoundIcon,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Capitals {
    #[default]
    None,
    Spell,
    Icon,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Params {
    pub rate: i32,
    pub pitch: i32,
    pub pitch_range: i32,
    pub volume: i32,
    pub spelling: bool,
    pub capitals: Capitals,
    pub voice_type: Option<String>,
    pub synthesis_voice: Option<String>,
    pub language: Option<String>,
    pub punctuation: Option<String>,
}

fn level(name: &str, value: &str) -> Result<i32, String> {
    let number = value.parse::<i32>().map_err(|_| format!("{name} takes an integer, not {value:?}"))?;
    if (LOWEST..=HIGHEST).contains(&number) { Ok(number) } else { Err(format!("{name} is {number}, outside {LOWEST}..{HIGHEST}")) }
}

fn optional(value: &str) -> Option<String> {
    (value != "NULL").then(|| value.to_owned())
}

fn one_of(name: &str, value: &str, allowed: &[&str]) -> Result<Option<String>, String> {
    match optional(value) {
        Some(v) if !allowed.contains(&v.as_str()) => Err(format!("{name} cannot be {v:?}")),
        other => Ok(other),
    }
}

impl Params {
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        match name {
            "rate" => self.rate = level(name, value)?,
            "pitch" => self.pitch = level(name, value)?,
            "pitch_range" => self.pitch_range = level(name, value)?,
            "volume" => self.volume = level(name, value)?,
            "punctuation_mode" => self.punctuation = one_of(name, value, &["none", "some", "most", "all"])?,
            "spelling_mode" => self.spelling = one_of(name, value, &["on", "off"])?.as_deref() == Some("on"),
            "cap_let_recogn" => {
                self.capitals = match one_of(name, value, &["none", "spell", "icon"])?.as_deref() {
                    Some("spell") => Capitals::Spell,
                    Some("icon") => Capitals::Icon,
                    _ => Capitals::None,
                }
            }
            "voice" => self.voice_type = one_of(name, value, &VOICE_TYPES)?,
            "synthesis_voice" => self.synthesis_voice = optional(value),
            "language" => self.language = optional(value),
            _ => return Err(format!("unknown parameter {name}")),
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub icon: Option<String>,
    pub utterance: Utterance,
    pub settings: Settings,
}

fn scaled(name: &str, value: i32) -> Option<i32> {
    let top = find_setting(name)?.maximum;
    Some(((value - LOWEST) * top + SPAN / 2) / SPAN)
}

#[must_use]
pub fn settings(params: &Params, config: &Config, engine: &Engine) -> Settings {
    let mut settings = config.settings.clone();
    let chosen = params.synthesis_voice.as_deref().and_then(Voice::find).or_else(|| params.voice_type.as_deref().and_then(|t| config.voice_type(t)));
    if let Some(voice) = chosen {
        settings.voice = voice;
    }
    if params.pitch != 0 {
        settings.tune = scaled("tune", params.pitch);
    }
    if params.pitch_range != 0 {
        settings.melody = scaled("melody", params.pitch_range);
    }
    if params.volume < 0 {
        settings.volume = settings.volume * (HIGHEST + params.volume) / HIGHEST;
    }
    if params.rate != 0 {
        let pace = engine.pace(&settings, FASTEST_FACTOR.powf(f64::from(params.rate) / f64::from(HIGHEST)));
        settings.rate = pace.rate;
        settings.tempo = pace.tempo;
    }
    settings
}

fn spelled(utterance: &Utterance) -> Utterance {
    let mut out = Utterance::new();
    for item in utterance.items() {
        out.add(match item {
            Item::Text(text) => Item::Spell(text.clone()),
            other => other.clone(),
        });
    }
    out
}

pub fn plan(kind: Kind, text: &str, params: &Params, config: &Config, engine: &Engine) -> Result<Plan, String> {
    let settings = settings(params, config, engine);
    let mut icon = None;
    let mut utterance = Utterance::new();
    match kind {
        Kind::Text => {
            utterance = parse_ssml(text).map_err(|e| e.to_string())?;
            if params.spelling {
                utterance = spelled(&utterance);
            }
        }
        Kind::Char if text == " " => {
            for item in keys::spoken(text) {
                utterance.add(item);
            }
        }
        Kind::Char => {
            if text.chars().any(char::is_uppercase) {
                match params.capitals {
                    Capitals::Icon => icon = Some(CAPITAL_ICON.to_owned()),
                    Capitals::Spell => {
                        utterance.text(&config.capital);
                    }
                    Capitals::None => {}
                }
            }
            utterance.spell(text);
        }
        Kind::Key => {
            for item in keys::spoken(text) {
                utterance.add(item);
            }
        }
        Kind::SoundIcon => icon = Some(text.to_owned()),
    }
    utterance.check(&settings).map_err(|e| e.to_string())?;
    Ok(Plan { icon, utterance, settings })
}
