use std::collections::VecDeque;

use super::SAMPLE_RATE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TrimSettings {
    pub(crate) threshold: i32,
    pub(crate) kept_silence: usize,
}

impl Default for TrimSettings {
    fn default() -> Self {
        Self { threshold: 300, kept_silence: SAMPLE_RATE as usize * 8 / 100 }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SilenceTrimmer {
    settings: TrimSettings,
    started: bool,
    lead: VecDeque<i16>,
    quiet: Vec<i16>,
    dropped: u64,
}

impl SilenceTrimmer {
    pub(crate) fn new(settings: TrimSettings) -> Self {
        Self { settings, ..Self::default() }
    }

    fn loud(&self, s: i16) -> bool {
        i32::from(s).abs() >= self.settings.threshold
    }

    fn keep_lead(&mut self, s: i16) {
        self.lead.push_back(s);
        if self.lead.len() > self.settings.kept_silence {
            self.lead.pop_front();
            self.dropped += 1;
        }
    }

    fn emit_lead(&mut self, emit: &mut impl FnMut(&[i16], u64)) {
        let lead: Vec<i16> = self.lead.drain(..).collect();
        emit(&lead, self.dropped);
    }

    pub(crate) fn push(&mut self, samples: &[i16], mut emit: impl FnMut(&[i16], u64)) {
        let mut i = 0;
        if !self.started {
            while i < samples.len() && !self.loud(samples[i]) {
                self.keep_lead(samples[i]);
                i += 1;
            }
            if i == samples.len() {
                return;
            }
            self.started = true;
            self.emit_lead(&mut emit);
        }
        let mut run = i;
        while i < samples.len() {
            if self.loud(samples[i]) {
                if !self.quiet.is_empty() {
                    emit(&self.quiet, self.dropped);
                    self.quiet.clear();
                    run = i;
                }
            } else {
                if run < i {
                    emit(&samples[run..i], self.dropped);
                }
                run = i + 1;
                self.quiet.push(samples[i]);
            }
            i += 1;
        }
        if run < samples.len() {
            emit(&samples[run..], self.dropped);
        }
    }

    pub(crate) fn finish(&mut self, mut emit: impl FnMut(&[i16], u64)) {
        if !self.started {
            self.emit_lead(&mut emit);
            return;
        }
        emit(&self.quiet[..self.quiet.len().min(self.settings.kept_silence)], self.dropped);
        self.quiet.clear();
    }

    pub(crate) fn release(&mut self, mut emit: impl FnMut(&[i16], u64)) {
        if !self.started {
            self.started = true;
            self.emit_lead(&mut emit);
            return;
        }
        emit(&self.quiet, self.dropped);
        self.quiet.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{SilenceTrimmer, TrimSettings};

    #[test]
    fn keeps_sample_order_and_does_not_depend_on_how_input_is_split() {
        let settings = TrimSettings { threshold: 10, kept_silence: 2 };
        let input: [i16; 13] = [0, 1, 2, 3, 50, 60, 4, 5, 70, 6, 7, 8, 9];
        for piece in 1..=input.len() {
            let mut trimmer = SilenceTrimmer::new(settings);
            let mut out = Vec::new();
            for chunk in input.chunks(piece) {
                trimmer.push(chunk, |s, _| out.extend_from_slice(s));
            }
            trimmer.finish(|s, _| out.extend_from_slice(s));
            assert_eq!(out, [2, 3, 50, 60, 4, 5, 70, 6, 7], "{piece}");
        }
    }
}
