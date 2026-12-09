use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::stretcher::TimeStretcher;
use super::trimmer::{SilenceTrimmer, TrimSettings};
use crate::text::words::WordMap;

const FLUSH_SIZE: usize = 4096;
const FULL_VOLUME: i32 = 100;

pub type AudioSink<'a> = dyn FnMut(&[i16]) -> bool + 'a;
pub type MarkSink<'a> = dyn FnMut(&str, u64) + 'a;
pub type WordSink<'a> = dyn FnMut(&WordPosition) + 'a;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordPosition {
    pub item: usize,
    pub text: Range<usize>,
    pub sample: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Audio(Vec<i16>),
    Mark { name: String, sample: u64 },
    Word(WordPosition),
}

pub(crate) enum Target<'a> {
    Callback { audio: &'a mut AudioSink<'a>, mark: Option<&'a mut MarkSink<'a>>, word: Option<&'a mut WordSink<'a>> },
    Queue(VecDeque<Event>),
}

#[derive(Debug)]
struct PendingWord {
    item: usize,
    text: Range<usize>,
    at: u64,
}

struct Delivery<'a> {
    target: Target<'a>,
    stop: Option<Arc<AtomicBool>>,
    volume: i32,
    stopped: bool,
    emitted: u64,
    buffer: Vec<i16>,
    dropped: u64,
    words: VecDeque<PendingWord>,
}

impl Delivery<'_> {
    fn stopped(&self) -> bool {
        self.stopped || self.stop.as_ref().is_some_and(|s| s.load(Ordering::Relaxed))
    }

    fn tracks_words(&self) -> bool {
        matches!(self.target, Target::Queue(_) | Target::Callback { word: Some(_), .. })
    }

    fn release_words(&mut self, limit: u64) {
        let start = self.emitted - self.buffer.len() as u64;
        while let Some(word) = self.words.front() {
            let sample = word.at.saturating_sub(self.dropped);
            if sample >= limit {
                break;
            }
            let Some(PendingWord { item, text, .. }) = self.words.pop_front() else { break };
            let position = WordPosition { item, text, sample: sample.min(self.emitted) };
            match &mut self.target {
                Target::Callback { word: Some(word), .. } => word(&position),
                Target::Callback { word: None, .. } => {}
                Target::Queue(queue) => {
                    let mut begins = start;
                    let mut at = queue.len();
                    while at > 0 && begins > position.sample {
                        if let Event::Audio(samples) = &queue[at - 1] {
                            begins -= samples.len() as u64;
                        }
                        at -= 1;
                    }
                    queue.insert(at, Event::Word(position));
                }
            }
        }
    }

    fn deliver(&mut self) {
        if self.stopped() {
            self.buffer.clear();
            self.words.clear();
            return;
        }
        self.release_words(self.emitted);
        if self.buffer.is_empty() {
            return;
        }
        match &mut self.target {
            Target::Callback { audio, .. } => {
                if !audio(&self.buffer) {
                    self.stopped = true;
                }
                self.buffer.clear();
            }
            Target::Queue(queue) => queue.push_back(Event::Audio(std::mem::take(&mut self.buffer))),
        }
    }

    fn emit(&mut self, samples: &[i16], dropped: u64) {
        self.dropped = dropped;
        self.emitted += samples.len() as u64;
        if self.volume == FULL_VOLUME {
            self.buffer.extend_from_slice(samples);
        } else {
            let volume = self.volume;
            self.buffer.extend(samples.iter().map(|&s| i16::try_from(i32::from(s) * volume / FULL_VOLUME).unwrap_or(s)));
        }
        if self.buffer.len() >= FLUSH_SIZE {
            self.deliver();
        }
    }
}

impl std::fmt::Debug for Delivery<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Delivery").field("volume", &self.volume).field("stopped", &self.stopped).field("emitted", &self.emitted).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ChunkWords {
    pub(crate) item: usize,
    pub(crate) map: Arc<WordMap>,
    pub(crate) base: usize,
}

#[derive(Debug, Clone, Copy)]
struct Segment {
    raw: u64,
    entered: u64,
    tempo: f64,
}

#[derive(Debug)]
struct Positions {
    raw: u64,
    entered: u64,
    segments: Vec<Segment>,
}

impl Default for Positions {
    fn default() -> Self {
        Self { raw: 0, entered: 0, segments: vec![Segment { raw: 0, entered: 0, tempo: 1.0 }] }
    }
}

impl Positions {
    fn tempo(&self) -> f64 {
        self.segments.last().map_or(1.0, |s| s.tempo)
    }

    fn rebase(&mut self) {
        let tempo = self.tempo();
        self.segments.push(Segment { raw: self.raw, entered: self.entered, tempo });
    }

    fn retempo(&mut self, tempo: f64) {
        if let Some(last) = self.segments.last_mut() {
            last.tempo = tempo;
        }
    }

    fn forget(&mut self) {
        let keep = self.segments.len().saturating_sub(1);
        self.segments.drain(..keep);
    }

    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    fn entered_at(&self, raw: u64) -> u64 {
        let i = self.segments.partition_point(|s| s.raw <= raw).saturating_sub(1);
        let Some(s) = self.segments.get(i) else { return self.entered };
        s.entered + (raw.saturating_sub(s.raw) as f64 / s.tempo).round() as u64
    }
}

fn shaped(trimmer: &mut Option<SilenceTrimmer>, delivery: &mut Delivery<'_>, positions: &mut Positions, samples: &[i16]) {
    positions.entered += samples.len() as u64;
    match trimmer {
        Some(t) => t.push(samples, |s, dropped| delivery.emit(s, dropped)),
        None => delivery.emit(samples, 0),
    }
}

#[derive(Debug)]
pub(crate) struct Output<'a> {
    trimmer: Option<SilenceTrimmer>,
    stretcher: TimeStretcher,
    stretched: Vec<i16>,
    delivery: Delivery<'a>,
    positions: Positions,
    words: Option<ChunkWords>,
    last_word: Option<(usize, usize)>,
}

impl<'a> Output<'a> {
    #[cfg(test)]
    pub(crate) fn new(sink: &'a mut AudioSink<'a>, trim: Option<TrimSettings>, volume: i32, stop: Option<Arc<AtomicBool>>) -> Self {
        Self::with_target(Target::Callback { audio: sink, mark: None, word: None }, trim, volume, stop)
    }

    pub(crate) fn with_target(target: Target<'a>, trim: Option<TrimSettings>, volume: i32, stop: Option<Arc<AtomicBool>>) -> Self {
        Self {
            trimmer: trim.map(SilenceTrimmer::new),
            stretcher: TimeStretcher::default(),
            stretched: Vec::new(),
            delivery: Delivery {
                target,
                stop,
                volume: volume.clamp(0, FULL_VOLUME),
                stopped: false,
                emitted: 0,
                buffer: Vec::new(),
                dropped: 0,
                words: VecDeque::new(),
            },
            positions: Positions::default(),
            words: None,
            last_word: None,
        }
    }

    pub(crate) fn mark(&mut self, name: &str) {
        self.flush();
        if self.stopped() {
            return;
        }
        let sample = self.position();
        match &mut self.delivery.target {
            Target::Callback { mark: Some(mark), .. } => mark(name, sample),
            Target::Callback { mark: None, .. } => {}
            Target::Queue(queue) => queue.push_back(Event::Mark { name: name.to_owned(), sample }),
        }
    }

    pub(crate) fn tracks_words(&self) -> bool {
        self.delivery.tracks_words()
    }

    pub(crate) fn set_words(&mut self, words: Option<ChunkWords>) {
        self.positions.forget();
        if let (Some(words), Some((item, _))) = (&words, self.last_word)
            && words.item != item
        {
            self.last_word = None;
        }
        self.words = words;
    }

    pub(crate) fn raw_position(&self) -> u64 {
        self.positions.raw
    }

    pub(crate) fn word(&mut self, offset: usize, raw: u64) {
        if self.stopped() {
            return;
        }
        let Some(words) = &self.words else { return };
        let Some((index, text)) = words.map.find(words.base + offset) else { return };
        if self.last_word.is_some_and(|(item, last)| item == words.item && last >= index) {
            return;
        }
        self.last_word = Some((words.item, index));
        let at = self.positions.entered_at(raw);
        let pending = PendingWord { item: words.item, text, at };
        let place = self.delivery.words.partition_point(|w| w.at <= at);
        self.delivery.words.insert(place, pending);
    }

    pub(crate) fn next_event(&mut self) -> Option<Event> {
        let stopped = self.stopped();
        match &mut self.delivery.target {
            Target::Queue(queue) if stopped => {
                queue.clear();
                None
            }
            Target::Queue(queue) => queue.pop_front(),
            Target::Callback { .. } => None,
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        self.delivery.stopped()
    }

    pub(crate) fn position(&self) -> u64 {
        self.delivery.emitted
    }

    pub(crate) fn push(&mut self, samples: &[i16]) {
        if self.stopped() {
            return;
        }
        self.positions.raw += samples.len() as u64;
        if self.stretcher.identity() {
            shaped(&mut self.trimmer, &mut self.delivery, &mut self.positions, samples);
            return;
        }
        self.stretched.clear();
        self.stretcher.push(samples, &mut self.stretched);
        shaped(&mut self.trimmer, &mut self.delivery, &mut self.positions, &self.stretched);
    }

    fn drain_stretcher(&mut self) {
        if !self.stretcher.identity() {
            self.stretched.clear();
            self.stretcher.drain(&mut self.stretched);
            shaped(&mut self.trimmer, &mut self.delivery, &mut self.positions, &self.stretched);
        }
        self.positions.rebase();
    }

    pub(crate) fn set_tempo(&mut self, tempo: f64) {
        self.drain_stretcher();
        self.stretcher.set_tempo(tempo);
        self.positions.retempo(self.stretcher.tempo());
    }

    pub(crate) fn pause(&mut self, samples: usize) {
        if self.stopped() {
            return;
        }
        self.drain_stretcher();
        if let Some(t) = &mut self.trimmer {
            let delivery = &mut self.delivery;
            t.release(|s, dropped| delivery.emit(s, dropped));
        }
        let dropped = self.delivery.dropped;
        self.delivery.emit(&vec![0; samples], dropped);
        self.positions.entered += samples as u64;
        self.positions.rebase();
    }

    pub(crate) fn set_volume(&mut self, volume: i32) {
        self.delivery.volume = volume.clamp(0, FULL_VOLUME);
    }

    pub(crate) fn finish(&mut self) {
        if !self.stopped() {
            self.drain_stretcher();
            if let Some(t) = &mut self.trimmer {
                let delivery = &mut self.delivery;
                t.finish(|s, dropped| delivery.emit(s, dropped));
            }
        }
        self.flush();
        if !self.stopped() {
            self.delivery.release_words(u64::MAX);
        }
    }

    pub(crate) fn flush(&mut self) {
        if !self.stopped() {
            self.drain_stretcher();
        }
        self.flush_audio();
    }

    pub(crate) fn flush_audio(&mut self) {
        self.delivery.deliver();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::super::SAMPLE_RATE;
    use super::super::stretcher::tests::sine;
    use super::super::trimmer::TrimSettings;
    use super::Output;

    const KEPT: usize = SAMPLE_RATE as usize * 8 / 100;

    fn run(trim: Option<TrimSettings>, volume: i32, work: impl FnOnce(&mut Output<'_>)) -> Vec<i16> {
        let mut samples = Vec::new();
        let mut sink = |s: &[i16]| {
            samples.extend_from_slice(s);
            true
        };
        let mut out = Output::new(&mut sink, trim, volume, None);
        work(&mut out);
        drop(out);
        samples
    }

    #[test]
    fn without_trimming_every_sample_passes_scaled_by_volume() {
        let samples = run(None, 50, |out| {
            out.push(&[1000, -1000, 0, 2]);
            out.finish();
        });
        assert_eq!(samples, [500, -500, 0, 1]);
    }

    #[test]
    fn trimming_keeps_at_most_80_ms_of_silence_before_and_after_speech() {
        let mut input = vec![0; KEPT * 3];
        input.push(5000);
        input.extend(vec![0; KEPT * 3]);
        let samples = run(Some(TrimSettings::default()), 100, |out| {
            out.push(&input);
            out.finish();
        });
        assert_eq!(samples.len(), KEPT * 2 + 1);
        assert_eq!(samples[KEPT], 5000);
    }

    #[test]
    fn silence_between_loud_samples_is_kept_in_full() {
        let mut input = vec![5000];
        input.extend(vec![0; KEPT * 4]);
        input.push(5000);
        let samples = run(Some(TrimSettings::default()), 100, |out| {
            out.push(&input);
            out.finish();
        });
        assert_eq!(samples.len(), KEPT * 4 + 2);
    }

    #[test]
    fn all_silent_input_is_cut_to_the_kept_lead() {
        let samples = run(Some(TrimSettings::default()), 100, |out| {
            out.push(&vec![0; KEPT * 5]);
            out.finish();
        });
        assert_eq!(samples.len(), KEPT);
    }

    #[test]
    fn a_sink_returning_false_stops_the_output() {
        let mut delivered = 0;
        let mut calls = 0;
        let mut sink = |s: &[i16]| {
            delivered += s.len();
            calls += 1;
            calls < 1
        };
        let mut out = Output::new(&mut sink, None, 100, None);
        let input = vec![1000; 10000];
        out.push(&input);
        assert!(out.stopped());
        out.push(&input);
        out.finish();
        drop(out);
        assert_eq!(delivered, 10000);
    }

    #[test]
    fn a_stop_request_stops_the_output() {
        let stop = Arc::new(AtomicBool::new(false));
        let mut delivered = 0;
        let mut sink = |s: &[i16]| {
            delivered += s.len();
            true
        };
        let mut out = Output::new(&mut sink, None, 100, Some(Arc::clone(&stop)));
        stop.store(true, Ordering::Relaxed);
        out.push(&[1000; 100]);
        out.finish();
        assert!(out.stopped());
        drop(out);
        assert_eq!(delivered, 0);
    }

    #[test]
    fn a_pause_is_never_trimmed_and_the_position_counts_delivered_samples() {
        let mut positions = Vec::new();
        let samples = run(Some(TrimSettings { threshold: 10, kept_silence: 2 }), 100, |out| {
            out.push(&[0, 0, 0, 50, 0, 0, 0]);
            positions.push(out.position());
            out.pause(5);
            positions.push(out.position());
            out.pause(4);
            out.finish();
            positions.push(out.position());
        });
        assert_eq!(positions, [3, 3 + 3 + 5, 3 + 3 + 5 + 4]);
        let mut expected = vec![0, 0, 50];
        expected.extend(vec![0; 3 + 5 + 4]);
        assert_eq!(samples, expected);
    }

    #[test]
    fn a_pause_before_any_speech_keeps_the_lead_and_starts_the_output() {
        let samples = run(Some(TrimSettings { threshold: 10, kept_silence: 2 }), 100, |out| {
            out.push(&[0, 0, 0, 0]);
            out.pause(3);
            out.push(&[1, 60]);
            out.finish();
        });
        assert_eq!(samples, [0, 0, 0, 0, 0, 1, 60]);
    }

    #[test]
    fn volume_can_change_between_pushes() {
        let samples = run(None, 100, |out| {
            out.push(&[1000]);
            out.set_volume(50);
            out.push(&[1000]);
            out.set_volume(150);
            out.push(&[1000]);
            out.finish();
        });
        assert_eq!(samples, [1000, 500, 1000]);
    }

    #[test]
    fn stretched_output_survives_many_buffers_and_drains_on_flush() {
        let input = sine(200.0, 40000, 8000.0);
        let mut position = 0;
        let samples = run(None, 100, |out| {
            out.set_tempo(2.0);
            for chunk in input.chunks(3000) {
                out.push(chunk);
            }
            out.flush();
            position = out.position();
        });
        assert_eq!(samples.len(), input.len() / 2);
        assert_eq!(position, samples.len() as u64);
    }

    #[test]
    fn delivering_audio_does_not_restart_the_stretcher() {
        let input = sine(197.0, 40_000, 8000.0);
        let expected = run(None, 100, |out| {
            out.set_tempo(1.37);
            out.push(&input);
            out.finish();
        });
        let streamed = run(None, 100, |out| {
            out.set_tempo(1.37);
            for samples in input.chunks(2048) {
                out.push(samples);
                out.flush_audio();
            }
            out.finish();
        });
        assert_eq!(streamed, expected);
    }
}
