#![allow(unsafe_code)]

mod datakey;
mod engine;
mod server;
mod tokens;

pub mod registry;

use windows::Win32::System::Com::CoTaskMemAlloc;
use windows_core::{Error, GUID, HRESULT, PCWSTR, PWSTR, Result};

pub(crate) const ENGINE: GUID = GUID::from_u128(0x3fee4a13_3d34_40d4_96a5_400642e643f2);
pub(crate) const ENUMERATOR: GUID = GUID::from_u128(0x10c57fed_ce82_4acf_9ec7_1055a99b6f53);
pub(crate) const SPDFID_WAVE_FORMAT_EX: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
pub(crate) const SPERR_NOT_FOUND: i32 = 0x8004_503A_u32.cast_signed();
pub(crate) const SPERR_NO_MORE_ITEMS: i32 = 0x0004_5039;
pub(crate) const SPERR_UNINITIALIZED: i32 = 0x8004_5001_u32.cast_signed();

pub(crate) fn failure(code: i32) -> Error {
    Error::from_hresult(HRESULT(code))
}

pub(crate) fn guid_text(guid: GUID) -> String {
    format!("{{{guid:?}}}")
}

pub(crate) fn text(value: PCWSTR) -> String {
    if value.is_null() { String::new() } else { String::from_utf16_lossy(unsafe { value.as_wide() }) }
}

pub(crate) fn co_string(value: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let memory = unsafe { CoTaskMemAlloc(wide.len() * 2) }.cast::<u16>();
    if memory.is_null() {
        return Err(Error::from_hresult(windows::Win32::Foundation::E_OUTOFMEMORY));
    }
    unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), memory, wide.len()) };
    Ok(PWSTR(memory))
}

pub(crate) fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let message = panic.downcast_ref::<&str>().map(|s| (*s).to_owned()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default();
        log::error!("panic: {message}");
        Err(Error::from_hresult(windows::Win32::Foundation::E_UNEXPECTED))
    })
}

#[derive(Clone)]
pub(crate) struct Agile<T>(pub(crate) T);

unsafe impl<T> Send for Agile<T> {}
unsafe impl<T> Sync for Agile<T> {}
