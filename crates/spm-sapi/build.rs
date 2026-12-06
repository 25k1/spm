fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        println!("cargo:rustc-cdylib-link-arg=/IGNORE:4104");
    }
}
