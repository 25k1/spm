use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows_core::{HSTRING, PCWSTR};

use super::{ENGINE, ENUMERATOR, guid_text};
use crate::voices::{ENUMERATOR as ENUMERATOR_KEY, VENDOR};

pub const VOICES: &str = "SOFTWARE\\Microsoft\\Speech\\Voices";
const CLASSES: &str = "SOFTWARE\\Classes\\CLSID";
const SERVERS: [(windows_core::GUID, &str); 2] = [(ENGINE, "Speaking Mouse voice"), (ENUMERATOR, "Speaking Mouse voices")];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Machine,
    User,
}

impl Scope {
    fn root(self) -> HKEY {
        match self {
            Self::Machine => HKEY_LOCAL_MACHINE,
            Self::User => HKEY_CURRENT_USER,
        }
    }

    #[must_use]
    pub fn category_id(self, category: &str) -> String {
        let root = match self {
            Self::Machine => "HKEY_LOCAL_MACHINE",
            Self::User => "HKEY_CURRENT_USER",
        };
        format!("{root}\\{category}")
    }
}

fn checked(error: WIN32_ERROR, what: &str) -> Result<(), String> {
    error.ok().map_err(|e| format!("{what}: {}", e.message()))
}

fn set(root: HKEY, path: &str, values: &[(&str, &str)]) -> Result<(), String> {
    let mut key = HKEY::default();
    checked(
        unsafe { RegCreateKeyExW(root, &HSTRING::from(path), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &raw mut key, None) },
        &format!("cannot create {path}"),
    )?;
    let written = values.iter().try_for_each(|(name, value)| {
        let bytes: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        checked(unsafe { RegSetValueExW(key, &HSTRING::from(*name), None, REG_SZ, Some(&bytes)) }, &format!("cannot write {path}\\{name}"))
    });
    if unsafe { RegCloseKey(key) }.is_err() {
        log::warn!("cannot close {path}");
    }
    written
}

fn enumerator_key(category: &str) -> String {
    format!("{category}\\TokenEnums\\{ENUMERATOR_KEY}")
}

pub fn register(scope: Scope, category: &str, dll: &Path) -> Result<(), String> {
    let root = scope.root();
    let dll = dll.display().to_string();
    for (class, name) in SERVERS {
        let path = format!("{CLASSES}\\{}", guid_text(class));
        set(root, &path, &[("", name)])?;
        set(root, &format!("{path}\\InprocServer32"), &[("", &dll), ("ThreadingModel", "Both")])?;
    }
    set(root, &enumerator_key(category), &[("", VENDOR), ("CLSID", &guid_text(ENUMERATOR))])
}

pub fn unregister(scope: Scope, category: &str) -> Result<(), String> {
    let root = scope.root();
    let paths = SERVERS.iter().map(|(class, _)| format!("{CLASSES}\\{}", guid_text(*class))).chain([enumerator_key(category)]);
    for path in paths {
        let error = unsafe { RegDeleteTreeW(root, &HSTRING::from(&path)) };
        if error != ERROR_FILE_NOT_FOUND {
            checked(error, &format!("cannot delete {path}"))?;
        }
    }
    Ok(())
}
