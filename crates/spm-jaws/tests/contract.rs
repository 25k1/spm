#![cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
};
use windows::core::{HSTRING, s, w};

const INDEX_MESSAGE: u32 = 0x415;
const ESCAPE: char = '\u{1b}';

type Text = *const u16;

struct Driver {
    this: *const c_void,
    vtable: *const usize,
    version: u32,
    get: unsafe extern "C" fn(*mut *const c_void) -> i32,
}

unsafe impl Send for Driver {}
unsafe impl Sync for Driver {}

static DRIVER: OnceLock<Driver> = OnceLock::new();
static SERIAL: Mutex<()> = Mutex::new(());
static INDEXES: Mutex<Vec<i32>> = Mutex::new(Vec::new());

macro_rules! slot {
    ($driver:expr, $n:expr, fn($($ty:ty),*) -> $ret:ty $(, $arg:expr)*) => {{
        let driver: &Driver = $driver;
        let f: unsafe extern "C" fn(*const c_void $(, $ty)*) -> $ret = unsafe { std::mem::transmute(*driver.vtable.add($n)) };
        unsafe { f(driver.this $(, $arg)*) }
    }};
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn read(text: Text) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let mut length = 0;
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) }))
}

fn library() -> PathBuf {
    let built = spm_testing::built_library("spm-jaws", "spmjaws.dll");
    let temporary = std::env::temp_dir();
    for old in std::fs::read_dir(&temporary).into_iter().flatten().flatten() {
        if old.file_name().to_string_lossy().starts_with("spm_jaws_contract_") {
            drop(std::fs::remove_dir_all(old.path()));
        }
    }
    let home = temporary.join(format!("spm_jaws_contract_{}", std::process::id()));
    let folder = home.join("Drivers").join("spm");
    std::fs::create_dir_all(&folder).unwrap();
    let jls = folder.join("spm.jls");
    std::fs::copy(&built, &jls).unwrap_or_else(|e| panic!("cannot copy {}: {e}", built.display()));
    unsafe { std::env::set_var("SPM_JFW_HOME", &home) };
    jls
}

fn driver() -> &'static Driver {
    DRIVER.get_or_init(|| {
        let jls = library();
        let module =
            unsafe { LoadLibraryExW(&HSTRING::from(jls.as_path()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) }.unwrap();
        let get = unsafe { GetProcAddress(module, s!("GetTTSInterfaceW")) }.unwrap();
        let version = unsafe { GetProcAddress(module, s!("GetTTSInterfaceVersion")) }.unwrap();
        let get: unsafe extern "C" fn(*mut *const c_void) -> i32 = unsafe { std::mem::transmute(get) };
        let version: unsafe extern "C" fn() -> u32 = unsafe { std::mem::transmute(version) };
        let mut this = std::ptr::null();
        assert_eq!(unsafe { get(&raw mut this) }, 0);
        let vtable = unsafe { *this.cast::<*const usize>() };
        Driver { this, vtable, version: unsafe { version() }, get }
    })
}

unsafe extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == INDEX_MESSAGE {
        let result = slot!(driver(), 43, fn(u32, usize, isize) -> i32, 0, 0, lparam.0);
        assert_eq!(result, 0);
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn indexes() -> Vec<i32> {
    INDEXES.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

unsafe extern "C" fn on_index(_: *mut c_void, index: i32) {
    INDEXES.lock().unwrap_or_else(PoisonError::into_inner).push(index);
}

struct Jaws {
    driver: &'static Driver,
    _serial: MutexGuard<'static, ()>,
}

fn home() -> PathBuf {
    driver();
    PathBuf::from(std::env::var_os("SPM_JFW_HOME").unwrap())
}

fn log() -> String {
    std::fs::read_to_string(home().join("spm.log")).unwrap()
}

impl Jaws {
    fn open() -> Self {
        Self::open_on("")
    }

    fn open_on(port: &str) -> Self {
        let serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        let driver = driver();
        let instance = unsafe { GetModuleHandleW(None) }.unwrap();
        let class = WNDCLASSW { lpfnWndProc: Some(window_procedure), hInstance: instance.into(), lpszClassName: w!("spm_jaws_contract"), ..Default::default() };
        unsafe { RegisterClassW(&raw const class) };
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("spm_jaws_contract"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance.into()),
                None,
            )
        }
        .unwrap();
        assert_eq!(slot!(driver, 33, fn(Option<unsafe extern "C" fn(*mut c_void, i32)>, *mut c_void) -> i32, Some(on_index), std::ptr::null_mut()), 0);
        let name = wide("spm");
        let port = wide(port);
        assert_eq!(slot!(driver, 40, fn(Text, Text, *mut c_void, u32) -> i32, name.as_ptr(), port.as_ptr(), window.0, INDEX_MESSAGE), 0);
        INDEXES.lock().unwrap_or_else(PoisonError::into_inner).clear();
        Self { driver, _serial: serial }
    }

    fn string(&self, n: usize) -> String {
        read(slot!(self.driver, n, fn() -> Text)).unwrap()
    }

    fn command(&self, n: usize, value: u32) -> String {
        read(slot!(self.driver, n, fn(u32) -> Text, value)).unwrap()
    }

    fn named(&self, n: usize, value: &str) -> Option<String> {
        let value = wide(value);
        read(slot!(self.driver, n, fn(Text) -> Text, value.as_ptr()))
    }

    fn index(&self, index: u16) -> String {
        read(slot!(self.driver, 13, fn(u16) -> Text, index)).unwrap()
    }

    fn send(&self, text: &str) {
        let text = wide(text);
        assert_eq!(slot!(self.driver, 29, fn(Text) -> i32, text.as_ptr()), 0);
    }

    fn speaking(&self) -> bool {
        slot!(self.driver, 49, fn() -> i32) != 0
    }

    fn pump(&self, until: impl Fn(&Self) -> bool, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&raw const message) };
            }
            if until(self) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }

    fn silent(&self) -> String {
        self.command(17, 0)
    }

    fn list(&self, n: usize, max: u16) -> Vec<String> {
        let mut out = vec![std::ptr::null::<u16>(); usize::from(max)];
        let mut count = 0u16;
        assert_eq!(slot!(self.driver, n, fn(*mut Text, u16, *mut u16) -> i32, out.as_mut_ptr(), max, &raw mut count), 0);
        out[..usize::from(count)].iter().map(|t| read(*t).unwrap()).collect()
    }
}

impl Drop for Jaws {
    fn drop(&mut self) {
        assert_eq!(slot!(self.driver, 30, fn() -> i32), 0);
        assert_eq!(slot!(self.driver, 41, fn() -> i32), 0);
    }
}

#[test]
fn the_exports_give_1_driver_and_the_interface_version() {
    let jaws = Jaws::open();
    assert_eq!(jaws.driver.version, 0x0390_0000);
    let mut again = std::ptr::null();
    assert_eq!(unsafe { (jaws.driver.get)(&raw mut again) }, 0);
    assert_eq!(again, jaws.driver.this);
    assert_eq!(unsafe { (jaws.driver.get)(std::ptr::null_mut()) }, 0x7f);
}

#[test]
fn ranges_defaults_and_names_come_from_their_slots() {
    let jaws = Jaws::open();
    let d = jaws.driver;
    assert_eq!([0, 1, 7, 8, 11, 12, 20, 22].map(|n| slot!(d, n, fn() -> u32)), [50, 100, 100, 0, 100, 0, 5, 5]);
    assert_eq!([2, 3, 4, 9, 10, 21, 26, 27, 28].map(|n| slot!(d, n, fn() -> u16)), [50, 1, 10, 100, 0, 5, 500, 0, 20]);
    assert_eq!([23, 24, 25].map(|n| slot!(d, n, fn() -> i32)), [10, 500, 500]);
    assert_eq!(jaws.string(5), "Петрович");
    assert_eq!(jaws.string(6), "0x419");
    assert_eq!(jaws.string(39), "Speaking Mouse");
    assert_eq!(jaws.string(52), "spm");
    let voices = jaws.list(35, 250);
    assert_eq!(voices.len(), if spm::Voice::Dictor.is_built() { 11 } else { 10 });
    assert_eq!(voices[0], "0x419|Speaking Mouse|КингКонг");
    assert_eq!(voices.last().unwrap(), if spm::Voice::Dictor.is_built() { "0x419|Speaking Mouse|Диктор" } else { "0x419|Speaking Mouse|Капитан" });
    assert_eq!(jaws.list(35, 3).len(), 3);
    assert_eq!(jaws.list(44, 60), ["0x419"]);
    assert_eq!(jaws.named(58, "0x419").as_deref(), Some("0x419|Speaking Mouse|Петрович"));
    assert_eq!(jaws.named(58, "0x409"), None);
    let name = wide("Диктор");
    assert_eq!(slot!(d, 36, fn(Text) -> u16, name.as_ptr()), 50);
    assert_eq!(slot!(d, 37, fn(Text) -> u32, name.as_ptr()), 100);
    assert_eq!(slot!(d, 38, fn(Text) -> u32, name.as_ptr()), 50);
    assert_eq!(slot!(d, 42, fn() -> u32), 1);
    assert_eq!([47, 51].map(|n| slot!(d, n, fn() -> i32)), [1, 1]);
    assert_eq!(slot!(d, 45, fn(Text) -> i32, name.as_ptr()), 0x77);
    assert_eq!(slot!(d, 59, fn(Text) -> i32, name.as_ptr()), 0x77);
    assert_eq!([55, 56].map(|n| slot!(d, n, fn(u32) -> i32, 50)), [0x77, 0x77]);
    assert_eq!(slot!(d, 60, fn(i32) -> i32, 1), 0);
    let mut out = [std::ptr::null::<u16>(); 1];
    assert_eq!(slot!(d, 35, fn(*mut Text, u16, *mut u16) -> i32, out.as_mut_ptr(), 1, std::ptr::null_mut()), 0x7f);
}

#[test]
fn the_markup_strings_are_escape_commands() {
    let jaws = Jaws::open();
    assert_eq!(jaws.index(7), format!("{ESCAPE}index=7{ESCAPE}"));
    assert_eq!(jaws.command(15, 70), format!("{ESCAPE}rate=70{ESCAPE}"));
    assert_eq!(read(slot!(jaws.driver, 16, fn(u16) -> Text, 40)).unwrap(), format!("{ESCAPE}pitch=40{ESCAPE}"));
    assert_eq!(jaws.command(17, 90), format!("{ESCAPE}volume=90{ESCAPE}"));
    assert_eq!(jaws.command(54, 250), format!("{ESCAPE}silence=250{ESCAPE}"));
    assert_eq!(jaws.string(19), format!("{ESCAPE}force={ESCAPE}"));
    assert_eq!(jaws.named(14, "Диктор").unwrap(), format!("{ESCAPE}voice=Диктор{ESCAPE}"));
    assert_eq!(jaws.named(18, "0x419").unwrap(), format!("{ESCAPE}language=0x419{ESCAPE}"));
}

#[test]
fn speech_posts_its_indexes_to_the_window_in_order() {
    let jaws = Jaws::open();
    let text = format!(
        "{}{}{}Раз{} два, три{} четыре.{}{}",
        jaws.named(18, "0x419").unwrap(),
        jaws.named(14, "Диктор").unwrap(),
        jaws.silent(),
        jaws.index(1),
        jaws.index(2),
        jaws.string(19),
        jaws.index(3)
    );
    jaws.send(&text);
    assert!(jaws.speaking());
    assert!(jaws.pump(|j| indexes().len() == 3 && !j.speaking(), Duration::from_secs(15)), "{:?}", indexes());
    assert_eq!(indexes(), [1, 2, 3]);
}

#[test]
fn stop_silences_within_200_ms_and_drops_the_indexes() {
    let jaws = Jaws::open();
    let mut text = jaws.silent();
    for index in 10..40 {
        text.push_str("Это предложение здесь, чтобы его прервали. ");
        text.push_str(&jaws.index(index));
    }
    jaws.send(&text);
    assert!(jaws.pump(|_| !indexes().is_empty(), Duration::from_secs(15)));
    let stopped = Instant::now();
    assert_eq!(slot!(jaws.driver, 30, fn() -> i32), 0);
    while jaws.speaking() && stopped.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(stopped.elapsed() < Duration::from_millis(200), "{:?}", stopped.elapsed());
    let after = indexes();
    jaws.pump(|_| false, Duration::from_millis(500));
    assert_eq!(indexes(), after);
    jaws.send(&format!("Снова.{}", jaws.index(99)));
    assert!(jaws.pump(|_| indexes().last() == Some(&99), Duration::from_secs(15)));
}

#[test]
fn pause_holds_speech_until_resumed() {
    let jaws = Jaws::open();
    jaws.send(&format!("{}Раз два три четыре пять.{}", jaws.silent(), jaws.index(5)));
    assert_eq!(slot!(jaws.driver, 31, fn() -> i32), 0);
    jaws.pump(|_| false, Duration::from_millis(3000));
    assert!(jaws.speaking());
    assert_eq!(indexes(), []);
    assert_eq!(slot!(jaws.driver, 32, fn() -> i32), 0);
    assert!(jaws.pump(|j| indexes() == [5] && !j.speaking(), Duration::from_secs(15)));
}

#[test]
fn speech_before_open_and_after_close_starts_the_driver_again() {
    let jaws = Jaws::open();
    assert_eq!(slot!(jaws.driver, 41, fn() -> i32), 0);
    assert!(!jaws.speaking());
    jaws.send(&format!("{}Ещё раз.{}", jaws.silent(), jaws.index(8)));
    assert!(jaws.pump(|j| indexes() == [8] && !j.speaking(), Duration::from_secs(15)));
}

#[test]
fn the_log_file_records_the_driver_starting() {
    let jaws = Jaws::open();
    drop(jaws);
    let log = log();
    assert!(log.contains("for JAWS, 64-bit"), "{log}");
    assert!(log.contains("OpenTTS synthesizer Some(\"spm\")"), "{log}");
}

#[test]
fn spm_ini_in_the_home_folder_is_read_and_its_problems_logged() {
    let jaws = Jaws::open();
    let ini = home().join("spm.ini");
    std::fs::write(&ini, "[Settings]\npauses=999\nstress=off\n[Driver]\nSpellCharacters=off\n").unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    jaws.send(&format!("{}Раз.{}", jaws.silent(), jaws.index(3)));
    assert!(jaws.pump(|j| indexes() == [3] && !j.speaking(), Duration::from_secs(15)));
    drop(jaws);
    std::fs::remove_file(ini).unwrap();
    let log = log();
    assert!(log.contains("spm.ini line 2: setting pauses is 999, outside 0..300"), "{log}");
    assert!(log.contains("settings: stress; dictionaries: 0"), "{log}");
}

#[test]
fn the_port_jaws_gives_picks_the_audio_device() {
    let jaws = Jaws::open_on("0");
    jaws.send(&format!("{}Раз.{}", jaws.silent(), jaws.index(4)));
    assert!(jaws.pump(|j| indexes() == [4] && !j.speaking(), Duration::from_secs(15)));
    drop(jaws);
    let first = log();
    assert!(first.contains("audio stream open on the device chosen in JAWS") || first.contains("names no audio device"), "{first}");
    let jaws = Jaws::open_on("speakers");
    drop(jaws);
    assert!(log().contains("port Some(\"speakers\") names no audio device"));
}

#[test]
fn ducking_is_switched_by_jaws_and_speech_goes_on() {
    let jaws = Jaws::open();
    assert_eq!(slot!(jaws.driver, 60, fn(i32) -> i32, 1), 0);
    jaws.send(&format!("{}Раз.{}", jaws.silent(), jaws.index(6)));
    assert!(jaws.pump(|j| indexes() == [6] && !j.speaking(), Duration::from_secs(15)));
    assert_eq!(slot!(jaws.driver, 60, fn(i32) -> i32, 0), 0);
    drop(jaws);
    let log = log();
    assert!(log.contains("audio ducking on") && log.contains("audio ducking off"), "{log}");
}
