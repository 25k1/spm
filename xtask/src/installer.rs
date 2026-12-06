use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::common::{at, cargo, copy, report, root, run, windows_path};
use crate::driver::Driver;

const INNO_VERSION: &str = "7.1.1";
const INNO_SHA256: &str = "8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0";
const LICENSE_FILES: [&str; 5] = ["license", "licence", "copying", "notice", "copyright"];

pub(crate) struct Installer {
    pub(crate) driver: &'static Driver,
    pub(crate) script: &'static str,
    pub(crate) test: &'static str,
    pub(crate) guide: &'static str,
    pub(crate) setup: &'static str,
}

fn dependencies(driver: &Driver) -> Result<BTreeSet<(String, String)>, String> {
    run(cargo(&["fetch", "--quiet"]))?;
    let mut crates = BTreeSet::new();
    for (target, _) in driver.targets {
        let output =
            cargo(&["tree", "--package", driver.package, "--target", target, "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}"])
                .output()
                .map_err(|e| format!("cannot run cargo tree: {e}"))?;
        if !output.status.success() {
            return Err(format!("cargo tree failed: {}", String::from_utf8_lossy(&output.stderr)));
        }
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let mut words = line.split_whitespace();
            let (Some(name), Some(version)) = (words.next(), words.next()) else { continue };
            let in_workspace = words.next().is_some_and(|source| source.starts_with('(') && source != "(*)");
            if !in_workspace {
                crates.insert((name.to_owned(), version.trim_start_matches('v').to_owned()));
            }
        }
    }
    Ok(crates)
}

fn registry() -> Result<Vec<PathBuf>, String> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| Path::new(&h).join(".cargo")))
        .ok_or("no Cargo home")?;
    let sources = home.join("registry").join("src");
    Ok(fs::read_dir(&sources).map_err(at(&sources))?.flatten().map(|e| e.path()).collect())
}

fn licenses(driver: &Driver, to: &Path) -> Result<usize, String> {
    let registries = registry()?;
    let mut missing = Vec::new();
    let crates = dependencies(driver)?;
    for (name, version) in &crates {
        let folder = format!("{name}-{version}");
        let Some(source) = registries.iter().map(|r| r.join(&folder)).find(|s| s.is_dir()) else {
            missing.push(folder);
            continue;
        };
        let texts: Vec<PathBuf> = fs::read_dir(&source)
            .map_err(at(&source))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .filter(|p| {
                let file = p.file_name().map_or_else(String::new, |f| f.to_string_lossy().to_lowercase());
                LICENSE_FILES.iter().any(|prefix| file.starts_with(prefix))
            })
            .collect();
        if texts.is_empty() {
            missing.push(folder);
            continue;
        }
        for text in texts {
            copy(&text, &to.join(&folder).join(text.file_name().unwrap_or_default()))?;
        }
    }
    if missing.is_empty() { Ok(crates.len()) } else { Err(format!("no license text found for {}", missing.join(", "))) }
}

fn iscc() -> Result<PathBuf, String> {
    if let Some(iscc) = std::env::var_os("ISCC") {
        return Ok(PathBuf::from(iscc));
    }
    let tools = root().join("target/tools");
    let folder = tools.join(format!("inno-{INNO_VERSION}"));
    let iscc = folder.join("ISCC.exe");
    if iscc.is_file() {
        return Ok(iscc);
    }
    let download = tools.join(format!("inno-{INNO_VERSION}-download"));
    if download.exists() {
        fs::remove_dir_all(&download).map_err(at(&download))?;
    }
    fs::create_dir_all(&download).map_err(at(&download))?;
    let file = format!("innosetup-{INNO_VERSION}-x64.exe");
    let setup = download.join(&file);
    let url = format!("https://github.com/jrsoftware/issrc/releases/download/is-{}/{file}", INNO_VERSION.replace('.', "_"));
    println!("downloading Inno Setup {INNO_VERSION}");
    let mut curl = Command::new("curl");
    curl.args(["--fail", "--location", "--silent", "--show-error", "--output"]).arg(&setup).arg(&url);
    run(curl)?;
    let bytes = fs::read(&setup).map_err(at(&setup))?;
    let hash = Sha256::digest(&bytes).iter().fold(String::new(), |mut out, b| {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
        out
    });
    if hash != INNO_SHA256 {
        drop(fs::remove_dir_all(&download));
        return Err(format!("{file} has SHA-256 {hash}, expected {INNO_SHA256}"));
    }
    let mut install = Command::new(&setup);
    install.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/CURRENTUSER", "/PORTABLE=1"]).arg(format!("/DIR={}", windows_path(&folder)));
    run(install)?;
    drop(fs::remove_dir_all(&download));
    if iscc.is_file() { Ok(iscc) } else { Err(format!("Inno Setup was not unpacked into {}", folder.display())) }
}

impl Installer {
    fn stage_folder(&self) -> PathBuf {
        root().join(self.driver.folder).join("stage")
    }

    pub(crate) fn stage(&self) -> Result<PathBuf, String> {
        self.driver.build()?;
        let stage = self.stage_folder();
        if stage.exists() {
            fs::remove_dir_all(&stage).map_err(at(&stage))?;
        }
        for (_, architecture) in self.driver.targets {
            copy(&self.driver.path(architecture), &stage.join(architecture).join(self.driver.file))?;
        }
        copy(&root().join(self.guide), &stage.join("USER_GUIDE.md"))?;
        let count = licenses(self.driver, &stage.join("licenses"))?;
        println!("staged the {} files, the guide and the licenses of {count} crates", self.driver.name);
        Ok(stage)
    }

    pub(crate) fn build(&self, stage: &Path) -> Result<(), String> {
        let iscc = iscc()?;
        let root = root();
        let output = root.join(self.driver.folder);
        let version = env!("CARGO_PKG_VERSION");
        let mut compile = Command::new(iscc);
        compile
            .arg("/Q")
            .arg(format!("/DStage={}", windows_path(stage)))
            .arg(format!("/DVersion={version}"))
            .arg(format!("/O{}", windows_path(&output)))
            .arg(windows_path(&root.join(self.script)))
            .current_dir(&root);
        run(compile)?;
        let setup = output.join(format!("speakingMouse-{}-v{version}-setup.exe", self.setup));
        report(&format!("{} installer", self.driver.name), &setup);
        let mut test = Command::new("powershell.exe");
        test.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(windows_path(&root.join(self.test)))
            .arg("-Setup")
            .arg(windows_path(&setup))
            .arg("-Stage")
            .arg(windows_path(stage))
            .current_dir(&root);
        run(test)
    }
}
