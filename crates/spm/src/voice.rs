#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Voice {
    KingKong,
    Faraon,
    Petrovich,
    Gremlin,
    Mouse,
    Elfs,
    Caban,
    Titan,
    Piero,
    Captain,
    Dictor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceInfo {
    pub voice: Voice,
    pub id: &'static str,
    pub name: &'static str,
}

pub const VOICE_COUNT: usize = 11;

const VOICES: [VoiceInfo; VOICE_COUNT] = [
    VoiceInfo { voice: Voice::KingKong, id: "kingkong", name: "КингКонг" },
    VoiceInfo { voice: Voice::Faraon, id: "faraon", name: "Фараон" },
    VoiceInfo { voice: Voice::Petrovich, id: "petrovich", name: "Петрович" },
    VoiceInfo { voice: Voice::Gremlin, id: "gremlin", name: "Гремлин" },
    VoiceInfo { voice: Voice::Mouse, id: "mouse", name: "Мышь" },
    VoiceInfo { voice: Voice::Elfs, id: "elfs", name: "Эльфы" },
    VoiceInfo { voice: Voice::Caban, id: "caban", name: "Кабан" },
    VoiceInfo { voice: Voice::Titan, id: "titan", name: "Титан" },
    VoiceInfo { voice: Voice::Piero, id: "piero", name: "Пьеро" },
    VoiceInfo { voice: Voice::Captain, id: "captain", name: "Капитан" },
    VoiceInfo { voice: Voice::Dictor, id: "dictor", name: "Диктор" },
];

#[cfg(not(any(feature = "builtin", feature = "dictor")))]
compile_error!("spm needs the builtin feature, the dictor feature or both");

#[cfg(feature = "builtin")]
pub(crate) const FIRST_BUILT: usize = Voice::KingKong as usize;
#[cfg(not(feature = "builtin"))]
pub(crate) const FIRST_BUILT: usize = Voice::Dictor as usize;
#[cfg(feature = "dictor")]
pub(crate) const LAST_BUILT: usize = Voice::Dictor as usize;
#[cfg(not(feature = "dictor"))]
pub(crate) const LAST_BUILT: usize = Voice::Captain as usize;

impl Voice {
    #[cfg(feature = "builtin")]
    pub const DEFAULT: Self = Self::Petrovich;
    #[cfg(not(feature = "builtin"))]
    pub const DEFAULT: Self = Self::Dictor;

    #[must_use]
    pub fn all() -> &'static [VoiceInfo] {
        &VOICES[FIRST_BUILT..=LAST_BUILT]
    }

    #[must_use]
    pub const fn is_built(self) -> bool {
        matches!(self.index(), FIRST_BUILT..=LAST_BUILT)
    }

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::all().iter().find(|v| v.id == id).map(|v| v.voice)
    }

    #[must_use]
    pub fn find(text: &str) -> Option<Self> {
        let text = text.trim();
        let lowered = text.to_lowercase();
        Self::all()
            .iter()
            .find(|v| v.id.eq_ignore_ascii_case(text) || v.name.to_lowercase() == lowered)
            .map(|v| v.voice)
            .or_else(|| text.parse().ok().and_then(Self::from_index))
    }

    #[must_use]
    pub fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index).ok().and_then(|i| VOICES.get(i)).map(|v| v.voice).filter(|v| v.is_built())
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub fn info(self) -> &'static VoiceInfo {
        &VOICES[self.index()]
    }
}

#[cfg(test)]
mod tests {
    use super::{FIRST_BUILT, LAST_BUILT, VOICE_COUNT, VOICES, Voice};

    fn built(voice: Voice) -> Option<Voice> {
        voice.is_built().then_some(voice)
    }

    #[test]
    fn the_voice_catalogue_lists_every_voice_once_in_enum_order() {
        for (i, info) in VOICES.iter().enumerate() {
            assert_eq!(info.voice.index(), i);
            assert_eq!(info.voice.info(), info);
            assert_ne!(info.name, "");
            assert!(VOICES[..i].iter().all(|other| other.id != info.id));
        }
        let all = Voice::all();
        assert_eq!(all.len(), usize::from(cfg!(feature = "builtin")) * 10 + usize::from(cfg!(feature = "dictor")));
        assert_eq!(all.len(), LAST_BUILT - FIRST_BUILT + 1);
        assert!(all.iter().all(|info| info.voice.is_built()));
        assert_eq!(VOICES.iter().filter(|info| info.voice.is_built()).count(), all.len());
        assert!(Voice::DEFAULT.is_built());
        assert_eq!(VOICE_COUNT, 11);
    }

    #[test]
    fn voices_are_found_by_id_name_or_index_in_any_case() {
        assert_eq!(Voice::find("dictor"), built(Voice::Dictor));
        assert_eq!(Voice::find(" KingKong "), built(Voice::KingKong));
        assert_eq!(Voice::find("Петрович"), built(Voice::Petrovich));
        assert_eq!(Voice::find("ДИКТОР"), built(Voice::Dictor));
        assert_eq!(Voice::find("4"), built(Voice::Mouse));
        assert_eq!(Voice::find("10"), built(Voice::Dictor));
        assert_eq!(Voice::find("11"), None);
        assert_eq!(Voice::find("robot"), None);
    }

    #[test]
    fn voices_are_found_by_id_and_index() {
        assert_eq!(Voice::from_id("dictor"), built(Voice::Dictor));
        assert_eq!(Voice::from_id("petrovich"), built(Voice::Petrovich));
        assert_eq!(Voice::from_id("Dictor"), None);
        assert_eq!(Voice::from_id(""), None);
        assert_eq!(Voice::from_index(10), built(Voice::Dictor));
        assert_eq!(Voice::from_index(0), built(Voice::KingKong));
        assert_eq!(Voice::from_index(11), None);
        assert_eq!(Voice::from_index(-1), None);
    }
}
