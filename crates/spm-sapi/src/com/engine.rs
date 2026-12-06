#![expect(clippy::inline_always)]

use std::sync::{Arc, Mutex, Once, OnceLock, PoisonError};

use spm::{Engine, Resources, Settings, UserDictionary, Voice};
use spm_driver::Live;
use windows::Win32::Foundation::{E_FAIL, E_OUTOFMEMORY, E_POINTER, LPARAM, WPARAM};
use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX};
use windows::Win32::Media::Speech::{
    ISpObjectToken, ISpObjectWithToken, ISpObjectWithToken_Impl, ISpTTSEngine, ISpTTSEngine_Impl, ISpTTSEngineSite, SPEI_SENTENCE_BOUNDARY, SPEI_TTS_BOOKMARK,
    SPEI_WORD_BOUNDARY, SPET_LPARAM_IS_STRING, SPET_LPARAM_IS_UNDEFINED, SPEVENT, SPEVENTENUM, SPEVENTLPARAMTYPE, SPVA_Bookmark, SPVA_Pronounce, SPVA_Silence,
    SPVA_Speak, SPVA_SpellOut, SPVSKIPTYPE, SPVST_SENTENCE, SPVTEXTFRAG,
};
use windows::Win32::System::Com::{CoTaskMemAlloc, CoTaskMemFree};
use windows_core::{Error, GUID, HSTRING, PCWSTR, Ref, Result, implement};

use super::{Agile, SPDFID_WAVE_FORMAT_EX, SPERR_NOT_FOUND, SPERR_UNINITIALIZED, failure, guarded, text};
use crate::config::{HOME, SapiOptions};
use crate::render::{Actions, Happening, Site, speak};
use crate::speech::{Action, Fragment};
use crate::voices::VOICE_VALUE;

const SAMPLE_RATE: u32 = 22_050;
const SAMPLE_BYTES: u16 = 2;

static LOG: Once = Once::new();
static RESOURCES: OnceLock<Option<Arc<Resources>>> = OnceLock::new();

fn resources() -> Result<Arc<Resources>> {
    RESOURCES
        .get_or_init(|| Resources::embedded().inspect_err(|e| log::error!("cannot load the voices: {e}")).ok())
        .clone()
        .ok_or_else(|| Error::from_hresult(E_FAIL))
}

fn use_dictionaries(engine: &mut Engine, dictionaries: Vec<UserDictionary>) {
    engine.clear_dictionaries();
    for dictionary in dictionaries {
        engine.add_dictionary(dictionary);
    }
}

struct Speaker {
    engine: Engine,
    voice: Voice,
    live: Live<SapiOptions>,
}

#[implement(ISpTTSEngine, ISpObjectWithToken)]
pub(crate) struct Tts {
    token: Mutex<Option<Agile<ISpObjectToken>>>,
    speaker: Mutex<Option<Speaker>>,
}

impl Tts {
    pub(crate) fn new() -> Self {
        Self { token: Mutex::new(None), speaker: Mutex::new(None) }
    }

    fn speak(&self, site: &ISpTTSEngineSite, fragments: &[Fragment]) -> Result<()> {
        let mut speaker = self.speaker.lock().unwrap_or_else(PoisonError::into_inner);
        let Speaker { engine, voice, live } = speaker.as_mut().ok_or_else(|| failure(SPERR_UNINITIALIZED))?;
        let config = live.current(|dictionaries| use_dictionaries(engine, dictionaries));
        let settings = Settings { voice: *voice, ..config.settings };
        let mut interest = 0;
        if let Err(e) = unsafe { site.GetEventInterest(&raw mut interest) } {
            log::warn!("cannot read the event interest: {e}");
        }
        speak(engine, fragments, &settings, &mut ComSite { site, interest }).map_err(|e| {
            log::warn!("cannot speak: {e}");
            Error::from_hresult(E_FAIL)
        })
    }

    fn open(&self, token: &ISpObjectToken) -> Result<()> {
        let raw = unsafe { token.GetStringValue(&HSTRING::from(VOICE_VALUE)) }?;
        let id = text(PCWSTR(raw.0));
        unsafe { CoTaskMemFree(Some(raw.0.cast())) };
        let voice = Voice::from_id(&id).ok_or_else(|| {
            log::error!("{VOICE_VALUE} {id:?} is not a voice");
            failure(SPERR_NOT_FOUND)
        })?;
        let mut engine = Engine::new(resources()?);
        let (live, dictionaries) = Live::open(HOME.path());
        use_dictionaries(&mut engine, dictionaries);
        log::info!("voice {} ready", voice.info().name);
        *self.speaker.lock().unwrap_or_else(PoisonError::into_inner) = Some(Speaker { engine, voice, live });
        *self.token.lock().unwrap_or_else(PoisonError::into_inner) = Some(Agile(token.clone()));
        Ok(())
    }
}

unsafe fn fragments(mut list: *const SPVTEXTFRAG) -> Vec<Fragment> {
    let mut found = Vec::new();
    while let Some(f) = unsafe { list.as_ref() } {
        let text = if f.pTextStart.is_null() || f.ulTextLen == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(f.pTextStart.0, f.ulTextLen as usize) })
        };
        let state = &f.State;
        let action = match state.eAction {
            a if a == SPVA_Speak || a == SPVA_Pronounce => Action::Speak,
            a if a == SPVA_SpellOut => Action::Spell,
            a if a == SPVA_Silence => Action::Silence(state.SilenceMSecs),
            a if a == SPVA_Bookmark => Action::Bookmark,
            _ => Action::Other,
        };
        found.push(Fragment { action, text, offset: f.ulTextSrcOffset, rate: state.RateAdj, volume: state.Volume, pitch: state.PitchAdj.MiddleAdj });
        list = f.pNext;
    }
    found
}

fn leading_number(name: &str) -> isize {
    let name = name.trim_start();
    let (sign, digits) = match name.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, name.strip_prefix('+').unwrap_or(name)),
    };
    let digits: String = digits.chars().take_while(char::is_ascii_digit).collect();
    digits.parse::<isize>().map_or(0, |n| sign * n)
}

struct ComSite<'a> {
    site: &'a ISpTTSEngineSite,
    interest: u64,
}

impl ComSite<'_> {
    fn add(&self, id: SPEVENTENUM, kind: SPEVENTLPARAMTYPE, sample: u64, wparam: usize, lparam: isize) {
        if self.interest & (1 << id.0) == 0 {
            return;
        }
        let event = SPEVENT {
            _bitfield: id.0 | (kind.0 << 16),
            ulStreamNum: 0,
            ullAudioStreamOffset: sample * u64::from(SAMPLE_BYTES),
            wParam: WPARAM(wparam),
            lParam: LPARAM(lparam),
        };
        if let Err(e) = unsafe { self.site.AddEvents(&raw const event, 1) } {
            log::warn!("cannot add an event: {e}");
        }
    }
}

impl Site for ComSite<'_> {
    fn actions(&mut self) -> Actions {
        Actions(unsafe { self.site.GetActions() })
    }

    fn rate(&mut self) -> i32 {
        unsafe { self.site.GetRate() }.unwrap_or(0)
    }

    fn volume(&mut self) -> u32 {
        unsafe { self.site.GetVolume() }.map_or(100, u32::from)
    }

    fn skip(&mut self) -> i32 {
        let mut kind = SPVSKIPTYPE::default();
        let mut count = 0;
        match unsafe { self.site.GetSkipInfo(&raw mut kind, &raw mut count) } {
            Ok(()) if kind == SPVST_SENTENCE => count,
            _ => 0,
        }
    }

    fn skipped(&mut self, count: i32) {
        if let Err(e) = unsafe { self.site.CompleteSkip(count) } {
            log::warn!("cannot complete a skip: {e}");
        }
    }

    fn write(&mut self, pcm: &[i16]) -> bool {
        let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut done = 0;
        while done < bytes.len() {
            let rest = &bytes[done..];
            match unsafe { self.site.Write(rest.as_ptr().cast(), u32::try_from(rest.len()).unwrap_or(u32::MAX)) } {
                Err(_) => return false,
                Ok(written) if written > 0 && (written as usize) < rest.len() => done += written as usize,
                Ok(_) => done = bytes.len(),
            }
        }
        true
    }

    fn happen(&mut self, happening: Happening) {
        let (id, sample, offset, length) = match happening {
            Happening::Sentence { sample, offset, length } => (SPEI_SENTENCE_BOUNDARY, sample, offset, length),
            Happening::Word { sample, offset, length } => (SPEI_WORD_BOUNDARY, sample, offset, length),
            Happening::Bookmark { sample, name } => {
                let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
                self.add(SPEI_TTS_BOOKMARK, SPET_LPARAM_IS_STRING, sample, leading_number(&name).cast_unsigned(), wide.as_ptr() as isize);
                return;
            }
        };
        self.add(id, SPET_LPARAM_IS_UNDEFINED, sample, length as usize, isize::try_from(offset).unwrap_or(isize::MAX));
    }
}

impl ISpTTSEngine_Impl for Tts_Impl {
    fn Speak(&self, _: u32, _: *const GUID, _: *const WAVEFORMATEX, list: *const SPVTEXTFRAG, site: Ref<ISpTTSEngineSite>) -> Result<()> {
        let site = site.ok()?;
        let fragments = unsafe { fragments(list) };
        guarded(|| self.speak(site, &fragments))
    }

    fn GetOutputFormat(&self, _: *const GUID, _: *const WAVEFORMATEX, format_id: *mut GUID, format: *mut *mut WAVEFORMATEX) -> Result<()> {
        if format_id.is_null() || format.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        let memory = unsafe { CoTaskMemAlloc(size_of::<WAVEFORMATEX>()) }.cast::<WAVEFORMATEX>();
        if memory.is_null() {
            return Err(Error::from_hresult(E_OUTOFMEMORY));
        }
        let wave = WAVEFORMATEX {
            wFormatTag: u16::try_from(WAVE_FORMAT_PCM).unwrap_or(1),
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE,
            nAvgBytesPerSec: SAMPLE_RATE * u32::from(SAMPLE_BYTES),
            nBlockAlign: SAMPLE_BYTES,
            wBitsPerSample: SAMPLE_BYTES * 8,
            cbSize: 0,
        };
        unsafe {
            memory.write_unaligned(wave);
            *format_id = SPDFID_WAVE_FORMAT_EX;
            *format = memory;
        }
        Ok(())
    }
}

impl ISpObjectWithToken_Impl for Tts_Impl {
    fn SetObjectToken(&self, token: Ref<ISpObjectToken>) -> Result<()> {
        LOG.call_once(|| {
            spm_driver::start_log(&HOME);
            log::info!("Speaking Mouse {} for SAPI 5, {}-bit", spm::VERSION, usize::BITS);
        });
        let token = token.ok()?;
        guarded(|| self.open(token))
    }

    fn GetObjectToken(&self) -> Result<ISpObjectToken> {
        self.token.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|token| token.0.clone()).ok_or_else(|| failure(SPERR_UNINITIALIZED))
    }
}

#[cfg(test)]
mod tests {
    use super::leading_number;

    #[test]
    fn a_bookmark_number_is_read_like_atol() {
        assert_eq!([leading_number(" 42abc"), leading_number("-7"), leading_number("+3"), leading_number("x9")], [42, -7, 3, 0]);
    }
}
