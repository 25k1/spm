#![forbid(unsafe_code)]

use spm::Voice;

pub const VENDOR: &str = "Speaking Mouse";
pub const LANGUAGE: &str = "419";
pub const ENUMERATOR: &str = "SpeakingMouse";
pub const VOICE_VALUE: &str = "SpeakingMouseVoice";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceToken {
    pub voice: Voice,
    pub key: &'static str,
    pub name: String,
    pub gender: &'static str,
    pub age: &'static str,
}

fn gender(voice: Voice) -> &'static str {
    match voice {
        Voice::Mouse | Voice::Elfs => "Female",
        _ => "Male",
    }
}

fn age(voice: Voice) -> &'static str {
    match voice {
        Voice::Gremlin | Voice::Mouse | Voice::Elfs => "Child",
        _ => "Adult",
    }
}

#[must_use]
pub fn tokens() -> Vec<VoiceToken> {
    Voice::all()
        .iter()
        .map(|info| VoiceToken { voice: info.voice, key: info.id, name: format!("{VENDOR} {}", info.name), gender: gender(info.voice), age: age(info.voice) })
        .collect()
}

#[must_use]
pub fn token_id(category: &str, key: &str) -> String {
    format!("{category}\\TokenEnums\\{ENUMERATOR}\\{key}")
}

#[must_use]
pub fn category_of(enumerator_token: &str) -> Option<&str> {
    let lowered = enumerator_token.to_ascii_lowercase();
    lowered.rfind("\\tokenenums\\").map(|at| &enumerator_token[..at])
}

#[cfg(test)]
mod tests {
    use spm::Voice;

    use super::{category_of, token_id, tokens};

    #[test]
    fn every_voice_has_a_token_named_for_the_vendor() {
        let all = tokens();
        assert_eq!(all.len(), if spm::Voice::Dictor.is_built() { 11 } else { 10 });
        assert_eq!(all[2].name, "Speaking Mouse Петрович");
        let last = all.last().unwrap();
        assert_eq!((last.voice, last.key), if spm::Voice::Dictor.is_built() { (Voice::Dictor, "dictor") } else { (Voice::Captain, "captain") });
    }

    #[test]
    fn the_category_comes_from_the_enumerator_token() {
        let category = "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices";
        assert_eq!(token_id(category, "mouse"), format!("{category}\\TokenEnums\\SpeakingMouse\\mouse"));
        assert_eq!(category_of(&format!("{category}\\TokenEnums\\SpeakingMouse")), Some(category));
        assert_eq!(category_of("HKEY_CURRENT_USER\\x\\tokenenums\\SpeakingMouse"), Some("HKEY_CURRENT_USER\\x"));
        assert_eq!(category_of("nothing"), None);
    }
}
