use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter};

const LOG: &str = "spm.log";

#[derive(Debug, Clone, Copy)]
pub struct Home {
    pub folder: &'static str,
    pub variable: &'static str,
}

impl Home {
    #[must_use]
    pub fn path(&self) -> Option<PathBuf> {
        match std::env::var_os(self.variable).filter(|h| !h.is_empty()) {
            Some(home) => Some(PathBuf::from(home)),
            None => std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join(self.folder)),
        }
    }
}

static LOG_FILE: Mutex<Option<File>> = Mutex::new(None);

fn write(level: Level, message: &str) {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let thread = std::thread::current();
    let line = format!("{}.{:03} {level} [{}] {message}\r\n", time.as_secs(), time.subsec_millis(), thread.name().unwrap_or("host"));
    if let Some(file) = LOG_FILE.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        drop(file.write_all(line.as_bytes()));
    }
}

pub fn start_log(home: &Home) {
    let Some(folder) = home.path() else { return };
    if std::fs::create_dir_all(&folder).is_err() {
        return;
    }
    let Ok(file) = File::options().create(true).append(true).open(folder.join(LOG)) else { return };
    *LOG_FILE.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
    spm::forward_log(write, LevelFilter::Info);
}
