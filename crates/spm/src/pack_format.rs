use std::ops::Range;

pub(crate) const MAGIC: &[u8; 8] = b"SPMRES\0\0";
pub(crate) const FORMAT_VERSION: u32 = 1;

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i: u32 = 0;
    while i < 256 {
        let mut c = i;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i as usize] = c;
        i += 1;
    }
    table
};

pub(crate) fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, &b| CRC_TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8))
}

pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) range: Range<usize>,
    pub(crate) crc: u32,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], &'static str> {
        let (head, rest) = self.0.split_at_checked(n).ok_or("unexpected end of data")?;
        self.0 = rest;
        Ok(head)
    }

    fn u16(&mut self) -> Result<u16, &'static str> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, &'static str> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

pub(crate) fn index(data: &[u8]) -> Result<Vec<Entry>, &'static str> {
    let mut r = Reader(data);
    if r.take(MAGIC.len()).ok() != Some(MAGIC.as_slice()) {
        return Err("not a Speaking Mouse resource file");
    }
    if r.u32()? != FORMAT_VERSION {
        return Err("unsupported resource file version");
    }
    (0..r.u32()?)
        .map(|_| {
            let length = r.u16()?;
            let name = String::from_utf8_lossy(r.take(usize::from(length))?).into_owned();
            let offset = r.u32()? as usize;
            let size = r.u32()? as usize;
            Ok(Entry { name, range: offset..offset.saturating_add(size), crc: r.u32()? })
        })
        .collect()
}

pub(crate) const VOICE_RECORDS: &str = "builtin.voices";
