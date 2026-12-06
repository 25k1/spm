pub(crate) mod front;
mod layout;
mod melody;
mod records;
pub(crate) mod synthesizer;
mod text_front;
mod transcriber;
mod units;
mod workspace;

fn low8(v: i32) -> u8 {
    v.to_le_bytes()[0]
}

fn s16(v: i32) -> i16 {
    let [a, b, _, _] = v.to_le_bytes();
    i16::from_le_bytes([a, b])
}

fn wrap16(v: i32) -> i32 {
    i32::from(s16(v))
}

fn index(v: i32) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::front::{FrontEnd, Resources};
    use super::synthesizer::to_dictor_notation;
    use spm_testing::{root, sha256_bytes_hex};

    use crate::synthesis::Preset;
    use crate::testing::shared_pack;
    use crate::text::cp1251::from_utf8;

    #[test]
    fn dictor_has_the_preset_of_the_original() {
        let resources = Resources::new(shared_pack()).unwrap();
        assert_eq!(resources.preset, Preset { speed: 5, timbre: 6, melody: None });
    }

    #[test]
    fn the_dictor_record_goldens_pass() {
        let resources = Resources::new(shared_pack()).unwrap();
        let mut front = FrontEnd::new(&resources);
        let phrases = std::fs::read_to_string(root().join("tests/corpus").join("dictor_phrases.txt")).unwrap();
        let path = root().join("tests/golden").join("dictor_records.tsv");
        let golden = std::fs::read_to_string(&path).unwrap();
        let mut recorded = golden.lines().take(1).map(str::to_owned).collect::<Vec<_>>();
        let mut failures = Vec::new();
        let mut rows = golden.lines().skip(1);
        for (i, line) in phrases.lines().enumerate() {
            let notation = to_dictor_notation(&from_utf8(line));
            let level = i32::try_from(i).unwrap();
            let (mut phrases, mut blob) = (0, Vec::new());
            let completed = front.run(&resources, &notation, level % 10, level / 10 % 10, &mut |records, _| {
                phrases += 1;
                blob.extend(u16::try_from(records.len()).unwrap().to_le_bytes());
                for r in records {
                    let mut name = r.name.clone();
                    name.resize(7, 0);
                    blob.extend(name);
                    for v in [r.duration, r.pitch_start, r.pitch_end] {
                        blob.extend(v.to_le_bytes());
                    }
                }
            });
            let row = format!("{i}\t{phrases}\t{}\t{}", u8::from(completed), sha256_bytes_hex(&blob));
            if rows.next() != Some(row.as_str()) {
                failures.push(format!("{i}: {line}"));
            }
            recorded.push(row);
        }
        if std::env::var_os("SPM_RECORD").is_some() {
            std::fs::write(&path, recorded.join("\n") + "\n").unwrap();
            return;
        }
        assert!(failures.is_empty(), "{} failed: {:?}", failures.len(), &failures[..failures.len().min(10)]);
    }
}
