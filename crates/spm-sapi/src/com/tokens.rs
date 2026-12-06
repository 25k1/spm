#![expect(clippy::inline_always)]

use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use windows::Win32::Foundation::{E_POINTER, S_FALSE};
use windows::Win32::Media::Speech::{
    IEnumSpObjectTokens, IEnumSpObjectTokens_Impl, ISpObjectToken, ISpObjectTokenInit, ISpObjectWithToken_Impl, SPCAT_VOICES, SpObjectToken,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows_core::{Error, HSTRING, Interface, OutRef, Ref, Result, implement};

use super::datakey::DataKey;
use super::{Agile, ENGINE, SPERR_UNINITIALIZED, failure, guid_text, text};
use crate::voices::{LANGUAGE, VENDOR, VOICE_VALUE, VoiceToken, category_of, token_id, tokens};

fn data(voice: &VoiceToken) -> DataKey {
    let attributes =
        DataKey::new().text("Name", &voice.name).text("Gender", voice.gender).text("Age", voice.age).text("Language", LANGUAGE).text("Vendor", VENDOR);
    DataKey::new()
        .text("", &voice.name)
        .text(LANGUAGE, &voice.name)
        .text("CLSID", &guid_text(ENGINE))
        .text(VOICE_VALUE, voice.key)
        .key("Attributes", attributes)
}

fn create(category: &str) -> Result<Vec<ISpObjectToken>> {
    tokens()
        .iter()
        .map(|voice| {
            let token: ISpObjectTokenInit = unsafe { CoCreateInstance(&SpObjectToken, None, CLSCTX_INPROC_SERVER) }?;
            let key: windows::Win32::Media::Speech::ISpDataKey = data(voice).into();
            unsafe { token.InitFromDataKey(&HSTRING::from(category), &HSTRING::from(token_id(category, voice.key)), &key) }?;
            token.cast()
        })
        .collect()
}

#[implement(IEnumSpObjectTokens, windows::Win32::Media::Speech::ISpObjectWithToken)]
pub(crate) struct Tokens {
    token: Mutex<Option<Agile<ISpObjectToken>>>,
    list: Arc<OnceLock<Agile<Vec<ISpObjectToken>>>>,
    next: Mutex<usize>,
}

impl Tokens {
    pub(crate) fn new() -> Self {
        Self { token: Mutex::new(None), list: Arc::new(OnceLock::new()), next: Mutex::new(0) }
    }

    fn list(&self) -> Result<&[ISpObjectToken]> {
        if let Some(list) = self.list.get() {
            return Ok(&list.0);
        }
        let token = self.token.lock().unwrap_or_else(PoisonError::into_inner).clone().map(|token| token.0);
        let category = match token {
            Some(token) => {
                let raw = unsafe { token.GetId() }?;
                let id = text(windows_core::PCWSTR(raw.0));
                unsafe { CoTaskMemFree(Some(raw.0.cast())) };
                category_of(&id).map(str::to_owned).ok_or_else(|| failure(SPERR_UNINITIALIZED))?
            }
            None => text(SPCAT_VOICES),
        };
        let made = create(&category)?;
        Ok(&self.list.get_or_init(|| Agile(made)).0)
    }

    fn position(&self) -> std::sync::MutexGuard<'_, usize> {
        self.next.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl IEnumSpObjectTokens_Impl for Tokens_Impl {
    fn Next(&self, count: u32, tokens: OutRef<ISpObjectToken>, fetched: *mut u32) -> Result<()> {
        if tokens.is_null() || (count > 1 && fetched.is_null()) {
            return Err(Error::from_hresult(E_POINTER));
        }
        let list = self.list()?;
        let mut next = self.position();
        let out = unsafe { std::mem::transmute::<OutRef<'_, ISpObjectToken>, *mut *mut c_void>(tokens) };
        let given = list.iter().skip(*next).take(count as usize).enumerate().map(|(i, token)| unsafe { out.add(i).write(token.clone().into_raw()) }).count();
        *next += given;
        if !fetched.is_null() {
            unsafe { *fetched = u32::try_from(given).unwrap_or(0) };
        }
        if given < count as usize { Err(Error::from_hresult(S_FALSE)) } else { Ok(()) }
    }

    fn Skip(&self, count: u32) -> Result<()> {
        let length = self.list()?.len();
        let mut next = self.position();
        *next = (*next + count as usize).min(length);
        Ok(())
    }

    fn Reset(&self) -> Result<()> {
        *self.position() = 0;
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumSpObjectTokens> {
        let copy = Tokens {
            token: Mutex::new(self.token.lock().unwrap_or_else(PoisonError::into_inner).clone()),
            list: Arc::clone(&self.list),
            next: Mutex::new(*self.position()),
        };
        Ok(copy.into())
    }

    fn Item(&self, index: u32) -> Result<ISpObjectToken> {
        self.list()?.get(index as usize).cloned().ok_or_else(|| Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG))
    }

    fn GetCount(&self, count: *mut u32) -> Result<()> {
        if count.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        let length = u32::try_from(self.list()?.len()).unwrap_or(0);
        unsafe { *count = length };
        Ok(())
    }
}

impl ISpObjectWithToken_Impl for Tokens_Impl {
    fn SetObjectToken(&self, token: Ref<ISpObjectToken>) -> Result<()> {
        *self.token.lock().unwrap_or_else(PoisonError::into_inner) = token.cloned().map(Agile);
        Ok(())
    }

    fn GetObjectToken(&self) -> Result<ISpObjectToken> {
        self.token.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|token| token.0.clone()).ok_or_else(|| failure(SPERR_UNINITIALIZED))
    }
}
