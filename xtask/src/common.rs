use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) const PACK: &str = "data/speakingmouse.spmres";

pub(crate) fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().map_or_default(Path::to_path_buf)
}

pub(crate) fn on_wsl() -> bool {
    cfg!(target_os = "linux") && env::var_os("WSL_DISTRO_NAME").is_some()
}

fn windows_variable(name: &str) -> Option<String> {
    let output = Command::new("cmd.exe").args(["/c", "set", name]).output().ok()?;
    let prefix = format!("{name}=");
    String::from_utf8_lossy(&output.stdout).lines().find_map(|line| line.trim_end().strip_prefix(&prefix).map(str::to_owned))
}

pub(crate) fn windows_path(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix("/mnt/").and_then(|rest| rest.split_once('/')) {
        Some((drive, rest)) => format!("{}:\\{}", drive.to_uppercase(), rest.replace('/', "\\")),
        None => text,
    }
}

fn prefixes(windows: bool) -> Vec<(String, &'static str)> {
    let home = if windows && on_wsl() {
        windows_variable("CARGO_HOME").or_else(|| windows_variable("USERPROFILE").map(|profile| format!("{profile}\\.cargo")))
    } else {
        let user = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|home| Path::new(&home).join(".cargo"));
        env::var_os("CARGO_HOME").map(PathBuf::from).or(user).map(|home| home.display().to_string())
    };
    let project = if windows && on_wsl() { windows_path(&root()) } else { root().display().to_string() };
    home.map(|home| (home, "cargo")).into_iter().chain([(project, "spmnative")]).collect()
}

pub(crate) fn without_build_paths(command: &mut Command, windows: bool) {
    static LINUX: OnceLock<String> = OnceLock::new();
    static WINDOWS: OnceLock<String> = OnceLock::new();
    let flags = (if windows && on_wsl() { &WINDOWS } else { &LINUX })
        .get_or_init(|| prefixes(windows).iter().map(|(from, to)| format!("--remap-path-prefix={from}={to}")).collect::<Vec<_>>().join("\u{1f}"));
    command.env("CARGO_ENCODED_RUSTFLAGS", flags);
    if windows && on_wsl() {
        let shared =
            env::var("WSLENV").ok().filter(|w| !w.is_empty()).map_or_else(|| "CARGO_ENCODED_RUSTFLAGS".to_owned(), |w| format!("{w}:CARGO_ENCODED_RUSTFLAGS"));
        command.env("WSLENV", shared);
    }
}

static DICTOR: AtomicBool = AtomicBool::new(false);

pub(crate) fn build_dictor() {
    DICTOR.store(true, Ordering::Relaxed);
}

pub(crate) fn dictor() -> bool {
    DICTOR.load(Ordering::Relaxed)
}

fn with_voices<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut all = args.to_vec();
    if dictor() && args.iter().any(|a| matches!(*a, "build" | "test" | "clippy")) {
        let end = args.iter().position(|a| *a == "--").unwrap_or(args.len());
        all.splice(end..end, ["--features", "spm/dictor"]);
    }
    all
}

fn optimized(args: &[&str]) -> bool {
    args.iter().any(|a| *a == "--release" || *a == "--profile")
}

pub(crate) fn cargo(args: &[&str]) -> Command {
    let mut command = Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    command.args(with_voices(args)).current_dir(root());
    if optimized(args) {
        without_build_paths(&mut command, false);
    }
    command
}

pub(crate) fn windows_cargo(args: &[&str]) -> Command {
    if on_wsl() {
        let mut command = Command::new("cmd.exe");
        command.arg("/c").arg("cargo").args(with_voices(args)).current_dir(root());
        if optimized(args) {
            without_build_paths(&mut command, true);
        }
        command
    } else {
        cargo(args)
    }
}

pub(crate) fn tool(variable: &str, program: &str) -> Command {
    let mut command = Command::new(env::var(variable).unwrap_or_else(|_| program.into()));
    command.current_dir(root());
    command
}

pub(crate) fn run(mut command: Command) -> Result<(), String> {
    let status = command.status().map_err(|e| format!("cannot start {command:?}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{command:?} failed with {status}")) }
}

pub(crate) fn at(path: &Path) -> impl FnOnce(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

pub(crate) fn create_parent(path: &Path) -> Result<(), String> {
    let parent = path.parent().unwrap_or(path);
    fs::create_dir_all(parent).map_err(at(parent))
}

pub(crate) fn copy(from: &Path, to: &Path) -> Result<(), String> {
    create_parent(to)?;
    fs::copy(from, to).map(|_| ()).map_err(|e| format!("cannot copy {} to {}: {e}", from.display(), to.display()))
}

pub(crate) fn report(label: &str, path: &Path) {
    match fs::metadata(path) {
        Ok(m) => println!("{label:<36}{:>12} bytes  {}", m.len(), path.display()),
        Err(_) => println!("{label:<36}{:>12}        {}", "missing", path.display()),
    }
}
