use super::codes::CodeTables;
use super::durations::DurationTables;
use super::letters::LetterTables;
use super::phrase::PhraseTables;
use super::prosody::ProsodyTables;
use super::renderer::RenderTables;
use super::text_input::TextTables;
use super::voices::VoiceTables;
use crate::error::DataError;
use crate::pack::ResourcePack;

#[derive(Debug, Clone)]
pub(crate) struct Resources {
    pub(super) voices: VoiceTables,
    pub(super) text: TextTables,
    pub(super) letters: LetterTables,
    pub(super) phrases: PhraseTables,
    pub(super) codes: CodeTables,
    pub(super) prosody: ProsodyTables,
    pub(super) durations: DurationTables,
    pub(super) render: RenderTables,
}

impl Resources {
    pub(crate) fn new(pack: &ResourcePack) -> Result<Self, DataError> {
        Ok(Self {
            voices: VoiceTables::load(pack)?,
            text: TextTables::load(pack)?,
            letters: LetterTables::load(pack)?,
            phrases: PhraseTables::load(pack)?,
            codes: CodeTables::load(pack)?,
            prosody: ProsodyTables::load(pack)?,
            durations: DurationTables::load(pack)?,
            render: RenderTables::load(pack)?,
        })
    }
}
