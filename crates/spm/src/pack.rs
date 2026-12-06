use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use crate::bytes::ByteReader;
use crate::error::DataError;
use crate::pack_format;

#[cfg(feature = "embedded-pack")]
static EMBEDDED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/embedded.spmres"));

#[derive(Debug, Clone)]
pub struct ResourcePack {
    data: Cow<'static, [u8]>,
    entries: BTreeMap<String, Range<usize>>,
}

impl ResourcePack {
    pub fn load(path: &Path) -> Result<Self, DataError> {
        let data = std::fs::read(path).map_err(|_| DataError(format!("cannot open {}", path.display())))?;
        Self::parse(data)
    }

    #[cfg(feature = "embedded-pack")]
    pub fn embedded() -> Result<Self, DataError> {
        Self::parse(EMBEDDED)
    }

    pub fn parse(data: impl Into<Cow<'static, [u8]>>) -> Result<Self, DataError> {
        let data = data.into();
        let entries = Self::entries(&data)?;
        Ok(Self { data, entries })
    }

    fn entries(data: &[u8]) -> Result<BTreeMap<String, Range<usize>>, DataError> {
        let mut entries = BTreeMap::new();
        for entry in pack_format::index(data).map_err(DataError::new)? {
            match data.get(entry.range.clone()) {
                Some(section) if pack_format::crc32(section) == entry.crc => {
                    entries.entry(entry.name).or_insert(entry.range);
                }
                _ => return Err(DataError(format!("damaged section {}", entry.name))),
            }
        }
        Ok(entries)
    }

    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn bytes(&self, name: &str) -> Result<&[u8], DataError> {
        let range = self.entries.get(name).ok_or_else(|| DataError(format!("missing section {name}")))?;
        Ok(&self.data[range.clone()])
    }

    pub fn strings(&self, name: &str) -> Result<Vec<&[u8]>, DataError> {
        let mut r = ByteReader::new(self.bytes(name)?);
        let count = r.len()?;
        let mut items = Vec::with_capacity(count.min(r.remaining() / 4));
        for _ in 0..count {
            let length = r.len()?;
            items.push(r.take(length)?);
        }
        Ok(items)
    }
}

#[cfg(test)]
pub(crate) mod writer {
    use std::collections::BTreeMap;

    #[derive(Debug, Default)]
    pub(crate) struct PackWriter {
        sections: BTreeMap<String, Vec<u8>>,
    }

    impl PackWriter {
        pub(crate) fn add(&mut self, name: &str, data: Vec<u8>) {
            self.sections.insert(name.to_owned(), data);
        }

        pub(crate) fn add_strings(&mut self, name: &str, items: &[&str]) {
            let mut out = Vec::new();
            out.extend_from_slice(&u32::try_from(items.len()).unwrap().to_le_bytes());
            for s in items {
                out.extend_from_slice(&u32::try_from(s.len()).unwrap().to_le_bytes());
                out.extend_from_slice(s.as_bytes());
            }
            self.add(name, out);
        }

        pub(crate) fn serialize(&self) -> Vec<u8> {
            let sections: Vec<(&str, &[u8])> = self.sections.iter().map(|(name, data)| (name.as_str(), data.as_slice())).collect();
            crate::pack_build::write(&sections)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ResourcePack;
    use super::writer::PackWriter;
    use crate::testing::shared_pack;

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crate::pack_format::crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn a_pack_round_trips_through_serialize_and_parse() {
        let mut writer = PackWriter::default();
        writer.add("one", vec![1, 2, 3]);
        writer.add_strings("words", &["alpha", "", "gamma"]);
        let pack = ResourcePack::parse(writer.serialize()).unwrap();
        assert!(pack.contains("one"));
        assert!(!pack.contains("two"));
        assert_eq!(pack.names().collect::<Vec<_>>(), ["one", "words"]);
        assert_eq!(pack.bytes("one").unwrap(), [1, 2, 3]);
        assert_eq!(pack.strings("words").unwrap(), [&b"alpha"[..], b"", b"gamma"]);
        assert_eq!(pack.bytes("missing").unwrap_err().to_string(), "missing section missing");
    }

    #[test]
    fn a_damaged_pack_is_rejected() {
        let mut writer = PackWriter::default();
        writer.add("one", vec![7; 64]);
        let mut data = writer.serialize();
        *data.last_mut().unwrap() ^= 0xff;
        assert_eq!(ResourcePack::parse(data).unwrap_err().to_string(), "damaged section one");
        assert_eq!(ResourcePack::parse(vec![1, 2, 3]).unwrap_err().to_string(), "not a Speaking Mouse resource file");
        let mut wrong_version = b"SPMRES\0\0".to_vec();
        wrong_version.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(ResourcePack::parse(wrong_version).unwrap_err().to_string(), "unsupported resource file version");
    }

    #[test]
    fn a_truncated_section_table_is_rejected() {
        let mut writer = PackWriter::default();
        writer.add("one", vec![1]);
        let data = writer.serialize();
        assert!(ResourcePack::parse(data[..20].to_vec()).is_err());
    }

    #[test]
    fn a_string_count_larger_than_the_section_is_an_error() {
        let mut writer = PackWriter::default();
        writer.add("list", vec![0xff, 0xff, 0xff, 0xff]);
        let pack = ResourcePack::parse(writer.serialize()).unwrap();
        assert!(pack.strings("list").is_err());
    }

    #[test]
    fn a_missing_file_names_its_path() {
        let error = ResourcePack::load(std::path::Path::new("no/such.spmres")).unwrap_err();
        assert_eq!(error.to_string(), "cannot open no/such.spmres");
    }

    #[test]
    fn the_shipped_pack_loads() {
        let pack = shared_pack();
        assert_eq!(pack.names().count(), 113);
        assert_eq!(pack.strings("builtin.phrase.prepositions").unwrap().len(), 50);
        assert_eq!(pack.strings("dictor.records.vowels").unwrap(), [b"\xe0\xf3\xe8\xfb\xfd\xee\xfa\xfc"]);
    }

    #[cfg(feature = "embedded-pack")]
    #[test]
    fn the_embedded_pack_is_the_shipped_pack() {
        let embedded = ResourcePack::embedded().unwrap();
        let shipped = shared_pack();
        let wanted = shipped.names().filter(|name| crate::pack_build::needed(name, cfg!(feature = "builtin"), cfg!(feature = "dictor")));
        assert!(embedded.names().eq(wanted));
        for name in embedded.names() {
            assert_eq!(embedded.bytes(name).unwrap(), shipped.bytes(name).unwrap(), "{name}");
        }
    }
}
