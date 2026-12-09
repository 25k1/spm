use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{PACK, at, cargo, copy, dictor, on_wsl, report, root, run, without_build_paths};
use crate::windows;

pub(crate) const TESTS: [&str; 4] = ["spm_ctypes", "driver", "docs", "spm"];

pub(crate) struct Target<'a> {
    pub(crate) interpreter: &'a [&'a str],
    pub(crate) library: PathBuf,
    pub(crate) module: PathBuf,
    pub(crate) windows: bool,
}

pub(crate) fn tests(target: &Target<'_>, tests: &[&str]) -> Result<(), String> {
    for test in tests {
        if *test == "docs" && !root().join("docs/settings.md").is_file() {
            println!("python test_docs: left out, there is no docs/settings.md");
            continue;
        }
        let (program, args) = target.interpreter.split_first().ok_or("no Python interpreter")?;
        let mut command = Command::new(program);
        command.args(args).arg("-I").arg(format!("python/tests/test_{test}.py")).current_dir(root());
        command.env("SPM_LIBRARY", &target.library).env("SPM_TEST_PACK", root().join(PACK)).env("SPM_MODULE", &target.module);
        if target.windows && on_wsl() {
            command.env("WSLENV", "SPM_LIBRARY/p:SPM_TEST_PACK/p:SPM_MODULE/p");
        }
        unittest(command, &format!("test_{test}"))?;
    }
    Ok(())
}

pub(crate) fn unittest(mut command: Command, name: &str) -> Result<(), String> {
    let output = command.output().map_err(|e| format!("cannot start {command:?}: {e}"))?;
    let report = String::from_utf8_lossy(&output.stderr).replace("\r\n", "\n");
    if !output.status.success() || report.contains("skipped") {
        return Err(format!("python {name} failed:\n{report}"));
    }
    println!("python {name}: {}", report.lines().rfind(|l| l.starts_with("Ran ")).unwrap_or("done"));
    Ok(())
}

pub(crate) fn test() -> Result<(), String> {
    run(cargo(&["build", "--release", "--package", "spm-capi", "--package", "spm-py", "--features", "spm-py/embedded-pack"]))?;
    let module = root().join("target/python");
    copy(&root().join("target/release/libspm.so"), &module.join("spm.abi3.so"))?;
    let target = Target { interpreter: &["python3"], library: root().join("target/release/libspmvoice.so"), module, windows: false };
    tests(&target, &TESTS)
}

fn maturin(windows: bool) -> Command {
    let variable = if windows { "MATURIN_WINDOWS" } else { "MATURIN" };
    let program = env::var(variable).unwrap_or_else(|_| "maturin".into());
    let mut command = if windows && on_wsl() {
        let mut command = Command::new("cmd.exe");
        command.arg("/c").arg(program);
        command
    } else {
        Command::new(program)
    };
    let features = if dictor() { "embedded-pack,dictor" } else { "embedded-pack" };
    command.args(["build", "--release", "--manifest-path", "crates/spm-py/Cargo.toml", "--features", features]).current_dir(root());
    command.arg("--out");
    without_build_paths(&mut command, windows);
    command
}

fn unpack(wheel: &Path, folder: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(folder);
    let file = fs::File::open(wheel).map_err(at(wheel))?;
    zip::ZipArchive::new(file).and_then(|mut z| z.extract(folder)).map_err(|e| format!("cannot unpack {}: {e}", wheel.display()))
}

fn built_wheel(folder: &Path) -> Result<PathBuf, String> {
    fs::read_dir(folder)
        .map_err(at(folder))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "whl"))
        .ok_or_else(|| format!("no wheel in {}", folder.display()))
}

pub(crate) fn wheel() -> Result<(), String> {
    let mut builds = vec![(false, "target/wheels/host")];
    if on_wsl() {
        builds.push((true, "target/wheels/windows"));
    }
    for (for_windows, out) in builds {
        let folder = root().join(out);
        let _ = fs::remove_dir_all(&folder);
        let mut command = maturin(for_windows);
        command.arg(out);
        if for_windows {
            command.args(["--target", windows::TARGETS[0]]);
        }
        run(command)?;
        let wheel = built_wheel(&folder)?;
        let unpacked = folder.join("unpacked");
        unpack(&wheel, &unpacked)?;
        let host: &[&str] = if cfg!(windows) { &["py"] } else { &["python3"] };
        let interpreter: &[&str] = if for_windows { &windows::PYTHON } else { host };
        let library = if for_windows {
            windows::build()?;
            windows::library(windows::TARGETS[0])
        } else {
            run(cargo(&["build", "--release", "--package", "spm-capi"]))?;
            root().join(if cfg!(windows) { "target/release/spmvoice.dll" } else { "target/release/libspmvoice.so" })
        };
        tests(&Target { interpreter, library, module: unpacked, windows: for_windows }, &["spm"])?;
        report("wheel", &wheel);
    }
    Ok(())
}
