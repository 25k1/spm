use crate::pack_format::{FORMAT_VERSION, MAGIC, VOICE_RECORDS, crc32};

const ALIGNMENT: usize = 16;

fn aligned(n: usize) -> usize {
    n.next_multiple_of(ALIGNMENT)
}

fn put32(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
}

pub(crate) fn write(sections: &[(&str, &[u8])]) -> Vec<u8> {
    let header = MAGIC.len() + 8 + sections.iter().map(|(name, _)| 2 + name.len() + 12).sum::<usize>();
    let mut out = MAGIC.to_vec();
    put32(&mut out, FORMAT_VERSION as usize);
    put32(&mut out, sections.len());
    let mut offset = aligned(header);
    for (name, data) in sections {
        out.extend_from_slice(&u16::try_from(name.len()).unwrap_or(u16::MAX).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        put32(&mut out, offset);
        put32(&mut out, data.len());
        out.extend_from_slice(&crc32(data).to_le_bytes());
        offset = aligned(offset + data.len());
    }
    for (_, data) in sections {
        out.resize(aligned(out.len()), 0);
        out.extend_from_slice(data);
    }
    out
}

#[cfg_attr(all(test, not(feature = "embedded-pack")), expect(dead_code))]
pub(crate) fn needed(name: &str, builtin: bool, dictor: bool) -> bool {
    let family = name.split('.').next().unwrap_or_default();
    match family {
        "builtin" => builtin || (dictor && name == VOICE_RECORDS),
        "dictor" => dictor,
        _ => true,
    }
}
