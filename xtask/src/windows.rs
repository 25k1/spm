use std::path::PathBuf;

use crate::common::{copy, on_wsl, root, run, windows_cargo};
use crate::python;

pub(crate) const TARGETS: [&str; 2] = ["x86_64-pc-windows-msvc", "i686-pc-windows-msvc"];
pub(crate) const TARGET_DIR: &str = "target/windows";
pub(crate) const PYTHON: [&str; 3] = ["cmd.exe", "/c", "py"];

pub(crate) fn library(target: &str) -> PathBuf {
    root().join(TARGET_DIR).join(target).join("release/spmvoice.dll")
}

pub(crate) fn build() -> Result<(), String> {
    for target in TARGETS {
        run(windows_cargo(&["build", "--release", "--package", "spm-capi", "--target", target, "--target-dir", TARGET_DIR]))?;
    }
    Ok(())
}

pub(crate) fn test() -> Result<(), String> {
    run(windows_cargo(&["test", "--workspace", "--all-features", "--target", TARGETS[0], "--target-dir", TARGET_DIR]))?;
    run(windows_cargo(&["test", "--workspace", "--exclude", "spm-py", "--all-features", "--target", TARGETS[1], "--target-dir", TARGET_DIR]))?;
    build()?;
    let target = TARGETS[0];
    run(windows_cargo(&["build", "--release", "--package", "spm-py", "--features", "embedded-pack", "--target", target, "--target-dir", TARGET_DIR]))?;
    let module = root().join(TARGET_DIR).join("python");
    copy(&root().join(TARGET_DIR).join(target).join("release/spm.dll"), &module.join("spm.pyd"))?;
    let interpreter: &[&str] = if on_wsl() { &PYTHON } else { &PYTHON[2..] };
    python::tests(&python::Target { interpreter, library: library(target), module, windows: true }, &python::TESTS)
}
