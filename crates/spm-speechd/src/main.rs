#![forbid(unsafe_code)]

use std::io::BufReader;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    spm_speechd::logger::init();
    let config = std::env::args_os().nth(1).map(PathBuf::from);
    match spm_speechd::module::serve(BufReader::new(std::io::stdin()), std::io::stdout(), config.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            log::error!("{message}");
            ExitCode::FAILURE
        }
    }
}
