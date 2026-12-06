mod buffers;
mod codes;
mod durations;
mod letters;
mod phrase;
mod pipeline;
mod prosody;
mod renderer;
pub(crate) mod resources;
mod speaker;
pub(crate) mod synthesizer;
mod text_input;
mod voices;

use crate::error::DataError;
use crate::pack::ResourcePack;

const FULL_PERCENT: i32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pace {
    speed: i32,
    pauses: i32,
}

impl Default for Pace {
    fn default() -> Self {
        Self { speed: 0, pauses: FULL_PERCENT }
    }
}

#[expect(clippy::cast_possible_truncation)]
const fn letter(c: char) -> u8 {
    match c {
        'ё' => 0xf1,
        'а'..='п' => 0xa0 + (c as u32 - 'а' as u32) as u8,
        'р'..='я' => 0xe0 + (c as u32 - 'р' as u32) as u8,
        _ => panic!("a lowercase Russian letter is expected"),
    }
}

fn low8(v: i32) -> u8 {
    v.to_le_bytes()[0]
}

fn low16(v: i32) -> u16 {
    let [a, b, _, _] = v.to_le_bytes();
    u16::from_le_bytes([a, b])
}

fn s16(v: i32) -> i32 {
    i32::from(low16(v).cast_signed())
}

fn s8(v: i32) -> i32 {
    i32::from(low8(v).cast_signed())
}

fn index(v: i32) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX)
}

fn first_string(pack: &ResourcePack, name: &str) -> Result<Vec<u8>, DataError> {
    pack.strings(name)?.first().map(|s| s.to_vec()).ok_or_else(|| DataError::new(format!("damaged section {name}")))
}

fn string_list(pack: &ResourcePack, name: &str) -> Result<Vec<Vec<u8>>, DataError> {
    Ok(pack.strings(name)?.into_iter().map(<[u8]>::to_vec).collect())
}

fn fixed<const N: usize>(pack: &ResourcePack, name: &str, message: &str) -> Result<[u8; N], DataError> {
    pack.bytes(name)?.try_into().map_err(|_| DataError::new(message))
}

fn position_in(set: &[u8], c: u8) -> i32 {
    set.iter().position(|&s| s == c).map_or(0, |p| i32::try_from(p).unwrap_or(i32::MAX) + 1)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::resources::Resources;
    use super::synthesizer::BuiltinSynthesizer;
    use super::{letter, low16, s8, s16};
    use crate::synthesis::{Preset, Synthesizer};
    use crate::testing::shared_pack;
    use crate::voice::Voice;

    #[test]
    fn the_built_in_voices_spell_russian_letters_in_lowercase_cp866() {
        assert_eq!(letter('а'), 0xa0);
        assert_eq!(letter('п'), 0xaf);
        assert_eq!(letter('р'), 0xe0);
        assert_eq!(letter('я'), 0xef);
        assert_eq!(letter('ё'), 0xf1);
        assert_eq!(letter('и'), 0xa8);
        assert_eq!(letter('т'), 0xe2);
    }

    #[test]
    fn each_voice_has_the_preset_of_the_original() {
        let synth = BuiltinSynthesizer::new(Arc::new(Resources::new(shared_pack()).unwrap()));
        let expected = [(5, 0, 2), (5, 0, 8), (5, 2, 1), (4, 3, 8), (5, 9, 3), (5, 3, 9), (5, 6, -1), (5, 0, -1), (5, 7, -1), (5, 6, -1)];
        let builtin = Voice::all().iter().filter(|info| info.voice != Voice::Dictor);
        assert_eq!(builtin.clone().count(), expected.len());
        for (info, (speed, timbre, melody)) in builtin.zip(expected) {
            let melody = (melody >= 0).then_some(melody);
            assert_eq!(synth.preset(info.voice), Preset { speed, timbre, melody }, "{}", info.id);
        }
    }

    #[test]
    fn narrowing_wraps_like_the_original_16_and_8_bit_registers() {
        assert_eq!(low16(-1), 0xffff);
        assert_eq!(low16(0x12345), 0x2345);
        assert_eq!(s16(0x8000), -0x8000);
        assert_eq!(s16(-0x8001), 0x7fff);
        assert_eq!(s8(0xff), -1);
        assert_eq!(s8(0x17f), 0x7f);
    }
}
