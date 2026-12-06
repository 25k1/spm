#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use spm::{ResourcePack, cp1251_to_utf8};
use spm_tools::{Failure, PACK_HELP, default_pack, finish, write_stdout};

#[derive(Debug, Parser)]
#[command(
    name = "spm-unpack",
    version,
    about = "Lists the sections of a resource pack, or writes them out as files.",
    after_help = "Strings are cp1251 and are printed as UTF-8; control and invisible characters are written as \\xNN.",
    disable_version_flag = true,
    disable_help_flag = true
)]
struct Options {
    #[arg(short, long, value_name = "FILE", help = PACK_HELP)]
    pack: Option<PathBuf>,
    #[arg(
        short,
        long,
        value_name = "DIR",
        conflicts_with = "section",
        help = "write every section into DIR as NAME.bin, its exact bytes; a list of strings also as NAME.txt, one item per line, for reading"
    )]
    output: Option<PathBuf>,
    #[arg(short, long, value_name = "NAME", help = "print one section: a list of strings as text, anything else as raw bytes")]
    section: Option<String>,
    #[arg(long, action = clap::ArgAction::Version, help = "print the version")]
    version: (),
    #[arg(short, long, action = clap::ArgAction::Help, help = "show this help")]
    help: (),
}

fn word(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at + 4)?;
    usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
}

fn strings(data: &[u8]) -> Option<Vec<&[u8]>> {
    let count = word(data, 0)?;
    if count == 0 || count > data.len() / 4 {
        return None;
    }
    let mut at = 4;
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        let length = word(data, at)?;
        at += 4;
        items.push(data.get(at..at.checked_add(length)?)?);
        at += length;
    }
    (at == data.len()).then_some(items)
}

fn readable(cp1251: &[u8]) -> String {
    let mut out = String::new();
    for &b in cp1251 {
        if b < 0x20 || matches!(b, 0x7f | 0x98 | 0xa0 | 0xad) {
            write!(out, "\\x{b:02x}").unwrap_or_default();
        } else {
            out.push_str(&cp1251_to_utf8(&[b]));
        }
    }
    out
}

fn lines(items: &[&[u8]]) -> String {
    items.iter().map(|item| readable(item) + "\n").collect()
}

fn write_file(path: &Path, data: &[u8]) -> Result<(), Failure> {
    std::fs::write(path, data).map_err(|_| Failure::Runtime(format!("cannot write {}", path.display())))
}

fn run(o: &Options) -> Result<(), Failure> {
    let pack = ResourcePack::load(&o.pack.clone().unwrap_or_else(default_pack)).map_err(Failure::runtime)?;
    if let Some(section) = &o.section {
        if !pack.contains(section) {
            return Err(Failure::Runtime(format!("no section {section}; run without --section to list them")));
        }
        let data = pack.bytes(section).map_err(Failure::runtime)?;
        return match strings(data) {
            Some(items) => write_stdout(lines(&items).as_bytes()),
            None => write_stdout(data),
        };
    }
    if let Some(folder) = &o.output {
        std::fs::create_dir_all(folder).map_err(|_| Failure::Runtime(format!("cannot create {}", folder.display())))?;
    }
    let (mut count, mut total) = (0, 0);
    for name in pack.names() {
        let data = pack.bytes(name).map_err(Failure::runtime)?;
        let items = strings(data);
        count += 1;
        total += data.len();
        if let Some(items) = &items {
            let unit = if items.len() == 1 { "string" } else { "strings" };
            spm_tools::out!("{name:<40} {:>9}  {} {unit}", data.len(), items.len());
        } else {
            spm_tools::out!("{name:<40} {:>9}", data.len());
        }
        let Some(folder) = &o.output else { continue };
        write_file(&folder.join(format!("{name}.bin")), data)?;
        if let Some(items) = items {
            write_file(&folder.join(format!("{name}.txt")), lines(&items).as_bytes())?;
        }
    }
    spm_tools::out!("{count} sections, {total} bytes");
    Ok(())
}

fn main() -> ExitCode {
    finish("spm-unpack", run(&Options::parse()))
}
