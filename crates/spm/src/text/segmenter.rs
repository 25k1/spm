use super::cp1251::{strip, strip_left};

const SENTENCE_ENDS: &[u8] = b".!?;\n";

fn last_of(s: &[u8], chars: &[u8], at_most: usize) -> Option<usize> {
    let end = s.len().min(at_most + 1);
    s[..end].iter().rposition(|c| chars.contains(c))
}

pub(crate) fn split_chunks(text: &[u8], limit: usize) -> Vec<&[u8]> {
    let limit = limit.max(1);
    let mut out = Vec::new();
    let mut rest = strip(text);
    while rest.len() > limit {
        let mut cut = last_of(rest, SENTENCE_ENDS, limit - 1);
        if cut.is_none_or(|c| c < limit / 3) {
            cut = last_of(rest, b" ", limit - 1);
        }
        let cut = cut.filter(|&c| c > 0).unwrap_or(limit - 1);
        let end = rest.len().min(cut + 1);
        out.push(&rest[..end]);
        rest = strip_left(&rest[end..]);
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::split_chunks;

    #[test]
    fn split_chunks_keeps_chunks_within_the_limit_and_prefers_sentence_ends() {
        assert_eq!(split_chunks(b"One two. Three four five. Six", 12), [&b"One two."[..], b"Three four ", b"five. Six"]);
        assert!(split_chunks(&[b'x'; 100], 30).iter().all(|c| c.len() <= 30));
        assert_eq!(split_chunks(b"   ", 10), Vec::<&[u8]>::new());
    }
}
