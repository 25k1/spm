use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::common::{PACK, at, report, root};
use crate::windows;

const DRIVER: &str = "synthDrivers/speakingMouse";

fn files(source: &Path, prefix: &str, found: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let mut entries = fs::read_dir(source).map_err(at(source))?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name == "__pycache__" || name == "manifest.ini.in" || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pyc")) {
            continue;
        }
        let inside = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if path.is_dir() {
            files(&path, &inside, found)?;
        } else {
            found.push((inside, path));
        }
    }
    Ok(())
}

pub(crate) fn build() -> Result<(), String> {
    windows::build()?;
    let root = root();
    let version = env!("CARGO_PKG_VERSION");
    let manifest = fs::read_to_string(root.join("addon/manifest.ini.in")).map_err(|e| format!("manifest.ini.in: {e}"))?.replace("@VERSION@", version);
    let mut found = Vec::new();
    files(&root.join("addon"), "", &mut found)?;
    found.push((format!("{DRIVER}/_capi.py"), root.join("python/spm_ctypes/binding.py")));
    found.push((format!("{DRIVER}/x64/spmvoice.dll"), windows::library(windows::TARGETS[0])));
    found.push((format!("{DRIVER}/x86/spmvoice.dll"), windows::library(windows::TARGETS[1])));
    found.push((format!("{DRIVER}/speakingmouse.spmres"), root.join(PACK)));
    let path = root.join(format!("target/speakingMouse-v{version}.nvda-addon"));
    let file = fs::File::create(&path).map_err(at(&path))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("manifest.ini", options).map_err(|e| e.to_string())?;
    zip.write_all(manifest.as_bytes()).map_err(|e| e.to_string())?;
    for (name, source) in &found {
        let data = fs::read(source).map_err(at(source))?;
        zip.start_file(name.as_str(), options).map_err(|e| e.to_string())?;
        zip.write_all(&data).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    report("NVDA add-on", &path);
    Ok(())
}
