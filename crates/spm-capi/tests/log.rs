#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;

use spmvoice::*;

fn c(text: &str) -> CString {
    CString::new(text).unwrap()
}

unsafe extern "C" fn hear_log(user: *mut c_void, level: c_int, message: *const c_char) {
    let log = unsafe { &mut *user.cast::<Vec<(c_int, String)>>() };
    log.push((level, unsafe { CStr::from_ptr(message) }.to_string_lossy().into_owned()));
}

#[test]
fn log_messages_are_forwarded_from_the_chosen_level() {
    let engine = spm_engine_new(c(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/speakingmouse.spmres")).as_ptr());
    assert!(!engine.is_null());
    let mut log: Vec<(c_int, String)> = Vec::new();
    let user = std::ptr::from_mut(&mut log).cast::<c_void>();
    assert_eq!(spm_set_log(Some(hear_log), user, 7), SPM_OUT_OF_RANGE);
    assert_eq!(spm_set_log(Some(hear_log), user, SPM_LOG_WARNING), SPM_OK);
    let settings = spm_settings_new();
    spm_settings_set(settings, c("voice").as_ptr(), 10);
    let utterance = spm_utterance_new();
    spm_utterance_set(utterance, c("trim").as_ptr(), 0);
    assert_eq!(spm_engine_speak(engine, utterance, settings, None, None, null_mut()), SPM_ERROR);
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].0, SPM_LOG_WARNING);
    assert!(log[0].1.contains("trim"), "{}", log[0].1);
    assert_eq!(spm_set_log(Some(hear_log), user, SPM_LOG_DEBUG), SPM_OK);
    assert_eq!(spm_engine_speak_text(engine, c("Раз.").as_ptr(), settings, None, null_mut()), SPM_OK);
    assert!(log.len() > 1);
    assert!(log[1..].iter().all(|(level, _)| *level == SPM_LOG_DEBUG));
    let count = log.len();
    assert_eq!(spm_set_log(None, null_mut(), SPM_LOG_DEBUG), SPM_OK);
    assert_eq!(spm_engine_speak(engine, utterance, settings, None, None, null_mut()), SPM_ERROR);
    assert_eq!(log.len(), count);
    spm_utterance_free(utterance);
    spm_settings_free(settings);
    spm_engine_free(engine);
}
