#[path = "src/pack_build.rs"]
mod pack_build;
#[path = "src/pack_format.rs"]
#[allow(dead_code)]
mod pack_format;

use std::path::PathBuf;

const PACK: &str = "../../data/speakingmouse.spmres";

fn main() {
    println!("cargo::rerun-if-changed={PACK}");
    println!("cargo::rerun-if-changed=src/pack_format.rs");
    println!("cargo::rerun-if-changed=src/pack_build.rs");
    if std::env::var_os("CARGO_FEATURE_EMBEDDED_PACK").is_none() {
        return;
    }
    let builtin = std::env::var_os("CARGO_FEATURE_BUILTIN").is_some();
    let dictor = std::env::var_os("CARGO_FEATURE_DICTOR").is_some();
    let data = std::fs::read(PACK).unwrap_or_else(|e| panic!("cannot read {PACK}: {e}"));
    let entries = pack_format::index(&data).unwrap_or_else(|e| panic!("{PACK}: {e}"));
    let sections: Vec<(&str, &[u8])> = entries
        .iter()
        .filter(|entry| pack_build::needed(&entry.name, builtin, dictor))
        .map(|entry| (entry.name.as_str(), &data[entry.range.clone()]))
        .collect();
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default()).join("embedded.spmres");
    std::fs::write(&out, pack_build::write(&sections)).unwrap_or_else(|e| panic!("cannot write {}: {e}", out.display()));
}
