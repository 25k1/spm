pub(crate) mod levels;
pub(crate) mod rate;
#[cfg(feature = "builtin")]
pub(crate) mod records;

use crate::audio::output::Output;
use crate::settings::Settings;
use crate::voice::Voice;
use rate::StepTempos;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub speed: i32,
    pub timbre: i32,
    pub melody: Option<i32>,
}

pub(crate) trait Synthesizer {
    fn prepare(&self, text: Vec<u8>) -> Vec<u8> {
        text
    }
    fn chunk_limit(&self) -> usize;
    fn speak(&mut self, chunk: &[u8], settings: &Settings, out: &mut Output<'_>);
    fn preset(&self, voice: Voice) -> Preset;
    fn step_tempos(&self) -> &StepTempos;
}
