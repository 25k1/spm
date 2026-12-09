use std::sync::Arc;

use super::front::{FrontEnd, PRESET, Resources};
use super::units::UnitSynthesizer;
use crate::audio::output::Output;
use crate::audio::pcm::widen;
use crate::audio::resampler::TwoTapResampler;
use crate::settings::Settings;
use crate::synthesis::levels::{NEUTRAL_TUNE, level, speed, tune};
use crate::synthesis::rate::StepTempos;
use crate::synthesis::{Preset, Synthesizer};
use crate::text::cp1251::{is_russian_vowel, strip_right, to_utf8};
use crate::text::numbers::spell_numbers;
use crate::text::words::word_starts;
use crate::voice::Voice;

// The original Max Reader plays Dictor's 8-bit PCM at this rate.
const NATIVE_SAMPLE_RATE: i32 = 11_025;
const PUSH_THRESHOLD: usize = 2048;
const LONGEST_TEXT: usize = 0xfe00;
const MEASURED_STEP_TEMPOS: StepTempos = [1.0, 1.047, 1.102, 1.176, 1.269, 1.375, 1.508, 1.67, 1.882, 2.132, 2.477, 2.911, 3.55, 4.267, 4.823];

fn step_for(t: Option<i32>) -> i32 {
    NATIVE_SAMPLE_RATE + t.map_or(NEUTRAL_TUNE, tune) - NEUTRAL_TUNE
}

pub(crate) fn to_dictor_notation(cp1251: &[u8]) -> Vec<u8> {
    let mut s: Vec<u8> = cp1251
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            if c != b'\'' {
                c
            } else if i > 0 && is_russian_vowel(cp1251[i - 1]) {
                b'+'
            } else {
                b' '
            }
        })
        .collect();
    let n = strip_right(&s).len();
    s.truncate(n);
    if s.last().is_some_and(|c| !b".!?,;:".contains(c)) {
        s.push(b'.');
    }
    s
}

#[derive(Debug, Clone)]
pub(crate) struct DictorSynthesizer {
    resources: Arc<Resources>,
    units: UnitSynthesizer,
    front: FrontEnd,
}

impl DictorSynthesizer {
    pub(crate) fn new(resources: Arc<Resources>) -> Self {
        let front = FrontEnd::new(&resources);
        Self { resources, units: UnitSynthesizer::new(), front }
    }
}

impl Synthesizer for DictorSynthesizer {
    fn prepare(&self, text: Vec<u8>) -> Vec<u8> {
        spell_numbers(&text)
    }

    fn chunk_limit(&self) -> usize {
        400
    }

    fn step_tempos(&self) -> &StepTempos {
        &MEASURED_STEP_TEMPOS
    }

    fn preset(&self, _voice: Voice) -> Preset {
        PRESET
    }

    fn speak(&mut self, chunk: &[u8], settings: &Settings, out: &mut Output<'_>) {
        let mut notation = to_dictor_notation(chunk);
        notation.truncate(LONGEST_TEXT);
        let mut resampler = TwoTapResampler::new(step_for(settings.tune));
        let mut pending = Vec::new();
        let timbre = settings.timbre.map_or(PRESET.timbre, level);
        let speed = settings.speed.map_or(PRESET.speed, speed);
        let Self { resources, units, front, .. } = self;
        let resources: &Resources = resources;
        let starts = if out.tracks_words() { word_starts(&notation) } else { Vec::new() };
        let read = front.run(resources, &notation, timbre, speed, &mut |records, range| {
            if records.is_empty() || out.stopped() {
                return;
            }
            let words = &starts[starts.partition_point(|&s| s < range.start)..starts.partition_point(|&s| s < range.end)];
            let begins = out.raw_position() + pending.len() as u64;
            if let Some(&first) = words.first() {
                out.word(first, begins);
            }
            units.render(&resources.units, records, settings.pauses, &mut |pcm| {
                if out.stopped() {
                    return true;
                }
                for &b in pcm {
                    resampler.push(i32::from(widen(b)), &mut pending);
                }
                if pending.len() >= PUSH_THRESHOLD {
                    out.push(&pending);
                    pending.clear();
                    out.flush_audio();
                }
                true
            });
            let ends = out.raw_position() + pending.len() as u64;
            if let (Some(&first), Some(&last)) = (words.first(), words.last()) {
                let span = (range.end.max(last + 1) - first) as u64;
                for &start in &words[1..] {
                    out.word(start, begins + (ends - begins) * (start - first) as u64 / span);
                }
            }
        });
        if !read {
            log::warn!("Диктор could not read a chunk of {} characters and skipped it", chunk.len());
            log::debug!("skipped chunk: {}", to_utf8(chunk));
            return;
        }
        if !pending.is_empty() && !out.stopped() {
            out.push(&pending);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{step_for, to_dictor_notation};
    use crate::cp;

    #[test]
    fn stress_marks_become_dictor_notation() {
        assert_eq!(to_dictor_notation(cp!("мо'локо' 'x  ")), cp!("мо+локо+  x.").to_vec());
        assert_eq!(to_dictor_notation(b"ok?"), b"ok?".to_vec());
        assert_eq!(to_dictor_notation(b"  "), Vec::<u8>::new());
    }

    #[test]
    fn neutral_pitch_uses_the_max_reader_playback_rate() {
        assert_eq!(step_for(None), 11_025);
        assert_eq!(step_for(Some(50)), 11_025);
    }
}
