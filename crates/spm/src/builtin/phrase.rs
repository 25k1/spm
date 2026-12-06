use super::buffers::{PhonemeBuffer, WORD_GAP};
use super::pipeline::{GroupPipeline, GroupPosition};
use super::resources::Resources;
use super::string_list;
use super::voices::VoiceState;
use crate::error::DataError;
use crate::pack::ResourcePack;

const FIRST_TERMINATOR: u8 = 0x2b;
const LAST_TERMINATOR: u8 = 0x33;
const LONGEST_LISTED_WORD: usize = 10;
const LONGEST_GROUP: i32 = 0x3c;

#[derive(Debug, Clone)]
pub(super) struct PhraseTables {
    conjunctions: Vec<Vec<u8>>,
    prepositions: Vec<Vec<u8>>,
    enclitics: Vec<Vec<u8>>,
}

impl PhraseTables {
    pub(super) fn load(pack: &ResourcePack) -> Result<Self, DataError> {
        let list = |name: &str| string_list(pack, &format!("builtin.phrase.{name}"));
        Ok(Self { conjunctions: list("conjunctions")?, prepositions: list("prepositions")?, enclitics: list("enclitics")? })
    }
}

fn terminator(p: u8) -> bool {
    (FIRST_TERMINATOR..=LAST_TERMINATOR).contains(&p)
}

fn word_end(p: u8) -> bool {
    (WORD_GAP..=LAST_TERMINATOR).contains(&p)
}

pub(super) type AudioEmitter<'a> = dyn FnMut(&[u8], &[(u32, usize)]) -> bool + 'a;

struct Splitter<'a, 'e> {
    ph: PhonemeBuffer,
    group_end: u8,
    r: &'a Resources,
    pipeline: &'a mut GroupPipeline,
    voice: &'a VoiceState,
    emit: &'a mut AudioEmitter<'e>,
    continues: bool,
    ends: bool,
    audio: Vec<u8>,
    words: Option<Vec<(u32, usize)>>,
}

impl Splitter<'_, '_> {
    fn listed(&self, list: &[Vec<u8>], at: i32) -> bool {
        let mut word = Vec::with_capacity(LONGEST_LISTED_WORD);
        while word.len() < LONGEST_LISTED_WORD {
            let p = self.ph.at(at + i32::try_from(word.len()).unwrap_or(0));
            if word_end(p) {
                break;
            }
            word.push(p);
        }
        list.contains(&word)
    }

    fn flush(&mut self, end: bool) -> bool {
        if end {
            self.ends = true;
        }
        self.audio.clear();
        if let Some(words) = &mut self.words {
            words.clear();
        }
        let position = GroupPosition { continues_phrase: self.continues, ends_phrase: self.ends };
        if !self.pipeline.speak(self.r, &self.ph, position, self.voice, &mut self.audio, self.words.as_mut()) {
            return false;
        }
        (self.emit)(&self.audio, self.words.as_deref().unwrap_or_default())
    }

    fn run(&mut self) -> bool {
        let t = &self.r.phrases;
        loop {
            let mut words = 1;
            let mut attach_next = false;
            self.continues = false;
            self.ends = false;
            let mut i = 0;
            while !terminator(self.ph.at(i)) {
                if self.ph.at(i - 1) == WORD_GAP {
                    if self.ph.at(i) == WORD_GAP && self.ph.at(i + 1) == WORD_GAP {
                        self.ph.set(i + 1, FIRST_TERMINATOR);
                    }
                    if attach_next {
                        self.ph.shift(i, i - 1);
                        attach_next = false;
                    } else {
                        if words > 1 {
                            if self.listed(&t.conjunctions, i) {
                                self.ph.set(i - 1, self.ph.at(i - 1).wrapping_add(1));
                                if !self.flush(true) {
                                    return false;
                                }
                                self.continues = false;
                                self.ends = false;
                                self.ph.shift(i, 0);
                                i = 0;
                                words = 0;
                                attach_next = true;
                            } else if self.listed(&t.enclitics, i) {
                                self.ph.shift(i, i - 1);
                            }
                        } else if self.listed(&t.conjunctions, i) {
                            attach_next = true;
                        }
                        if self.listed(&t.prepositions, i) {
                            attach_next = true;
                        }
                        if words > ((5 - i / 30) & 0xffff) || i + 1 > LONGEST_GROUP {
                            let mut end = i + 1;
                            while !word_end(self.ph.at(end - 1)) {
                                end += 1;
                            }
                            if self.ph.at(end - 1) == WORD_GAP && !self.listed(&t.conjunctions, end) {
                                self.ph.set(i - 1, self.group_end);
                                if !self.flush(false) {
                                    return false;
                                }
                                self.continues = true;
                                self.ph.shift(i, 0);
                                i = -1;
                                attach_next = false;
                                words = 0;
                            }
                        }
                    }
                    words = (words + 1) & 0xff;
                }
                i += 1;
            }
            if !self.flush(true) {
                return false;
            }
            self.ph.shift(i + 1, 0);
            if self.ph.at(0) == WORD_GAP && self.ph.at(1) == WORD_GAP {
                return true;
            }
        }
    }
}

pub(super) fn speak_phrase(
    phrase: PhonemeBuffer,
    group_end: u8,
    r: &Resources,
    pipeline: &mut GroupPipeline,
    voice: &VoiceState,
    track: bool,
    emit: &mut AudioEmitter<'_>,
) -> bool {
    let group_end = if terminator(group_end) { group_end } else { FIRST_TERMINATOR };
    let words = track.then(Vec::new);
    Splitter { ph: phrase, group_end, r, pipeline, voice, emit, continues: false, ends: false, audio: Vec::new(), words }.run()
}
