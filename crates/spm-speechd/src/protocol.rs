use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, PoisonError};

use spm::SAMPLE_RATE;

pub const AUDIO_PIECE: usize = 5000;
const ESCAPE: u8 = 0x7d;
const INVERT: u8 = 0x20;

#[derive(Clone)]
pub struct Output(Arc<Mutex<Box<dyn Write + Send>>>);

impl std::fmt::Debug for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Output").finish_non_exhaustive()
    }
}

impl Output {
    pub fn new(writer: impl Write + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Box::new(writer))))
    }

    pub fn send(&self, bytes: &[u8]) -> io::Result<()> {
        let mut writer = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        writer.write_all(bytes)?;
        writer.flush()
    }

    pub fn line(&self, text: &str) -> io::Result<()> {
        let mut bytes = Vec::with_capacity(text.len() + 1);
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(b'\n');
        self.send(&bytes)
    }
}

pub fn audio_event(samples: &[i16], out: &mut Vec<u8>) {
    out.extend_from_slice(
        format!("705-bits=16\n705-num_channels=1\n705-sample_rate={SAMPLE_RATE}\n705-num_samples={}\n705-big_endian=0\n705-AUDIO\0", samples.len()).as_bytes(),
    );
    for byte in samples.iter().flat_map(|s| s.to_le_bytes()) {
        if byte == b'\n' || byte == ESCAPE {
            out.extend_from_slice(&[ESCAPE, byte ^ INVERT]);
        } else {
            out.push(byte);
        }
    }
    out.extend_from_slice(b"\n705 AUDIO\n");
}

#[must_use]
pub fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

#[must_use]
pub fn mark_event(name: &str) -> String {
    format!("700-{}\n700 INDEX MARK\n", one_line(name))
}

#[must_use]
pub fn icon_event(name: &str) -> String {
    format!("706-{}\n706 ICON\n", one_line(name))
}

pub fn read_line(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    if input.read_until(b'\n', &mut bytes)? == 0 {
        return Ok(None);
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

pub fn read_block(input: &mut impl BufRead) -> io::Result<Option<Vec<String>>> {
    let mut lines = Vec::new();
    loop {
        let Some(line) = read_line(input)? else { return Ok(None) };
        if line == "." {
            return Ok(Some(lines));
        }
        lines.push(line.strip_prefix('.').map_or(line.clone(), str::to_owned));
    }
}
