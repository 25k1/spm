#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use spm::{Engine, Sink, StopHandle, UserDictionary};

use crate::plan::Job;
use crate::player::Player;

#[derive(Debug, Default)]
struct State {
    jobs: VecDeque<(u64, Job)>,
    generation: u64,
    current: Option<StopHandle>,
    dictionaries: Option<Vec<UserDictionary>>,
    quit: bool,
}

#[derive(Debug)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    player: Player,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug)]
pub struct Speaker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Speaker {
    pub fn start(engine: Engine, player: Player) -> Result<Self, String> {
        let shared = Arc::new(Shared { state: Mutex::default(), wake: Condvar::new(), player });
        let inner = Arc::clone(&shared);
        let thread = std::thread::Builder::new().name("spm speech".into()).spawn(move || work(&inner, engine)).map_err(|e| e.to_string())?;
        Ok(Self { shared, thread: Some(thread) })
    }

    pub fn speak(&self, job: Job) {
        let mut state = self.shared.lock();
        let generation = state.generation;
        state.jobs.push_back((generation, job));
        drop(state);
        self.shared.wake.notify_all();
    }

    pub fn stop(&self) {
        let mut state = self.shared.lock();
        state.generation += 1;
        state.jobs.clear();
        if let Some(current) = &state.current {
            current.stop();
        }
        self.shared.player.stop();
    }

    pub fn dictionaries(&self, dictionaries: Vec<UserDictionary>) {
        self.shared.lock().dictionaries = Some(dictionaries);
    }

    pub fn pause(&self, paused: bool) {
        self.shared.player.pause(paused);
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        let state = self.shared.lock();
        !state.jobs.is_empty() || state.current.is_some() || self.shared.player.busy()
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.stop();
        self.shared.lock().quit = true;
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the speech thread panicked");
        }
    }
}

fn work(shared: &Shared, mut engine: Engine) {
    loop {
        let mut state = shared.lock();
        while state.jobs.is_empty() && !state.quit {
            state = shared.wake.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        if state.quit {
            return;
        }
        if let Some(dictionaries) = state.dictionaries.take() {
            engine.clear_dictionaries();
            for dictionary in dictionaries {
                engine.add_dictionary(dictionary);
            }
        }
        let Some((generation, job)) = state.jobs.pop_front() else { continue };
        if generation != state.generation {
            continue;
        }
        let stop = StopHandle::new();
        state.current = Some(stop.clone());
        let output = shared.player.generation();
        drop(state);
        let player = &shared.player;
        let mut audio = |samples: &[i16]| player.play(output, samples);
        let mut mark = |name: &str, _: u64| match name.parse() {
            Ok(index) => player.mark(output, index),
            Err(_) => log::warn!("mark {name:?} is not an index"),
        };
        if let Err(e) = engine.speak(&job.utterance, &job.settings, Sink::new(&mut audio).marks(&mut mark).stop(&stop)) {
            log::warn!("cannot speak: {e}");
        }
        shared.lock().current = None;
    }
}
