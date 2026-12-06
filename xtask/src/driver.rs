use std::path::PathBuf;
use std::process::Command;

use crate::common::{copy, report, root, run, windows_cargo};
use crate::windows;

pub(crate) struct Driver {
    pub(crate) name: &'static str,
    pub(crate) package: &'static str,
    pub(crate) library: &'static str,
    pub(crate) folder: &'static str,
    pub(crate) file: &'static str,
    pub(crate) targets: &'static [(&'static str, &'static str)],
    pub(crate) tested: usize,
    pub(crate) script: &'static str,
}

impl Driver {
    pub(crate) fn path(&self, architecture: &str) -> PathBuf {
        root().join(self.folder).join(architecture).join(self.file)
    }

    pub(crate) fn report(&self) {
        for (_, architecture) in self.targets {
            report(&format!("{} {architecture} {}", self.name, self.file), &self.path(architecture));
        }
    }

    pub(crate) fn build(&self) -> Result<(), String> {
        for (target, architecture) in self.targets {
            run(windows_cargo(&["build", "--release", "--package", self.package, "--target", target, "--target-dir", windows::TARGET_DIR]))?;
            copy(&root().join(windows::TARGET_DIR).join(target).join("release").join(self.library), &self.path(architecture))?;
        }
        self.report();
        Ok(())
    }

    pub(crate) fn test(&self) -> Result<(), String> {
        let (tested, linted) = self.targets.split_at(self.tested);
        for (target, _) in tested {
            run(windows_cargo(&["test", "--package", self.package, "--target", target, "--target-dir", windows::TARGET_DIR]))?;
        }
        for (target, _) in linted {
            let lint = ["clippy", "--package", self.package, "--all-targets", "--target", target, "--target-dir", windows::TARGET_DIR];
            run(windows_cargo(&[&lint[..], &["--", "-D", "warnings"]].concat()))?;
        }
        self.build()
    }

    pub(crate) fn install(&self, uninstall: bool) -> Result<(), String> {
        if !uninstall {
            self.build()?;
        }
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", self.script]).current_dir(root());
        if uninstall {
            command.arg("-Uninstall");
        }
        run(command)
    }
}
