use super::buffers::{CodeBuffer, PhonemeBuffer};
use super::codes::build_codes;
use super::durations::DurationModel;
use super::prosody::{GroupFrame, plan_pitch};
use super::renderer::{Element, Renderer};
use super::resources::Resources;
use super::voices::VoiceState;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct GroupPosition {
    pub(super) continues_phrase: bool,
    pub(super) ends_phrase: bool,
}

#[derive(Debug, Clone)]
pub(super) struct GroupPipeline {
    durations: DurationModel,
    pub(super) renderer: Renderer,
    codes: CodeBuffer,
    elements: Vec<Element>,
    starts: Vec<usize>,
}

impl GroupPipeline {
    pub(super) fn new(r: &Resources) -> Self {
        Self {
            durations: DurationModel::new(&r.durations),
            renderer: Renderer::default(),
            codes: CodeBuffer::default(),
            elements: Vec::new(),
            starts: Vec::new(),
        }
    }

    pub(super) fn speak(
        &mut self,
        r: &Resources,
        phonemes: &PhonemeBuffer,
        position: GroupPosition,
        state: &VoiceState,
        out: &mut Vec<u8>,
        words: Option<&mut Vec<(u32, usize)>>,
    ) -> bool {
        let (pace, voice) = (state.pace, &state.setup);
        let built = build_codes(phonemes, &mut self.codes, &r.codes);
        if !built.complete {
            return false;
        }
        if !self.durations.assign(&r.durations, phonemes, &mut self.codes, pace, position.ends_phrase) {
            return false;
        }
        let bank = super::index(voice.bank & 1);
        let frame = GroupFrame { continues_phrase: position.continues_phrase, ends_phrase: position.ends_phrase, kind: built.kind };
        let contour = plan_pitch(phonemes, &mut self.codes, frame, &r.render.banks[bank], &r.prosody, bank);
        let c = &self.codes;
        self.elements.clear();
        self.elements.extend((0..c.count).map(|i| Element { code: c.element[i], pitch_class: c.part[i], duration: c.duration[i] }));
        let Some(words) = words else {
            self.renderer.render(&r.render, &self.elements, &contour, voice, out, None);
            return true;
        };
        self.starts.clear();
        self.renderer.render(&r.render, &self.elements, &contour, voice, out, Some(&mut self.starts));
        let mut last = 0;
        for (&tag, &start) in self.codes.tag[..self.codes.count].iter().zip(&self.starts) {
            if tag != 0 && tag != last {
                words.push((tag, start));
                last = tag;
            }
        }
        true
    }
}
