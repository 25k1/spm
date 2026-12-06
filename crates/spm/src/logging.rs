use std::sync::OnceLock;

use log::{Level, LevelFilter, Log, Metadata, Record};

pub type LogSink = fn(Level, &str);

struct Forwarder(LogSink);

impl Log for Forwarder {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target().starts_with("spm") && metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            (self.0)(record.level(), &record.args().to_string());
        }
    }

    fn flush(&self) {}
}

pub fn forward_log(sink: LogSink, level: LevelFilter) {
    static FORWARDER: OnceLock<Forwarder> = OnceLock::new();
    drop(log::set_logger(FORWARDER.get_or_init(|| Forwarder(sink))));
    log::set_max_level(level);
}

#[must_use]
pub fn parse_log_level(name: &str) -> Option<LevelFilter> {
    match name.trim().to_ascii_lowercase().as_str() {
        "off" => Some(LevelFilter::Off),
        "error" => Some(LevelFilter::Error),
        "warning" => Some(LevelFilter::Warn),
        "info" => Some(LevelFilter::Info),
        "debug" => Some(LevelFilter::Debug),
        "trace" => Some(LevelFilter::Trace),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use log::LevelFilter;

    use super::parse_log_level;

    #[test]
    fn log_levels_are_named_in_any_case() {
        assert_eq!(parse_log_level("Warning"), Some(LevelFilter::Warn));
        assert_eq!(parse_log_level(" off "), Some(LevelFilter::Off));
        assert_eq!(parse_log_level("TRACE"), Some(LevelFilter::Trace));
        assert_eq!(parse_log_level("warn"), None);
    }
}
