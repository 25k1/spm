use std::fs;
use std::path::PathBuf;

use crate::common::{at, create_parent, root};

fn generated() -> Result<String, String> {
    let crate_dir = root().join("crates/spm-capi");
    let config = cbindgen::Config::from_file(crate_dir.join("cbindgen.toml")).map_err(|e| format!("cbindgen.toml: {e}"))?;
    let mut out = Vec::new();
    cbindgen::generate_with_config(&crate_dir, config).map_err(|e| format!("cbindgen: {e}"))?.write(&mut out);
    String::from_utf8(out).map_err(|e| e.to_string())
}

fn path() -> PathBuf {
    root().join("crates/spm-capi/include/spm.h")
}

pub(crate) fn write() -> Result<(), String> {
    let path = path();
    create_parent(&path)?;
    fs::write(&path, generated()?).map_err(at(&path))
}

pub(crate) fn check() -> Result<(), String> {
    let current = fs::read_to_string(path()).unwrap_or_default();
    if current.replace("\r\n", "\n") == generated()? { Ok(()) } else { Err("crates/spm-capi/include/spm.h is out of date; run cargo xtask header".into()) }
}
