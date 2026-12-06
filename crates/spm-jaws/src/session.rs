#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use spm::{Engine, Resources};

use spm_driver::Live;

use crate::config::{Config, JawsOptions};
use crate::markup::parse;
use crate::plan::{Prosody, plan};
use crate::player::{Activity, Indexes, Opener, Player};
use crate::speaker::Speaker;

pub use spm_driver::RELOAD_CHECK;

#[derive(Debug)]
pub struct Session {
    speaker: Speaker,
    prosody: Mutex<Prosody>,
    live: Live<JawsOptions>,
}

impl Session {
    pub fn open(resources: Arc<Resources>, open: Opener, indexes: Indexes, activity: Activity, home: Option<PathBuf>) -> Result<Self, String> {
        let (live, dictionaries) = Live::open(home);
        let player = Player::start(open, indexes, activity)?;
        let mut engine = Engine::new(resources);
        for dictionary in dictionaries {
            engine.add_dictionary(dictionary);
        }
        let speaker = Speaker::start(engine, player)?;
        Ok(Self { speaker, prosody: Mutex::new(Prosody::default()), live })
    }

    fn config(&self) -> Config {
        self.live.current(|dictionaries| self.speaker.dictionaries(dictionaries))
    }

    pub fn send(&self, text: &str) {
        let config = self.config();
        let pieces = parse(text);
        let mut prosody = self.prosody.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(job) = plan(&pieces, &mut prosody, &config) {
            self.speaker.speak(job);
        }
    }

    pub fn stop(&self) {
        self.speaker.stop();
    }

    pub fn pause(&self, paused: bool) {
        self.speaker.pause(paused);
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        self.speaker.busy()
    }
}
