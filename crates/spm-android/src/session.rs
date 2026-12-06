use spm::{Engine, Outcome, ResourcePack, Resources, Settings, Sink, StopHandle, UserDictionary, Utterance, Voice, WordPosition, parse_ssml, setting_catalog};

pub const NORMAL_SPEECH_RATE: i32 = 100;

#[derive(Debug)]
pub struct Session {
    engine: Engine,
}

impl Session {
    pub fn open(pack: Vec<u8>) -> Result<Self, String> {
        let pack = ResourcePack::parse(pack).map_err(|e| e.to_string())?;
        let engine = Engine::new(Resources::from_pack(&pack).map_err(|e| e.to_string())?);
        Ok(Self { engine })
    }

    pub fn speak<'a>(&mut self, text: &str, ssml: bool, settings: &str, speech_rate: i32, stop: &'a StopHandle, sink: Sink<'a>) -> Result<Outcome, String> {
        let utterance = if ssml { parse_ssml(text).map_err(|e| e.to_string())? } else { Utterance::from_text(text) };
        let mut settings = parse_settings(settings)?;
        if speech_rate <= 0 {
            return Err(format!("the speech rate {speech_rate} is not positive"));
        }
        utterance.check(&settings).map_err(|e| e.to_string())?;
        if speech_rate != NORMAL_SPEECH_RATE {
            let pace = self.engine.pace(&settings, f64::from(speech_rate) / f64::from(NORMAL_SPEECH_RATE));
            settings.rate = pace.rate;
            settings.tempo = pace.tempo;
        }
        stop.clear();
        self.engine.speak(&utterance, &settings, sink.stop(stop)).map_err(|e| e.to_string())
    }

    pub fn add_dictionary(&mut self, text: &str) -> Result<usize, String> {
        let dictionary = UserDictionary::parse(text).map_err(|e| e.to_string())?;
        let entries = dictionary.len();
        self.engine.add_dictionary(dictionary);
        Ok(entries)
    }

    pub fn clear_dictionaries(&mut self) {
        self.engine.clear_dictionaries();
    }
}

#[derive(Debug)]
pub struct Utf16Words {
    offsets: Vec<usize>,
}

impl Utf16Words {
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut offsets = vec![0; text.len() + 1];
        let mut units = 0;
        for (at, c) in text.char_indices() {
            offsets[at] = units;
            units += c.len_utf16();
        }
        offsets[text.len()] = units;
        Self { offsets }
    }

    #[must_use]
    pub fn range(&self, word: &WordPosition) -> Option<(i32, i32)> {
        if word.item != 0 {
            return None;
        }
        let start = i32::try_from(*self.offsets.get(word.text.start)?).ok()?;
        let end = i32::try_from(*self.offsets.get(word.text.end)?).ok()?;
        Some((start, end))
    }
}

pub fn parse_settings(text: &str) -> Result<Settings, String> {
    let mut settings = Settings::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        settings.apply(line).map_err(|e| e.to_string())?;
    }
    Ok(settings)
}

pub fn check_dictionary(text: &str) -> Result<usize, String> {
    UserDictionary::parse(text).map(|d| d.len()).map_err(|e| e.to_string())
}

#[must_use]
pub fn voice_list() -> String {
    Voice::all().iter().map(|v| format!("{}\t{}", v.id, v.name)).collect::<Vec<_>>().join("\n")
}

#[must_use]
pub fn catalog() -> String {
    let defaults = Settings::default();
    setting_catalog()
        .iter()
        .map(|info| {
            let kind = info.kind.name();
            let default = defaults.get(info.name).ok().flatten().map_or_else(String::new, |v| v.to_string());
            format!("{}\t{kind}\t{}\t{}\t{default}\t{}", info.name, info.minimum, info.maximum, info.description)
        })
        .collect::<Vec<_>>()
        .join("\n")
}
