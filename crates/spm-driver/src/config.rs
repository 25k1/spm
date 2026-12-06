use std::path::{Path, PathBuf};

use log::LevelFilter;
use spm::{Settings, UserDictionary, decode_text, parse_log_level, setting_catalog};

pub const FILE: &str = "spm.ini";

pub trait Options: Default + Clone + PartialEq + std::fmt::Debug {
    const HOST: &'static str;
    const FROM_HOST: &'static [&'static str];

    fn set(&mut self, key: &str, value: &str) -> Option<Result<(), String>>;

    fn check(&self, _assigned: &[String]) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config<O> {
    pub settings: Settings,
    pub dictionaries: Vec<PathBuf>,
    pub log_level: LevelFilter,
    pub options: O,
}

impl<O: Options> Default for Config<O> {
    fn default() -> Self {
        Self { settings: Settings::default(), dictionaries: Vec::new(), log_level: LevelFilter::Info, options: O::default() }
    }
}

impl<O: Options> Config<O> {
    #[must_use]
    pub fn parse(text: &str, folder: &Path) -> (Self, Vec<String>) {
        let mut config = Self::default();
        let mut problems = Vec::new();
        let mut section = String::new();
        let mut assigned = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            let mut problem = |message: String| problems.push(format!("{FILE} line {}: {message}", number + 1));
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
                if !["settings", "driver", "dictionaries"].contains(&section.as_str()) {
                    problem(format!("unknown section [{}]", name.trim()));
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) else {
                problem(format!("expected name=value, not {line}"));
                continue;
            };
            let lowered = key.to_ascii_lowercase();
            match (section.as_str(), lowered.as_str()) {
                ("settings", name) if O::FROM_HOST.contains(&name) => problem(format!("{key} is set by {}", O::HOST)),
                ("settings", name) => match config.settings.assign(name, value) {
                    Ok(()) => assigned.push(name.to_owned()),
                    Err(e) => problem(e.to_string()),
                },
                ("driver", "loglevel") => match parse_log_level(value) {
                    Some(level) => config.log_level = level,
                    None => problem(format!("LogLevel is off, error, warning, info, debug or trace, not {value}")),
                },
                ("driver", name) => match config.options.set(name, value) {
                    Some(Ok(())) => {}
                    Some(Err(message)) => problem(message),
                    None => problem(format!("unknown option {key} in [driver]")),
                },
                ("dictionaries", "file") if !value.is_empty() => config.dictionaries.push(folder.join(value)),
                ("", _) => problem(format!("{key} is outside a section")),
                _ => problem(format!("unknown option {key} in [{section}]")),
            }
        }
        problems.extend(config.options.check(&assigned).into_iter().map(|message| format!("{FILE}: {message}")));
        (config, problems)
    }

    #[must_use]
    pub fn load(folder: &Path) -> (Self, Vec<String>) {
        match std::fs::read(folder.join(FILE)) {
            Ok(bytes) => Self::parse(&decode_text(&bytes), folder),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), Vec::new()),
            Err(e) => (Self::default(), vec![format!("cannot read {FILE}: {e}")]),
        }
    }

    #[must_use]
    pub fn load_dictionaries(&self) -> (Vec<UserDictionary>, Vec<String>) {
        let mut dictionaries = Vec::new();
        let mut problems = Vec::new();
        for path in &self.dictionaries {
            match UserDictionary::load(path) {
                Ok(dictionary) => dictionaries.push(dictionary),
                Err(e) => problems.push(format!("dictionary {e}")),
            }
        }
        (dictionaries, problems)
    }

    #[must_use]
    pub fn changed(&self) -> Vec<&'static str> {
        let defaults = Settings::default();
        setting_catalog().iter().map(|info| info.name).filter(|name| self.settings.get(name).ok() != defaults.get(name).ok()).collect()
    }

    #[must_use]
    pub fn files(&self, folder: &Path) -> Vec<PathBuf> {
        std::iter::once(folder.join(FILE)).chain(self.dictionaries.iter().cloned()).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use log::LevelFilter;
    use spm::{Settings, parse_switch};

    use super::{Config, FILE, Options};

    #[derive(Debug, Clone, Default, PartialEq)]
    struct Host {
        loud: bool,
    }

    impl Options for Host {
        const HOST: &'static str = "the host";
        const FROM_HOST: &'static [&'static str] = &["voice", "speed"];

        fn set(&mut self, key: &str, value: &str) -> Option<Result<(), String>> {
            (key == "loud").then(|| parse_switch(value).map(|on| self.loud = on).ok_or_else(|| format!("Loud is on or off, not {value}")))
        }

        fn check(&self, assigned: &[String]) -> Vec<String> {
            if self.loud && assigned.iter().any(|a| a == "volume") { vec!["volume is ignored while Loud is on".to_owned()] } else { Vec::new() }
        }
    }

    #[test]
    fn every_option_is_read() {
        let text =
            "; comment\n[Settings]\npauses=80\nstress=off\nTimbre=3\n\n[Driver]\nLoud=on\nLogLevel=debug\n[Dictionaries]\nFile=words.dic\nFile = names.dic\n";
        let (config, problems) = Config::<Host>::parse(text, Path::new("home"));
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!((config.settings.pauses, config.settings.stress, config.settings.timbre), (80, false, Some(3)));
        assert!(config.options.loud);
        assert_eq!(config.log_level, LevelFilter::Debug);
        assert_eq!(config.dictionaries, [Path::new("home").join("words.dic"), Path::new("home").join("names.dic")]);
    }

    #[test]
    fn bad_lines_are_reported_and_skipped() {
        let text = "pauses=80\n[Settings]\nvoice=dictor\npauses=999\nloudness=5\nstress=maybe\njunk\nspeed=3\n[Driver]\nLoud=perhaps\nLogLevel=loud\nColour=red\n[Voices]\n[Settings]\nvolume=50\n[Driver]\nLoud=on\n";
        let (config, problems) = Config::<Host>::parse(text, Path::new("."));
        let lines: Vec<&str> = problems.iter().map(|p| p.split(':').next().unwrap()).collect();
        let expected: Vec<String> = [1, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13].iter().map(|n| format!("{FILE} line {n}")).chain([FILE.to_owned()]).collect();
        assert_eq!(lines, expected);
        assert!(problems[1].ends_with("voice is set by the host"), "{}", problems[1]);
        assert!(problems[2].ends_with("setting pauses is 999, outside 0..300"), "{}", problems[2]);
        assert!(problems[7].ends_with("Loud is on or off, not perhaps"), "{}", problems[7]);
        assert!(problems[9].ends_with("unknown option Colour in [driver]"), "{}", problems[9]);
        assert!(problems[11].ends_with("volume is ignored while Loud is on"), "{}", problems[11]);
        assert_eq!(config.settings.pauses, Settings::default().pauses);
        assert_eq!(config.settings.volume, 50);
        assert!(config.options.loud);
    }

    #[test]
    fn a_utf16_file_is_read_from_its_folder() {
        let folder = std::env::temp_dir().join(format!("spm_driver_config_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let utf16: Vec<u8> = [0xff, 0xfe].into_iter().chain("[Settings]\r\npauses=70\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        std::fs::write(folder.join(FILE), utf16).unwrap();
        let (config, problems) = Config::<Host>::load(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!((config.settings.pauses, problems), (70, Vec::<String>::new()));
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        assert_eq!(Config::<Host>::load(Path::new("no such folder")), (Config::default(), Vec::new()));
    }
}
