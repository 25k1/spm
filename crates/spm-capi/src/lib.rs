#![allow(unsafe_code)]

use std::cell::{RefCell, UnsafeCell};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Mutex, OnceLock, RwLock};

use log::{Level, LevelFilter};
use spm::{
    Engine, Event, Item, ItemProblem, Outcome, SettingKind, Settings, Sink, StopHandle, Stream, UserDictionary, Utterance, Voice, find_setting, parse_ssml,
    setting_catalog,
};

pub const SPM_SAMPLE_RATE: c_int = 22050;

pub const SPM_OK: c_int = 0;
pub const SPM_STOPPED: c_int = 1;
pub const SPM_UNSET: c_int = 2;
pub const SPM_ERROR: c_int = -1;
pub const SPM_INVALID_ARGUMENT: c_int = -2;
pub const SPM_UNKNOWN_SETTING: c_int = -3;
pub const SPM_OUT_OF_RANGE: c_int = -4;
pub const SPM_INTERNAL_ERROR: c_int = -5;

pub const SPM_KIND_INTEGER: c_int = 0;
pub const SPM_KIND_BOOLEAN: c_int = 1;
pub const SPM_KIND_VOICE: c_int = 2;

pub const SPM_EVENT_AUDIO: c_int = 1;
pub const SPM_EVENT_MARK: c_int = 2;

pub const SPM_LOG_DEBUG: c_int = 0;
pub const SPM_LOG_INFO: c_int = 1;
pub const SPM_LOG_WARNING: c_int = 2;
pub const SPM_LOG_ERROR: c_int = 3;

pub type SpmAudioCallback = Option<unsafe extern "C" fn(user: *mut c_void, samples: *const i16, count: usize) -> c_int>;
pub type SpmMarkCallback = Option<unsafe extern "C" fn(user: *mut c_void, name: *const c_char, sample: u64)>;
pub type SpmLogCallback = Option<unsafe extern "C" fn(user: *mut c_void, level: c_int, message: *const c_char)>;

#[repr(C)]
#[derive(Debug)]
pub struct SpmSettingInfo {
    pub name: *const c_char,
    pub description: *const c_char,
    pub kind: c_int,
    pub minimum: c_int,
    pub maximum: c_int,
    pub has_default: c_int,
    pub default_value: c_int,
}

#[repr(C)]
#[derive(Debug)]
pub struct SpmEvent {
    pub kind: c_int,
    pub samples: *const i16,
    pub count: usize,
    pub name: *const c_char,
    pub sample: u64,
}

#[derive(Debug)]
pub struct SpmSettings(Settings);

#[derive(Debug)]
pub struct SpmUtterance(Utterance);

#[derive(Debug)]
pub struct SpmDictionary(UserDictionary);

#[derive(Debug)]
struct EngineState {
    engine: Engine,
    stressed: CString,
}

#[derive(Debug)]
pub struct SpmEngine {
    state: UnsafeCell<EngineState>,
    stop: Mutex<StopHandle>,
    presets: Vec<spm::Preset>,
}

#[derive(Debug)]
pub struct SpmStream {
    stream: Stream<&'static mut Engine>,
    current: Option<Event>,
    name: CString,
}

struct Failure {
    code: c_int,
    message: String,
}

impl Failure {
    fn new(code: c_int, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    fn error(message: &impl ToString) -> Self {
        Self::new(SPM_ERROR, message.to_string())
    }
}

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn c_string(text: &str) -> CString {
    CString::new(text.replace('\0', " ")).unwrap_or_default()
}

fn remember(message: &str) {
    LAST_ERROR.with_borrow_mut(|e| *e = c_string(message));
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let text = payload.downcast_ref::<&str>().copied().or_else(|| payload.downcast_ref::<String>().map(String::as_str)).unwrap_or("unknown panic");
    format!("internal error: {text}")
}

fn guarded<T>(fallback: impl FnOnce(c_int) -> T, body: impl FnOnce() -> Result<T, Failure>) -> T {
    let failure = match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok(value)) => return value,
        Ok(Err(failure)) => failure,
        Err(payload) => Failure::new(SPM_INTERNAL_ERROR, panic_message(payload.as_ref())),
    };
    remember(&failure.message);
    fallback(failure.code)
}

fn status(body: impl FnOnce() -> Result<c_int, Failure>) -> c_int {
    guarded(|code| code, body)
}

fn created<T>(body: impl FnOnce() -> Result<T, Failure>) -> *mut T {
    guarded(|_| std::ptr::null_mut(), || body().map(|value| Box::into_raw(Box::new(value))))
}

fn text(pointer: *const c_char, what: &str) -> Result<String, Failure> {
    if pointer.is_null() {
        return Err(Failure::new(SPM_INVALID_ARGUMENT, format!("{what} is null")));
    }
    Ok(unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned())
}

fn object<'a, T>(pointer: *const T, what: &str) -> Result<&'a T, Failure> {
    unsafe { pointer.as_ref() }.ok_or_else(|| Failure::new(SPM_INVALID_ARGUMENT, format!("{what} is null")))
}

fn object_mut<'a, T>(pointer: *mut T, what: &str) -> Result<&'a mut T, Failure> {
    unsafe { pointer.as_mut() }.ok_or_else(|| Failure::new(SPM_INVALID_ARGUMENT, format!("{what} is null")))
}

fn release<T>(pointer: *mut T) {
    if !pointer.is_null() {
        drop(unsafe { Box::from_raw(pointer) });
    }
}

fn setting_status(result: Result<(), spm::SettingError>, name: &str) -> Result<c_int, Failure> {
    match result {
        Ok(()) => Ok(SPM_OK),
        Err(spm::SettingError::UnknownName) => Err(Failure::new(SPM_UNKNOWN_SETTING, format!("unknown setting {name}"))),
        Err(spm::SettingError::OutOfRange) => {
            let range = find_setting(name).map_or_default(|i| format!(", outside {}..{}", i.minimum, i.maximum));
            Err(Failure::new(SPM_OUT_OF_RANGE, format!("value for {name} is out of range{range}")))
        }
    }
}

static VERSION: &CStr = match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
    Ok(v) => v,
    Err(_) => panic!(),
};

fn voice_strings() -> &'static [(CString, CString)] {
    static STRINGS: OnceLock<Vec<(CString, CString)>> = OnceLock::new();
    STRINGS.get_or_init(|| Voice::all().iter().map(|v| (c_string(v.id), c_string(v.name))).collect())
}

fn setting_strings() -> &'static [(CString, CString)] {
    static STRINGS: OnceLock<Vec<(CString, CString)>> = OnceLock::new();
    STRINGS.get_or_init(|| setting_catalog().iter().map(|s| (c_string(s.name), c_string(s.description))).collect())
}

struct Forward {
    callback: SpmLogCallback,
    user: usize,
}

static LOG_TARGET: RwLock<Option<Forward>> = RwLock::new(None);

fn forward(level: Level, message: &str) {
    let Ok(target) = LOG_TARGET.read() else { return };
    let Some(Forward { callback: Some(callback), user }) = target.as_ref() else { return };
    let level = match level {
        Level::Error => SPM_LOG_ERROR,
        Level::Warn => SPM_LOG_WARNING,
        Level::Info => SPM_LOG_INFO,
        Level::Debug | Level::Trace => SPM_LOG_DEBUG,
    };
    let message = c_string(message);
    unsafe { callback(*user as *mut c_void, level, message.as_ptr()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_version() -> *const c_char {
    VERSION.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_last_error() -> *const c_char {
    LAST_ERROR.with_borrow(|e| e.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_set_log(callback: SpmLogCallback, user: *mut c_void, minimum_level: c_int) -> c_int {
    status(|| {
        let filter = match minimum_level {
            _ if callback.is_none() => LevelFilter::Off,
            SPM_LOG_DEBUG => LevelFilter::Debug,
            SPM_LOG_INFO => LevelFilter::Info,
            SPM_LOG_WARNING => LevelFilter::Warn,
            SPM_LOG_ERROR => LevelFilter::Error,
            _ => return Err(Failure::new(SPM_OUT_OF_RANGE, format!("log level {minimum_level} is outside {SPM_LOG_DEBUG}..{SPM_LOG_ERROR}"))),
        };
        *LOG_TARGET.write().map_err(|_| Failure::error(&"the log callback is unavailable"))? = Some(Forward { callback, user: user as usize });
        spm::forward_log(forward, filter);
        Ok(SPM_OK)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_voice_count() -> c_int {
    c_int::try_from(Voice::all().len()).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_voice_id(voice: c_int) -> *const c_char {
    usize::try_from(voice).ok().and_then(|i| voice_strings().get(i)).map_or(std::ptr::null(), |s| s.0.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_voice_name(voice: c_int) -> *const c_char {
    usize::try_from(voice).ok().and_then(|i| voice_strings().get(i)).map_or(std::ptr::null(), |s| s.1.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_setting_count() -> c_int {
    c_int::try_from(setting_catalog().len()).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_setting_at(index: c_int, info: *mut SpmSettingInfo) -> c_int {
    status(|| {
        let out = object_mut(info, "info")?;
        let i = usize::try_from(index)
            .ok()
            .filter(|&i| i < setting_catalog().len())
            .ok_or_else(|| Failure::new(SPM_INVALID_ARGUMENT, format!("no setting {index}")))?;
        let setting = &setting_catalog()[i];
        let strings = &setting_strings()[i];
        *out = SpmSettingInfo {
            name: strings.0.as_ptr(),
            description: strings.1.as_ptr(),
            kind: match setting.kind {
                SettingKind::Integer => SPM_KIND_INTEGER,
                SettingKind::Boolean => SPM_KIND_BOOLEAN,
                SettingKind::Voice => SPM_KIND_VOICE,
            },
            minimum: setting.minimum,
            maximum: setting.maximum,
            has_default: c_int::from(setting.fallback.is_some()),
            default_value: setting.fallback.unwrap_or(0),
        };
        Ok(SPM_OK)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_setting_find(name: *const c_char) -> c_int {
    status(|| {
        let name = text(name, "name")?;
        setting_catalog()
            .iter()
            .position(|s| s.name == name)
            .and_then(|i| c_int::try_from(i).ok())
            .ok_or_else(|| Failure::new(SPM_UNKNOWN_SETTING, format!("unknown setting {name}")))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_settings_new() -> *mut SpmSettings {
    created(|| Ok(SpmSettings(Settings::default())))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_settings_clone(settings: *const SpmSettings) -> *mut SpmSettings {
    created(|| Ok(SpmSettings(object(settings, "settings")?.0.clone())))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_settings_free(settings: *mut SpmSettings) {
    release(settings);
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_settings_set(settings: *mut SpmSettings, name: *const c_char, value: c_int) -> c_int {
    status(|| {
        let settings = object_mut(settings, "settings")?;
        let name = text(name, "name")?;
        setting_status(settings.0.set(&name, value), &name)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_settings_get(settings: *const SpmSettings, name: *const c_char, value: *mut c_int) -> c_int {
    status(|| {
        let settings = object(settings, "settings")?;
        let out = object_mut(value, "value")?;
        let name = text(name, "name")?;
        match settings.0.get(&name) {
            Ok(Some(v)) => {
                *out = v;
                Ok(SPM_OK)
            }
            Ok(None) => Ok(SPM_UNSET),
            Err(e) => setting_status(Err(e), &name),
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_settings_reset(settings: *mut SpmSettings, name: *const c_char) -> c_int {
    status(|| {
        let settings = object_mut(settings, "settings")?;
        let name = text(name, "name")?;
        setting_status(settings.0.reset(&name), &name)
    })
}

fn utterance_item(utterance: *mut SpmUtterance, add: impl FnOnce(&mut Utterance) -> Result<(), Failure>) -> c_int {
    status(|| {
        add(&mut object_mut(utterance, "utterance")?.0)?;
        Ok(SPM_OK)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_new() -> *mut SpmUtterance {
    created(|| Ok(SpmUtterance(Utterance::new())))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_from_ssml(ssml: *const c_char) -> *mut SpmUtterance {
    created(|| Ok(SpmUtterance(parse_ssml(&text(ssml, "ssml")?).map_err(|e| Failure::error(&e))?)))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_free(utterance: *mut SpmUtterance) {
    release(utterance);
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_text(utterance: *mut SpmUtterance, utf8: *const c_char) -> c_int {
    utterance_item(utterance, |u| {
        u.text(&text(utf8, "text")?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_mark(utterance: *mut SpmUtterance, name: *const c_char) -> c_int {
    utterance_item(utterance, |u| {
        u.mark(&text(name, "name")?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_spell(utterance: *mut SpmUtterance, utf8: *const c_char) -> c_int {
    utterance_item(utterance, |u| {
        u.spell(&text(utf8, "text")?);
        Ok(())
    })
}

fn checked(utterance: *mut SpmUtterance, item: impl FnOnce() -> Result<Item, Failure>) -> c_int {
    utterance_item(utterance, |u| {
        u.try_add(item()?).map(|_| ()).map_err(|problem| {
            let code = if matches!(problem, ItemProblem::UnknownSetting(_)) { SPM_UNKNOWN_SETTING } else { SPM_OUT_OF_RANGE };
            Failure::new(code, problem.to_string())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_pause(utterance: *mut SpmUtterance, milliseconds: c_int) -> c_int {
    checked(utterance, || Ok(Item::Break(milliseconds)))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_set(utterance: *mut SpmUtterance, name: *const c_char, value: c_int) -> c_int {
    checked(utterance, || Ok(Item::Change { setting: text(name, "name")?, value: Some(value) }))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_reset(utterance: *mut SpmUtterance, name: *const c_char) -> c_int {
    checked(utterance, || Ok(Item::Change { setting: text(name, "name")?, value: None }))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_adjust(utterance: *mut SpmUtterance, name: *const c_char, percent: c_int) -> c_int {
    checked(utterance, || Ok(Item::Adjust { setting: text(name, "name")?, percent }))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_push(utterance: *mut SpmUtterance) -> c_int {
    utterance_item(utterance, |u| {
        u.push();
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_utterance_pop(utterance: *mut SpmUtterance) -> c_int {
    utterance_item(utterance, |u| {
        u.pop();
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_dictionary_parse(utf8: *const c_char) -> *mut SpmDictionary {
    created(|| Ok(SpmDictionary(UserDictionary::parse(&text(utf8, "text")?).map_err(|e| Failure::error(&e))?)))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_dictionary_load(path: *const c_char) -> *mut SpmDictionary {
    created(|| Ok(SpmDictionary(UserDictionary::load(Path::new(&text(path, "path")?)).map_err(|e| Failure::error(&e))?)))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_dictionary_free(dictionary: *mut SpmDictionary) {
    release(dictionary);
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_dictionary_size(dictionary: *const SpmDictionary) -> c_int {
    status(|| Ok(c_int::try_from(object(dictionary, "dictionary")?.0.len()).unwrap_or(c_int::MAX)))
}

fn open(path: *const c_char) -> Result<Engine, Failure> {
    #[cfg(feature = "embedded-pack")]
    if path.is_null() {
        return Ok(Engine::new(spm::Resources::embedded().map_err(|e| Failure::error(&e))?));
    }
    Engine::open(Path::new(&text(path, "path")?)).map_err(|e| Failure::error(&e))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_new(pack_path: *const c_char) -> *mut SpmEngine {
    created(|| {
        let engine = open(pack_path)?;
        let presets = Voice::all().iter().map(|v| engine.preset(v.voice)).collect();
        Ok(SpmEngine { state: UnsafeCell::new(EngineState { engine, stressed: CString::default() }), stop: Mutex::new(StopHandle::new()), presets })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_free(engine: *mut SpmEngine) {
    release(engine);
}

fn state<'a>(engine: *mut SpmEngine) -> Result<&'a mut EngineState, Failure> {
    Ok(unsafe { &mut *object(engine, "engine")?.state.get() })
}

fn fresh_stop(engine: *mut SpmEngine) -> Result<StopHandle, Failure> {
    let handle = object(engine, "engine")?;
    let mut stop = handle.stop.lock().map_err(|_| Failure::error(&"the stop handle is unavailable"))?;
    *stop = StopHandle::new();
    Ok(stop.clone())
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_stop(engine: *mut SpmEngine) {
    if let Ok(handle) = object(engine, "engine")
        && let Ok(stop) = handle.stop.lock()
    {
        stop.stop();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_preset(engine: *mut SpmEngine, voice: c_int, speed: *mut c_int, timbre: *mut c_int, melody: *mut c_int) -> c_int {
    status(|| {
        let handle = object(engine, "engine")?;
        let position = Voice::from_index(voice).and_then(|v| Voice::all().iter().position(|info| info.voice == v));
        let preset = position.and_then(|i| handle.presets.get(i)).ok_or_else(|| Failure::new(SPM_INVALID_ARGUMENT, format!("no voice {voice}")))?;
        for (pointer, value) in [(speed, preset.speed), (timbre, preset.timbre), (melody, preset.melody.unwrap_or(-1))] {
            if let Some(out) = unsafe { pointer.as_mut() } {
                *out = value;
            }
        }
        Ok(SPM_OK)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_stress(engine: *mut SpmEngine, utf8: *const c_char) -> *const c_char {
    guarded(
        |_| std::ptr::null(),
        || {
            let state = state(engine)?;
            state.stressed = c_string(&state.engine.stress(&text(utf8, "text")?));
            Ok(state.stressed.as_ptr())
        },
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_reset_state(engine: *mut SpmEngine) -> c_int {
    status(|| {
        state(engine)?.engine.reset_state();
        Ok(SPM_OK)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_add_dictionary(engine: *mut SpmEngine, dictionary: *const SpmDictionary) -> c_int {
    status(|| {
        let dictionary = object(dictionary, "dictionary")?.0.clone();
        state(engine)?.engine.add_dictionary(dictionary);
        Ok(SPM_OK)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_clear_dictionaries(engine: *mut SpmEngine) -> c_int {
    status(|| {
        state(engine)?.engine.clear_dictionaries();
        Ok(SPM_OK)
    })
}

fn settings_or_default(settings: *const SpmSettings) -> Settings {
    unsafe { settings.as_ref() }.map_or_default(|s| s.0.clone())
}

fn outcome_status(outcome: Outcome) -> c_int {
    match outcome {
        Outcome::Completed => SPM_OK,
        Outcome::Stopped => SPM_STOPPED,
    }
}

fn speak(
    engine: *mut SpmEngine,
    utterance: &Utterance,
    settings: *const SpmSettings,
    audio: SpmAudioCallback,
    mark: SpmMarkCallback,
    user: *mut c_void,
) -> Result<c_int, Failure> {
    let stop = fresh_stop(engine)?;
    let state = state(engine)?;
    let settings = settings_or_default(settings);
    let mut on_audio = |samples: &[i16]| audio.is_none_or(|f| unsafe { f(user, samples.as_ptr(), samples.len()) } == 0);
    let mut on_mark = |name: &str, sample: u64| {
        if let Some(f) = mark {
            let name = c_string(name);
            unsafe { f(user, name.as_ptr(), sample) };
        }
    };
    let sink = Sink::new(&mut on_audio).marks(&mut on_mark).stop(&stop);
    let outcome = state.engine.speak(utterance, &settings, sink).map_err(|e| Failure::error(&e))?;
    Ok(outcome_status(outcome))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_speak(
    engine: *mut SpmEngine,
    utterance: *const SpmUtterance,
    settings: *const SpmSettings,
    audio: SpmAudioCallback,
    mark: SpmMarkCallback,
    user: *mut c_void,
) -> c_int {
    status(|| speak(engine, &object(utterance, "utterance")?.0, settings, audio, mark, user))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_speak_text(
    engine: *mut SpmEngine,
    utf8: *const c_char,
    settings: *const SpmSettings,
    audio: SpmAudioCallback,
    user: *mut c_void,
) -> c_int {
    status(|| speak(engine, &Utterance::from_text(&text(utf8, "text")?), settings, audio, None, user))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_engine_start(engine: *mut SpmEngine, utterance: *const SpmUtterance, settings: *const SpmSettings) -> *mut SpmStream {
    created(|| {
        let utterance = &object(utterance, "utterance")?.0;
        let stop = fresh_stop(engine)?;
        let state: &'static mut EngineState = state(engine)?;
        let stream = state.engine.start(utterance, &settings_or_default(settings), Some(&stop)).map_err(|e| Failure::error(&e))?;
        Ok(SpmStream { stream, current: None, name: CString::default() })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_stream_next(stream: *mut SpmStream, event: *mut SpmEvent) -> c_int {
    status(|| {
        let stream = object_mut(stream, "stream")?;
        let out = object_mut(event, "event")?;
        stream.current = loop {
            match stream.stream.next_event() {
                Some(Event::Word(_)) => {}
                event => break event,
            }
        };
        *out = match &stream.current {
            None | Some(Event::Word(_)) => return Ok(0),
            Some(Event::Audio(samples)) => {
                SpmEvent { kind: SPM_EVENT_AUDIO, samples: samples.as_ptr(), count: samples.len(), name: std::ptr::null(), sample: 0 }
            }
            Some(Event::Mark { name, sample }) => {
                stream.name = c_string(name);
                SpmEvent { kind: SPM_EVENT_MARK, samples: std::ptr::null(), count: 0, name: stream.name.as_ptr(), sample: *sample }
            }
        };
        Ok(1)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_stream_outcome(stream: *const SpmStream) -> c_int {
    status(|| object(stream, "stream")?.stream.outcome().map(outcome_status).ok_or_else(|| Failure::new(SPM_ERROR, "the stream has not ended")))
}

#[unsafe(no_mangle)]
pub extern "C" fn spm_stream_free(stream: *mut SpmStream) {
    release(stream);
}
