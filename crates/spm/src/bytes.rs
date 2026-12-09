use crate::error::DataError;

fn end_of_data() -> DataError {
    DataError::new("unexpected end of data")
}

#[derive(Debug, Clone)]
pub(crate) struct ByteReader<'a> {
    data: &'a [u8],
}

impl<'a> ByteReader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], DataError> {
        let (head, rest) = self.data.split_at_checked(n).ok_or_else(end_of_data)?;
        self.data = rest;
        Ok(head)
    }

    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], DataError> {
        let (head, rest) = self.data.split_first_chunk::<N>().ok_or_else(end_of_data)?;
        self.data = rest;
        Ok(*head)
    }

    #[cfg(feature = "builtin")]
    pub(crate) fn u8(&mut self) -> Result<u8, DataError> {
        self.array().map(|[b]: [u8; 1]| b)
    }

    #[cfg_attr(not(any(test, feature = "builtin")), expect(dead_code))]
    pub(crate) fn u16(&mut self) -> Result<u16, DataError> {
        self.array().map(u16::from_le_bytes)
    }

    pub(crate) fn u32(&mut self) -> Result<u32, DataError> {
        self.array().map(u32::from_le_bytes)
    }

    pub(crate) fn remaining(&self) -> usize {
        self.data.len()
    }

    pub(crate) fn len(&mut self) -> Result<usize, DataError> {
        self.u32().map(|v| v as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::ByteReader;

    #[test]
    fn reads_little_endian_values_in_order() {
        let mut r = ByteReader::new(&[0x34, 0x12, 0x78, 0x56, 0x34, 0x12, 9]);
        assert_eq!(r.u16(), Ok(0x1234));
        assert_eq!(r.u32(), Ok(0x1234_5678));
        assert_eq!(r.take(1), Ok(&[9][..]));
        assert!(r.take(1).is_err());
    }

    #[test]
    fn a_short_read_is_an_error() {
        let mut r = ByteReader::new(&[1, 2, 3]);
        assert!(r.u32().is_err());
        assert!(r.take(4).is_err());
        assert_eq!(r.take(3), Ok(&[1, 2, 3][..]));
    }
}
