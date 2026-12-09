#![forbid(unsafe_code)]

use std::cell::RefCell;

use spm::{Engine, Settings, Sink, WordPosition};

use crate::speech::{Fragment, Plan, Position, Prosody, Sentence, plan, sentences};

pub const CHUNK: usize = 1102;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Actions(pub u32);

impl Actions {
    pub const ABORT: Self = Self(1);
    pub const SKIP: Self = Self(2);
    pub const RATE: Self = Self(4);
    pub const VOLUME: Self = Self(8);

    #[must_use]
    pub fn has(self, action: Self) -> bool {
        self.0 & action.0 != 0
    }

    #[must_use]
    pub fn with(self, action: Self, on: bool) -> Self {
        if on { Self(self.0 | action.0) } else { self }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Happening {
    Sentence { sample: u64, offset: u32, length: u32 },
    Word { sample: u64, offset: u32, length: u32 },
    Bookmark { sample: u64, name: String },
}

pub trait Site {
    fn actions(&mut self) -> Actions;
    fn rate(&mut self) -> i32;
    fn volume(&mut self) -> u32;
    fn skip(&mut self) -> i32;
    fn skipped(&mut self, count: i32);
    fn write(&mut self, pcm: &[i16]) -> bool;
    fn happen(&mut self, happening: Happening);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Finish,
    Restart(Position),
}

struct Run<'a> {
    fragments: &'a [Fragment],
    sentences: &'a [Sentence],
    plan: &'a Plan,
    base: u64,
    pushed: u64,
    volume: u32,
    rate: i32,
    current: Option<usize>,
    from: Position,
    retime: bool,
    cut: Option<u64>,
    next: Next,
}

fn sentence_at(sentences: &[Sentence], at: Position) -> Option<usize> {
    sentences.iter().rposition(|s| s.start <= at)
}

fn scaled(samples: &[i16], volume: u32) -> Vec<i16> {
    let volume = i32::try_from(volume.min(100)).unwrap_or(100);
    samples.iter().map(|&s| i16::try_from(i32::from(s) * volume / 100).unwrap_or(s)).collect()
}

impl Run<'_> {
    fn sample(&self, sample: u64) -> u64 {
        self.base + sample
    }

    fn skip(&mut self, site: &mut dyn Site) {
        let wanted = site.skip();
        let here = self.current.or_else(|| self.sentences.iter().position(|s| s.start >= self.from)).unwrap_or(self.sentences.len());
        let target = i64::try_from(here).unwrap_or(0) + i64::from(wanted);
        let last = i64::try_from(self.sentences.len()).unwrap_or(0);
        let target = target.clamp(0, last);
        site.skipped(i32::try_from(target - i64::try_from(here).unwrap_or(0)).unwrap_or(0));
        self.next = usize::try_from(target).ok().and_then(|t| self.sentences.get(t)).map_or(Next::Finish, |s| Next::Restart(s.start));
        self.current = None;
    }

    fn audio(&mut self, site: &mut dyn Site, samples: &[i16]) -> bool {
        for chunk in samples.chunks(CHUNK) {
            let actions = site.actions();
            if actions.has(Actions::ABORT) {
                self.next = Next::Finish;
                return false;
            }
            if actions.has(Actions::SKIP) {
                self.skip(site);
                return false;
            }
            if actions.has(Actions::RATE) {
                let rate = site.rate();
                self.retime |= rate != self.rate;
                self.rate = rate;
            }
            if actions.has(Actions::VOLUME) {
                self.volume = site.volume();
            }
            let room = self.cut.map_or(chunk.len(), |cut| usize::try_from(cut.saturating_sub(self.pushed)).unwrap_or(usize::MAX).min(chunk.len()));
            if room > 0 && !site.write(&scaled(&chunk[..room], self.volume)) {
                self.next = Next::Finish;
                return false;
            }
            self.pushed += room as u64;
            if room < chunk.len() {
                return false;
            }
        }
        true
    }

    fn word(&mut self, site: &mut dyn Site, word: &WordPosition) {
        let Some(Some(source)) = self.plan.sources.get(word.item) else { return };
        if self.cut.is_some() {
            return;
        }
        let fragment = &self.fragments[source.fragment];
        let at = Position { fragment: source.fragment, offset: source.start + word.text.start };
        let sentence = sentence_at(self.sentences, at);
        if sentence != self.current {
            if self.retime && self.current.is_some() {
                self.cut = Some(word.sample);
                self.next = sentence.map_or(Next::Finish, |s| Next::Restart(self.sentences[s].start));
                return;
            }
            if let Some(s) = sentence.map(|s| &self.sentences[s]) {
                let (offset, length) = self.fragments[s.start.fragment].units(s.start.offset..s.end);
                site.happen(Happening::Sentence { sample: self.sample(word.sample), offset, length });
            }
            self.current = sentence;
        }
        let (offset, length) = fragment.units(at.offset..source.start + word.text.end);
        site.happen(Happening::Word { sample: self.sample(word.sample), offset, length });
    }

    fn mark(&mut self, site: &mut dyn Site, name: &str, sample: u64) {
        if self.cut.is_some_and(|cut| sample >= cut) {
            return;
        }
        if let Some(bookmark) = name.parse::<usize>().ok().and_then(|i| self.plan.bookmarks.get(i)) {
            site.happen(Happening::Bookmark { sample: self.sample(sample), name: bookmark.clone() });
        }
    }
}

pub fn speak(engine: &mut Engine, fragments: &[Fragment], settings: &Settings, site: &mut dyn Site) -> Result<(), String> {
    let sentences = sentences(fragments);
    let mut from = Position::default();
    let mut written = 0;
    let mut rate = site.rate();
    let mut volume = site.volume();
    let mut current = None;
    loop {
        let prosody = Prosody { site_rate: rate, preset_timbre: engine.preset(settings.voice).timbre };
        let plan = plan(fragments, from, settings, prosody, &|s, f| engine.pace(s, f));
        if plan.utterance.items().is_empty() {
            return Ok(());
        }
        let run = RefCell::new(Run {
            fragments,
            sentences: &sentences,
            plan: &plan,
            base: written,
            pushed: 0,
            volume,
            rate,
            current,
            from,
            retime: false,
            cut: None,
            next: Next::Finish,
        });
        let site = RefCell::new(&mut *site);
        let mut audio = |samples: &[i16]| run.borrow_mut().audio(&mut **site.borrow_mut(), samples);
        let mut word = |word: &WordPosition| run.borrow_mut().word(&mut **site.borrow_mut(), word);
        let mut mark = |name: &str, sample: u64| run.borrow_mut().mark(&mut **site.borrow_mut(), name, sample);
        engine.speak(&plan.utterance, settings, Sink::new(&mut audio).words(&mut word).marks(&mut mark)).map_err(|e| e.to_string())?;
        let run = run.into_inner();
        written += run.pushed;
        (rate, volume, current) = (run.rate, run.volume, run.current);
        match run.next {
            Next::Finish => return Ok(()),
            Next::Restart(position) => {
                if run.cut.is_some() {
                    current = None;
                }
                from = position;
            }
        }
    }
}
