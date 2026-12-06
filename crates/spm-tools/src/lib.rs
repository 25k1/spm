#![forbid(unsafe_code)]

use std::fmt::Display;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use log::{Level, LevelFilter};
use spm::{AssignError, SAMPLE_RATE, Settings, Voice, setting_catalog};

pub const PACK_HELP: &str = "resource pack (default: speakingmouse.spmres beside the program, in ../share/spmnative, else in the current folder)";
#[macro_export]
macro_rules! out {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}

const PACK_NAME: &str = "speakingmouse.spmres";
const RUNTIME_FAILURE: u8 = 1;
const USAGE_FAILURE: u8 = 2;

#[derive(Debug)]
pub enum Failure {
    Usage(String),
    Runtime(String),
    Failed,
}

impl Failure {
    pub fn runtime(message: impl Display) -> Self {
        Self::Runtime(message.to_string())
    }
}

pub fn finish(program: &str, result: Result<(), Failure>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("{program}: {message}");
            ExitCode::from(USAGE_FAILURE)
        }
        Err(Failure::Runtime(message)) => {
            eprintln!("{program}: {message}");
            ExitCode::from(RUNTIME_FAILURE)
        }
        Err(Failure::Failed) => ExitCode::from(RUNTIME_FAILURE),
    }
}

#[must_use]
pub fn default_pack() -> PathBuf {
    let name = PathBuf::from(PACK_NAME);
    let Some(folder) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) else { return name };
    let mut candidates = vec![folder.join(PACK_NAME)];
    if let Some(parent) = folder.parent() {
        candidates.push(parent.join("share").join("spmnative").join(PACK_NAME));
    }
    candidates.into_iter().find(|c| c.is_file()).unwrap_or(name)
}

pub fn read_text(source: &str) -> Result<String, Failure> {
    let mut bytes = Vec::new();
    let read = if source == "-" { std::io::stdin().read_to_end(&mut bytes) } else { std::fs::File::open(source).and_then(|mut f| f.read_to_end(&mut bytes)) };
    read.map_err(|_| Failure::Runtime(format!("cannot read {source}")))?;
    String::from_utf8(bytes).map_err(|_| Failure::Runtime(format!("{source} is not UTF-8 text")))
}

#[must_use]
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let bytes = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

pub fn write_stdout(data: &[u8]) -> Result<(), Failure> {
    let mut out = std::io::stdout().lock();
    out.write_all(data).and_then(|()| out.flush()).map_err(|_| Failure::Runtime("cannot write to standard output".into()))
}

#[must_use]
pub fn raw(samples: &[i16]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

pub fn settings_from(voice: Option<&str>, assignments: &[String]) -> Result<Settings, AssignError> {
    let mut settings = Settings::default();
    if let Some(voice) = voice {
        settings.assign("voice", voice)?;
    }
    for assignment in assignments {
        settings.apply(assignment)?;
    }
    Ok(settings)
}

fn to_stderr(_: Level, message: &str) {
    eprintln!("{message}");
}

pub fn log_to_stderr(level: LevelFilter) {
    spm::forward_log(to_stderr, level);
}

pub fn print_voices() {
    for v in Voice::all() {
        out!("{:2}  {:<10} {}", v.voice.index(), v.id, v.name);
    }
}

pub fn print_settings() {
    for s in setting_catalog() {
        let fallback = s.fallback.map_or_else(|| "unset".to_owned(), |f| f.to_string());
        let range = format!("{}..{}", s.minimum, s.maximum);
        out!("{:<15} {range:<9} default {fallback:<6} {}", s.name, s.description);
    }
}

#[must_use]
pub fn seconds(samples: usize) -> f64 {
    let samples = u32::try_from(samples).unwrap_or(u32::MAX);
    f64::from(samples) / f64::from(SAMPLE_RATE)
}
