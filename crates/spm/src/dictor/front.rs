use std::ops::Range;

use super::records::{RecordBuilder, RecordTables};
use super::text_front::{Piece, TextFront};
use super::units::{RECORD_SIZE, Record, UnitTables};
use crate::bytes::ByteReader;
use crate::error::DataError;
use crate::pack::ResourcePack;
use crate::synthesis::Preset;
use crate::synthesis::records::{VOICE_RECORDS, VoiceRecord};

#[derive(Debug, Clone)]
pub(crate) struct Resources {
    pub(super) preset: Preset,
    workspace: Box<[u8]>,
    pub(super) units: UnitTables,
    records: RecordTables,
}

const PRESET_VOICE: usize = 6;

fn preset(pack: &ResourcePack) -> Result<Preset, DataError> {
    let record = VoiceRecord::read_all(&mut ByteReader::new(pack.bytes(VOICE_RECORDS)?))?[PRESET_VOICE];
    Ok(Preset { speed: i32::from(record.speed), timbre: i32::from(record.timbre), melody: None })
}

impl Resources {
    pub(crate) fn new(pack: &ResourcePack) -> Result<Self, DataError> {
        Ok(Self { preset: preset(pack)?, workspace: pack.bytes("dictor.data")?.into(), units: UnitTables::load(pack)?, records: RecordTables::load(pack)? })
    }
}

#[derive(Debug, Clone)]
struct State {
    text: TextFront,
    records: RecordBuilder,
}

#[derive(Debug, Clone)]
pub(super) struct FrontEnd {
    state: State,
}

impl FrontEnd {
    pub(super) fn new(resources: &Resources) -> Self {
        Self { state: State { text: TextFront::new(&resources.workspace), records: RecordBuilder::new() } }
    }

    pub(super) fn run(&mut self, resources: &Resources, notation: &[u8], timbre: i32, speed: i32, phrase: &mut dyn FnMut(&[Record], Range<usize>)) -> bool {
        let mut draft = self.state.clone();
        let State { text, records } = &mut draft;
        let mut begin = 0;
        let read = text.read(notation, &mut |piece, end| {
            let range = begin..end.max(begin);
            begin = range.end;
            match piece {
                Piece::Phrase(bytes) => phrase(&records.build(&resources.records, bytes, timbre, speed)?, range),
                Piece::Fixed(data, count) => phrase(&data.as_chunks::<RECORD_SIZE>().0.iter().take(count).map(|r| Record::parse(r)).collect::<Vec<_>>(), range),
            }
            Ok(())
        });
        if read.is_err() {
            return false;
        }
        self.state = draft;
        true
    }
}
