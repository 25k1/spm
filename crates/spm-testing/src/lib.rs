#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::path::PathBuf;

use sha2::{Digest, Sha256};

#[must_use]
pub fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[must_use]
pub fn pack_path() -> PathBuf {
    root().join("data/speakingmouse.spmres")
}

fn json_line(s: &str) -> String {
    let inner = &s[1..s.len() - 1];
    let mut out = String::new();
    let mut chars = inner.chars();
    let hex = |chars: &mut std::str::Chars<'_>| u32::from_str_radix(&chars.by_ref().take(4).collect::<String>(), 16).unwrap_or(0xfffd);
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let mut code = hex(&mut chars);
                if (0xd800..0xdc00).contains(&code) && chars.as_str().starts_with("\\u") {
                    chars.nth(1);
                    code = 0x10000 + ((code - 0xd800) << 10) + (hex(&mut chars) - 0xdc00);
                }
                out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
            }
            Some(e) => out.push(e),
            None => {}
        }
    }
    out
}

#[must_use]
pub fn corpus(name: &str) -> Vec<String> {
    let path = root().join("tests/corpus").join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines().map(|l| json_line(l.strip_suffix('\r').unwrap_or(l))).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenRow {
    pub corpus: String,
    pub line: usize,
    pub voice: String,
    pub params: String,
    pub cancel_after: String,
    pub engine: String,
    pub check: String,
    pub samples: String,
    pub sha256: String,
}

impl GoldenRow {
    fn parse(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split('\t').collect();
        let [corpus, row, voice, params, cancel_after, engine, check, samples, sha256] = fields[..] else { return None };
        Some(Self {
            corpus: corpus.to_owned(),
            line: row.parse().ok()?,
            voice: voice.to_owned(),
            params: params.to_owned(),
            cancel_after: cancel_after.to_owned(),
            engine: engine.to_owned(),
            check: check.to_owned(),
            samples: samples.to_owned(),
            sha256: sha256.to_owned(),
        })
    }

    #[must_use]
    pub fn text(&self) -> String {
        corpus(&self.corpus).swap_remove(self.line)
    }

    #[must_use]
    pub fn line(&self) -> String {
        self.with_audio(&self.samples, &self.sha256)
    }

    #[must_use]
    pub fn with_audio(&self, samples: impl std::fmt::Display, sha256: &str) -> String {
        format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{samples}\t{sha256}", self.corpus, self.line, self.voice, self.params, self.cancel_after, self.engine, self.check)
    }
}

#[must_use]
pub fn audio_goldens_path() -> PathBuf {
    root().join("tests/golden/audio.tsv")
}

fn audio_table() -> String {
    let path = audio_goldens_path();
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[must_use]
pub fn audio_goldens() -> (String, Vec<GoldenRow>) {
    let table = audio_table();
    let mut lines = table.lines();
    let header = lines.next().unwrap_or_default().to_owned();
    (header, lines.filter_map(GoldenRow::parse).collect())
}

#[must_use]
pub fn first_golden() -> GoldenRow {
    audio_goldens().1.swap_remove(0)
}

#[must_use]
pub fn sha256_bytes_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[must_use]
pub fn sha256_hex(samples: &[i16]) -> String {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    sha256_bytes_hex(&bytes)
}

#[must_use]
pub fn built_library(package: &str, file: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let profile = exe
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "debug" || n == "release"))
        .unwrap_or_else(|| panic!("{} is not in a build profile", exe.display()));
    let mut candidates = vec![profile.join(file)];
    if let Ok(builds) = std::fs::read_dir(profile.join("build").join(package)) {
        candidates.extend(builds.flatten().map(|b| b.path().join("out").join(file)));
    }
    candidates
        .into_iter()
        .filter_map(|c| Some((std::fs::metadata(&c).ok()?.modified().ok()?, c)))
        .max()
        .map_or_else(|| panic!("{file} is not built"), |(_, c)| c)
}
