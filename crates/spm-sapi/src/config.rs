#![forbid(unsafe_code)]

use spm_driver::Home;

pub const HOME: Home = Home { folder: "spm_sapi", variable: "SPM_SAPI_HOME" };

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SapiOptions;

impl spm_driver::Options for SapiOptions {
    const HOST: &'static str = "SAPI";
    const FROM_HOST: &'static [&'static str] = &["voice"];

    fn set(&mut self, _: &str, _: &str) -> Option<Result<(), String>> {
        None
    }
}

pub type Config = spm_driver::Config<SapiOptions>;

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Config;

    #[test]
    fn the_voice_comes_from_sapi_and_the_rest_from_the_file() {
        let (config, problems) = Config::parse("[Settings]\nvoice=dictor\nrate=70\nvolume=80\n[Driver]\nRateBoost=on\n", Path::new("."));
        assert_eq!((config.settings.rate, config.settings.volume), (Some(70), 80));
        assert_eq!(problems, ["spm.ini line 2: voice is set by SAPI", "spm.ini line 6: unknown option RateBoost in [driver]"]);
    }
}
