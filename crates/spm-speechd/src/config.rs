use std::path::{Path, PathBuf};

use spm::{Settings, UserDictionary, Voice};

pub const VOICE_TYPES: [&str; 8] = ["male1", "male2", "male3", "female1", "female2", "female3", "child_male", "child_female"];
const CAPITAL_WORD: &str = "заглавная";

#[derive(Debug, Clone)]
pub struct Config {
    pub settings: Settings,
    pub voice_types: Vec<(String, Voice)>,
    pub dictionaries: Vec<PathBuf>,
    pub capital: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { settings: Settings::default(), voice_types: Vec::new(), dictionaries: Vec::new(), capital: CAPITAL_WORD.to_owned() }
    }
}

impl Config {
    pub fn load(path: Option<&Path>) -> Result<Self, String> {
        let Some(path) = path.filter(|p| p.is_file()) else {
            log::info!("no configuration file, using the defaults");
            return Ok(Self::default());
        };
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let folder = path.parent().unwrap_or(Path::new("."));
        Self::parse(&text, folder).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn parse(text: &str, folder: &Path) -> Result<Self, String> {
        let mut config = Self::default();
        for (number, line) in text.lines().enumerate() {
            let words = words(line).map_err(|e| format!("line {}: {e}", number + 1))?;
            let Some((option, values)) = words.split_first() else { continue };
            config.apply(option, values).map_err(|e| format!("line {}: {e}", number + 1))?;
        }
        for path in &mut config.dictionaries {
            if path.is_relative() {
                *path = folder.join(&*path);
            }
        }
        Ok(config)
    }

    fn apply(&mut self, option: &str, values: &[String]) -> Result<(), String> {
        let count = match option {
            "SpmVoiceType" => 2,
            _ => 1,
        };
        if values.len() != count {
            return Err(format!("{option} takes {count} value{}", if count == 1 { "" } else { "s" }));
        }
        match option {
            "SpmVoice" => self.settings.voice = voice(&values[0])?,
            "SpmSetting" => self.settings.apply(&values[0]).map_err(|e| e.to_string())?,
            "SpmDictionary" => self.dictionaries.push(PathBuf::from(&values[0])),
            "SpmCapitalWord" => values[0].clone_into(&mut self.capital),
            "SpmVoiceType" => {
                if !VOICE_TYPES.contains(&values[0].as_str()) {
                    return Err(format!("unknown voice type {}", values[0]));
                }
                let chosen = voice(&values[1])?;
                self.voice_types.retain(|(name, _)| *name != values[0]);
                self.voice_types.push((values[0].clone(), chosen));
            }
            _ => return Err(format!("unknown option {option}")),
        }
        Ok(())
    }

    pub fn load_dictionaries(&self) -> Result<Vec<UserDictionary>, String> {
        self.dictionaries.iter().map(|path| UserDictionary::load(path).map_err(|e| e.to_string())).collect()
    }

    #[must_use]
    pub fn voice_type(&self, name: &str) -> Option<Voice> {
        self.voice_types.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }
}

fn voice(name: &str) -> Result<Voice, String> {
    Voice::find(name).ok_or_else(|| format!("unknown voice {name}"))
}

fn words(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() && !rest.starts_with('#') {
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').ok_or("a quote is not closed")?;
            words.push(quoted[..end].to_owned());
            rest = &quoted[end + 1..];
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            words.push(rest[..end].to_owned());
            rest = &rest[end..];
        }
        rest = rest.trim_start();
    }
    Ok(words)
}
