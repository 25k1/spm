use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, TryLockError, Weak};
use std::thread::JoinHandle;

use engine::{
    Item, ItemProblem, Outcome, Resources, SettingError, SettingKind, Settings, Sink, StopHandle, UserDictionary, Utterance, UtteranceError, Voice,
    find_setting, parse_ssml, setting_catalog,
};
use log::{Level, LevelFilter};
use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBool, PyBytes, PyDict, PyIterator, PyList, PyString, PyType};

create_exception!(spm, Error, PyException);

static SETTING_ERROR: PyOnceLock<Py<PyType>> = PyOnceLock::new();

const STREAM_AHEAD: usize = 16;

fn setting_error(py: Python<'_>, message: String) -> PyErr {
    match SETTING_ERROR.get(py) {
        Some(kind) => PyErr::from_type(kind.bind(py).clone(), message),
        None => PyValueError::new_err(message),
    }
}

fn error(message: &impl ToString) -> PyErr {
    Error::new_err(message.to_string())
}

fn problem_error(py: Python<'_>, problem: &ItemProblem) -> PyErr {
    setting_error(py, problem.to_string())
}

fn settings_error(py: Python<'_>, error: SettingError, name: &str, value: Option<i32>) -> PyErr {
    match (error, find_setting(name), value) {
        (SettingError::OutOfRange, Some(info), Some(value)) => {
            setting_error(py, format!("setting {name} is {value}, outside {}..{}", info.minimum, info.maximum))
        }
        _ => setting_error(py, format!("unknown setting {name}")),
    }
}

fn voice_of(py: Python<'_>, voice: &Bound<'_, PyAny>) -> PyResult<Voice> {
    if let Ok(text) = voice.extract::<String>() {
        return Voice::find(&text).ok_or_else(|| setting_error(py, format!("unknown voice {text:?}")));
    }
    if !voice.is_instance_of::<PyBool>()
        && let Ok(index) = voice.extract::<i32>()
    {
        return Voice::from_index(index).ok_or_else(|| setting_error(py, format!("unknown voice {index}")));
    }
    Err(setting_error(py, format!("unknown voice {voice}")))
}

fn setting_value(py: Python<'_>, name: &str, value: &Bound<'_, PyAny>) -> PyResult<i32> {
    let info = find_setting(name).ok_or_else(|| setting_error(py, format!("unknown setting {name}")))?;
    if info.kind == SettingKind::Voice && value.is_instance_of::<PyString>() {
        return voice_of(py, value).and_then(|v| i32::try_from(v.index()).map_err(|e| error(&e)));
    }
    if value.is_instance_of::<PyString>() {
        return Err(setting_error(py, format!("setting {name} takes an integer, not {value}")));
    }
    match value.extract::<i64>() {
        Ok(number) => i32::try_from(number).map_err(|_| setting_error(py, format!("setting {name} is {number}, outside {}..{}", info.minimum, info.maximum))),
        Err(_) => Err(setting_error(py, format!("setting {name} takes an integer, not {value}"))),
    }
}

fn samples_to_bytes<'py>(py: Python<'py>, samples: &[i16]) -> PyResult<Bound<'py, PyBytes>> {
    PyBytes::new_with(py, samples.len() * 2, |buffer| {
        for (bytes, sample) in buffer.as_chunks_mut::<2>().0.iter_mut().zip(samples) {
            *bytes = sample.to_le_bytes();
        }
        Ok(())
    })
}

fn shared_resources(pack: Option<&Path>) -> Result<Arc<Resources>, String> {
    static LOADED: Mutex<Vec<(PathBuf, Weak<Resources>)>> = Mutex::new(Vec::new());
    let Some(pack) = pack else {
        return embedded_resources();
    };
    let key = pack.canonicalize().unwrap_or_else(|_| pack.to_path_buf());
    let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    loaded.retain(|(_, r)| r.strong_count() > 0);
    if let Some(resources) = loaded.iter().find(|(p, _)| *p == key).and_then(|(_, r)| r.upgrade()) {
        return Ok(resources);
    }
    let resources = Resources::load(pack).map_err(|e| e.to_string())?;
    loaded.push((key, Arc::downgrade(&resources)));
    Ok(resources)
}

#[cfg(feature = "embedded-pack")]
fn embedded_resources() -> Result<Arc<Resources>, String> {
    static EMBEDDED: std::sync::OnceLock<Result<Arc<Resources>, String>> = std::sync::OnceLock::new();
    EMBEDDED.get_or_init(|| Resources::embedded().map_err(|e| e.to_string())).clone()
}

#[cfg(not(feature = "embedded-pack"))]
fn embedded_resources() -> Result<Arc<Resources>, String> {
    Err("this build has no voice data built in; give the path of speakingmouse.spmres".into())
}

#[pyclass(module = "spm", name = "SettingKind", eq, eq_int, frozen, from_py_object)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PySettingKind {
    #[pyo3(name = "INTEGER")]
    Integer = 0,
    #[pyo3(name = "BOOLEAN")]
    Boolean = 1,
    #[pyo3(name = "VOICE")]
    Voice = 2,
}

#[pyclass(module = "spm", name = "LogLevel", eq, eq_int, frozen, from_py_object)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PyLogLevel {
    #[pyo3(name = "DEBUG")]
    Debug = 0,
    #[pyo3(name = "INFO")]
    Info = 1,
    #[pyo3(name = "WARNING")]
    Warning = 2,
    #[pyo3(name = "ERROR")]
    Error = 3,
}

#[pymethods]
impl PySettingKind {
    #[getter]
    fn name(slf: &Bound<'_, Self>) -> &'static str {
        match slf.get() {
            Self::Integer => "INTEGER",
            Self::Boolean => "BOOLEAN",
            Self::Voice => "VOICE",
        }
    }
}

#[pymethods]
impl PyLogLevel {
    #[getter]
    fn name(slf: &Bound<'_, Self>) -> &'static str {
        match slf.get() {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

#[pyclass(module = "spm", name = "VoiceInfo", frozen, eq, hash, get_all)]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PyVoiceInfo {
    index: i32,
    id: String,
    name: String,
}

#[pymethods]
impl PyVoiceInfo {
    fn __repr__(&self) -> String {
        format!("VoiceInfo(index={}, id={:?}, name={:?})", self.index, self.id, self.name)
    }
}

#[pyclass(module = "spm", name = "SettingInfo", frozen, eq, get_all)]
#[derive(Debug, Clone, PartialEq)]
struct PySettingInfo {
    name: String,
    description: String,
    kind: PySettingKind,
    minimum: i32,
    maximum: i32,
    default: Option<i32>,
}

#[pymethods]
impl PySettingInfo {
    fn __repr__(&self) -> String {
        format!("SettingInfo(name={:?}, minimum={}, maximum={}, default={:?})", self.name, self.minimum, self.maximum, self.default)
    }
}

#[pyclass(module = "spm", name = "Preset", frozen, eq, hash, get_all)]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PyPreset {
    speed: i32,
    timbre: i32,
    melody: Option<i32>,
}

#[pymethods]
impl PyPreset {
    fn __repr__(&self) -> String {
        format!("Preset(speed={}, timbre={}, melody={:?})", self.speed, self.timbre, self.melody)
    }
}

#[pyclass(module = "spm", name = "Mark", frozen, eq, hash, get_all)]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PyMark {
    name: String,
    sample: u64,
}

#[pymethods]
impl PyMark {
    #[new]
    fn new(name: String, sample: u64) -> Self {
        Self { name, sample }
    }

    fn __repr__(&self) -> String {
        format!("Mark(name={:?}, sample={})", self.name, self.sample)
    }
}

#[pyfunction]
fn voices() -> Vec<PyVoiceInfo> {
    Voice::all().iter().map(|v| PyVoiceInfo { index: i32::try_from(v.voice.index()).unwrap_or(-1), id: v.id.to_owned(), name: v.name.to_owned() }).collect()
}

#[pyfunction]
fn setting_infos() -> Vec<PySettingInfo> {
    setting_catalog()
        .iter()
        .map(|s| PySettingInfo {
            name: s.name.to_owned(),
            description: s.description.to_owned(),
            kind: match s.kind {
                SettingKind::Integer => PySettingKind::Integer,
                SettingKind::Boolean => PySettingKind::Boolean,
                SettingKind::Voice => PySettingKind::Voice,
            },
            minimum: s.minimum,
            maximum: s.maximum,
            default: s.fallback,
        })
        .collect()
}

#[pyclass(module = "spm", name = "Settings", mapping)]
#[derive(Debug, Clone)]
struct PySettings(Settings);

#[pymethods]
impl PySettings {
    #[new]
    #[pyo3(signature = (**values))]
    fn new(py: Python<'_>, values: Option<&Bound<'_, PyDict>>) -> PyResult<Self> {
        let mut settings = Self(Settings::default());
        settings.assign(py, values)?;
        Ok(settings)
    }

    fn __getitem__(&self, py: Python<'_>, name: &str) -> PyResult<Option<i32>> {
        self.0.get(name).map_err(|e| settings_error(py, e, name, None))
    }

    fn __setitem__(&mut self, py: Python<'_>, name: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
        if value.is_none() {
            return self.0.reset(name).map_err(|e| settings_error(py, e, name, None));
        }
        let value = setting_value(py, name, value)?;
        self.0.set(name, value).map_err(|e| settings_error(py, e, name, Some(value)))
    }

    fn __delitem__(&mut self, py: Python<'_>, name: &str) -> PyResult<()> {
        self.0.reset(name).map_err(|e| settings_error(py, e, name, None))
    }

    #[expect(clippy::unused_self)]
    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyIterator>> {
        PyList::new(py, setting_catalog().iter().map(|s| s.name))?.try_iter()
    }

    #[expect(clippy::unused_self)]
    fn __len__(&self) -> usize {
        setting_catalog().len()
    }

    #[expect(clippy::unused_self)]
    fn __contains__(&self, name: &Bound<'_, PyAny>) -> bool {
        name.extract::<String>().is_ok_and(|n| find_setting(&n).is_some())
    }

    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other.cast::<Self>().is_ok_and(|o| o.borrow().0 == self.0)
    }

    fn __repr__(&self) -> String {
        let values: Vec<String> = self.values().into_iter().map(|(n, v)| format!("{n}={}", v.map_or("None".to_owned(), |v| v.to_string()))).collect();
        format!("Settings({})", values.join(", "))
    }

    #[pyo3(signature = (**values))]
    fn update<'py>(mut slf: PyRefMut<'py, Self>, py: Python<'py>, values: Option<&Bound<'py, PyDict>>) -> PyResult<PyRefMut<'py, Self>> {
        slf.assign(py, values)?;
        Ok(slf)
    }

    fn as_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let dict = PyDict::new(py);
        for (name, value) in self.values() {
            dict.set_item(name, value)?;
        }
        Ok(dict)
    }

    fn copy(&self) -> Self {
        self.clone()
    }
}

impl PySettings {
    fn assign(&mut self, py: Python<'_>, values: Option<&Bound<'_, PyDict>>) -> PyResult<()> {
        for (name, value) in values.into_iter().flatten() {
            self.__setitem__(py, &name.extract::<String>()?, &value)?;
        }
        Ok(())
    }

    fn values(&self) -> Vec<(&'static str, Option<i32>)> {
        setting_catalog().iter().map(|s| (s.name, self.0.get(s.name).ok().flatten())).collect()
    }
}

#[pyclass(module = "spm", name = "Utterance")]
#[derive(Debug, Clone)]
struct PyUtterance(Utterance);

impl PyUtterance {
    fn checked<'py>(mut slf: PyRefMut<'py, Self>, py: Python<'py>, item: Item) -> PyResult<PyRefMut<'py, Self>> {
        slf.0.try_add(item).map_err(|p| problem_error(py, &p))?;
        Ok(slf)
    }
}

#[pymethods]
impl PyUtterance {
    #[new]
    #[pyo3(signature = (text = None))]
    fn new(text: Option<&str>) -> Self {
        Self(text.map_or_else(Utterance::new, Utterance::from_text))
    }

    #[staticmethod]
    fn from_ssml(ssml: &str) -> PyResult<Self> {
        parse_ssml(ssml).map(Self).map_err(|e| error(&e))
    }

    fn text<'py>(mut slf: PyRefMut<'py, Self>, text: &str) -> PyRefMut<'py, Self> {
        slf.0.text(text);
        slf
    }

    fn mark<'py>(mut slf: PyRefMut<'py, Self>, name: &str) -> PyRefMut<'py, Self> {
        slf.0.mark(name);
        slf
    }

    fn spell<'py>(mut slf: PyRefMut<'py, Self>, text: &str) -> PyRefMut<'py, Self> {
        slf.0.spell(text);
        slf
    }

    fn pause<'py>(slf: PyRefMut<'py, Self>, py: Python<'py>, milliseconds: i32) -> PyResult<PyRefMut<'py, Self>> {
        Self::checked(slf, py, Item::Break(milliseconds))
    }

    fn set<'py>(slf: PyRefMut<'py, Self>, py: Python<'py>, name: &str, value: &Bound<'py, PyAny>) -> PyResult<PyRefMut<'py, Self>> {
        let value = setting_value(py, name, value)?;
        Self::checked(slf, py, Item::Change { setting: name.to_owned(), value: Some(value) })
    }

    fn reset<'py>(slf: PyRefMut<'py, Self>, py: Python<'py>, name: &str) -> PyResult<PyRefMut<'py, Self>> {
        Self::checked(slf, py, Item::Change { setting: name.to_owned(), value: None })
    }

    fn adjust<'py>(slf: PyRefMut<'py, Self>, py: Python<'py>, name: &str, percent: i32) -> PyResult<PyRefMut<'py, Self>> {
        Self::checked(slf, py, Item::Adjust { setting: name.to_owned(), percent })
    }

    fn push(mut slf: PyRefMut<'_, Self>) -> PyRefMut<'_, Self> {
        slf.0.push();
        slf
    }

    fn pop(mut slf: PyRefMut<'_, Self>) -> PyRefMut<'_, Self> {
        slf.0.pop();
        slf
    }

    fn __len__(&self) -> usize {
        self.0.items().len()
    }

    fn __repr__(&self) -> String {
        format!("Utterance({} items)", self.0.items().len())
    }
}

#[pyclass(module = "spm", name = "Dictionary", frozen)]
#[derive(Debug, Clone)]
struct PyDictionary(UserDictionary);

#[pymethods]
impl PyDictionary {
    #[staticmethod]
    fn parse(text: &str) -> PyResult<Self> {
        UserDictionary::parse(text).map(Self).map_err(|e| error(&e))
    }

    #[staticmethod]
    fn load(path: &Bound<'_, PyAny>) -> PyResult<Self> {
        UserDictionary::load(&path.extract::<PathBuf>()?).map(Self).map_err(|e| error(&e))
    }

    fn apply(&self, text: &str) -> String {
        self.0.apply(text)
    }

    fn __len__(&self) -> usize {
        self.0.len()
    }
}

struct Forward {
    handler: Py<PyAny>,
}

static LOG_HANDLER: RwLock<Option<Forward>> = RwLock::new(None);

fn forward(level: Level, message: &str) {
    let level = match level {
        Level::Error => PyLogLevel::Error,
        Level::Warn => PyLogLevel::Warning,
        Level::Info => PyLogLevel::Info,
        Level::Debug | Level::Trace => PyLogLevel::Debug,
    };
    Python::attach(|py| {
        let handler = {
            let guard = LOG_HANDLER.read().unwrap_or_else(PoisonError::into_inner);
            let Some(forward) = guard.as_ref() else { return };
            forward.handler.clone_ref(py)
        };
        let _ = handler.call1(py, (level, message));
    });
}

#[pyfunction]
#[pyo3(signature = (handler, level = PyLogLevel::Info))]
fn set_log(handler: Option<Py<PyAny>>, level: PyLogLevel) {
    let filter = match (&handler, level) {
        (None, _) => LevelFilter::Off,
        (_, PyLogLevel::Debug) => LevelFilter::Debug,
        (_, PyLogLevel::Info) => LevelFilter::Info,
        (_, PyLogLevel::Warning) => LevelFilter::Warn,
        (_, PyLogLevel::Error) => LevelFilter::Error,
    };
    *LOG_HANDLER.write().unwrap_or_else(PoisonError::into_inner) = handler.map(|handler| Forward { handler });
    engine::forward_log(forward, filter);
}

#[derive(Debug)]
enum Slot {
    Ready(Box<engine::Engine>),
    Streaming,
    Closed,
}

#[pyclass(module = "spm", name = "Engine", frozen)]
#[derive(Debug)]
struct PyEngine {
    slot: Mutex<Slot>,
    stop: Mutex<StopHandle>,
    presets: Vec<PyPreset>,
}

fn speech(speech: &Bound<'_, PyAny>) -> PyResult<Utterance> {
    if let Ok(text) = speech.extract::<String>() {
        return Ok(Utterance::from_text(&text));
    }
    Ok(speech.cast::<PyUtterance>()?.borrow().0.clone())
}

fn chosen(settings: Option<&Bound<'_, PySettings>>) -> Settings {
    settings.map_or_else(Settings::default, |s| s.borrow().0.clone())
}

impl PyEngine {
    fn slot(&self) -> PyResult<MutexGuard<'_, Slot>> {
        match self.slot.try_lock() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::Poisoned(p)) => Ok(p.into_inner()),
            Err(TryLockError::WouldBlock) => Err(error(&"the engine is busy speaking")),
        }
    }

    fn engine<'a>(guard: &'a mut MutexGuard<'_, Slot>) -> PyResult<&'a mut engine::Engine> {
        match &mut **guard {
            Slot::Ready(engine) => Ok(engine),
            Slot::Streaming => Err(error(&"the engine is streaming; finish or close the stream first")),
            Slot::Closed => Err(error(&"the engine is closed")),
        }
    }

    fn fresh_stop(&self) -> StopHandle {
        let mut stop = self.stop.lock().unwrap_or_else(PoisonError::into_inner);
        *stop = StopHandle::new();
        stop.clone()
    }

    fn restore(&self, engine: Box<engine::Engine>) {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*slot, Slot::Streaming) {
            *slot = Slot::Ready(engine);
        }
    }

    fn collect(&self, py: Python<'_>, utterance: &Utterance, settings: &Settings) -> PyResult<(Outcome, Vec<i16>)> {
        let stop = self.fresh_stop();
        let mut guard = self.slot()?;
        let engine = Self::engine(&mut guard)?;
        let (outcome, samples) = py.detach(|| {
            let mut samples = Vec::new();
            let mut on_audio = |s: &[i16]| {
                samples.extend_from_slice(s);
                true
            };
            let outcome = engine.speak(utterance, settings, Sink::new(&mut on_audio).stop(&stop));
            (outcome, samples)
        });
        Ok((outcome.map_err(|e| error(&e))?, samples))
    }
}

#[pymethods]
impl PyEngine {
    #[new]
    #[pyo3(signature = (pack = None))]
    fn new(py: Python<'_>, pack: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let pack = pack.map(PyAnyMethods::extract::<PathBuf>).transpose()?;
        let resources = py.detach(|| shared_resources(pack.as_deref())).map_err(|e| error(&e))?;
        let engine = engine::Engine::new(resources);
        let presets = Voice::all()
            .iter()
            .map(|v| {
                let p = engine.preset(v.voice);
                PyPreset { speed: p.speed, timbre: p.timbre, melody: p.melody }
            })
            .collect();
        Ok(Self { slot: Mutex::new(Slot::Ready(Box::new(engine))), stop: Mutex::new(StopHandle::new()), presets })
    }

    #[pyo3(signature = (**values))]
    #[expect(clippy::unused_self)]
    fn settings(&self, py: Python<'_>, values: Option<&Bound<'_, PyDict>>) -> PyResult<PySettings> {
        PySettings::new(py, values)
    }

    #[pyo3(signature = (text = None))]
    #[expect(clippy::unused_self)]
    fn utterance(&self, text: Option<&str>) -> PyUtterance {
        PyUtterance::new(text)
    }

    #[expect(clippy::unused_self)]
    fn ssml(&self, ssml: &str) -> PyResult<PyUtterance> {
        PyUtterance::from_ssml(ssml)
    }

    fn preset(&self, py: Python<'_>, voice: &Bound<'_, PyAny>) -> PyResult<PyPreset> {
        let voice = voice_of(py, voice)?;
        let index = Voice::all().iter().position(|v| v.voice == voice).unwrap_or(0);
        self.presets.get(index).cloned().ok_or_else(|| error(&"no such voice"))
    }

    #[pyo3(signature = (speech, settings = None, on_audio = None, on_mark = None))]
    fn speak(
        &self,
        py: Python<'_>,
        speech: &Bound<'_, PyAny>,
        settings: Option<&Bound<'_, PySettings>>,
        on_audio: Option<&Bound<'_, PyAny>>,
        on_mark: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<bool> {
        let on_audio = on_audio.map(|c| c.clone().unbind());
        let on_mark = on_mark.map(|c| c.clone().unbind());
        let utterance = self::speech(speech)?;
        let settings = chosen(settings);
        let stop = self.fresh_stop();
        let mut guard = self.slot()?;
        let engine = Self::engine(&mut guard)?;
        let (outcome, failure) = py.detach(|| {
            let failure: Mutex<Option<PyErr>> = Mutex::new(None);
            let fail = |e: PyErr| {
                let mut f = failure.lock().unwrap_or_else(PoisonError::into_inner);
                if f.is_none() {
                    *f = Some(e);
                }
            };
            let failed = || failure.lock().unwrap_or_else(PoisonError::into_inner).is_some();
            let mut audio = |samples: &[i16]| {
                if failed() {
                    return false;
                }
                Python::attach(|py| {
                    let result = py.check_signals().and_then(|()| match &on_audio {
                        None => Ok(true),
                        Some(callback) => callback.call1(py, (samples_to_bytes(py, samples)?,))?.bind(py).is_truthy(),
                    });
                    result.unwrap_or_else(|e| {
                        fail(e);
                        false
                    })
                })
            };
            let mut mark = |name: &str, sample: u64| {
                if failed() {
                    return;
                }
                if let Some(callback) = &on_mark {
                    Python::attach(|py| {
                        if let Err(e) = callback.call1(py, (name, sample)) {
                            fail(e);
                        }
                    });
                }
            };
            let outcome = engine.speak(&utterance, &settings, Sink::new(&mut audio).marks(&mut mark).stop(&stop));
            (outcome, failure.into_inner().unwrap_or_else(PoisonError::into_inner))
        });
        if let Some(e) = failure {
            return Err(e);
        }
        Ok(outcome.map_err(|e| error(&e))? == Outcome::Completed)
    }

    #[pyo3(signature = (speech, settings = None, **values))]
    fn render<'py>(
        &self,
        py: Python<'py>,
        speech: &Bound<'py, PyAny>,
        settings: Option<&Bound<'py, PySettings>>,
        values: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let utterance = self::speech(speech)?;
        let mut chosen = PySettings(chosen(settings));
        chosen.assign(py, values)?;
        let (_, samples) = self.collect(py, &utterance, &chosen.0)?;
        samples_to_bytes(py, &samples)
    }

    #[pyo3(signature = (speech, settings = None))]
    fn stream(slf: &Bound<'_, Self>, speech: &Bound<'_, PyAny>, settings: Option<&Bound<'_, PySettings>>) -> PyResult<PyStream> {
        let this = slf.get();
        let utterance = self::speech(speech)?;
        let settings = chosen(settings);
        utterance.check(&settings).map_err(|e| error(&e))?;
        let stop = this.fresh_stop();
        let mut engine = {
            let mut guard = this.slot()?;
            Self::engine(&mut guard)?;
            match std::mem::replace(&mut *guard, Slot::Streaming) {
                Slot::Ready(engine) => engine,
                other => {
                    *guard = other;
                    return Err(error(&"the engine is not ready"));
                }
            }
        };
        let (sender, receiver) = sync_channel::<Piece>(STREAM_AHEAD);
        let worker_stop = stop.clone();
        let worker = std::thread::spawn(move || {
            let mut audio = |samples: &[i16]| sender.send(Piece::Audio(samples.to_vec())).is_ok();
            let mut mark = |name: &str, sample: u64| {
                let _ = sender.send(Piece::Mark { name: name.to_owned(), sample });
            };
            let outcome = engine.speak(&utterance, &settings, Sink::new(&mut audio).marks(&mut mark).stop(&worker_stop));
            (engine, outcome)
        });
        Ok(PyStream { engine: slf.clone().unbind(), stop, state: Mutex::new(StreamState { receiver: Some(receiver), worker: Some(worker), completed: None }) })
    }

    fn stress(&self, text: &str) -> PyResult<String> {
        let mut guard = self.slot()?;
        Ok(Self::engine(&mut guard)?.stress(text))
    }

    fn reset_state(&self) -> PyResult<()> {
        let mut guard = self.slot()?;
        Self::engine(&mut guard)?.reset_state();
        Ok(())
    }

    fn add_dictionary(&self, dictionary: &Bound<'_, PyAny>) -> PyResult<()> {
        let dictionary = match dictionary.cast::<PyDictionary>() {
            Ok(d) => d.get().0.clone(),
            Err(_) => UserDictionary::load(&dictionary.extract::<PathBuf>()?).map_err(|e| error(&e))?,
        };
        let mut guard = self.slot()?;
        Self::engine(&mut guard)?.add_dictionary(dictionary);
        Ok(())
    }

    fn clear_dictionaries(&self) -> PyResult<()> {
        let mut guard = self.slot()?;
        Self::engine(&mut guard)?.clear_dictionaries();
        Ok(())
    }

    fn stop(&self) {
        self.stop.lock().unwrap_or_else(PoisonError::into_inner).stop();
    }

    fn close(&self) {
        self.stop();
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        *slot = Slot::Closed;
    }

    fn __enter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __exit__(&self, _kind: &Bound<'_, PyAny>, _value: &Bound<'_, PyAny>, _traceback: &Bound<'_, PyAny>) {
        self.close();
    }
}

type Worker = JoinHandle<(Box<engine::Engine>, Result<Outcome, UtteranceError>)>;

#[derive(Debug)]
enum Piece {
    Audio(Vec<i16>),
    Mark { name: String, sample: u64 },
}

#[derive(Debug)]
struct StreamState {
    receiver: Option<Receiver<Piece>>,
    worker: Option<Worker>,
    completed: Option<bool>,
}

#[pyclass(module = "spm", name = "Stream", frozen)]
#[derive(Debug)]
struct PyStream {
    engine: Py<PyEngine>,
    stop: StopHandle,
    state: Mutex<StreamState>,
}

impl PyStream {
    fn state(&self) -> MutexGuard<'_, StreamState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn finish(&self, py: Python<'_>, stopped: bool) {
        let worker = {
            let mut state = self.state();
            state.receiver = None;
            state.worker.take()
        };
        let Some(worker) = worker else { return };
        let joined = py.detach(|| worker.join());
        let completed = match joined {
            Ok((engine, outcome)) => {
                self.engine.get().restore(engine);
                !stopped && matches!(outcome, Ok(Outcome::Completed))
            }
            Err(_) => false,
        };
        self.state().completed = Some(completed);
    }
}

#[pymethods]
impl PyStream {
    fn __iter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __next__(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let Some(receiver) = self.state().receiver.take() else { return Ok(None) };
        if self.stop.is_stopped() {
            drop(receiver);
            self.finish(py, true);
            return Ok(None);
        }
        let (receiver, event) = py.detach(move || {
            let event = receiver.recv();
            (receiver, event)
        });
        let Ok(event) = event else {
            drop(receiver);
            self.finish(py, self.stop.is_stopped());
            return Ok(None);
        };
        {
            let mut state = self.state();
            if state.worker.is_some() {
                state.receiver = Some(receiver);
            }
        }
        if self.stop.is_stopped() {
            self.state().receiver = None;
            self.finish(py, true);
            return Ok(None);
        }
        Ok(Some(match event {
            Piece::Audio(samples) => samples_to_bytes(py, &samples)?.into_any().unbind(),
            Piece::Mark { name, sample } => Py::new(py, PyMark { name, sample })?.into_any(),
        }))
    }

    #[getter]
    fn completed(&self) -> Option<bool> {
        self.state().completed
    }

    fn close(&self, py: Python<'_>) {
        self.stop.stop();
        self.finish(py, true);
    }

    fn __enter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __exit__(&self, py: Python<'_>, _kind: &Bound<'_, PyAny>, _value: &Bound<'_, PyAny>, _traceback: &Bound<'_, PyAny>) {
        self.close(py);
    }
}

impl Drop for PyStream {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(PoisonError::into_inner);
        state.receiver = None;
        let Some(worker) = state.worker.take() else { return };
        self.stop.stop();
        let joined = Python::attach(|py| py.detach(|| worker.join()));
        if let Ok((engine, _)) = joined {
            self.engine.get().restore(engine);
        }
    }
}

#[pymodule]
mod spm {
    use pyo3::prelude::*;
    use pyo3::types::{PyDict, PyTuple, PyType};

    #[pymodule_export]
    use super::{Error, PyDictionary, PyEngine, PyLogLevel, PyMark, PyPreset, PySettingInfo, PySettingKind, PySettings, PyStream, PyUtterance, PyVoiceInfo};
    #[pymodule_export]
    use super::{set_log, setting_infos, voices};

    #[pymodule_init]
    fn init(m: &Bound<'_, PyModule>) -> PyResult<()> {
        let py = m.py();
        m.add("SAMPLE_RATE", engine::SAMPLE_RATE)?;
        m.add("__version__", engine::VERSION)?;
        let bases = PyTuple::new(py, [py.get_type::<super::Error>().into_any(), py.get_type::<pyo3::exceptions::PyValueError>().into_any()])?;
        let namespace = PyDict::new(py);
        namespace.set_item("__module__", "spm")?;
        let kind = py.get_type::<PyType>().call1(("SettingError", bases, namespace))?.cast_into::<PyType>()?;
        m.add("SettingError", &kind)?;
        let _ = super::SETTING_ERROR.set(py, kind.unbind());
        Ok(())
    }
}
