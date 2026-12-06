#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spm::SAMPLE_RATE;

pub const POLL: Duration = Duration::from_millis(10);
pub const HOLD: Duration = Duration::from_millis(400);
const CLOCK_BUFFER: usize = SAMPLE_RATE as usize / 5;

pub trait Device {
    fn free(&mut self) -> Result<usize, String>;
    fn write(&mut self, samples: &[i16]) -> Result<(), String>;
    fn queued(&mut self) -> Result<usize, String>;
    fn clear(&mut self) -> Result<(), String>;
    fn pause(&mut self, paused: bool) -> Result<(), String>;
    fn idle(&mut self) -> Result<(), String>;
    fn stale(&mut self) -> bool {
        false
    }
}

pub type Opener = Box<dyn Fn() -> Result<Box<dyn Device>, String> + Send>;
pub type Indexes = Box<dyn Fn(i32) + Send>;
pub type Activity = Box<dyn Fn(bool) + Send>;

#[derive(Debug)]
pub struct Clock {
    written: usize,
    since: Instant,
    played: usize,
    paused: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Self { written: 0, since: Instant::now(), played: 0, paused: false }
    }
}

impl Clock {
    fn played(&self) -> usize {
        if self.paused {
            return self.played;
        }
        let elapsed = self.since.elapsed().as_secs_f64() * f64::from(SAMPLE_RATE);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let elapsed = elapsed as usize;
        (self.played + elapsed).min(self.written)
    }

    fn settle(&mut self) {
        self.played = self.played();
        self.since = Instant::now();
    }
}

impl Device for Clock {
    fn free(&mut self) -> Result<usize, String> {
        Ok(CLOCK_BUFFER.saturating_sub(self.queued()?))
    }

    fn write(&mut self, samples: &[i16]) -> Result<(), String> {
        self.settle();
        self.written += samples.len();
        Ok(())
    }

    fn queued(&mut self) -> Result<usize, String> {
        Ok(self.written - self.played())
    }

    fn clear(&mut self) -> Result<(), String> {
        *self = Self { paused: self.paused, ..Self::default() };
        Ok(())
    }

    fn pause(&mut self, paused: bool) -> Result<(), String> {
        self.settle();
        self.paused = paused;
        Ok(())
    }

    fn idle(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
pub struct Capture(pub Arc<Mutex<Vec<i16>>>);

impl Device for Capture {
    fn free(&mut self) -> Result<usize, String> {
        Ok(usize::MAX)
    }

    fn write(&mut self, samples: &[i16]) -> Result<(), String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend_from_slice(samples);
        Ok(())
    }

    fn queued(&mut self) -> Result<usize, String> {
        Ok(0)
    }

    fn clear(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self, _: bool) -> Result<(), String> {
        Ok(())
    }

    fn idle(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Debug, Default)]
struct State {
    samples: VecDeque<i16>,
    marks: VecDeque<(u64, i32)>,
    pushed: u64,
    generation: u64,
    requests: Requests,
    is_paused: bool,
    sounding: bool,
}

#[derive(Debug, Default)]
struct Requests {
    clear: bool,
    pause: Option<bool>,
    quit: bool,
}

#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug)]
pub struct Player {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn start(open: Opener, indexes: Indexes, activity: Activity) -> Result<Self, String> {
        let shared = Arc::new(Shared::default());
        let inner = Arc::clone(&shared);
        let thread =
            std::thread::Builder::new().name("spm audio".into()).spawn(move || render(&inner, &open, &indexes, &activity)).map_err(|e| e.to_string())?;
        Ok(Self { shared, thread: Some(thread) })
    }

    #[must_use]
    pub fn generation(&self) -> u64 {
        self.shared.lock().generation
    }

    #[must_use]
    pub fn play(&self, generation: u64, samples: &[i16]) -> bool {
        let mut state = self.shared.lock();
        if state.generation != generation {
            return false;
        }
        state.samples.extend(samples);
        state.pushed += samples.len() as u64;
        drop(state);
        self.shared.wake.notify_all();
        true
    }

    pub fn mark(&self, generation: u64, index: i32) {
        let mut state = self.shared.lock();
        if state.generation == generation {
            let at = state.pushed;
            state.marks.push_back((at, index));
            drop(state);
            self.shared.wake.notify_all();
        }
    }

    pub fn stop(&self) {
        let mut state = self.shared.lock();
        state.generation += 1;
        state.samples.clear();
        state.marks.clear();
        state.pushed = 0;
        state.requests.clear = true;
        drop(state);
        self.shared.wake.notify_all();
    }

    pub fn pause(&self, paused: bool) {
        self.shared.lock().requests.pause = Some(paused);
        self.shared.wake.notify_all();
    }

    #[must_use]
    pub fn busy(&self) -> bool {
        let state = self.shared.lock();
        !state.samples.is_empty() || !state.marks.is_empty() || state.sounding || state.requests.clear
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.lock().requests.quit = true;
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the audio thread panicked");
        }
    }
}

struct Output<'a> {
    device: Box<dyn Device>,
    open: &'a Opener,
    fallback: bool,
    written: u64,
}

impl Output<'_> {
    fn new(open: &Opener) -> Output<'_> {
        let mut output = Output { device: Box::new(Clock::default()), open, fallback: true, written: 0 };
        output.reopen();
        output
    }

    fn reopen(&mut self) {
        match (self.open)() {
            Ok(device) => {
                self.device = device;
                self.fallback = false;
            }
            Err(e) => {
                log::error!("cannot open the audio device, speech stays silent: {e}");
                self.device = Box::new(Clock::default());
                self.fallback = true;
            }
        }
    }

    fn failed(&mut self, e: &str) {
        log::error!("audio failed: {e}");
        self.reopen();
    }

    fn clear(&mut self) {
        if let Err(e) = self.device.clear() {
            self.failed(&e);
        }
        self.written = 0;
        if self.fallback {
            self.reopen();
        }
    }
}

struct Audible {
    on: bool,
    quiet: Option<Instant>,
}

impl Audible {
    fn update(&mut self, playing: bool, activity: &Activity) -> Option<Duration> {
        if playing {
            self.quiet = None;
            if !self.on {
                self.on = true;
                activity(true);
            }
            return None;
        }
        if !self.on {
            return None;
        }
        let quiet = *self.quiet.get_or_insert_with(Instant::now);
        let left = HOLD.saturating_sub(quiet.elapsed());
        if left.is_zero() {
            self.on = false;
            self.quiet = None;
            activity(false);
            return None;
        }
        Some(left)
    }
}

fn render(shared: &Shared, open: &Opener, indexes: &Indexes, activity: &Activity) {
    let mut output = Output::new(open);
    let mut state = shared.lock();
    let mut reached = Vec::new();
    let mut audible = Audible { on: false, quiet: None };
    while !state.requests.quit {
        if output.device.stale() {
            log::info!("the default audio device changed");
            output.reopen();
            if state.is_paused
                && let Err(e) = output.device.pause(true)
            {
                output.failed(&e);
            }
        }
        if state.requests.clear {
            state.requests.clear = false;
            output.clear();
        }
        if let Some(paused) = state.requests.pause.take()
            && paused != state.is_paused
        {
            state.is_paused = paused;
            if let Err(e) = output.device.pause(paused) {
                output.failed(&e);
            }
        }
        if !state.is_paused && !state.samples.is_empty() {
            match output.device.free() {
                Ok(free) => {
                    let count = free.min(state.samples.len());
                    if count > 0 {
                        let chunk: Vec<i16> = state.samples.drain(..count).collect();
                        match output.device.write(&chunk) {
                            Ok(()) => output.written += count as u64,
                            Err(e) => output.failed(&e),
                        }
                    }
                }
                Err(e) => output.failed(&e),
            }
        }
        let queued = output.device.queued().unwrap_or_else(|e| {
            output.failed(&e);
            0
        });
        let played = output.written.saturating_sub(queued as u64);
        while let Some(&(at, index)) = state.marks.front() {
            if at > played {
                break;
            }
            state.marks.pop_front();
            reached.push(index);
        }
        state.sounding = queued > 0;
        let waiting = state.sounding || !state.samples.is_empty() || !state.marks.is_empty();
        if !waiting
            && !state.is_paused
            && let Err(e) = output.device.idle()
        {
            output.failed(&e);
        }
        let playing = waiting && !state.is_paused;
        if !reached.is_empty() {
            drop(state);
            audible.update(playing, activity);
            for index in reached.drain(..) {
                indexes(index);
            }
            state = shared.lock();
            continue;
        }
        drop(state);
        let hold = audible.update(playing, activity);
        state = shared.lock();
        let timeout = if waiting { Some(POLL) } else { hold };
        state = match timeout {
            Some(timeout) => shared.wake.wait_timeout(state, timeout).unwrap_or_else(PoisonError::into_inner).0,
            None if state.requests.quit || state.requests.clear || state.requests.pause.is_some() || !state.samples.is_empty() || !state.marks.is_empty() => {
                state
            }
            None => shared.wake.wait(state).unwrap_or_else(PoisonError::into_inner),
        };
    }
    if audible.on {
        activity(false);
    }
}
