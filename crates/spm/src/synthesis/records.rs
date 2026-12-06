use crate::bytes::ByteReader;
use crate::error::DataError;

pub(crate) use crate::pack_format::VOICE_RECORDS;
pub(crate) const BUILTIN_VOICES: usize = 10;

#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(not(feature = "builtin"), expect(dead_code))]
pub(crate) struct VoiceRecord {
    pub(crate) persona: u8,
    pub(crate) timbre: u8,
    pub(crate) speed: u8,
    pub(crate) melody: u8,
    pub(crate) ratio_numerator: u8,
    pub(crate) ratio_denominator: u8,
}

impl VoiceRecord {
    pub(crate) fn read_all(r: &mut ByteReader<'_>) -> Result<[Self; BUILTIN_VOICES], DataError> {
        let mut records = [Self::default(); BUILTIN_VOICES];
        for v in &mut records {
            *v = Self { persona: r.u8()?, timbre: r.u8()?, speed: r.u8()?, melody: r.u8()?, ratio_numerator: r.u8()?, ratio_denominator: r.u8()? };
        }
        Ok(records)
    }
}
