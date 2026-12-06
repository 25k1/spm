#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock, PoisonError};

use spm::{Resources, Voice};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindow, PostMessageW};
use windows::core::w;

use crate::config::HOME;
use crate::ducking::Ducking;
use crate::markup::Command;
use crate::plan::{DEFAULT_PITCH, DEFAULT_RATE, DEFAULT_VOLUME, HIGHEST, LANGUAGE, LCID, LOWEST, PRODUCT, Prosody, STEP, voice_id};
use crate::session::Session;
use crate::wasapi::{Wasapi, endpoint_for_port};

const INTERFACE_VERSION: u32 = 0x0390_0000;
const OK: i32 = 0;
const FAILED: i32 = 1;
const NOT_SUPPORTED: i32 = 0x77;
const NULL_POINTER: i32 = 0x7f;
const DRIVER_NAME: &str = "spm";
const DEFAULT_PUNCTUATION: u16 = 1;
const UPPER_CASE_PITCH_INCREMENT: u16 = 10;
const MIN_WORDS_IN_CLAUSE: i32 = 10;
const MAX_WORDS_IN_CLAUSE: i32 = 500;
const MAX_INDEX_DIFF: i32 = 500;
const WORDS_FORCE_SPEAK: u16 = 500;
const WORDS_AVERAGE_LENGTH: u16 = 20;

type This = *const Driver;
type Text = *const u16;
type Callback = unsafe extern "C" fn(*mut c_void, i32);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

unsafe fn read(text: Text) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let mut length = 0;
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) }))
}

fn guard<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or_else(|_| {
        log::error!("a call from JAWS panicked");
        fallback
    })
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Default)]
struct Indexes {
    window: Mutex<(usize, u32)>,
    pending: Mutex<VecDeque<i32>>,
}

impl Indexes {
    fn post(&self, index: i32) {
        let (window, message) = *locked(&self.window);
        let mut hwnd = HWND(window as *mut c_void);
        if window == 0 || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            let Ok(found) = (unsafe { FindWindowW(w!("JFW"), None) }) else {
                locked(&self.pending).push_back(index);
                return;
            };
            hwnd = found;
        }
        if unsafe { PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(index as isize)) }.is_err() {
            locked(&self.pending).push_back(index);
        }
    }
}

struct Names {
    product: Vec<u16>,
    driver: Vec<u16>,
    language: Vec<u16>,
    default_voice: Vec<u16>,
    default_id: Vec<u16>,
    voices: Vec<Vec<u16>>,
    languages: Vec<Vec<u16>>,
}

impl Names {
    fn new() -> Self {
        let default = Prosody::default().voice;
        Self {
            product: wide(PRODUCT),
            driver: wide(DRIVER_NAME),
            language: wide(LANGUAGE),
            default_voice: wide(default.info().name),
            default_id: wide(&voice_id(default)),
            voices: Voice::all().iter().map(|v| wide(&voice_id(v.voice))).collect(),
            languages: vec![wide(LANGUAGE)],
        }
    }
}

#[repr(C)]
pub(crate) struct Driver {
    vtable: &'static VTable,
    session: Mutex<Option<Session>>,
    callback: Mutex<Option<(Callback, usize)>>,
    indexes: Arc<Indexes>,
    ducking: Arc<Ducking>,
    endpoint: Mutex<Option<String>>,
    command: Mutex<Vec<u16>>,
    names: Names,
    resources: OnceLock<Result<Arc<Resources>, String>>,
}

static DRIVER: OnceLock<Driver> = OnceLock::new();
static LOGGING: Once = Once::new();

fn driver() -> &'static Driver {
    DRIVER.get_or_init(|| Driver {
        vtable: &VTABLE,
        session: Mutex::new(None),
        callback: Mutex::new(None),
        indexes: Arc::default(),
        ducking: Arc::default(),
        endpoint: Mutex::new(None),
        command: Mutex::new(Vec::new()),
        names: Names::new(),
        resources: OnceLock::new(),
    })
}

impl Driver {
    fn command(&self, command: &Command) -> Text {
        let mut buffer = locked(&self.command);
        *buffer = wide(&command.encode());
        buffer.as_ptr()
    }

    fn session(&self) -> Result<MutexGuard<'_, Option<Session>>, String> {
        let mut session = locked(&self.session);
        if session.is_none() {
            let resources = self.resources.get_or_init(|| Resources::embedded().map_err(|e| e.to_string())).clone()?;
            let indexes = Arc::clone(&self.indexes);
            let ducking = Arc::clone(&self.ducking);
            let endpoint = locked(&self.endpoint).clone();
            *session = Some(Session::open(
                resources,
                Box::new(move || Wasapi::open(endpoint.as_deref())),
                Box::new(move |index| indexes.post(index)),
                Box::new(move |playing| ducking.playing(playing)),
                HOME.path(),
            )?);
            log::info!("speech started");
        }
        Ok(session)
    }

    fn with_session(&self, action: impl FnOnce(&Session)) -> i32 {
        match self.session() {
            Ok(session) => {
                if let Some(session) = session.as_ref() {
                    action(session);
                }
                OK
            }
            Err(e) => {
                log::error!("cannot start speech: {e}");
                FAILED
            }
        }
    }

    fn deliver(&self, index: i32) {
        let callback = *locked(&self.callback);
        if let Some((callback, context)) = callback {
            unsafe { callback(context as *mut c_void, index) };
        }
    }
}

unsafe fn retrieve(items: &[Vec<u16>], out: *mut Text, max: u16, count: *mut u16) -> i32 {
    if out.is_null() || count.is_null() {
        return NULL_POINTER;
    }
    let n = items.len().min(usize::from(max));
    for (i, item) in items.iter().take(n).enumerate() {
        unsafe { *out.add(i) = item.as_ptr() };
    }
    unsafe { *count = u16::try_from(n).unwrap_or(u16::MAX) };
    OK
}

#[repr(C)]
struct VTable {
    get_default_speed: unsafe extern "C" fn(This) -> u32,
    get_default_volume: unsafe extern "C" fn(This) -> u32,
    get_default_pitch: unsafe extern "C" fn(This) -> u16,
    get_default_punctuation: unsafe extern "C" fn(This) -> u16,
    get_default_upc_increment: unsafe extern "C" fn(This) -> u16,
    get_default_voice_name: unsafe extern "C" fn(This) -> Text,
    get_default_language: unsafe extern "C" fn(This) -> Text,
    get_max_speed: unsafe extern "C" fn(This) -> u32,
    get_min_speed: unsafe extern "C" fn(This) -> u32,
    get_max_pitch: unsafe extern "C" fn(This) -> u16,
    get_min_pitch: unsafe extern "C" fn(This) -> u16,
    get_max_volume: unsafe extern "C" fn(This) -> u32,
    get_min_volume: unsafe extern "C" fn(This) -> u32,
    get_index_string: unsafe extern "C" fn(This, u16) -> Text,
    get_voice_string: unsafe extern "C" fn(This, Text) -> Text,
    get_speed_string: unsafe extern "C" fn(This, u32) -> Text,
    get_pitch_string: unsafe extern "C" fn(This, u16) -> Text,
    get_volume_string: unsafe extern "C" fn(This, u32) -> Text,
    get_language_string: unsafe extern "C" fn(This, Text) -> Text,
    get_force_speech_string: unsafe extern "C" fn(This) -> Text,
    get_speed_increment: unsafe extern "C" fn(This) -> u32,
    get_pitch_increment: unsafe extern "C" fn(This) -> u16,
    get_volume_increment: unsafe extern "C" fn(This) -> u32,
    get_min_words_in_clause: unsafe extern "C" fn(This) -> i32,
    get_max_words_in_clause: unsafe extern "C" fn(This) -> i32,
    get_max_index_diff: unsafe extern "C" fn(This) -> i32,
    words_force_speak: unsafe extern "C" fn(This) -> u16,
    words_percent_spoken_before_send: unsafe extern "C" fn(This) -> u16,
    words_average_length: unsafe extern "C" fn(This) -> u16,
    send_to_tts: unsafe extern "C" fn(This, Text) -> i32,
    stop_speech: unsafe extern "C" fn(This) -> i32,
    pause_speech: unsafe extern "C" fn(This) -> i32,
    resume_speech: unsafe extern "C" fn(This) -> i32,
    set_index_callback: unsafe extern "C" fn(This, Option<Callback>, *mut c_void) -> i32,
    check_index: unsafe extern "C" fn(This) -> i32,
    retrieve_voices: unsafe extern "C" fn(This, *mut Text, u16, *mut u16) -> i32,
    get_voice_default_pitch: unsafe extern "C" fn(This, Text) -> u16,
    get_voice_default_volume: unsafe extern "C" fn(This, Text) -> u32,
    get_voice_default_speed: unsafe extern "C" fn(This, Text) -> u32,
    get_tts_product_name: unsafe extern "C" fn(This) -> Text,
    open_tts: unsafe extern "C" fn(This, Text, Text, *mut c_void, u32) -> i32,
    close_tts: unsafe extern "C" fn(This) -> i32,
    release_driver: unsafe extern "C" fn(This) -> u32,
    process_window_message: unsafe extern "C" fn(This, u32, usize, isize) -> i32,
    retrieve_languages: unsafe extern "C" fn(This, *mut Text, u16, *mut u16) -> i32,
    set_language: unsafe extern "C" fn(This, Text) -> i32,
    share_sound_card: unsafe extern "C" fn(This, i32),
    unknown_47: unsafe extern "C" fn(This) -> i32,
    line_pauses: unsafe extern "C" fn(This, i32),
    is_speaking: unsafe extern "C" fn(This) -> i32,
    set_punctuation: unsafe extern "C" fn(This, i32) -> i32,
    uses_sound_card: unsafe extern "C" fn(This) -> i32,
    get_driver_name: unsafe extern "C" fn(This) -> Text,
    set_speech_priority: unsafe extern "C" fn(This, i32) -> i32,
    get_silence_string: unsafe extern "C" fn(This, u32) -> Text,
    set_speech_rate: unsafe extern "C" fn(This, u32) -> i32,
    set_speech_volume: unsafe extern "C" fn(This, u32) -> i32,
    adapt_to_new_desktop: unsafe extern "C" fn(This) -> i32,
    get_preferred_voice_for_language: unsafe extern "C" fn(This, Text) -> Text,
    load_voice: unsafe extern "C" fn(This, Text) -> i32,
    set_audio_ducking: unsafe extern "C" fn(This, i32) -> i32,
    unknown_61: unsafe extern "C" fn(This, u8) -> i32,
    unknown_62: unsafe extern "C" fn(This) -> i32,
    unknown_63: unsafe extern "C" fn(This, Text, Text) -> i32,
}

unsafe extern "C" fn default_speed(_: This) -> u32 {
    DEFAULT_RATE
}

unsafe extern "C" fn default_volume(_: This) -> u32 {
    DEFAULT_VOLUME
}

unsafe extern "C" fn default_pitch(_: This) -> u16 {
    u16::try_from(DEFAULT_PITCH).unwrap_or_default()
}

unsafe extern "C" fn default_punctuation(_: This) -> u16 {
    DEFAULT_PUNCTUATION
}

unsafe extern "C" fn upper_case_increment(_: This) -> u16 {
    UPPER_CASE_PITCH_INCREMENT
}

unsafe extern "C" fn default_voice_name(_: This) -> Text {
    driver().names.default_voice.as_ptr()
}

unsafe extern "C" fn default_language(_: This) -> Text {
    driver().names.language.as_ptr()
}

unsafe extern "C" fn highest(_: This) -> u32 {
    HIGHEST
}

unsafe extern "C" fn lowest(_: This) -> u32 {
    LOWEST
}

unsafe extern "C" fn highest_pitch(_: This) -> u16 {
    u16::try_from(HIGHEST).unwrap_or_default()
}

unsafe extern "C" fn lowest_pitch(_: This) -> u16 {
    u16::try_from(LOWEST).unwrap_or_default()
}

unsafe extern "C" fn index_string(_: This, index: u16) -> Text {
    guard(std::ptr::null(), || driver().command(&Command::Index(index)))
}

unsafe extern "C" fn voice_string(_: This, voice: Text) -> Text {
    guard(std::ptr::null(), || driver().command(&Command::Voice(unsafe { read(voice) }.unwrap_or_default())))
}

unsafe extern "C" fn speed_string(_: This, speed: u32) -> Text {
    guard(std::ptr::null(), || driver().command(&Command::Rate(speed)))
}

unsafe extern "C" fn pitch_string(_: This, pitch: u16) -> Text {
    guard(std::ptr::null(), || driver().command(&Command::Pitch(u32::from(pitch))))
}

unsafe extern "C" fn volume_string(_: This, volume: u32) -> Text {
    guard(std::ptr::null(), || driver().command(&Command::Volume(volume)))
}

unsafe extern "C" fn language_string(_: This, language: Text) -> Text {
    guard(std::ptr::null(), || driver().command(&Command::Language(unsafe { read(language) }.unwrap_or_default())))
}

unsafe extern "C" fn force_string(_: This) -> Text {
    guard(std::ptr::null(), || driver().command(&Command::Force))
}

unsafe extern "C" fn silence_string(_: This, milliseconds: u32) -> Text {
    guard(std::ptr::null(), || driver().command(&Command::Silence(milliseconds)))
}

unsafe extern "C" fn step(_: This) -> u32 {
    STEP
}

unsafe extern "C" fn pitch_step(_: This) -> u16 {
    u16::try_from(STEP).unwrap_or_default()
}

unsafe extern "C" fn min_words_in_clause(_: This) -> i32 {
    MIN_WORDS_IN_CLAUSE
}

unsafe extern "C" fn max_words_in_clause(_: This) -> i32 {
    MAX_WORDS_IN_CLAUSE
}

unsafe extern "C" fn max_index_diff(_: This) -> i32 {
    MAX_INDEX_DIFF
}

unsafe extern "C" fn words_force_speak(_: This) -> u16 {
    WORDS_FORCE_SPEAK
}

unsafe extern "C" fn words_percent_spoken(_: This) -> u16 {
    0
}

unsafe extern "C" fn words_average_length(_: This) -> u16 {
    WORDS_AVERAGE_LENGTH
}

unsafe extern "C" fn send_to_tts(_: This, text: Text) -> i32 {
    guard(FAILED, || {
        let Some(text) = (unsafe { read(text) }) else { return NULL_POINTER };
        log::trace!("SendToTTS {text:?}");
        driver().with_session(|session| session.send(&text))
    })
}

unsafe extern "C" fn stop_speech(_: This) -> i32 {
    guard(FAILED, || {
        if let Some(session) = locked(&driver().session).as_ref() {
            session.stop();
        }
        locked(&driver().indexes.pending).clear();
        OK
    })
}

unsafe extern "C" fn pause_speech(_: This) -> i32 {
    guard(FAILED, || driver().with_session(|session| session.pause(true)))
}

unsafe extern "C" fn resume_speech(_: This) -> i32 {
    guard(FAILED, || driver().with_session(|session| session.pause(false)))
}

unsafe extern "C" fn set_index_callback(_: This, callback: Option<Callback>, context: *mut c_void) -> i32 {
    guard(FAILED, || {
        *locked(&driver().callback) = callback.map(|c| (c, context as usize));
        OK
    })
}

unsafe extern "C" fn check_index(_: This) -> i32 {
    guard(FAILED, || {
        let pending: Vec<i32> = locked(&driver().indexes.pending).drain(..).collect();
        for index in pending {
            driver().deliver(index);
        }
        OK
    })
}

unsafe extern "C" fn retrieve_voices(_: This, out: *mut Text, max: u16, count: *mut u16) -> i32 {
    guard(FAILED, || unsafe { retrieve(&driver().names.voices, out, max, count) })
}

unsafe extern "C" fn retrieve_languages(_: This, out: *mut Text, max: u16, count: *mut u16) -> i32 {
    guard(FAILED, || unsafe { retrieve(&driver().names.languages, out, max, count) })
}

unsafe extern "C" fn voice_default_pitch(_: This, _: Text) -> u16 {
    u16::try_from(DEFAULT_PITCH).unwrap_or_default()
}

unsafe extern "C" fn voice_default_volume(_: This, _: Text) -> u32 {
    DEFAULT_VOLUME
}

unsafe extern "C" fn voice_default_speed(_: This, _: Text) -> u32 {
    DEFAULT_RATE
}

unsafe extern "C" fn product_name(_: This) -> Text {
    driver().names.product.as_ptr()
}

unsafe extern "C" fn driver_name(_: This) -> Text {
    driver().names.driver.as_ptr()
}

unsafe extern "C" fn open_tts(_: This, synthesizer: Text, port: Text, window: *mut c_void, message: u32) -> i32 {
    guard(FAILED, || {
        let (synthesizer, port) = unsafe { (read(synthesizer), read(port)) };
        log::info!("OpenTTS synthesizer {synthesizer:?}, port {port:?}, message 0x{message:X}");
        let driver = driver();
        *locked(&driver.indexes.window) = (window as usize, message);
        driver.ducking.window(window as usize);
        let endpoint = port.as_deref().and_then(endpoint_for_port);
        if port.as_deref().is_some_and(|p| !p.trim().is_empty()) && endpoint.is_none() {
            log::warn!("port {port:?} names no audio device, using the default device");
        }
        let mut chosen = locked(&driver.endpoint);
        if *chosen == endpoint {
            drop(chosen);
        } else {
            *chosen = endpoint;
            drop(chosen);
            let session = locked(&driver.session).take();
            drop(session);
        }
        driver.with_session(|_| {})
    })
}

unsafe extern "C" fn close_tts(_: This) -> i32 {
    guard(FAILED, || {
        log::info!("CloseTTS");
        let session = locked(&driver().session).take();
        drop(session);
        OK
    })
}

unsafe extern "C" fn release_driver(_: This) -> u32 {
    1
}

unsafe extern "C" fn process_window_message(_: This, _: u32, _: usize, index: isize) -> i32 {
    guard(FAILED, || {
        driver().deliver(i32::try_from(index).unwrap_or(-1));
        OK
    })
}

unsafe extern "C" fn not_supported_text(_: This, _: Text) -> i32 {
    NOT_SUPPORTED
}

unsafe extern "C" fn not_supported_number(_: This, _: u32) -> i32 {
    NOT_SUPPORTED
}

unsafe extern "C" fn not_supported(_: This) -> i32 {
    NOT_SUPPORTED
}

unsafe extern "C" fn not_supported_flag(_: This, _: u8) -> i32 {
    NOT_SUPPORTED
}

unsafe extern "C" fn not_supported_two(_: This, _: Text, _: Text) -> i32 {
    NOT_SUPPORTED
}

unsafe extern "C" fn ignored(_: This, _: i32) {}

unsafe extern "C" fn yes(_: This) -> i32 {
    1
}

unsafe extern "C" fn accepted(_: This, _: i32) -> i32 {
    OK
}

unsafe extern "C" fn set_audio_ducking(_: This, enabled: i32) -> i32 {
    guard(FAILED, || {
        driver().ducking.enable(enabled != 0);
        OK
    })
}

unsafe extern "C" fn zero(_: This, _: i32) -> i32 {
    0
}

unsafe extern "C" fn done(_: This) -> i32 {
    OK
}

unsafe extern "C" fn is_speaking(_: This) -> i32 {
    guard(0, || i32::from(locked(&driver().session).as_ref().is_some_and(Session::busy)))
}

unsafe extern "C" fn preferred_voice(_: This, language: Text) -> Text {
    guard(std::ptr::null(), || {
        let language = unsafe { read(language) }.unwrap_or_default();
        let lcid = u32::from_str_radix(language.trim().trim_start_matches("0x").trim_start_matches("0X"), 16).ok();
        if lcid == Some(LCID) { driver().names.default_id.as_ptr() } else { std::ptr::null() }
    })
}

static VTABLE: VTable = VTable {
    get_default_speed: default_speed,
    get_default_volume: default_volume,
    get_default_pitch: default_pitch,
    get_default_punctuation: default_punctuation,
    get_default_upc_increment: upper_case_increment,
    get_default_voice_name: default_voice_name,
    get_default_language: default_language,
    get_max_speed: highest,
    get_min_speed: lowest,
    get_max_pitch: highest_pitch,
    get_min_pitch: lowest_pitch,
    get_max_volume: highest,
    get_min_volume: lowest,
    get_index_string: index_string,
    get_voice_string: voice_string,
    get_speed_string: speed_string,
    get_pitch_string: pitch_string,
    get_volume_string: volume_string,
    get_language_string: language_string,
    get_force_speech_string: force_string,
    get_speed_increment: step,
    get_pitch_increment: pitch_step,
    get_volume_increment: step,
    get_min_words_in_clause: min_words_in_clause,
    get_max_words_in_clause: max_words_in_clause,
    get_max_index_diff: max_index_diff,
    words_force_speak,
    words_percent_spoken_before_send: words_percent_spoken,
    words_average_length,
    send_to_tts,
    stop_speech,
    pause_speech,
    resume_speech,
    set_index_callback,
    check_index,
    retrieve_voices,
    get_voice_default_pitch: voice_default_pitch,
    get_voice_default_volume: voice_default_volume,
    get_voice_default_speed: voice_default_speed,
    get_tts_product_name: product_name,
    open_tts,
    close_tts,
    release_driver,
    process_window_message,
    retrieve_languages,
    set_language: not_supported_text,
    share_sound_card: ignored,
    unknown_47: yes,
    line_pauses: ignored,
    is_speaking,
    set_punctuation: accepted,
    uses_sound_card: yes,
    get_driver_name: driver_name,
    set_speech_priority: zero,
    get_silence_string: silence_string,
    set_speech_rate: not_supported_number,
    set_speech_volume: not_supported_number,
    adapt_to_new_desktop: done,
    get_preferred_voice_for_language: preferred_voice,
    load_voice: not_supported_text,
    set_audio_ducking,
    unknown_61: not_supported_flag,
    unknown_62: not_supported,
    unknown_63: not_supported_two,
};

#[unsafe(no_mangle)]
unsafe extern "C" fn GetTTSInterfaceW(out: *mut This) -> i32 {
    guard(FAILED, || {
        LOGGING.call_once(|| {
            spm_driver::start_log(&HOME);
            log::info!("Speaking Mouse {} for JAWS, {}-bit", spm::VERSION, usize::BITS);
        });
        if out.is_null() {
            return NULL_POINTER;
        }
        unsafe { *out = std::ptr::from_ref(driver()) };
        OK
    })
}

#[unsafe(no_mangle)]
extern "C" fn GetTTSInterfaceVersion() -> u32 {
    INTERFACE_VERSION
}
