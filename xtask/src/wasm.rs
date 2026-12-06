use std::fs;

use crate::common::{PACK, cargo, copy, report, root, run, tool};

pub(crate) const TARGET: &str = "wasm32-unknown-unknown";
const SITE_FILES: [&str; 5] = ["index.html", "app.js", "worker.js", "player.js", "style.css"];
const TESTS: [&str; 2] = ["web/tests/spm.test.mjs", "web/tests/goldens.test.mjs"];

pub(crate) fn build() -> Result<(), String> {
    run(cargo(&["build", "--package", "spm-wasm", "--target", TARGET, "--profile", "wasm"]))?;
    let root = root();
    let pkg = root.join("target/wasm/pkg");
    let _ = fs::remove_dir_all(&pkg);
    let mut bindgen = tool("WASM_BINDGEN", "wasm-bindgen");
    bindgen.args(["--target", "web", "--weak-refs", "--out-dir"]).arg(&pkg).arg(root.join("target").join(TARGET).join("wasm/spm_wasm.wasm"));
    run(bindgen)?;
    let module = pkg.join("spm_wasm_bg.wasm");
    let mut optimizer = tool("WASM_OPT", "wasm-opt");
    optimizer.args(["-O3", "--strip-debug", "--strip-producers", "--strip-target-features"]).arg(&module).arg("-o").arg(&module);
    run(optimizer)?;
    let site = root.join("target/wasm/site");
    let _ = fs::remove_dir_all(&site);
    for file in SITE_FILES {
        copy(&root.join("web").join(file), &site.join(file))?;
    }
    for file in ["spm_wasm.js", "spm_wasm_bg.wasm"] {
        copy(&pkg.join(file), &site.join(file))?;
    }
    copy(&root.join(PACK), &site.join("speakingmouse.spmres"))?;
    report("wasm module", &module);
    Ok(())
}

pub(crate) fn test() -> Result<(), String> {
    build()?;
    let mut node = tool("NODE", "node");
    node.arg("--test").args(TESTS);
    run(node)
}
