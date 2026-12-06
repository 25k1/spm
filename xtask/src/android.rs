use std::process::Command;

use crate::common::{cargo, report, root, run};

pub(crate) const ABIS: [&str; 3] = ["arm64-v8a", "armeabi-v7a", "x86_64"];
pub(crate) const LIBRARIES: &str = "target/android/jniLibs";
pub(crate) const APK: &str = "android/app/build/outputs/apk/release/app-release.apk";
const API: &str = "26";

fn gradle(tasks: &[&str]) -> Command {
    let project = root().join("android");
    let mut command = Command::new(project.join(if cfg!(windows) { "gradlew.bat" } else { "gradlew" }));
    command.arg("--console=plain").args(tasks).current_dir(project).env_remove("LD_LIBRARY_PATH");
    command
}

fn libraries() -> Result<(), String> {
    run(cargo(&["build", "--release", "--package", "spm-android"]))?;
    let mut args = vec!["ndk"];
    for abi in ABIS {
        args.extend(["-t", abi]);
    }
    args.extend(["-P", API, "-o", LIBRARIES, "build", "--release", "--package", "spm-android"]);
    run(cargo(&args))
}

pub(crate) fn build() -> Result<(), String> {
    libraries()?;
    run(gradle(&["lintRelease", "testDebugUnitTest", "assembleRelease"]))?;
    report("Android APK", &root().join(APK));
    Ok(())
}

pub(crate) fn test() -> Result<(), String> {
    libraries()?;
    run(gradle(&["connectedDebugAndroidTest"]))
}
