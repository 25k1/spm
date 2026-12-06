pub(crate) mod cp1251;
pub(crate) mod dictionary;
pub(crate) mod latin;
#[cfg(feature = "dictor")]
pub(crate) mod numbers;
pub(crate) mod reading;
pub(crate) mod regex;
pub(crate) mod segmenter;
pub(crate) mod spelling;
pub(crate) mod symbols;
pub(crate) mod unicode;
pub(crate) mod words;

#[must_use]
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(utf16) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = utf16.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(utf16) = bytes.strip_prefix(&[0xfe, 0xff]) {
        let units: Vec<u16> = utf16.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::decode_text;

    #[test]
    fn text_is_decoded_by_its_byte_order_mark() {
        let little: Vec<u8> = [0xff, 0xfe].into_iter().chain("кот=пёс".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let big: Vec<u8> = [0xfe, 0xff].into_iter().chain("кот=пёс".encode_utf16().flat_map(u16::to_be_bytes)).collect();
        let marked: Vec<u8> = [0xef, 0xbb, 0xbf].into_iter().chain("кот=пёс".bytes()).collect();
        for bytes in [little, big, marked, "кот=пёс".as_bytes().to_vec()] {
            assert_eq!(decode_text(&bytes), "кот=пёс");
        }
    }
}
