mod common;

use std::cell::RefCell;

use log::{Level, LevelFilter, Log, Metadata, Record};
use spm::Settings;

thread_local! {
    static CAPTURED: RefCell<Option<Vec<(Level, String)>>> = const { RefCell::new(None) };
}

struct Capture;

impl Log for Capture {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &Record<'_>) {
        CAPTURED.with_borrow_mut(|c| {
            if let Some(c) = c {
                c.push((record.level(), record.args().to_string()));
            }
        });
    }

    fn flush(&self) {}
}

static LOGGER: Capture = Capture;

fn captured(f: impl FnOnce()) -> Vec<(Level, String)> {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(LevelFilter::Debug);
    CAPTURED.with_borrow_mut(|c| *c = Some(Vec::new()));
    f();
    CAPTURED.with_borrow_mut(Option::take).unwrap_or_default()
}

#[test]
fn the_engine_logs_through_the_log_facade() {
    let mut engine = common::engine();
    let messages = captured(|| {
        engine.speak_text("Раз.", &Settings::default(), &mut |_: &[i16]| true).unwrap();
    });
    assert_eq!(messages.first(), Some(&(Level::Debug, "utterance of 1 items".to_owned())));
    let bad = Settings { volume: 101, ..Settings::default() };
    let messages = captured(|| {
        assert!(engine.speak_text("Раз.", &bad, &mut |_: &[i16]| true).is_err());
    });
    assert_eq!(messages, [(Level::Warn, "utterance rejected: setting volume is 101, outside 0..100".to_owned())]);
    if spm::Voice::Dictor.is_built() {
        let dictor = Settings { voice: spm::Voice::Dictor, ..Settings::default() };
        let messages = captured(|| {
            engine.speak_text("лиА", &dictor, &mut |_: &[i16]| true).unwrap();
        });
        assert!(messages.contains(&(Level::Warn, "Диктор could not read a chunk of 3 characters and skipped it".to_owned())), "{messages:?}");
    }
}
