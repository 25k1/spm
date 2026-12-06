use crate::common::{cargo, run};
use crate::{header, python, wasm};

pub(crate) fn check() -> Result<(), String> {
    run(cargo(&["fmt", "--all", "--check"]))?;
    header::check()?;
    run(cargo(&["clippy", "--workspace", "--all-targets", "--all-features", "--", "-D", "warnings"]))?;
    run(cargo(&["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]))?;
    run(cargo(&["clippy", "--package", "spm", "--all-targets", "--no-default-features", "--features", "dictor,embedded-pack", "--", "-D", "warnings"]))?;
    run(cargo(&["clippy", "--package", "spm-wasm", "--target", wasm::TARGET, "--", "-D", "warnings"]))?;
    run(cargo(&["test", "--workspace", "--all-features"]))?;
    run(cargo(&["test", "--workspace"]))?;
    run(cargo(&["test", "--package", "spm", "--no-default-features", "--features", "dictor,embedded-pack"]))?;
    python::test()?;
    wasm::test()
}
