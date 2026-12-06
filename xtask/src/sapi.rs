use crate::driver::Driver;
use crate::installer::Installer;

pub(crate) const SAPI: Driver = Driver {
    name: "SAPI 5",
    package: "spm-sapi",
    library: "spmsapi.dll",
    folder: "target/sapi",
    file: "spmsapi.dll",
    targets: &[("x86_64-pc-windows-msvc", "x64"), ("i686-pc-windows-msvc", "x86"), ("aarch64-pc-windows-msvc", "arm64")],
    tested: 2,
    script: "sapi/install-dev.ps1",
};
const INSTALLER: Installer =
    Installer { driver: &SAPI, script: "sapi/spm-sapi.iss", test: "sapi/test-installer.ps1", guide: "sapi/USER_GUIDE.md", setup: "sapi" };

pub(crate) fn installer() -> Result<(), String> {
    INSTALLER.build(&INSTALLER.stage()?)
}
