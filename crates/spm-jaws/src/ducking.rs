#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{ACC_UTILITY_STATE_FLAGS, ANRUS_PRIORITY_AUDIO_ACTIVE, ANRUS_PRIORITY_AUDIO_ACTIVE_NODUCK, AccSetRunningUtilityState};

#[derive(Debug, Default)]
struct State {
    window: usize,
    enabled: bool,
    playing: bool,
    ducked: bool,
    failures: u32,
}

#[derive(Debug, Default)]
pub(crate) struct Ducking(Mutex<State>);

impl State {
    fn apply(&mut self) {
        let duck = self.enabled && self.playing;
        if duck == self.ducked || self.window == 0 {
            return;
        }
        let mask = ANRUS_PRIORITY_AUDIO_ACTIVE.0 | ANRUS_PRIORITY_AUDIO_ACTIVE_NODUCK.0;
        let value = if duck { ANRUS_PRIORITY_AUDIO_ACTIVE } else { ACC_UTILITY_STATE_FLAGS(0) };
        match unsafe { AccSetRunningUtilityState(HWND(self.window as *mut c_void), mask, value) } {
            Ok(()) => {
                self.ducked = duck;
                log::debug!("{}", if duck { "ducking other audio" } else { "other audio released" });
            }
            Err(e) => {
                self.failures += 1;
                if self.failures == 1 {
                    log::info!("audio ducking is unavailable: {e}");
                }
            }
        }
    }
}

impl Ducking {
    fn with(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut state);
        state.apply();
    }

    pub(crate) fn window(&self, window: usize) {
        self.with(|state| {
            if state.window != window {
                let playing = std::mem::replace(&mut state.playing, false);
                state.apply();
                state.window = window;
                state.playing = playing;
            }
        });
    }

    pub(crate) fn enable(&self, enabled: bool) {
        log::info!("audio ducking {}", if enabled { "on" } else { "off" });
        self.with(|state| state.enabled = enabled);
    }

    pub(crate) fn playing(&self, playing: bool) {
        self.with(|state| state.playing = playing);
    }
}
