#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};

use spmvoice::*;

const LAST_VOICE: c_int = if spm::Voice::Dictor.is_built() { 10 } else { 9 };

fn c(text: &str) -> CString {
    CString::new(text).unwrap()
}

fn string(pointer: *const c_char) -> String {
    assert!(!pointer.is_null());
    unsafe { CStr::from_ptr(pointer) }.to_str().unwrap().to_owned()
}

fn last_error() -> String {
    string(spm_last_error())
}

fn pack() -> CString {
    c(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/speakingmouse.spmres"))
}

struct Engine(*mut SpmEngine);

impl Engine {
    fn new() -> Self {
        let engine = spm_engine_new(pack().as_ptr());
        assert!(!engine.is_null(), "{}", last_error());
        Self(engine)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        spm_engine_free(self.0);
    }
}

struct Settings(*mut SpmSettings);

impl Settings {
    fn new() -> Self {
        Self(spm_settings_new())
    }
}

impl Drop for Settings {
    fn drop(&mut self) {
        spm_settings_free(self.0);
    }
}

struct Utterance(*mut SpmUtterance);

impl Utterance {
    fn new() -> Self {
        Self(spm_utterance_new())
    }
}

impl Drop for Utterance {
    fn drop(&mut self) {
        spm_utterance_free(self.0);
    }
}

#[derive(Default)]
struct Heard {
    samples: Vec<i16>,
    marks: Vec<(String, u64)>,
    calls: usize,
    stop_after: Option<usize>,
}

unsafe extern "C" fn hear_audio(user: *mut c_void, samples: *const i16, count: usize) -> c_int {
    let heard = unsafe { &mut *user.cast::<Heard>() };
    heard.samples.extend_from_slice(unsafe { std::slice::from_raw_parts(samples, count) });
    heard.calls += 1;
    c_int::from(heard.stop_after.is_some_and(|n| heard.calls >= n))
}

unsafe extern "C" fn hear_mark(user: *mut c_void, name: *const c_char, sample: u64) {
    let heard = unsafe { &mut *user.cast::<Heard>() };
    heard.marks.push((string(name), sample));
}

fn user(heard: &mut Heard) -> *mut c_void {
    std::ptr::from_mut(heard).cast()
}

fn speak(engine: &Engine, utterance: &Utterance, settings: *const SpmSettings) -> (c_int, Heard) {
    let mut heard = Heard::default();
    let rc = spm_engine_speak(engine.0, utterance.0, settings, Some(hear_audio), Some(hear_mark), user(&mut heard));
    (rc, heard)
}

fn speak_text(engine: &Engine, text: &str, settings: *const SpmSettings) -> (c_int, Vec<i16>) {
    let mut heard = Heard::default();
    let rc = spm_engine_speak_text(engine.0, c(text).as_ptr(), settings, Some(hear_audio), user(&mut heard));
    (rc, heard.samples)
}

fn streamed(stream: *mut SpmStream) -> Heard {
    assert!(!stream.is_null(), "{}", last_error());
    let mut heard = Heard::default();
    let mut event = SpmEvent { kind: 0, samples: null(), count: 0, name: null(), sample: 0 };
    while spm_stream_next(stream, &raw mut event) == 1 {
        match event.kind {
            SPM_EVENT_AUDIO => heard.samples.extend_from_slice(unsafe { std::slice::from_raw_parts(event.samples, event.count) }),
            SPM_EVENT_MARK => heard.marks.push((string(event.name), event.sample)),
            other => panic!("unexpected event {other}"),
        }
    }
    heard
}

#[test]
fn the_version_and_the_voices_are_listed() {
    assert_eq!(string(spm_version()), env!("CARGO_PKG_VERSION"));
    assert_eq!(spm_voice_count(), LAST_VOICE + 1);
    assert_eq!(string(spm_voice_name(LAST_VOICE)), if spm::Voice::Dictor.is_built() { "Диктор" } else { "Капитан" });
    assert_ne!(string(spm_voice_id(0)).len(), 0);
    assert!(spm_voice_id(LAST_VOICE + 1).is_null());
    assert!(spm_voice_name(-1).is_null());
}

#[test]
fn every_setting_is_listed_with_its_range_and_default() {
    assert!(spm_setting_count() > 0);
    let settings = Settings::new();
    for index in 0..spm_setting_count() {
        let mut info = SpmSettingInfo { name: null(), description: null(), kind: -1, minimum: 0, maximum: 0, has_default: 0, default_value: 0 };
        assert_eq!(spm_setting_at(index, &raw mut info), SPM_OK);
        let name = string(info.name);
        assert_ne!(string(info.description).len(), 0);
        assert!(info.minimum <= info.maximum, "{name}");
        assert!([SPM_KIND_INTEGER, SPM_KIND_BOOLEAN, SPM_KIND_VOICE].contains(&info.kind));
        assert_eq!(spm_setting_find(info.name), index);
        let mut value = -1;
        let rc = spm_settings_get(settings.0, info.name, &raw mut value);
        if info.has_default == 1 {
            assert_eq!((rc, value), (SPM_OK, info.default_value), "{name}");
        } else {
            assert_eq!(rc, SPM_UNSET, "{name}");
        }
    }
    let mut info = SpmSettingInfo { name: null(), description: null(), kind: -1, minimum: 0, maximum: 0, has_default: 0, default_value: 0 };
    assert_eq!(spm_setting_at(spm_setting_count(), &raw mut info), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_setting_at(-1, &raw mut info), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_setting_at(0, null_mut()), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_setting_find(c("pitch").as_ptr()), SPM_UNKNOWN_SETTING);
}

#[test]
fn settings_are_set_rejected_and_reset_by_name() {
    let settings = Settings::new();
    let speed = c("speed");
    let mut value = 0;
    assert_eq!(spm_settings_set(settings.0, speed.as_ptr(), 4), SPM_OK);
    assert_eq!(spm_settings_get(settings.0, speed.as_ptr(), &raw mut value), SPM_OK);
    assert_eq!(value, 4);
    assert_eq!(spm_settings_set(settings.0, speed.as_ptr(), 15), SPM_OUT_OF_RANGE);
    assert!(last_error().contains("speed"));
    assert_eq!(spm_settings_set(settings.0, c("voice").as_ptr(), 11), SPM_OUT_OF_RANGE);
    assert_eq!(spm_settings_set(settings.0, c("pitch").as_ptr(), 1), SPM_UNKNOWN_SETTING);
    assert_eq!(last_error(), "unknown setting pitch");
    assert_eq!(spm_settings_get(settings.0, c("pitch").as_ptr(), &raw mut value), SPM_UNKNOWN_SETTING);
    let copy = Settings(spm_settings_clone(settings.0));
    assert_eq!(spm_settings_reset(settings.0, speed.as_ptr()), SPM_OK);
    assert_eq!(spm_settings_get(settings.0, speed.as_ptr(), &raw mut value), SPM_UNSET);
    assert_eq!(spm_settings_get(copy.0, speed.as_ptr(), &raw mut value), SPM_OK);
    assert_eq!(value, 4);
    assert_eq!(spm_settings_set(null_mut(), speed.as_ptr(), 1), SPM_INVALID_ARGUMENT);
    assert_eq!(last_error(), "settings is null");
    assert_eq!(spm_settings_set(settings.0, null(), 1), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_settings_get(settings.0, speed.as_ptr(), null_mut()), SPM_INVALID_ARGUMENT);
    assert!(spm_settings_clone(null()).is_null());
}

#[test]
fn text_is_spoken_with_a_settings_handle_or_the_defaults() {
    let engine = Engine::new();
    let settings = Settings::new();
    let (rc, samples) = speak_text(&engine, "Проверка.", settings.0);
    assert_eq!(rc, SPM_OK);
    assert_ne!(samples.len(), 0);
    let (rc, defaults) = speak_text(&engine, "Проверка.", null());
    assert_eq!(rc, SPM_OK);
    assert_eq!(defaults, samples);
    assert_eq!(spm_engine_reset_state(engine.0), SPM_OK);
    assert_eq!(spm_engine_reset_state(null_mut()), SPM_INVALID_ARGUMENT);
    let (rc, after_reset) = speak_text(&engine, "Проверка.", null());
    assert_eq!(rc, SPM_OK);
    assert_ne!(after_reset.len(), 0);
    assert_eq!(spm_engine_speak_text(engine.0, c("Раз.").as_ptr(), null(), None, null_mut()), SPM_OK);
    assert_eq!(spm_engine_speak_text(engine.0, null(), null(), None, null_mut()), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_engine_speak_text(null_mut(), c("Раз.").as_ptr(), null(), None, null_mut()), SPM_INVALID_ARGUMENT);
}

#[test]
fn a_missing_pack_gives_no_engine_and_a_reason() {
    assert!(spm_engine_new(c("/nonexistent/speakingmouse.spmres").as_ptr()).is_null());
    assert_ne!(last_error().len(), 0);
    if !cfg!(feature = "embedded-pack") {
        assert!(spm_engine_new(null()).is_null());
        assert_eq!(last_error(), "path is null");
    }
}

#[test]
fn null_handles_are_freed_and_stopped_without_harm() {
    spm_engine_free(null_mut());
    spm_settings_free(null_mut());
    spm_utterance_free(null_mut());
    spm_dictionary_free(null_mut());
    spm_stream_free(null_mut());
    spm_engine_stop(null_mut());
}

#[test]
fn utterances_reject_bad_items_at_once() {
    let u = Utterance::new();
    assert_eq!(spm_utterance_text(u.0, c("Раз.").as_ptr()), SPM_OK);
    assert_eq!(spm_utterance_mark(u.0, c("one").as_ptr()), SPM_OK);
    assert_eq!(spm_utterance_spell(u.0, c("abc").as_ptr()), SPM_OK);
    assert_eq!(spm_utterance_spell(u.0, null()), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_utterance_pause(u.0, 250), SPM_OK);
    assert_eq!(spm_utterance_pause(u.0, -1), SPM_OUT_OF_RANGE);
    assert_eq!(spm_utterance_pause(u.0, 60001), SPM_OUT_OF_RANGE);
    assert!(last_error().contains("60001"));
    assert_eq!(spm_utterance_set(u.0, c("voice").as_ptr(), LAST_VOICE), SPM_OK);
    assert_eq!(spm_utterance_set(u.0, c("speed").as_ptr(), 15), SPM_OUT_OF_RANGE);
    assert_eq!(spm_utterance_set(u.0, c("pitch").as_ptr(), 1), SPM_UNKNOWN_SETTING);
    assert_eq!(spm_utterance_reset(u.0, c("voice").as_ptr()), SPM_OK);
    assert_eq!(spm_utterance_reset(u.0, c("pitch").as_ptr()), SPM_UNKNOWN_SETTING);
    assert_eq!(spm_utterance_text(null_mut(), c("x").as_ptr()), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_utterance_mark(u.0, null()), SPM_INVALID_ARGUMENT);
}

#[test]
fn utterances_are_spoken_with_marks() {
    let engine = Engine::new();
    let u = Utterance::new();
    spm_utterance_mark(u.0, c("start").as_ptr());
    spm_utterance_text(u.0, c("Раз два.").as_ptr());
    spm_utterance_mark(u.0, c("end").as_ptr());
    let (rc, heard) = speak(&engine, &u, null());
    assert_eq!(rc, SPM_OK);
    assert_eq!(heard.marks.len(), 2);
    assert_eq!(heard.marks[0], ("start".to_owned(), 0));
    assert_eq!(heard.marks[1].0, "end");
    assert!(heard.marks[1].1 > 0);
    assert!(heard.marks[1].1 <= heard.samples.len() as u64);
    let trim = Utterance::new();
    spm_utterance_set(trim.0, c("trim").as_ptr(), 0);
    let (rc, heard) = speak(&engine, &trim, null());
    assert_eq!(rc, SPM_ERROR);
    assert!(last_error().contains("trim"), "{}", last_error());
    assert_eq!(heard.samples.len(), 0);
    assert_eq!(spm_engine_speak(engine.0, null(), null(), None, None, null_mut()), SPM_INVALID_ARGUMENT);
}

#[test]
fn utterances_come_from_ssml_and_adjust_settings() {
    assert!(spm_utterance_from_ssml(c("<speak>a").as_ptr()).is_null());
    assert_eq!(last_error(), "<speak> is not closed");
    assert!(spm_utterance_from_ssml(null()).is_null());
    let u = Utterance(spm_utterance_from_ssml(c("<speak><prosody rate=\"+20%\">Раз.</prosody><mark name=\"end\"/></speak>").as_ptr()));
    assert!(!u.0.is_null());
    let speed = c("speed");
    assert_eq!(spm_utterance_adjust(u.0, speed.as_ptr(), -100), SPM_OK);
    assert_eq!(spm_utterance_adjust(u.0, speed.as_ptr(), 101), SPM_OUT_OF_RANGE);
    assert_eq!(spm_utterance_adjust(u.0, c("voice").as_ptr(), 1), SPM_OUT_OF_RANGE);
    assert_eq!(spm_utterance_adjust(u.0, c("pace").as_ptr(), 1), SPM_UNKNOWN_SETTING);
    assert_eq!(spm_utterance_adjust(null_mut(), speed.as_ptr(), 1), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_utterance_push(u.0), SPM_OK);
    assert_eq!(spm_utterance_pop(u.0), SPM_OK);
    assert_eq!(spm_utterance_pop(u.0), SPM_OK);
    assert_eq!(spm_utterance_push(null_mut()), SPM_INVALID_ARGUMENT);
    let engine = Engine::new();
    let (rc, heard) = speak(&engine, &u, null());
    assert_eq!(rc, SPM_ERROR);
    assert_eq!(last_error(), "item 9: pop without a matching push");
    assert_eq!(heard.samples.len(), 0);
}

#[test]
fn user_dictionaries_are_parsed_loaded_and_attached() {
    assert!(spm_dictionary_parse(c("без знака").as_ptr()).is_null());
    assert_eq!(last_error(), "line 1: expected word=replacement");
    assert!(spm_dictionary_parse(null()).is_null());
    assert!(spm_dictionary_load(c("missing.dic").as_ptr()).is_null());
    assert_ne!(last_error().len(), 0);
    let dictionary = spm_dictionary_parse(c("кот=кошка\nre:x=y").as_ptr());
    assert!(!dictionary.is_null());
    assert_eq!(spm_dictionary_size(dictionary), 2);
    assert_eq!(spm_dictionary_size(null()), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_engine_add_dictionary(null_mut(), dictionary), SPM_INVALID_ARGUMENT);
    let engine = Engine::new();
    let (_, before) = speak_text(&engine, "кот", null());
    assert_eq!(spm_engine_add_dictionary(engine.0, dictionary), SPM_OK);
    spm_dictionary_free(dictionary);
    let (_, with) = speak_text(&engine, "кот", null());
    let (_, replaced) = speak_text(&engine, "кошка", null());
    assert_ne!(with, before);
    assert_eq!(with, replaced);
    assert_eq!(spm_engine_add_dictionary(engine.0, null()), SPM_INVALID_ARGUMENT);
    assert_eq!(spm_engine_clear_dictionaries(engine.0), SPM_OK);
    assert_eq!(spm_engine_clear_dictionaries(null_mut()), SPM_INVALID_ARGUMENT);
    let (_, cleared) = speak_text(&engine, "кот", null());
    assert_eq!(cleared, before);
}

#[test]
fn stress_and_presets_come_from_the_engine() {
    let engine = Engine::new();
    assert_eq!(string(spm_engine_stress(engine.0, c("мама мыла раму").as_ptr())), "ма'ма мы'ла ра'му");
    assert!(spm_engine_stress(engine.0, null()).is_null());
    assert!(spm_engine_stress(null_mut(), c("мама").as_ptr()).is_null());
    let (mut speed, mut timbre, mut melody) = (-2, -2, -2);
    assert_eq!(spm_engine_preset(engine.0, 0, &raw mut speed, &raw mut timbre, &raw mut melody), SPM_OK);
    assert!(speed >= 0 && timbre >= 0 && melody >= -1);
    assert_eq!(spm_engine_preset(engine.0, 0, null_mut(), null_mut(), null_mut()), SPM_OK);
    assert_eq!(spm_engine_preset(engine.0, LAST_VOICE + 1, null_mut(), null_mut(), null_mut()), SPM_INVALID_ARGUMENT);
}

#[test]
fn the_stream_gives_the_same_audio_and_marks_as_the_callbacks() {
    let engine = Engine::new();
    let u = Utterance(spm_utterance_from_ssml(c("<speak>Раз <mark name=\"m\"/>два. <break time=\"300ms\"/>Три.</speak>").as_ptr()));
    let settings = Settings::new();
    spm_settings_set(settings.0, c("voice").as_ptr(), LAST_VOICE);
    let (rc, spoken) = speak(&engine, &u, settings.0);
    assert_eq!(rc, SPM_OK);
    spm_engine_reset_state(engine.0);
    let stream = spm_engine_start(engine.0, u.0, settings.0);
    assert_eq!(spm_stream_outcome(stream), SPM_ERROR);
    let heard = streamed(stream);
    assert_eq!(spm_stream_outcome(stream), SPM_OK);
    let mut event = SpmEvent { kind: 0, samples: null(), count: 0, name: null(), sample: 0 };
    assert_eq!(spm_stream_next(stream, &raw mut event), 0);
    assert_eq!(spm_stream_next(stream, null_mut()), SPM_INVALID_ARGUMENT);
    spm_stream_free(stream);
    assert_eq!(heard.samples, spoken.samples);
    assert_eq!(heard.marks, spoken.marks);
    assert_eq!(heard.marks.len(), 1);
}

#[test]
fn a_rejected_utterance_starts_no_stream() {
    let engine = Engine::new();
    let u = Utterance::new();
    spm_utterance_pop(u.0);
    assert!(spm_engine_start(engine.0, u.0, null()).is_null());
    assert_eq!(last_error(), "item 1: pop without a matching push");
    assert!(spm_engine_start(engine.0, null(), null()).is_null());
    assert!(spm_engine_start(null_mut(), u.0, null()).is_null());
}

#[test]
fn a_callback_returning_non_zero_stops_the_speech() {
    let engine = Engine::new();
    let text = c("Раз два три четыре пять. Вышел зайчик погулять.");
    let mut whole = Heard::default();
    assert_eq!(spm_engine_speak_text(engine.0, text.as_ptr(), null(), Some(hear_audio), user(&mut whole)), SPM_OK);
    let mut heard = Heard { stop_after: Some(1), ..Heard::default() };
    assert_eq!(spm_engine_speak_text(engine.0, text.as_ptr(), null(), Some(hear_audio), user(&mut heard)), SPM_STOPPED);
    assert_eq!(heard.calls, 1);
    assert!(heard.samples.len() < whole.samples.len());
}

struct Stopper {
    engine: *mut SpmEngine,
    calls: AtomicUsize,
}

unsafe extern "C" fn stop_from_callback(user: *mut c_void, _: *const i16, _: usize) -> c_int {
    let stopper = unsafe { &*user.cast::<Stopper>() };
    if stopper.calls.fetch_add(1, Ordering::Relaxed) == 0 {
        spm_engine_stop(stopper.engine);
    }
    0
}

#[test]
fn a_stop_request_ends_the_current_speech_only() {
    let engine = Engine::new();
    let text = c("Раз два три четыре пять. Вышел зайчик погулять.");
    let stopper = Stopper { engine: engine.0, calls: AtomicUsize::new(0) };
    let user = std::ptr::from_ref(&stopper).cast_mut().cast();
    assert_eq!(spm_engine_speak_text(engine.0, text.as_ptr(), null(), Some(stop_from_callback), user), SPM_STOPPED);
    assert_eq!(stopper.calls.load(Ordering::Relaxed), 1);
    spm_engine_stop(engine.0);
    let (rc, samples) = speak_text(&engine, "Раз.", null());
    assert_eq!(rc, SPM_OK);
    assert_ne!(samples.len(), 0);
}

#[test]
fn a_stop_request_from_another_thread_ends_a_stream() {
    let engine = Engine::new();
    let u = Utterance::new();
    spm_utterance_text(u.0, c("Раз два три четыре пять. Вышел зайчик погулять. Вдруг охотник выбегает, прямо в зайчика стреляет.").as_ptr());
    let stream = spm_engine_start(engine.0, u.0, null());
    let mut event = SpmEvent { kind: 0, samples: null(), count: 0, name: null(), sample: 0 };
    assert_eq!(spm_stream_next(stream, &raw mut event), 1);
    let address = engine.0 as usize;
    std::thread::spawn(move || spm_engine_stop(address as *mut SpmEngine)).join().unwrap();
    assert_eq!(spm_stream_next(stream, &raw mut event), 0);
    assert_eq!(spm_stream_outcome(stream), SPM_STOPPED);
    spm_stream_free(stream);
    let (rc, _) = speak_text(&engine, "Раз.", null());
    assert_eq!(rc, SPM_OK);
}

#[test]
fn the_last_error_belongs_to_the_calling_thread() {
    assert_eq!(spm_settings_set(null_mut(), null(), 0), SPM_INVALID_ARGUMENT);
    let other = std::thread::spawn(|| {
        assert_eq!(spm_utterance_push(null_mut()), SPM_INVALID_ARGUMENT);
        last_error()
    })
    .join()
    .unwrap();
    assert_eq!(other, "utterance is null");
    assert_eq!(last_error(), "settings is null");
}

struct Asker {
    engine: *mut SpmEngine,
    speeds: Vec<c_int>,
}

unsafe extern "C" fn preset_from_callback(user: *mut c_void, _: *const i16, _: usize) -> c_int {
    let asker = unsafe { &mut *user.cast::<Asker>() };
    let mut speed = -2;
    assert_eq!(spm_engine_preset(asker.engine, LAST_VOICE, &raw mut speed, null_mut(), null_mut()), SPM_OK);
    asker.speeds.push(speed);
    0
}

#[test]
fn presets_can_be_read_during_speech() {
    let engine = Engine::new();
    let mut speed = -2;
    assert_eq!(spm_engine_preset(engine.0, LAST_VOICE, &raw mut speed, null_mut(), null_mut()), SPM_OK);
    let mut asker = Asker { engine: engine.0, speeds: Vec::new() };
    let user = std::ptr::from_mut(&mut asker).cast();
    assert_eq!(spm_engine_speak_text(engine.0, c("Раз два три.").as_ptr(), null(), Some(preset_from_callback), user), SPM_OK);
    assert_ne!(asker.speeds.len(), 0);
    assert!(asker.speeds.iter().all(|&s| s == speed));
}
