#![forbid(unsafe_code)]

use spm::parse_switch;
use spm_driver::Home;

pub const HOME: Home = Home { folder: "spm_jfw", variable: "SPM_JFW_HOME" };

#[derive(Debug, Clone, PartialEq)]
pub struct JawsOptions {
    pub rate_boost: bool,
    pub spell_characters: bool,
}

impl Default for JawsOptions {
    fn default() -> Self {
        Self { rate_boost: false, spell_characters: true }
    }
}

fn switch(target: &mut bool, name: &str, value: &str) -> Result<(), String> {
    parse_switch(value).map(|on| *target = on).ok_or_else(|| format!("{name} is on or off, not {value}"))
}

impl spm_driver::Options for JawsOptions {
    const HOST: &'static str = "JAWS";
    const FROM_HOST: &'static [&'static str] = &["voice", "rate", "speed", "tune", "volume"];

    fn set(&mut self, key: &str, value: &str) -> Option<Result<(), String>> {
        match key {
            "rateboost" => Some(switch(&mut self.rate_boost, "RateBoost", value)),
            "spellcharacters" => Some(switch(&mut self.spell_characters, "SpellCharacters", value)),
            _ => None,
        }
    }

    fn check(&self, assigned: &[String]) -> Vec<String> {
        if self.rate_boost && assigned.iter().any(|name| name == "tempo") { vec!["tempo is ignored while RateBoost is on".to_owned()] } else { Vec::new() }
    }
}

pub type Config = spm_driver::Config<JawsOptions>;

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Config;

    #[test]
    fn the_jaws_options_are_read_and_checked() {
        let text = "[Settings]\ntempo=150\nvoice=dictor\n[Driver]\nRateBoost=on\nspellcharacters=off\nRateBoost=perhaps\n";
        let (config, problems) = Config::parse(text, Path::new("."));
        assert!(config.options.rate_boost);
        assert!(!config.options.spell_characters);
        assert_eq!(
            problems,
            ["spm.ini line 3: voice is set by JAWS", "spm.ini line 7: RateBoost is on or off, not perhaps", "spm.ini: tempo is ignored while RateBoost is on"]
        );
    }
}
