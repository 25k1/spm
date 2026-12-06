#![expect(clippy::inline_always)]

use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::E_POINTER;
use windows::Win32::Media::Speech::{ISpDataKey, ISpDataKey_Impl};
use windows_core::{Error, PCWSTR, PWSTR, Result, implement};

use super::{Agile, SPERR_NO_MORE_ITEMS, SPERR_NOT_FOUND, co_string, failure, text};

const ERROR_MORE_DATA: i32 = 0x8007_00EA_u32.cast_signed();

#[derive(Debug, Clone)]
enum Value {
    Text(String),
    Number(u32),
    Bytes(Vec<u8>),
}

#[implement(ISpDataKey)]
pub(crate) struct DataKey {
    values: Mutex<Vec<(String, Value)>>,
    keys: Mutex<Vec<(String, Agile<ISpDataKey>)>>,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn not_found() -> Error {
    failure(SPERR_NOT_FOUND)
}

fn find<'a, T>(entries: &'a [(String, T)], name: &str) -> Option<&'a T> {
    entries.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v)
}

fn remove<T>(entries: &mut Vec<(String, T)>, name: &str) -> Result<()> {
    let before = entries.len();
    entries.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
    if entries.len() == before { Err(not_found()) } else { Ok(()) }
}

fn name_at<T>(entries: &[(String, T)], index: u32) -> Result<PWSTR> {
    entries.get(index as usize).map_or_else(|| Err(failure(SPERR_NO_MORE_ITEMS)), |(name, _)| co_string(name))
}

impl DataKey {
    pub(crate) fn new() -> Self {
        Self { values: Mutex::new(Vec::new()), keys: Mutex::new(Vec::new()) }
    }

    #[must_use]
    pub(crate) fn text(self, name: &str, value: &str) -> Self {
        self.put(name, Value::Text(value.to_owned()));
        self
    }

    #[must_use]
    pub(crate) fn key(self, name: &str, key: Self) -> Self {
        locked(&self.keys).push((name.to_owned(), Agile(key.into())));
        self
    }

    fn put(&self, name: &str, value: Value) {
        let mut values = locked(&self.values);
        match values.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            Some(entry) => entry.1 = value,
            None => values.push((name.to_owned(), value)),
        }
    }

    fn get(&self, name: PCWSTR) -> Result<Value> {
        find(&locked(&self.values), &text(name)).cloned().ok_or_else(not_found)
    }
}

impl ISpDataKey_Impl for DataKey_Impl {
    fn SetData(&self, name: &PCWSTR, count: u32, data: *const u8) -> Result<()> {
        let bytes = if data.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(data, count as usize) }.to_vec() };
        self.put(&text(*name), Value::Bytes(bytes));
        Ok(())
    }

    fn GetData(&self, name: &PCWSTR, count: *mut u32, data: *mut u8) -> Result<()> {
        let Value::Bytes(bytes) = self.get(*name)? else { return Err(not_found()) };
        if count.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        let size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        let room = unsafe { std::mem::replace(&mut *count, size) };
        if data.is_null() {
            return Ok(());
        }
        if room < size {
            return Err(failure(ERROR_MORE_DATA));
        }
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len()) };
        Ok(())
    }

    fn SetStringValue(&self, name: &PCWSTR, value: &PCWSTR) -> Result<()> {
        self.put(&text(*name), Value::Text(text(*value)));
        Ok(())
    }

    fn GetStringValue(&self, name: &PCWSTR) -> Result<PWSTR> {
        match self.get(*name)? {
            Value::Text(value) => co_string(&value),
            _ => Err(not_found()),
        }
    }

    fn SetDWORD(&self, name: &PCWSTR, value: u32) -> Result<()> {
        self.put(&text(*name), Value::Number(value));
        Ok(())
    }

    fn GetDWORD(&self, name: &PCWSTR, value: *mut u32) -> Result<()> {
        let Value::Number(number) = self.get(*name)? else { return Err(not_found()) };
        if value.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe { *value = number };
        Ok(())
    }

    fn OpenKey(&self, name: &PCWSTR) -> Result<ISpDataKey> {
        find(&locked(&self.keys), &text(*name)).map(|key| key.0.clone()).ok_or_else(not_found)
    }

    fn CreateKey(&self, name: &PCWSTR) -> Result<ISpDataKey> {
        let name = text(*name);
        let mut keys = locked(&self.keys);
        if let Some(key) = find(&keys, &name) {
            return Ok(key.0.clone());
        }
        let key: ISpDataKey = DataKey::new().into();
        keys.push((name, Agile(key.clone())));
        Ok(key)
    }

    fn DeleteKey(&self, name: &PCWSTR) -> Result<()> {
        remove(&mut locked(&self.keys), &text(*name))
    }

    fn DeleteValue(&self, name: &PCWSTR) -> Result<()> {
        remove(&mut locked(&self.values), &text(*name))
    }

    fn EnumKeys(&self, index: u32) -> Result<PWSTR> {
        name_at(&locked(&self.keys), index)
    }

    fn EnumValues(&self, index: u32) -> Result<PWSTR> {
        name_at(&locked(&self.values), index)
    }
}
