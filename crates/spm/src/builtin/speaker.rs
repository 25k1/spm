use super::letters::PhraseBuilder;
use super::phrase::speak_phrase;
use super::pipeline::GroupPipeline;
use super::resources::Resources;
use super::text_input::TextInput;
use super::voices::VoiceState;

const FLUSH_AT: usize = 8192;
const HELD_BACK: usize = 8;
const BLOCK: usize = 2048;
const LONGEST_DROPPED_TAIL: usize = 5;

pub(super) type PcmSink<'a> = dyn FnMut(&[u8], &[(usize, usize)]) -> bool + 'a;

struct Output<'s, 'a> {
    sink: &'s mut PcmSink<'a>,
    buffer: Vec<u8>,
    total: usize,
    words: Vec<(usize, usize)>,
}

impl Output<'_, '_> {
    fn position(&self) -> usize {
        self.total + self.buffer.len()
    }

    fn note(&mut self, words: &[(u32, usize)]) {
        let base = self.position();
        self.words.extend(words.iter().filter_map(|&(tag, at)| Some((usize::try_from(tag).ok()?.checked_sub(1)?, base + at))));
    }

    fn put(&mut self, audio: &[u8]) -> bool {
        self.buffer.extend_from_slice(audio);
        if self.buffer.len() < FLUSH_AT {
            return true;
        }
        let n = self.buffer.len() - HELD_BACK;
        let ok = (self.sink)(&self.buffer[..n], &self.words);
        self.words.clear();
        self.buffer.drain(..n);
        self.total += n;
        ok
    }

    fn finish(&mut self) -> bool {
        let rem = (self.total + self.buffer.len()) % BLOCK;
        if rem > 0 && rem <= LONGEST_DROPPED_TAIL {
            self.buffer.truncate(self.buffer.len() - rem);
        }
        (self.buffer.is_empty() && self.words.is_empty()) || (self.sink)(&self.buffer, &self.words)
    }
}

fn tag(start: usize, track: bool) -> u32 {
    if track { u32::try_from(start + 1).unwrap_or(0) } else { 0 }
}

#[derive(Debug, Clone)]
pub(super) struct Speaker {
    input: TextInput,
    builder: PhraseBuilder,
    pipeline: GroupPipeline,
}

impl Speaker {
    pub(super) fn new(r: &Resources) -> Self {
        Self { input: TextInput::default(), builder: PhraseBuilder::default(), pipeline: GroupPipeline::new(r) }
    }

    pub(super) fn speak(&mut self, r: &Resources, cp1251: &[u8], voice: &VoiceState, track: bool, sink: &mut PcmSink<'_>) -> bool {
        let mut out = Output { sink, buffer: Vec::new(), total: 0, words: Vec::new() };
        let mut audio = Vec::new();
        self.input.start(&r.text, cp1251);
        self.pipeline.renderer.clear_echo();
        self.builder.reset();
        self.pipeline.renderer.pulse(&voice.setup, &mut audio);
        if !out.put(&audio) {
            return false;
        }
        while let Some(token) = self.input.next(&r.text) {
            if !self.builder.add_word(&r.letters, &token.word, token.terminator, token.has_stress_marks, tag(token.start, track)) {
                self.builder.close();
                let ok =
                    speak_phrase(self.builder.phonemes().clone(), self.builder.group_end(), r, &mut self.pipeline, voice, track, &mut |a: &[u8],
                                                                                                                                       words: &[(
                        u32,
                        usize,
                    )]| {
                        out.note(words);
                        out.put(a)
                    });
                self.builder.reset();
                if !ok {
                    return false;
                }
            }
            if token.terminator != b' ' {
                audio.clear();
                self.pipeline.renderer.pause(&r.render, &voice.setup, voice.pace.pauses, &mut audio);
                if !out.put(&audio) {
                    return false;
                }
            }
        }
        out.finish()
    }
}
