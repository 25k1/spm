#![cfg(windows)]
#![allow(unsafe_code)]

use std::path::PathBuf;

use spmsapi::registry::{Scope, VOICES, register, unregister};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HGLOBAL};
use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX};
use windows::Win32::Media::Speech::{
    IEnumSpObjectTokens, ISpObjectToken, ISpObjectTokenCategory, ISpStream, ISpVoice, SPEI_END_INPUT_STREAM, SPEI_RESERVED1, SPEI_RESERVED2,
    SPEI_SENTENCE_BOUNDARY, SPEI_TTS_BOOKMARK, SPEI_WORD_BOUNDARY, SPET_LPARAM_IS_STRING, SPEVENT, SPEVENTENUM, SPF_ASYNC, SPF_IS_NOT_XML, SPF_IS_XML,
    SPF_PURGEBEFORESPEAK, SpObjectTokenCategory, SpStream, SpVoice,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IStream, STREAM_SEEK_SET};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegDeleteTreeW, RegOpenKeyExW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_core::{GUID, HSTRING, PCWSTR, PWSTR};

const ROOT: &str = "Software\\SpeakingMouseTest";
const CATEGORY: &str = "Software\\SpeakingMouseTest\\Voices";
const SPDFID_WAVE_FORMAT_EX: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
const TEXT: &str = "Первое предложение здесь. Второе предложение тут! Третье, последнее.";

fn library() -> PathBuf {
    let built = spm_testing::built_library("spm-sapi", "spmsapi.dll");
    let folder = std::env::temp_dir().join(format!("spm_sapi_test_{}", std::process::id()));
    std::fs::create_dir_all(folder.join("home")).unwrap();
    let dll = folder.join("spmsapi.dll");
    std::fs::copy(&built, &dll).unwrap_or_else(|e| panic!("cannot copy {}: {e}", built.display()));
    unsafe { std::env::set_var("SPM_SAPI_HOME", folder.join("home")) };
    dll
}

fn elevated() -> bool {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.unwrap();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut length = 0;
    let size = u32::try_from(size_of::<TOKEN_ELEVATION>()).unwrap();
    let asked = unsafe { GetTokenInformation(token, TokenElevation, Some((&raw mut elevation).cast()), size, &raw mut length) };
    drop(unsafe { CloseHandle(token) });
    asked.unwrap();
    elevation.TokenIsElevated != 0
}

fn scope() -> Scope {
    if !elevated() {
        return Scope::User;
    }
    let installed = format!("{VOICES}\\TokenEnums\\{}", spmsapi::voices::ENUMERATOR);
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(&installed), None, KEY_READ, &raw mut key) }.is_ok() {
        assert!(unsafe { RegCloseKey(key) }.is_ok());
        panic!("the Speaking Mouse SAPI 5 voices are installed for this machine; run the tests without administrator rights");
    }
    Scope::Machine
}

fn hive(scope: Scope) -> HKEY {
    match scope {
        Scope::Machine => HKEY_LOCAL_MACHINE,
        Scope::User => HKEY_CURRENT_USER,
    }
}

struct Registered(PathBuf, Scope);

impl Drop for Registered {
    fn drop(&mut self) {
        unregister(self.1, CATEGORY).unwrap();
        assert!(unsafe { RegDeleteTreeW(hive(self.1), &HSTRING::from(ROOT)) }.is_ok());
        drop(std::fs::remove_dir_all(&self.0));
    }
}

fn string(value: PWSTR) -> String {
    let text = String::from_utf16_lossy(unsafe { value.as_wide() });
    unsafe { CoTaskMemFree(Some(value.0.cast())) };
    text
}

fn voices(scope: Scope) -> Vec<ISpObjectToken> {
    let category: ISpObjectTokenCategory = unsafe { CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL) }.unwrap();
    unsafe { category.SetId(&HSTRING::from(scope.category_id(CATEGORY)), false) }.unwrap();
    let tokens: IEnumSpObjectTokens = unsafe { category.EnumTokens(PCWSTR::null(), PCWSTR::null()) }.unwrap();
    let mut count = 0;
    unsafe { tokens.GetCount(&raw mut count) }.unwrap();
    (0..count).map(|i| unsafe { tokens.Item(i) }.unwrap()).collect()
}

fn name(token: &ISpObjectToken) -> String {
    string(unsafe { token.GetStringValue(PCWSTR::null()) }.unwrap())
}

fn interest(events: &[SPEVENTENUM]) -> u64 {
    events.iter().fold((1 << SPEI_RESERVED1.0) | (1 << SPEI_RESERVED2.0), |mask, e| mask | (1 << e.0))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Heard {
    Sentence(u64, String),
    Word(u64, String),
    Bookmark(u64, String, usize),
}

struct Speech {
    voice: ISpVoice,
    stream: IStream,
}

impl Speech {
    fn new(token: &ISpObjectToken) -> Self {
        let voice: ISpVoice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }.unwrap();
        unsafe { voice.SetVoice(token) }.unwrap();
        let stream = unsafe { CreateStreamOnHGlobal(HGLOBAL::default(), true) }.unwrap();
        let format = WAVEFORMATEX {
            wFormatTag: u16::try_from(WAVE_FORMAT_PCM).unwrap(),
            nChannels: 1,
            nSamplesPerSec: 22_050,
            nAvgBytesPerSec: 44_100,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let output: ISpStream = unsafe { CoCreateInstance(&SpStream, None, CLSCTX_ALL) }.unwrap();
        unsafe { output.SetBaseStream(&stream, &SPDFID_WAVE_FORMAT_EX, &raw const format) }.unwrap();
        unsafe { voice.SetOutput(&output, false) }.unwrap();
        let wanted = interest(&[SPEI_WORD_BOUNDARY, SPEI_SENTENCE_BOUNDARY, SPEI_TTS_BOOKMARK, SPEI_END_INPUT_STREAM]);
        unsafe { voice.SetInterest(wanted, wanted) }.unwrap();
        Self { voice, stream }
    }

    fn say(&self, text: &str, flags: u32) {
        unsafe { self.voice.Speak(&HSTRING::from(text), flags, None) }.unwrap();
    }

    fn audio(&self) -> Vec<i16> {
        unsafe { self.stream.Seek(0, STREAM_SEEK_SET, None) }.unwrap();
        let mut bytes = Vec::new();
        let mut buffer = vec![0u8; 65_536];
        loop {
            let mut read = 0;
            unsafe { self.stream.Read(buffer.as_mut_ptr().cast(), u32::try_from(buffer.len()).unwrap(), Some(&raw mut read)) }.unwrap();
            if read == 0 {
                break;
            }
            bytes.extend_from_slice(&buffer[..read as usize]);
        }
        bytes.as_chunks::<2>().0.iter().map(|&pair| i16::from_le_bytes(pair)).collect()
    }

    fn heard(&self, text: &str) -> Vec<Heard> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let piece = |offset: isize, length: usize| String::from_utf16_lossy(&units[offset.cast_unsigned()..offset.cast_unsigned() + length]);
        let mut heard = Vec::new();
        loop {
            let mut event = SPEVENT::default();
            let mut fetched = 0;
            unsafe { self.voice.GetEvents(1, &raw mut event, &raw mut fetched) }.unwrap();
            if fetched == 0 {
                return heard;
            }
            let (id, kind) = (event._bitfield & 0xffff, event._bitfield >> 16);
            let bytes = event.ullAudioStreamOffset;
            match SPEVENTENUM(id) {
                SPEVENTENUM(5) => heard.push(Heard::Word(bytes, piece(event.lParam.0, event.wParam.0))),
                SPEVENTENUM(7) => heard.push(Heard::Sentence(bytes, piece(event.lParam.0, event.wParam.0))),
                SPEVENTENUM(4) => heard.push(Heard::Bookmark(bytes, string(PWSTR(event.lParam.0 as *mut u16)), event.wParam.0)),
                _ if kind == SPET_LPARAM_IS_STRING.0 => drop(string(PWSTR(event.lParam.0 as *mut u16))),
                _ => {}
            }
        }
    }
}

fn words(heard: &[Heard]) -> Vec<&str> {
    heard.iter().filter_map(|h| if let Heard::Word(_, w) = h { Some(w.as_str()) } else { None }).collect()
}

fn token(voices: &[ISpObjectToken], key: &str) -> ISpObjectToken {
    let wanted = spm::Voice::from_id(key).unwrap().info().name;
    voices.iter().find(|t| name(t).ends_with(wanted)).unwrap().clone()
}

#[test]
fn speaking_through_sapi() {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
    let dll = library();
    let scope = scope();
    register(scope, CATEGORY, &dll).unwrap();
    let _registered = Registered(dll.parent().unwrap().to_owned(), scope);
    let voices = voices(scope);
    let names: Vec<String> = voices.iter().map(name).collect();
    assert_eq!(names.len(), if spm::Voice::Dictor.is_built() { 11 } else { 10 }, "{names:?}");
    assert!(names.iter().all(|n| n.starts_with("Speaking Mouse ")), "{names:?}");

    let row = spm_testing::first_golden();
    let speech = Speech::new(&token(&voices, &row.voice));
    speech.say(&row.text(), SPF_IS_NOT_XML.0.cast_unsigned());
    let audio = speech.audio();
    assert_eq!(audio.len().to_string(), row.samples, "golden row samples");
    assert_eq!(spm_testing::sha256_hex(&audio), row.sha256, "golden row audio");

    let petrovich = token(&voices, "petrovich");
    let speech = Speech::new(&petrovich);
    let marked = format!("{}<bookmark mark=\"17 first\"/>{}", &TEXT[..TEXT.find(" Второе").unwrap()], &TEXT[TEXT.find(" Второе").unwrap()..]);
    speech.say(&marked, SPF_IS_XML.0.cast_unsigned());
    let plain = speech.audio().len();
    let heard = speech.heard(&marked);
    assert_eq!(words(&heard), ["Первое", "предложение", "здесь", "Второе", "предложение", "тут", "Третье", "последнее"]);
    let sentences: Vec<&Heard> = heard.iter().filter(|h| matches!(h, Heard::Sentence(..))).collect();
    assert_eq!(sentences.len(), 3, "{heard:?}");
    assert!(matches!(sentences[1], Heard::Sentence(_, s) if s == "Второе предложение тут!"), "{heard:?}");
    let bookmark = heard.iter().position(|h| matches!(h, Heard::Bookmark(_, name, 17) if name == "17 first")).expect("the bookmark");
    assert!(matches!(heard[bookmark + 1], Heard::Sentence(..)), "{heard:?}");
    let offsets: Vec<u64> = heard
        .iter()
        .map(|h| match h {
            Heard::Sentence(b, _) | Heard::Word(b, _) | Heard::Bookmark(b, ..) => *b,
        })
        .collect();
    assert!(offsets.is_sorted() && offsets.last().is_some_and(|&b| b < plain as u64 * 2), "{offsets:?}");

    let fast = Speech::new(&petrovich);
    unsafe { fast.voice.SetRate(5) }.unwrap();
    fast.say(TEXT, SPF_IS_NOT_XML.0.cast_unsigned());
    let quick = fast.audio().len();
    assert!(quick * 10 < plain * 8, "{quick} {plain}");

    let stopped = Speech::new(&petrovich);
    let long = TEXT.repeat(200);
    stopped.say(&long, (SPF_ASYNC.0 | SPF_IS_NOT_XML.0).cast_unsigned());
    std::thread::sleep(std::time::Duration::from_millis(20));
    unsafe { stopped.voice.Speak(PCWSTR::null(), SPF_PURGEBEFORESPEAK.0.cast_unsigned(), None) }.unwrap();
    unsafe { stopped.voice.WaitUntilDone(10_000) }.unwrap();
    let cut = stopped.audio().len();
    assert!(cut < plain * 100, "{cut} {plain}");

    let loud = Speech::new(&petrovich);
    loud.say(TEXT, SPF_IS_NOT_XML.0.cast_unsigned());
    let half = Speech::new(&petrovich);
    unsafe { half.voice.SetVolume(50) }.unwrap();
    half.say(TEXT, SPF_IS_NOT_XML.0.cast_unsigned());
    let (loud, half) = (loud.audio(), half.audio());
    assert_eq!(loud.len(), half.len());
    assert!(loud.iter().zip(&half).all(|(&a, &b)| i32::from(b) == i32::from(a) * 50 / 100), "volume 50 halves every sample");

    let length = |xml: &str| {
        let speech = Speech::new(&petrovich);
        speech.say(xml, SPF_IS_XML.0.cast_unsigned());
        (speech.audio(), speech.heard(xml))
    };
    let (short, _) = length("Раз.<silence msec=\"500\"/>Два.");
    let (long, _) = length("Раз.<silence msec=\"1500\"/>Два.");
    assert!((long.len() - short.len()).abs_diff(22_050) < 500, "{} {}", long.len(), short.len());
    let (high, _) = length("<pitch middle=\"5\">Раз два.</pitch>");
    let (low, _) = length("<pitch middle=\"-5\">Раз два.</pitch>");
    assert_ne!(high, low);
    if spm::Voice::Dictor.is_built() {
        let dictor = token(&voices, "dictor");
        let audio_at = |pitch| {
            let speech = Speech::new(&dictor);
            let text = format!("<pitch middle=\"{pitch}\">Говорит диктор.</pitch>");
            speech.say(&text, SPF_IS_XML.0.cast_unsigned());
            speech.audio()
        };
        let neutral = audio_at(0);
        let first = audio_at(2);
        assert_ne!(neutral, [] as [i16; 0]);
        assert_eq!(audio_at(-6), neutral);
        assert_eq!(audio_at(1), neutral);
        assert_ne!(first, neutral);
        assert_eq!(audio_at(3), first);
        assert_ne!(audio_at(8), first);
    }
    let spelled = "Читаю <spell>NVDA</spell> вслух.";
    let (_, heard) = length(spelled);
    assert_eq!(words(&heard), ["Читаю", "NVDA", "вслух"]);

    let home = dll.parent().unwrap().join("home");
    assert!(std::fs::read_to_string(home.join("spm.log")).unwrap().contains("voice Петрович ready"));
    let live = Speech::new(&petrovich);
    live.say(TEXT, SPF_IS_NOT_XML.0.cast_unsigned());
    let before = live.audio().len();
    std::fs::write(home.join("spm.ini"), "[Settings]\r\ntempo=150\r\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1_200));
    live.say(TEXT, SPF_IS_NOT_XML.0.cast_unsigned());
    let after = live.audio().len() - before;
    assert!(after * 10 < before * 8, "{after} {before}");
}
