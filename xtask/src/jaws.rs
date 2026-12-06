use std::fs;
use std::path::PathBuf;

use crate::common::root;
use crate::driver::Driver;
use crate::installer::Installer;

pub(crate) const JAWS: Driver = Driver {
    name: "JAWS",
    package: "spm-jaws",
    library: "spmjaws.dll",
    folder: "target/jaws",
    file: "spm.jls",
    targets: &[("x86_64-pc-windows-msvc", "x64"), ("aarch64-pc-windows-msvc", "arm64")],
    tested: 1,
    script: "jaws/install-dev.ps1",
};
const PROFILE: &str = "Speaking Mouse.vpf";
const INSTALLER: Installer =
    Installer { driver: &JAWS, script: "jaws/spm-jaws.iss", test: "jaws/test-installer.ps1", guide: "jaws/USER_GUIDE.md", setup: "jaws" };

fn cp1251(text: &str) -> Result<Vec<u8>, String> {
    text.chars()
        .map(|c| match c {
            '\0'..='\u{7f}' => Ok(c as u8),
            'Ё' => Ok(0xa8),
            'ё' => Ok(0xb8),
            'А'..='я' => Ok(0xc0 + u8::try_from(u32::from(c) - u32::from('А')).unwrap_or(0)),
            _ => Err(format!("{c:?} has no code page 1251 byte")),
        })
        .collect()
}

fn stage() -> Result<PathBuf, String> {
    let stage = INSTALLER.stage()?;
    let profile = fs::read_to_string(root().join("jaws").join(PROFILE)).map_err(|e| format!("{PROFILE}: {e}"))?;
    fs::write(stage.join(PROFILE), cp1251(&profile)?).map_err(|e| format!("{PROFILE}: {e}"))?;
    Ok(stage)
}

pub(crate) fn installer() -> Result<(), String> {
    INSTALLER.build(&stage()?)
}
