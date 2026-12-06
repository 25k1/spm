#![expect(clippy::inline_always)]

use std::ffi::c_void;
use std::path::PathBuf;

use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, HMODULE, S_FALSE, S_OK};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
};
use windows_core::{BOOL, Error, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement};

use super::engine::Tts;
use super::registry::{Scope, VOICES, register, unregister};
use super::tokens::Tokens;
use super::{ENGINE, ENUMERATOR, text};

#[implement(IClassFactory)]
struct Factory(GUID);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, object: *mut *mut c_void) -> Result<()> {
        if object.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe { *object = std::ptr::null_mut() };
        if !outer.is_null() {
            return Err(Error::from_hresult(CLASS_E_NOAGGREGATION));
        }
        let made: IUnknown = if self.0 == ENGINE { Tts::new().into() } else { Tokens::new().into() };
        unsafe { made.query(iid, object) }.ok()
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

fn module() -> Option<PathBuf> {
    let mut handle = HMODULE::default();
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    unsafe { GetModuleHandleExW(flags, PCWSTR((module as *const ()).cast::<u16>()), &raw mut handle) }.ok()?;
    let mut path = vec![0; 32_768];
    let length = unsafe { GetModuleFileNameW(Some(handle), &mut path) } as usize;
    (length > 0 && length < path.len()).then(|| PathBuf::from(String::from_utf16_lossy(&path[..length])))
}

fn outcome(done: std::result::Result<(), String>) -> HRESULT {
    match done {
        Ok(()) => S_OK,
        Err(message) => {
            log::error!("{message}");
            E_FAIL
        }
    }
}

fn install(scope: Scope) -> HRESULT {
    outcome(module().ok_or_else(|| "cannot find spmsapi.dll".to_owned()).and_then(|dll| register(scope, VOICES, &dll)))
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DllGetClassObject(class: *const GUID, iid: *const GUID, object: *mut *mut c_void) -> HRESULT {
    if class.is_null() || iid.is_null() || object.is_null() {
        return E_POINTER;
    }
    unsafe { *object = std::ptr::null_mut() };
    let class = unsafe { *class };
    if class != ENGINE && class != ENUMERATOR {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory(class).into();
    unsafe { factory.query(iid, object) }
}

#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[unsafe(no_mangle)]
extern "system" fn DllRegisterServer() -> HRESULT {
    install(Scope::Machine)
}

#[unsafe(no_mangle)]
extern "system" fn DllUnregisterServer() -> HRESULT {
    outcome(unregister(Scope::Machine, VOICES))
}

#[unsafe(no_mangle)]
extern "system" fn DllInstall(install_it: BOOL, command: PCWSTR) -> HRESULT {
    let scope = if text(command).trim().eq_ignore_ascii_case("user") { Scope::User } else { Scope::Machine };
    if install_it.as_bool() { install(scope) } else { outcome(unregister(scope, VOICES)) }
}
