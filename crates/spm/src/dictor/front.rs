use std::ops::Range;

use super::records::{RecordBuilder, RecordTables};
use super::text_front::{Piece, TextFront};
use super::units::{RECORD_SIZE, Record, UnitTables};
use crate::error::DataError;
use crate::pack::ResourcePack;
use crate::synthesis::Preset;

#[derive(Debug, Clone)]
pub(crate) struct Resources {
    workspace: Box<[u8]>,
    pub(super) units: UnitTables,
    records: RecordTables,
}

// The original Max Reader supplies timbre 1 and uses Spmdi.dll's default speed.
pub(super) const PRESET: Preset = Preset { speed: 5, timbre: 1, melody: None };

impl Resources {
    pub(crate) fn new(pack: &ResourcePack) -> Result<Self, DataError> {
        Ok(Self { workspace: pack.bytes("dictor.data")?.into(), units: UnitTables::load(pack)?, records: RecordTables::load(pack)? })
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
