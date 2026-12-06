use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use spm::UserDictionary;

use crate::config::{Config, Options};

pub const RELOAD_CHECK: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
struct Stamps(Vec<(PathBuf, Option<(SystemTime, u64)>)>);

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

impl Stamps {
    fn of(files: Vec<PathBuf>) -> Self {
        Self(
            files
                .into_iter()
                .map(|file| {
                    let seen = stamp(&file);
                    (file, seen)
                })
                .collect(),
        )
    }

    fn changed(&self) -> bool {
        self.0.iter().any(|(path, seen)| stamp(path) != *seen)
    }
}

#[derive(Debug)]
struct Loaded<O> {
    config: Config<O>,
    stamps: Stamps,
    checked: Instant,
}

fn load<O: Options>(home: Option<&Path>) -> (Loaded<O>, Vec<UserDictionary>) {
    let Some(home) = home else {
        return (Loaded { config: Config::default(), stamps: Stamps::default(), checked: Instant::now() }, Vec::new());
    };
    let (config, problems) = Config::<O>::load(home);
    log::set_max_level(config.log_level);
    for problem in problems {
        log::warn!("{problem}");
    }
    let (dictionaries, problems) = config.load_dictionaries();
    for problem in problems {
        log::warn!("{problem}");
    }
    let changed = config.changed();
    let changed = if changed.is_empty() { "defaults".to_owned() } else { changed.join(", ") };
    log::info!("settings: {changed}; dictionaries: {}", dictionaries.len());
    let stamps = Stamps::of(config.files(home));
    (Loaded { config, stamps, checked: Instant::now() }, dictionaries)
}

#[derive(Debug)]
pub struct Live<O> {
    home: Option<PathBuf>,
    loaded: Mutex<Loaded<O>>,
}

impl<O: Options> Live<O> {
    #[must_use]
    pub fn open(home: Option<PathBuf>) -> (Self, Vec<UserDictionary>) {
        let (loaded, dictionaries) = load(home.as_deref());
        (Self { home, loaded: Mutex::new(loaded) }, dictionaries)
    }

    pub fn current(&self, reloaded: impl FnOnce(Vec<UserDictionary>)) -> Config<O> {
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        if self.home.is_some() && loaded.checked.elapsed() >= RELOAD_CHECK {
            loaded.checked = Instant::now();
            if loaded.stamps.changed() {
                let (fresh, dictionaries) = load(self.home.as_deref());
                *loaded = fresh;
                reloaded(dictionaries);
            }
        }
        loaded.config.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Live, RELOAD_CHECK};
    use crate::config::{FILE, Options};

    #[derive(Debug, Clone, Default, PartialEq)]
    struct Plain;

    impl Options for Plain {
        const HOST: &'static str = "the host";
        const FROM_HOST: &'static [&'static str] = &[];

        fn set(&mut self, _: &str, _: &str) -> Option<Result<(), String>> {
            None
        }
    }

    #[test]
    fn a_changed_file_is_read_again_with_its_dictionaries() {
        let folder = std::env::temp_dir().join(format!("spm_driver_live_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(FILE), "[Settings]\npauses=70\n").unwrap();
        let (live, dictionaries) = Live::<Plain>::open(Some(folder.clone()));
        assert!(dictionaries.is_empty());
        assert_eq!(live.current(|_| panic!("nothing changed")).settings.pauses, 70);
        std::fs::write(folder.join("words.dic"), "кот=пёс\n").unwrap();
        std::fs::write(folder.join(FILE), "[Settings]\npauses=60\n[Dictionaries]\nFile=words.dic\n").unwrap();
        std::thread::sleep(RELOAD_CHECK + Duration::from_millis(100));
        let mut reloaded = None;
        assert_eq!(live.current(|d| reloaded = Some(d.len())).settings.pauses, 60);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(reloaded, Some(1));
    }

    #[test]
    fn without_a_home_the_defaults_stay() {
        let (live, _) = Live::<Plain>::open(None);
        assert_eq!(live.current(|_| panic!("no home")).settings, spm::Settings::default());
    }
}
