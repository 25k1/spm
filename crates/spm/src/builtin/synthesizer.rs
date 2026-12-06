use std::sync::Arc;

use super::resources::Resources;
use super::speaker::Speaker;
use crate::audio::output::Output;
use crate::audio::pcm::widen_all;
use crate::settings::Settings;
use crate::synthesis::rate::StepTempos;
use crate::synthesis::{Preset, Synthesizer};
use crate::voice::Voice;

const MEASURED_STEP_TEMPOS: StepTempos = [1.0, 1.074, 1.151, 1.255, 1.371, 1.513, 1.68, 1.904, 2.181, 2.567, 2.973, 3.377, 3.752, 4.12, 4.465];

#[derive(Debug, Clone)]
pub(crate) struct BuiltinSynthesizer {
    resources: Arc<Resources>,
    speaker: Speaker,
}

impl BuiltinSynthesizer {
    pub(crate) fn new(resources: Arc<Resources>) -> Self {
        let speaker = Speaker::new(&resources);
        Self { resources, speaker }
    }
}

impl Synthesizer for BuiltinSynthesizer {
    fn chunk_limit(&self) -> usize {
        3000
    }

    fn step_tempos(&self) -> &StepTempos {
        &MEASURED_STEP_TEMPOS
    }

    fn preset(&self, voice: Voice) -> Preset {
        self.resources.voices.preset(voice.index())
    }

    fn speak(&mut self, chunk: &[u8], settings: &Settings, out: &mut Output<'_>) {
        let voice = self.resources.voices.select(settings.voice.index(), settings);
        let mut samples = Vec::new();
        let track = out.tracks_words();
        let base = out.raw_position();
        let mut sink = |pcm: &[u8], words: &[(usize, usize)]| {
            for &(offset, at) in words {
                out.word(offset, base + at as u64);
            }
            if pcm.is_empty() {
                return !out.stopped();
            }
            widen_all(pcm, &mut samples);
            out.push(&samples);
            out.flush();
            !out.stopped()
        };
        let mut draft = self.speaker.clone();
        if draft.speak(&self.resources, chunk, &voice, track, &mut sink) && !out.stopped() {
            self.speaker = draft;
        }
    }
}
