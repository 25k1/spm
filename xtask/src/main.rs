#![forbid(unsafe_code)]

mod addon;
mod android;
mod ci;
mod common;
mod driver;
mod header;
mod installer;
mod jaws;
mod python;
mod sapi;
mod size;
mod speechd;
mod wasm;
mod windows;

use std::env;
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask [--dictor] <ci | header | python | wheel | wasm | wasm-test | android | android-test | speechd | jaws | jaws-test | jaws-installer | jaws-install | jaws-uninstall | sapi | sapi-test | sapi-installer | sapi-install | sapi-uninstall | windows | windows-test | addon | size>";

fn main() -> ExitCode {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if let Some(at) = args.iter().position(|a| a == "--dictor") {
        args.remove(at);
        common::build_dictor();
    }
    let result = match args.first().map(String::as_str) {
        Some("ci") => ci::check(),
        Some("header") => header::write(),
        Some("python") => python::test(),
        Some("wheel") => python::wheel(),
        Some("wasm") => wasm::build(),
        Some("wasm-test") => wasm::test(),
        Some("android") => android::build(),
        Some("android-test") => android::test(),
        Some("speechd") => speechd::test(),
        Some("jaws") => jaws::JAWS.build(),
        Some("jaws-test") => jaws::JAWS.test(),
        Some("jaws-installer") => jaws::installer(),
        Some("jaws-install") => jaws::JAWS.install(false),
        Some("jaws-uninstall") => jaws::JAWS.install(true),
        Some("sapi") => sapi::SAPI.build(),
        Some("sapi-test") => sapi::SAPI.test(),
        Some("sapi-installer") => sapi::installer(),
        Some("sapi-install") => sapi::SAPI.install(false),
        Some("sapi-uninstall") => sapi::SAPI.install(true),
        Some("windows") => windows::build(),
        Some("windows-test") => windows::test(),
        Some("addon") => addon::build(),
        Some("size") => size::print(),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
