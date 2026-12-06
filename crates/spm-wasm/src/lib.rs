#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::fmt::Display;
use std::rc::Rc;

use js_sys::{Array, Function, Int16Array, Object, Reflect};
use log::{Level, LevelFilter};
use spm::{
    Event, Item, ItemProblem, Outcome, Preset, ResourcePack, Resources, SettingError, SettingKind, Settings, Sink, StopHandle, UserDictionary, Voice,
    find_setting, parse_ssml, setting_catalog,
};
use wasm_bindgen::prelude::*;

fn error(message: impl Display) -> JsValue {
    js_sys::Error::new(&message.to_string()).into()
}

fn setting_error(message: impl Display) -> JsValue {
    let error = js_sys::Error::new(&message.to_string());
    error.set_name("SettingError");
    error.into()
}

fn object(fields: &[(&str, JsValue)]) -> Result<JsValue, JsValue> {
    let object = Object::new();
    for (name, value) in fields {
        Reflect::set(&object, &JsValue::from_str(name), value)?;
    }
    Ok(object.into())
}

fn shown(value: &JsValue) -> String {
    js_sys::JSON::stringify(value).ok().and_then(|text| text.as_string()).unwrap_or_else(|| "a value without JSON form".to_owned())
}

fn optional(value: Option<i32>) -> JsValue {
    value.map_or(JsValue::NULL, JsValue::from)
}

fn voice_of(value: &JsValue) -> Result<Voice, JsValue> {
    if let Some(text) = value.as_string() {
        return Voice::find(&text).ok_or_else(|| setting_error(format!("unknown voice {text:?}")));
    }
    integer(value).and_then(Voice::from_index).ok_or_else(|| setting_error(format!("unknown voice {}", shown(value))))
}

#[expect(clippy::cast_possible_truncation)]
fn integer(value: &JsValue) -> Option<i32> {
    value.as_f64().filter(|n| n.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(n)).map(|n| n as i32)
}

fn setting_value(name: &str, value: &JsValue) -> Result<i32, JsValue> {
    let info = find_setting(name).ok_or_else(|| setting_error(format!("unknown setting {name}")))?;
    if info.kind == SettingKind::Voice {
        return voice_of(value).map(|v| i32::try_from(v.index()).unwrap_or_default());
    }
    if let Some(flag) = value.as_bool().filter(|_| info.kind == SettingKind::Boolean) {
        return Ok(i32::from(flag));
    }
    if let Some(number) = value.as_f64().filter(|n| n.fract() == 0.0) {
        return integer(value).ok_or_else(|| setting_error(format!("setting {name} is {number}, outside {}..{}", info.minimum, info.maximum)));
    }
    let wanted = if info.kind == SettingKind::Boolean { "a boolean or an integer" } else { "an integer" };
    Err(setting_error(format!("setting {name} takes {wanted}, not {}", shown(value))))
}

fn settings_of(value: &JsValue) -> Result<Settings, JsValue> {
    let mut settings = Settings::default();
    if value.is_undefined() || value.is_null() {
        return Ok(settings);
    }
    let fields = value.dyn_ref::<Object>().filter(|_| !value.is_function()).ok_or_else(|| setting_error("settings must be an object"))?;
    for entry in Object::entries(fields) {
        let entry = Array::from(&entry);
        let name = entry.get(0).as_string().unwrap_or_default();
        let value = entry.get(1);
        let result = if value.is_undefined() || value.is_null() { settings.reset(&name) } else { settings.set(&name, setting_value(&name, &value)?) };
        if let Err(problem) = result {
            return Err(match (problem, find_setting(&name)) {
                (SettingError::OutOfRange, Some(info)) => {
                    setting_error(format!("setting {name} is {}, outside {}..{}", setting_value(&name, &value)?, info.minimum, info.maximum))
                }
                _ => setting_error(format!("unknown setting {name}")),
            });
        }
    }
    Ok(settings)
}

fn problem_error(problem: &ItemProblem) -> JsValue {
    setting_error(problem)
}

fn busy() -> JsValue {
    error("the engine is busy speaking")
}

fn unavailable(slot: &Slot) -> JsValue {
    match slot {
        Slot::Streaming => error("the engine is streaming; finish or close the stream first"),
        _ => error("the engine is closed"),
    }
}

#[expect(clippy::cast_precision_loss)]
fn mark(name: &str, sample: u64) -> Result<JsValue, JsValue> {
    object(&[("name", name.into()), ("sample", JsValue::from(sample as f64))])
}

fn preset_object(preset: Preset) -> Result<JsValue, JsValue> {
    object(&[("speed", preset.speed.into()), ("timbre", preset.timbre.into()), ("melody", optional(preset.melody))])
}

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = r#"
export type SettingValue = number | boolean | string | null | undefined;
export type Settings = { [name: string]: SettingValue };
export type LogLevel = "debug" | "info" | "warning" | "error";
export interface VoiceInfo { index: number; id: string; name: string }
export interface SettingInfo { name: string; description: string; kind: "integer" | "boolean" | "voice"; minimum: number; maximum: number; default: number | null }
export interface Preset { speed: number; timbre: number; melody: number | null }
export interface Mark { name: string; sample: number }
"#;

#[wasm_bindgen]
#[must_use]
pub fn version() -> String {
    spm::VERSION.to_owned()
}

#[wasm_bindgen(js_name = sampleRate)]
#[must_use]
pub fn sample_rate() -> u32 {
    spm::SAMPLE_RATE
}

#[wasm_bindgen(unchecked_return_type = "VoiceInfo[]")]
pub fn voices() -> Result<Array, JsValue> {
    Voice::all()
        .iter()
        .map(|v| object(&[("index", JsValue::from(u32::try_from(v.voice.index()).unwrap_or_default())), ("id", v.id.into()), ("name", v.name.into())]))
        .collect()
}

#[wasm_bindgen(js_name = settingInfos, unchecked_return_type = "SettingInfo[]")]
pub fn setting_infos() -> Result<Array, JsValue> {
    let defaults = Settings::default();
    setting_catalog()
        .iter()
        .map(|info| {
            let kind = info.kind.name();
            object(&[
                ("name", info.name.into()),
                ("description", info.description.into()),
                ("kind", kind.into()),
                ("minimum", info.minimum.into()),
                ("maximum", info.maximum.into()),
                ("default", optional(defaults.get(info.name).ok().flatten())),
            ])
        })
        .collect()
}

thread_local! {
    static LOG_HANDLER: RefCell<Option<Function>> = const { RefCell::new(None) };
}

fn forward(level: Level, message: &str) {
    let level = match level {
        Level::Error => "error",
        Level::Warn => "warning",
        Level::Info => "info",
        Level::Debug | Level::Trace => "debug",
    };
    LOG_HANDLER.with_borrow(|handler| {
        if let Some(handler) = handler {
            drop(handler.call2(&JsValue::NULL, &level.into(), &message.into()));
        }
    });
}

#[wasm_bindgen(js_name = setLog)]
#[expect(clippy::needless_pass_by_value)]
pub fn set_log(
    #[wasm_bindgen(unchecked_optional_param_type = "(level: LogLevel, message: string) => void")] handler: Option<Function>,
    #[wasm_bindgen(unchecked_optional_param_type = "LogLevel")] level: Option<String>,
) -> Result<(), JsValue> {
    let filter = match level.as_deref().unwrap_or("info") {
        "debug" => LevelFilter::Debug,
        "info" => LevelFilter::Info,
        "warning" => LevelFilter::Warn,
        "error" => LevelFilter::Error,
        other => return Err(error(format!("unknown log level {other:?}"))),
    };
    let filter = if handler.is_some() { filter } else { LevelFilter::Off };
    LOG_HANDLER.with_borrow_mut(|h| *h = handler);
    spm::forward_log(forward, filter);
    Ok(())
}

#[wasm_bindgen]
#[derive(Debug, Clone, Default)]
pub struct Utterance(spm::Utterance);

impl Utterance {
    fn checked(&mut self, item: Item) -> Result<(), JsValue> {
        self.0.try_add(item).map(|_| ()).map_err(|p| problem_error(&p))
    }
}

#[wasm_bindgen]
impl Utterance {
    #[wasm_bindgen(constructor)]
    #[must_use]
    #[expect(clippy::needless_pass_by_value)]
    pub fn new(text: Option<String>) -> Self {
        Self(text.as_deref().map_or_else(spm::Utterance::new, spm::Utterance::from_text))
    }

    #[wasm_bindgen(js_name = fromSsml)]
    pub fn from_ssml(ssml: &str) -> Result<Self, JsValue> {
        parse_ssml(ssml).map(Self).map_err(error)
    }

    pub fn text(&mut self, text: &str) {
        self.0.text(text);
    }

    pub fn mark(&mut self, name: &str) {
        self.0.mark(name);
    }

    pub fn spell(&mut self, text: &str) {
        self.0.spell(text);
    }

    pub fn pause(&mut self, milliseconds: i32) -> Result<(), JsValue> {
        self.checked(Item::Break(milliseconds))
    }

    pub fn set(&mut self, name: &str, #[wasm_bindgen(unchecked_param_type = "number | boolean | string")] value: &JsValue) -> Result<(), JsValue> {
        let value = setting_value(name, value)?;
        self.checked(Item::Change { setting: name.to_owned(), value: Some(value) })
    }

    pub fn reset(&mut self, name: &str) -> Result<(), JsValue> {
        self.checked(Item::Change { setting: name.to_owned(), value: None })
    }

    pub fn adjust(&mut self, name: &str, percent: i32) -> Result<(), JsValue> {
        self.checked(Item::Adjust { setting: name.to_owned(), percent })
    }

    pub fn push(&mut self) {
        self.0.push();
    }

    pub fn pop(&mut self) {
        self.0.pop();
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn length(&self) -> usize {
        self.0.items().len()
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone)]
pub struct Dictionary(UserDictionary);

#[wasm_bindgen]
impl Dictionary {
    #[wasm_bindgen(constructor)]
    pub fn new(text: &str) -> Result<Self, JsValue> {
        UserDictionary::parse(text).map(Self).map_err(error)
    }

    #[must_use]
    pub fn apply(&self, text: &str) -> String {
        self.0.apply(text)
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn length(&self) -> usize {
        self.0.len()
    }
}

#[derive(Debug)]
enum Slot {
    Ready(Box<spm::Engine>),
    Streaming,
    Closed,
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct Engine {
    slot: Rc<RefCell<Slot>>,
    stop: StopHandle,
    presets: Vec<Preset>,
}

impl Engine {
    fn with<T>(&self, action: impl FnOnce(&mut spm::Engine) -> Result<T, JsValue>) -> Result<T, JsValue> {
        let mut slot = self.slot.try_borrow_mut().map_err(|_| busy())?;
        match &mut *slot {
            Slot::Ready(engine) => action(engine),
            other => Err(unavailable(other)),
        }
    }
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(pack: Vec<u8>) -> Result<Self, JsValue> {
        let pack = ResourcePack::parse(pack).map_err(error)?;
        let engine = spm::Engine::new(Resources::from_pack(&pack).map_err(error)?);
        let presets = Voice::all().iter().map(|v| engine.preset(v.voice)).collect();
        Ok(Self { slot: Rc::new(RefCell::new(Slot::Ready(Box::new(engine)))), stop: StopHandle::new(), presets })
    }

    pub fn render(&self, utterance: &Utterance, #[wasm_bindgen(unchecked_optional_param_type = "Settings")] settings: &JsValue) -> Result<Vec<i16>, JsValue> {
        let settings = settings_of(settings)?;
        self.with(|engine| {
            self.stop.clear();
            let mut samples = Vec::new();
            let mut audio = |chunk: &[i16]| {
                samples.extend_from_slice(chunk);
                true
            };
            engine.speak(&utterance.0, &settings, Sink::new(&mut audio).stop(&self.stop)).map_err(error)?;
            Ok(samples)
        })
    }

    #[expect(clippy::needless_pass_by_value)]
    pub fn speak(
        &self,
        utterance: &Utterance,
        #[wasm_bindgen(unchecked_optional_param_type = "Settings")] settings: &JsValue,
        #[wasm_bindgen(js_name = onAudio, unchecked_optional_param_type = "(chunk: Int16Array) => unknown")] on_audio: Option<Function>,
        #[wasm_bindgen(js_name = onMark, unchecked_optional_param_type = "(name: string, sample: number) => void")] on_mark: Option<Function>,
    ) -> Result<bool, JsValue> {
        let settings = settings_of(settings)?;
        self.with(|engine| {
            self.stop.clear();
            let failure = RefCell::new(None);
            let mut audio = |chunk: &[i16]| {
                let Some(on_audio) = &on_audio else { return true };
                match on_audio.call1(&JsValue::NULL, &Int16Array::from(chunk)) {
                    Ok(answer) => answer != JsValue::FALSE,
                    Err(e) => {
                        failure.borrow_mut().get_or_insert(e);
                        false
                    }
                }
            };
            let mut marks = |name: &str, sample: u64| {
                let Some(on_mark) = &on_mark else { return };
                #[expect(clippy::cast_precision_loss)]
                let sample = JsValue::from(sample as f64);
                if let Err(e) = on_mark.call2(&JsValue::NULL, &name.into(), &sample) {
                    failure.borrow_mut().get_or_insert(e);
                    self.stop.stop();
                }
            };
            let outcome = engine.speak(&utterance.0, &settings, Sink::new(&mut audio).marks(&mut marks).stop(&self.stop)).map_err(error)?;
            match failure.into_inner() {
                Some(e) => Err(e),
                None => Ok(outcome == Outcome::Completed),
            }
        })
    }

    pub fn start(&self, utterance: &Utterance, #[wasm_bindgen(unchecked_optional_param_type = "Settings")] settings: &JsValue) -> Result<Stream, JsValue> {
        let settings = settings_of(settings)?;
        let mut slot = self.slot.try_borrow_mut().map_err(|_| busy())?;
        let engine = match std::mem::replace(&mut *slot, Slot::Streaming) {
            Slot::Ready(engine) => engine,
            other => {
                let failure = unavailable(&other);
                *slot = other;
                return Err(failure);
            }
        };
        self.stop.clear();
        match spm::Stream::start(engine, &utterance.0, &settings, Some(&self.stop)) {
            Ok(stream) => Ok(Stream { inner: Some(stream), slot: Rc::clone(&self.slot), outcome: None }),
            Err((engine, e)) => {
                *slot = Slot::Ready(engine);
                Err(error(e))
            }
        }
    }

    pub fn stress(&self, text: &str) -> Result<String, JsValue> {
        self.with(|engine| Ok(engine.stress(text)))
    }

    #[wasm_bindgen(js_name = resetState)]
    pub fn reset_state(&self) -> Result<(), JsValue> {
        self.with(|engine| {
            engine.reset_state();
            Ok(())
        })
    }

    #[wasm_bindgen(js_name = addDictionary)]
    pub fn add_dictionary(&self, dictionary: &Dictionary) -> Result<(), JsValue> {
        self.with(|engine| {
            engine.add_dictionary(dictionary.0.clone());
            Ok(())
        })
    }

    #[wasm_bindgen(js_name = clearDictionaries)]
    pub fn clear_dictionaries(&self) -> Result<(), JsValue> {
        self.with(|engine| {
            engine.clear_dictionaries();
            Ok(())
        })
    }

    #[wasm_bindgen(unchecked_return_type = "Preset")]
    pub fn preset(&self, #[wasm_bindgen(unchecked_param_type = "number | string")] voice: &JsValue) -> Result<JsValue, JsValue> {
        let voice = voice_of(voice)?;
        preset_object(self.presets[Voice::all().iter().position(|v| v.voice == voice).unwrap_or_default()])
    }

    pub fn stop(&self) {
        self.stop.stop();
    }

    pub fn close(&self) {
        self.stop.stop();
        if let Ok(mut slot) = self.slot.try_borrow_mut() {
            *slot = Slot::Closed;
        }
    }
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct Stream {
    inner: Option<spm::Stream<Box<spm::Engine>>>,
    slot: Rc<RefCell<Slot>>,
    outcome: Option<Outcome>,
}

impl Stream {
    fn finish(&mut self, outcome: Option<Outcome>) {
        let Some(stream) = self.inner.take() else { return };
        self.outcome = stream.outcome().or(outcome);
        let engine = stream.into_engine();
        let mut slot = self.slot.borrow_mut();
        if matches!(*slot, Slot::Streaming) {
            *slot = Slot::Ready(engine);
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.finish(Some(Outcome::Stopped));
    }
}

#[wasm_bindgen]
impl Stream {
    #[wasm_bindgen(unchecked_return_type = "Int16Array | Mark | undefined")]
    pub fn read(&mut self) -> Result<JsValue, JsValue> {
        let Some(stream) = &mut self.inner else { return Ok(JsValue::UNDEFINED) };
        loop {
            match stream.next_event() {
                Some(Event::Audio(chunk)) => return Ok(Int16Array::from(&chunk[..]).into()),
                Some(Event::Mark { name, sample }) => return mark(&name, sample),
                Some(Event::Word(_)) => {}
                None => {
                    self.finish(None);
                    return Ok(JsValue::UNDEFINED);
                }
            }
        }
    }

    #[wasm_bindgen(getter, unchecked_return_type = "\"completed\" | \"stopped\" | undefined")]
    #[must_use]
    pub fn outcome(&self) -> Option<String> {
        self.outcome.map(|o| if o == Outcome::Completed { "completed" } else { "stopped" }.to_owned())
    }

    pub fn close(&mut self) {
        self.finish(Some(Outcome::Stopped));
    }
}
