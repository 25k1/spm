use crate::common::{cargo, report, root, run};
use crate::{android, jaws, sapi, speechd, wasm, windows};

pub(crate) fn print() -> Result<(), String> {
    run(cargo(&["build", "--release", "--package", "spm-capi", "--package", "spm-tools", "--package", "spm-speechd"]))?;
    let root = root();
    report("Linux x64 spmvoice", &root.join("target/release/libspmvoice.so"));
    report("Linux x64 sd_spm", &root.join(speechd::MODULE));
    for target in windows::TARGETS {
        report(&format!("{target} spmvoice"), &windows::library(target));
    }
    for tool in ["spm-say", "spm-unpack", "spm-bench"] {
        report(&format!("Linux x64 {tool}"), &root.join("target/release").join(tool));
    }
    for abi in android::ABIS {
        report(&format!("Android {abi} spmandroid"), &root.join(android::LIBRARIES).join(abi).join("libspmandroid.so"));
    }
    report("Android APK", &root.join(android::APK));
    jaws::JAWS.report();
    sapi::SAPI.report();
    wasm::build()
}
