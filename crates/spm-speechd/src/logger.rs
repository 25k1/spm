use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use log::{Level, LevelFilter};

struct Logger {
    file: Mutex<Option<File>>,
    level: Mutex<LevelFilter>,
}

static LOGGER: Logger = Logger { file: Mutex::new(None), level: Mutex::new(LevelFilter::Warn) };

fn write(level: Level, message: &str) {
    let line = format!("sd_spm {level}: {message}\n");
    let mut file = LOGGER.file.lock().unwrap_or_else(PoisonError::into_inner);
    match file.as_mut() {
        Some(file) => drop(file.write_all(line.as_bytes())),
        None => drop(std::io::stderr().write_all(line.as_bytes())),
    }
}

pub fn init() {
    spm::forward_log(write, LevelFilter::Warn);
}

fn apply(level: LevelFilter, debugging: bool) {
    log::set_max_level(if debugging { LevelFilter::Debug.max(level) } else { level });
}

pub fn set_level(level: u8) {
    let filter = match level {
        0 => LevelFilter::Off,
        1 => LevelFilter::Error,
        2 => LevelFilter::Warn,
        3 => LevelFilter::Info,
        4 => LevelFilter::Debug,
        _ => LevelFilter::Trace,
    };
    *LOGGER.level.lock().unwrap_or_else(PoisonError::into_inner) = filter;
    let debugging = LOGGER.file.lock().unwrap_or_else(PoisonError::into_inner).is_some();
    apply(filter, debugging);
}

pub fn debug_to(path: Option<&Path>) -> std::io::Result<()> {
    let file = path.map(|p| File::options().create(true).append(true).open(p)).transpose()?;
    let debugging = file.is_some();
    *LOGGER.file.lock().unwrap_or_else(PoisonError::into_inner) = file;
    apply(*LOGGER.level.lock().unwrap_or_else(PoisonError::into_inner), debugging);
    Ok(())
}
