use std::borrow::{BorrowMut, Cow};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use thiserror::Error;

use crate::audio::SAMPLE_RATE;
use crate::audio::output::{ChunkWords, Event, Output, Target};
use crate::audio::trimmer::TrimSettings;
#[cfg(feature = "builtin")]
use crate::builtin::resources::Resources as BuiltinResources;
#[cfg(feature = "builtin")]
use crate::builtin::synthesizer::BuiltinSynthesizer;
#[cfg(feature = "dictor")]
use crate::dictor::front::Resources as DictorResources;
#[cfg(feature = "dictor")]
use crate::dictor::synthesizer::DictorSynthesizer;
use crate::error::DataError;
use crate::pack::ResourcePack;
use crate::settings::{InvalidSetting, SettingError, SettingInfo, SettingKind, Settings, find_setting};
use crate::stress::{Data, Dictionary};
use crate::synthesis::levels::{NEUTRAL_TUNE, TUNE_UNIT};
use crate::synthesis::rate::{TOP_RATE, choose_rate, rate_of_step};
use crate::synthesis::{Preset, Synthesizer};
use crate::text::cp1251::to_utf8;
use crate::text::dictionary::UserDictionary;
use crate::text::latin::read_latin;
use crate::text::reading::{ReadingOptions, apply_reading};
use crate::text::segmenter::split_chunks;
use crate::text::spelling::spell;
use crate::text::unicode::to_cp1251;
use crate::text::words::WordMap;
use crate::utterance::{Item, Utterance};
use crate::voice::Voice;

const WHOLE_UTTERANCE: [&str; 3] = ["trim", "trim_threshold", "trim_silence"];

#[derive(Debug)]
pub struct Resources {
    stress: Arc<Data>,
    #[cfg(feature = "builtin")]
    builtin: Arc<BuiltinResources>,
    #[cfg(feature = "dictor")]
    dictor: Arc<DictorResources>,
}

impl Resources {
    pub fn load(path: &Path) -> Result<Arc<Self>, DataError> {
        Self::from_pack(&ResourcePack::load(path)?)
    }

    #[cfg(feature = "embedded-pack")]
    pub fn embedded() -> Result<Arc<Self>, DataError> {
        Self::from_pack(&ResourcePack::embedded()?)
    }

    pub fn from_pack(pack: &ResourcePack) -> Result<Arc<Self>, DataError> {
        Ok(Arc::new(Self {
            stress: Arc::new(Data::new(pack)?),
            #[cfg(feature = "builtin")]
            builtin: Arc::new(BuiltinResources::new(pack)?),
            #[cfg(feature = "dictor")]
            dictor: Arc::new(DictorResources::new(pack)?),
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Stopped,
}

#[derive(Debug, Clone, Default)]
pub struct StopHandle(Arc<AtomicBool>);

impl StopHandle {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.0.store(false, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

pub use crate::audio::output::{AudioSink, MarkSink, WordSink};

#[expect(missing_debug_implementations)]
pub struct Sink<'a> {
    audio: &'a mut AudioSink<'a>,
    mark: Option<&'a mut MarkSink<'a>>,
    word: Option<&'a mut WordSink<'a>>,
    stop: Option<&'a StopHandle>,
}

impl<'a> Sink<'a> {
    pub fn new(audio: &'a mut AudioSink<'a>) -> Self {
        Self { audio, mark: None, word: None, stop: None }
    }

    #[must_use]
    pub fn words(mut self, word: &'a mut WordSink<'a>) -> Self {
        self.word = Some(word);
        self
    }

    #[must_use]
    pub fn marks(mut self, mark: &'a mut MarkSink<'a>) -> Self {
        self.mark = Some(mark);
        self
    }

    #[must_use]
    pub fn stop(mut self, stop: &'a StopHandle) -> Self {
        self.stop = Some(stop);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ItemProblem {
    #[error("a break of {0} ms is outside 0..{longest}", longest = Utterance::LONGEST_BREAK)]
    BreakOutOfRange(i32),
    #[error("{0} applies to the whole utterance and cannot change within it")]
    WholeUtterance(String),
    #[error("unknown setting {0}")]
    UnknownSetting(String),
    #[error("setting {name} is {value}, outside {minimum}..{maximum}")]
    OutOfRange { name: String, value: i32, minimum: i32, maximum: i32 },
    #[error("setting {0} is not a number and cannot be adjusted")]
    NotANumber(String),
    #[error("an adjustment of {name} by {percent}% is outside -{largest}..{largest}", largest = Utterance::LARGEST_ADJUSTMENT)]
    AdjustmentOutOfRange { name: String, percent: i32 },
    #[error("pop without a matching push")]
    PopWithoutPush,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UtteranceError {
    #[error(transparent)]
    Settings(#[from] InvalidSetting),
    #[error("item {index}: {problem}")]
    Item { index: usize, problem: ItemProblem },
}

fn apply(settings: &mut Settings, setting: &str, value: Option<i32>) -> Result<(), SettingError> {
    match value {
        Some(v) => settings.set(setting, v),
        None => settings.reset(setting),
    }
}

fn change_problem(error: SettingError, setting: &str, value: Option<i32>) -> ItemProblem {
    match (error, find_setting(setting)) {
        (SettingError::OutOfRange, Some(info)) => {
            ItemProblem::OutOfRange { name: setting.to_owned(), value: value.unwrap_or(0), minimum: info.minimum, maximum: info.maximum }
        }
        _ => ItemProblem::UnknownSetting(setting.to_owned()),
    }
}

fn adjust_problem(setting: &str, percent: i32) -> Option<ItemProblem> {
    match find_setting(setting) {
        None => Some(ItemProblem::UnknownSetting(setting.to_owned())),
        Some(info) if info.kind != SettingKind::Integer => Some(ItemProblem::NotANumber(setting.to_owned())),
        Some(_) if percent.abs() > Utterance::LARGEST_ADJUSTMENT => Some(ItemProblem::AdjustmentOutOfRange { name: setting.to_owned(), percent }),
        Some(_) => None,
    }
}

impl Item {
    #[must_use]
    pub fn problem(&self) -> Option<ItemProblem> {
        match self {
            Item::Break(ms) if !(0..=Utterance::LONGEST_BREAK).contains(ms) => Some(ItemProblem::BreakOutOfRange(*ms)),
            Item::Change { setting, value } => apply(&mut Settings::default(), setting, *value).err().map(|e| change_problem(e, setting, *value)),
            Item::Adjust { setting, percent } => adjust_problem(setting, *percent),
            _ => None,
        }
    }
}

impl Utterance {
    pub fn try_add(&mut self, item: Item) -> Result<&mut Self, ItemProblem> {
        match item.problem() {
            Some(problem) => Err(problem),
            None => Ok(self.add(item)),
        }
    }

    pub fn check(&self, settings: &Settings) -> Result<(), UtteranceError> {
        check(self, settings)
    }
}

fn problem(item: &Item, current: &mut Settings, saved: &mut Vec<Settings>) -> Option<ItemProblem> {
    match item {
        Item::Break(ms) if !(0..=Utterance::LONGEST_BREAK).contains(ms) => Some(ItemProblem::BreakOutOfRange(*ms)),
        Item::Change { setting, .. } if WHOLE_UTTERANCE.contains(&setting.as_str()) => Some(ItemProblem::WholeUtterance(setting.clone())),
        Item::Change { setting, value } => apply(current, setting, *value).err().map(|e| change_problem(e, setting, *value)),
        Item::Adjust { setting, percent } => adjust_problem(setting, *percent),
        Item::Push => {
            saved.push(current.clone());
            None
        }
        Item::Pop => match saved.pop() {
            Some(previous) => {
                *current = previous;
                None
            }
            None => Some(ItemProblem::PopWithoutPush),
        },
        _ => None,
    }
}

fn check(utterance: &Utterance, settings: &Settings) -> Result<(), UtteranceError> {
    settings.validate()?;
    let mut current = settings.clone();
    let mut saved = Vec::new();
    for (i, item) in utterance.items().iter().enumerate() {
        if let Some(problem) = problem(item, &mut current, &mut saved) {
            return Err(UtteranceError::Item { index: i + 1, problem });
        }
    }
    Ok(())
}

fn trimming(settings: &Settings) -> Option<TrimSettings> {
    settings.trim.then(|| TrimSettings {
        threshold: settings.trim_threshold,
        kept_silence: usize::try_from(settings.trim_silence).unwrap_or(0) * SAMPLE_RATE as usize / 1000,
    })
}

#[derive(Debug)]
struct Stages {
    stress: Dictionary,
    #[cfg(feature = "builtin")]
    builtin: BuiltinSynthesizer,
    #[cfg(feature = "dictor")]
    dictor: DictorSynthesizer,
}

macro_rules! select {
    ($stages:expr, $voice:expr, $($borrow:tt)+) => {{
        #[cfg(all(feature = "builtin", feature = "dictor"))]
        let synthesizer: $($borrow)+ dyn Synthesizer = if $voice == Voice::Dictor { $($borrow)+ $stages.dictor } else { $($borrow)+ $stages.builtin };
        #[cfg(all(feature = "builtin", not(feature = "dictor")))]
        let synthesizer: $($borrow)+ dyn Synthesizer = { let _ = $voice; $($borrow)+ $stages.builtin };
        #[cfg(not(feature = "builtin"))]
        let synthesizer: $($borrow)+ dyn Synthesizer = { let _ = $voice; $($borrow)+ $stages.dictor };
        synthesizer
    }};
}

fn built(voice: Voice) -> Voice {
    if voice.is_built() { voice } else { Voice::DEFAULT }
}

impl Stages {
    fn new(r: &Resources) -> Self {
        Self {
            stress: Dictionary::new(Arc::clone(&r.stress)),
            #[cfg(feature = "builtin")]
            builtin: BuiltinSynthesizer::new(Arc::clone(&r.builtin)),
            #[cfg(feature = "dictor")]
            dictor: DictorSynthesizer::new(Arc::clone(&r.dictor)),
        }
    }

    fn synthesizer(&self, voice: Voice) -> &dyn Synthesizer {
        select!(self, voice, &)
    }

    fn synthesizer_mut(&mut self, voice: Voice) -> &mut dyn Synthesizer {
        select!(self, voice, &mut)
    }

    fn prepare_text(&mut self, utf8: &str, source: Option<Source<'_>>, settings: &Settings, out: &mut Output<'_>) -> PendingText {
        let stress = &self.stress;
        let synth: &dyn Synthesizer = select!(self, settings.voice, &);
        let mut effective = settings.clone();
        let mut tempo = f64::from(settings.tempo) / 100.0;
        if let Some(rate) = settings.rate {
            let choice = choose_rate(rate, synth.step_tempos());
            effective.speed = Some(i32::try_from(choice.step).unwrap_or(0));
            tempo *= choice.stretch;
        }
        out.set_tempo(tempo);
        let read = apply_reading(utf8, ReadingOptions { numbers: settings.numbers, markup: settings.markup });
        let mut text = synth.prepare(read_latin(&to_cp1251(&read), settings.latin));
        if settings.stress {
            text = stress.mark_text(&text);
        }
        let chunks: VecDeque<(usize, Vec<u8>)> =
            split_chunks(&text, synth.chunk_limit()).into_iter().map(|chunk| (chunk.as_ptr() as usize - text.as_ptr() as usize, chunk.to_vec())).collect();
        log::debug!("text of {} characters in {} chunks for voice {}", text.len(), chunks.len(), settings.voice.index());
        let words = source.filter(|_| out.tracks_words()).map(|source| {
            let map = match source.form {
                Form::Text => WordMap::new(source.text, &text),
                Form::Spelled => WordMap::whole(source.text),
            };
            (source.item, Arc::new(map))
        });
        PendingText { chunks, settings: effective, words }
    }
}

#[derive(Debug, Clone, Copy)]
enum Form {
    Text,
    Spelled,
}

#[derive(Debug, Clone, Copy)]
struct Source<'s> {
    item: usize,
    text: &'s str,
    form: Form,
}

#[derive(Debug)]
struct PendingText {
    chunks: VecDeque<(usize, Vec<u8>)>,
    settings: Settings,
    words: Option<(usize, Arc<WordMap>)>,
}

#[derive(Debug)]
struct Speech<'i, 'a> {
    items: Cow<'i, [Item]>,
    next: usize,
    current: Settings,
    saved: Vec<Settings>,
    pending: Option<PendingText>,
    out: Output<'a>,
    finished: bool,
}

impl<'i, 'a> Speech<'i, 'a> {
    fn new(items: Cow<'i, [Item]>, settings: &Settings, target: Target<'a>, stop: Option<Arc<AtomicBool>>) -> Self {
        let out = Output::with_target(target, trimming(settings), settings.volume, stop);
        Self { items, next: 0, current: settings.clone(), saved: Vec::new(), pending: None, out, finished: false }
    }

    fn step(&mut self, engine: &mut Engine) -> bool {
        if self.finished {
            return false;
        }
        if let Some(pending) = &mut self.pending {
            if let Some((base, chunk)) = pending.chunks.pop_front().filter(|_| !self.out.stopped()) {
                self.out.set_words(pending.words.as_ref().map(|(item, map)| ChunkWords { item: *item, map: Arc::clone(map), base }));
                engine.stages.synthesizer_mut(pending.settings.voice).speak(&chunk, &pending.settings, &mut self.out);
                self.out.set_words(None);
                if !self.out.stopped() {
                    self.out.flush();
                }
                return true;
            }
            self.pending = None;
        }
        if self.out.stopped() || self.next == self.items.len() {
            self.out.finish();
            self.finished = true;
            return false;
        }
        let index = self.next;
        let item = &self.items[index];
        self.next += 1;
        match item {
            Item::Text(utf8) => {
                let source = Some(Source { item: index, text: utf8, form: Form::Text });
                let pending = if self.current.dictionary && !engine.dictionaries.is_empty() {
                    let replaced = engine.dictionaries.iter().fold(utf8.clone(), |text, d| d.apply(&text));
                    engine.stages.prepare_text(&replaced, source, &self.current, &mut self.out)
                } else {
                    engine.stages.prepare_text(utf8, source, &self.current, &mut self.out)
                };
                self.pending = Some(pending);
            }
            Item::Mark(name) => self.out.mark(name),
            Item::Spell(utf8) => {
                let spelled = Settings { stress: false, ..self.current.clone() };
                let source = Some(Source { item: index, text: utf8, form: Form::Spelled });
                self.pending = Some(engine.stages.prepare_text(&spell(utf8), source, &spelled, &mut self.out));
            }
            Item::Break(ms) => self.out.pause(usize::try_from(*ms).unwrap_or(0) * SAMPLE_RATE as usize / 1000),
            Item::Change { setting, value } => {
                if apply(&mut self.current, setting, *value).is_ok() {
                    self.out.set_volume(self.current.volume);
                }
            }
            Item::Adjust { setting, percent } => {
                engine.adjust(&mut self.current, setting, *percent);
                self.out.set_volume(self.current.volume);
            }
            Item::Push => self.saved.push(self.current.clone()),
            Item::Pop => {
                if let Some(previous) = self.saved.pop() {
                    self.current = previous;
                }
                self.out.set_volume(self.current.volume);
            }
        }
        true
    }

    fn outcome(&self) -> Outcome {
        if self.out.stopped() {
            log::debug!("speech stopped after {} samples", self.out.position());
            return Outcome::Stopped;
        }
        Outcome::Completed
    }
}

#[derive(Debug)]
pub struct Stream<E: BorrowMut<Engine>> {
    engine: E,
    speech: Speech<'static, 'static>,
    outcome: Option<Outcome>,
}

impl<E: BorrowMut<Engine>> Stream<E> {
    pub fn start(mut engine: E, utterance: &Utterance, settings: &Settings, stop: Option<&StopHandle>) -> Result<Self, (E, UtteranceError)> {
        if let Err(e) = engine.borrow_mut().begin(utterance, settings) {
            return Err((engine, e));
        }
        let speech = Speech::new(Cow::Owned(utterance.items().to_vec()), settings, Target::Queue(VecDeque::new()), stop.map(|s| Arc::clone(&s.0)));
        Ok(Self { engine, speech, outcome: None })
    }

    pub fn next_event(&mut self) -> Option<Event> {
        loop {
            if let Some(event) = self.speech.out.next_event() {
                return Some(event);
            }
            if self.outcome.is_some() {
                return None;
            }
            if !self.speech.step(self.engine.borrow_mut()) {
                self.outcome = Some(self.speech.outcome());
            }
        }
    }

    #[must_use]
    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }

    pub fn into_engine(self) -> E {
        self.engine
    }
}

impl<E: BorrowMut<Engine>> Iterator for Stream<E> {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        self.next_event()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    pub rate: Option<i32>,
    pub tempo: i32,
}

const SLOWEST_TEMPO: i32 = 50;
const FASTEST_TEMPO: i32 = 300;

#[derive(Debug)]
pub struct Engine {
    resources: Arc<Resources>,
    stages: Stages,
    dictionaries: Vec<UserDictionary>,
}

impl Engine {
    pub fn open(pack: &Path) -> Result<Self, DataError> {
        Ok(Self::new(Resources::load(pack)?))
    }

    #[must_use]
    pub fn new(resources: Arc<Resources>) -> Self {
        let stages = Stages::new(&resources);
        Self { resources, stages, dictionaries: Vec::new() }
    }

    pub fn speak_text(&mut self, utf8: &str, settings: &Settings, audio: &mut AudioSink<'_>) -> Result<Outcome, UtteranceError> {
        self.speak(&Utterance::from_text(utf8), settings, Sink::new(audio))
    }

    pub fn speak(&mut self, utterance: &Utterance, settings: &Settings, sink: Sink<'_>) -> Result<Outcome, UtteranceError> {
        self.begin(utterance, settings)?;
        let Sink { audio, mark, word, stop } = sink;
        let target = Target::Callback { audio, mark, word };
        let mut speech = Speech::new(Cow::Borrowed(utterance.items()), settings, target, stop.map(|s| Arc::clone(&s.0)));
        while speech.step(self) {}
        Ok(speech.outcome())
    }

    pub fn start(&mut self, utterance: &Utterance, settings: &Settings, stop: Option<&StopHandle>) -> Result<Stream<&mut Self>, UtteranceError> {
        Stream::start(self, utterance, settings, stop).map_err(|(_, e)| e)
    }

    fn begin(&mut self, utterance: &Utterance, settings: &Settings) -> Result<(), UtteranceError> {
        if let Err(e) = check(utterance, settings) {
            log::warn!("utterance rejected: {e}");
            return Err(e);
        }
        log::debug!("utterance of {} items", utterance.items().len());
        if settings.fresh {
            self.reset_state();
        }
        Ok(())
    }

    fn effective(&self, settings: &Settings, info: &SettingInfo) -> i32 {
        if let Ok(Some(value)) = settings.get(info.name) {
            return value;
        }
        let voice = built(settings.voice);
        let synth = self.stages.synthesizer(voice);
        let preset = synth.preset(voice);
        match info.name {
            "rate" => rate_of_step(settings.speed.unwrap_or(preset.speed), synth.step_tempos()),
            "speed" => preset.speed,
            "timbre" => preset.timbre,
            "melody" if preset.melody.is_some() => preset.melody.unwrap_or_default(),
            "tune" => NEUTRAL_TUNE / TUNE_UNIT,
            _ => info.fallback.unwrap_or(i32::midpoint(info.minimum, info.maximum)),
        }
    }

    fn adjust(&self, settings: &mut Settings, setting: &str, percent: i32) {
        let Some(info) = find_setting(setting) else { return };
        let span = percent * (info.maximum - info.minimum);
        let delta = (span + if span >= 0 { 50 } else { -50 }) / 100;
        let value = (self.effective(settings, info) + delta).clamp(info.minimum, info.maximum);
        if settings.set(info.name, value).is_err() {
            log::warn!("cannot adjust {}", info.name);
        }
    }

    #[must_use]
    #[expect(clippy::cast_possible_truncation)]
    pub fn pace(&self, settings: &Settings, factor: f64) -> Pace {
        let unchanged = Pace { rate: settings.rate, tempo: settings.tempo };
        if !factor.is_finite() || factor <= 0.0 || (factor - 1.0).abs() < 1e-9 {
            return unchanged;
        }
        let Some(info) = find_setting("rate") else { return unchanged };
        let tempos = self.stages.synthesizer(settings.voice).step_tempos();
        let span = (tempos[tempos.len() - 1] / tempos[0]).ln();
        let target = f64::from(self.effective(settings, info)) + f64::from(TOP_RATE) * factor.ln() / span;
        let rate = target.clamp(0.0, f64::from(TOP_RATE));
        let stretch = ((target - rate) / f64::from(TOP_RATE) * span).exp();
        let tempo = (f64::from(settings.tempo) * stretch).round().clamp(f64::from(SLOWEST_TEMPO), f64::from(FASTEST_TEMPO)) as i32;
        Pace { rate: Some(rate.round() as i32), tempo }
    }

    #[must_use]
    pub fn stress(&self, utf8: &str) -> String {
        to_utf8(&self.stages.stress.mark_text(&to_cp1251(utf8)))
    }

    pub fn reset_state(&mut self) {
        self.stages = Stages::new(&self.resources);
    }

    pub fn add_dictionary(&mut self, dictionary: UserDictionary) {
        self.dictionaries.push(dictionary);
    }

    pub fn clear_dictionaries(&mut self) {
        self.dictionaries.clear();
    }

    #[must_use]
    pub fn preset(&self, voice: Voice) -> Preset {
        let voice = built(voice);
        self.stages.synthesizer(voice).preset(voice)
    }
}
