#![forbid(unsafe_code)]

mod audio;
#[cfg(feature = "builtin")]
mod builtin;
mod bytes;
#[cfg(feature = "dictor")]
mod dictor;
mod engine;
mod error;
mod logging;
mod pack;
#[cfg(test)]
mod pack_build;
mod pack_format;
mod settings;
mod ssml;
mod stress;
mod synthesis;
#[cfg(test)]
mod testing;
mod text;
mod utterance;
mod voice;

pub use audio::SAMPLE_RATE;
pub use audio::output::{Event, WordPosition};
pub use engine::{AudioSink, Engine, ItemProblem, MarkSink, Outcome, Pace, Resources, Sink, StopHandle, Stream, UtteranceError, WordSink};
pub use error::DataError;
pub use logging::{LogSink, forward_log, parse_log_level};
pub use pack::ResourcePack;
pub use settings::{AssignError, InvalidSetting, SettingError, SettingInfo, SettingKind, Settings, find_setting, parse_switch, setting_catalog};
pub use ssml::{SsmlError, parse_ssml};
pub use synthesis::Preset;
pub(crate) use text::cp1251::cp;
pub use text::cp1251::to_utf8 as cp1251_to_utf8;
pub use text::decode_text;
pub use text::dictionary::{DictionaryError, UserDictionary};
pub use utterance::{Item, Utterance};
pub use voice::{VOICE_COUNT, Voice, VoiceInfo};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
