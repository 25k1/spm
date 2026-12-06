use std::process::Command;

use crate::common::{cargo, report, root, run};
use crate::python::unittest;

pub(crate) const MODULE: &str = "target/release/sd_spm";

pub(crate) fn test() -> Result<(), String> {
    run(cargo(&["build", "--release", "--package", "spm-speechd"]))?;
    let module = root().join(MODULE);
    report("Speech Dispatcher module", &module);
    let mut command = Command::new("python3");
    command.arg("-I").arg("python/tests/test_speechd.py").env("SPM_SD_MODULE", &module).current_dir(root());
    unittest(command, "test_speechd")
}
