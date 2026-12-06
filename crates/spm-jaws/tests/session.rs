use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use spm::{Engine, Resources, Settings, Sink, UserDictionary, Utterance, Voice};
use spmjaws::markup::Command;
use spmjaws::player::{Capture, Clock, Device, HOLD, Opener};
use spmjaws::session::{RELOAD_CHECK, Session};

const LONG: &str = "Раз два три четыре пять шесть семь восемь девять десять. ";

struct Test {
    session: Session,
    capture: Capture,
    indexes: Arc<Mutex<Vec<i32>>>,
    activity: Arc<Mutex<Vec<bool>>>,
}

impl Test {
    fn new(clock: bool) -> Self {
        let capture = Capture::default();
        let device = capture.clone();
        let open = Box::new(move || -> Result<Box<dyn Device>, String> {
            if clock { Ok(Box::new(Clock::default())) } else { Ok(Box::new(device.clone())) }
        });
        Self::with(open, capture, None)
    }

    fn with(open: Opener, capture: Capture, home: Option<PathBuf>) -> Self {
        let indexes = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&indexes);
        let activity = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&activity);
        let session = Session::open(
            Resources::embedded().unwrap(),
            open,
            Box::new(move |index| seen.lock().unwrap().push(index)),
            Box::new(move |on| heard.lock().unwrap().push(on)),
            home,
        )
        .unwrap();
        Self { session, capture, indexes, activity }
    }

    fn captured(home: PathBuf) -> Self {
        let capture = Capture::default();
        let device = capture.clone();
        Self::with(Box::new(move || -> Result<Box<dyn Device>, String> { Ok(Box::new(device.clone())) }), capture, Some(home))
    }

    fn say(&self, text: &str) -> Vec<i16> {
        self.session.send(text);
        assert!(self.wait(30));
        self.take_audio()
    }

    fn wait(&self, seconds: u64) -> bool {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < deadline {
            if !self.session.busy() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }

    fn indexes(&self) -> Vec<i32> {
        self.indexes.lock().unwrap().clone()
    }

    fn take_audio(&self) -> Vec<i16> {
        std::mem::take(&mut *self.capture.0.lock().unwrap())
    }
}

fn sequence(steps: &[(Utterance, Settings, &[&str])]) -> Vec<Vec<i16>> {
    let mut engine = Engine::new(Resources::embedded().unwrap());
    let mut outputs = Vec::new();
    for (utterance, settings, dictionaries) in steps {
        engine.clear_dictionaries();
        for dictionary in *dictionaries {
            engine.add_dictionary(UserDictionary::parse(dictionary).unwrap());
        }
        let mut samples = Vec::new();
        let mut audio = |chunk: &[i16]| {
            samples.extend_from_slice(chunk);
            true
        };
        engine.speak(utterance, settings, Sink::new(&mut audio)).unwrap();
        outputs.push(samples);
    }
    outputs
}

fn direct(utterance: &Utterance, settings: &Settings) -> Vec<i16> {
    sequence(&[(utterance.clone(), settings.clone(), &[])]).remove(0)
}

#[test]
fn a_golden_row_sent_like_jaws_comes_out_bit_exact() {
    let row = spm_testing::first_golden();
    let voice = Voice::from_id(&row.voice).unwrap();
    let jaws = Test::new(false);
    jaws.session.send(&format!("{}{}{}", Command::Language("0x419".into()).encode(), Command::Voice(voice.info().name.into()).encode(), row.text()));
    assert!(jaws.wait(60));
    let audio = jaws.take_audio();
    assert_eq!(audio.len().to_string(), row.samples);
    assert_eq!(spm_testing::sha256_hex(&audio), row.sha256);
}

#[test]
fn indexes_arrive_in_order_after_their_audio() {
    let jaws = Test::new(false);
    let last = Voice::all().last().unwrap();
    let text = format!(
        "{}Раз{} два{} три.{}{}",
        Command::Voice(last.name.into()).encode(),
        Command::Index(1).encode(),
        Command::Index(2).encode(),
        Command::Force.encode(),
        Command::Index(3).encode()
    );
    jaws.session.send(&text);
    assert!(jaws.wait(10));
    assert_eq!(jaws.indexes(), [1, 2, 3]);
    let mut utterance = Utterance::new();
    utterance.text("Раз").mark("1").text(" два").mark("2").text(" три.").mark("3");
    let settings = Settings { voice: last.voice, ..Settings::default() };
    assert_eq!(jaws.take_audio(), direct(&utterance, &settings));
}

#[test]
fn rate_pitch_and_volume_last_until_jaws_changes_them() {
    let jaws = Test::new(false);
    jaws.session.send(&format!("{}{}{}раз два три", Command::Rate(100).encode(), Command::Pitch(20).encode(), Command::Volume(30).encode()));
    assert!(jaws.wait(10));
    let first = jaws.take_audio();
    jaws.session.send("раз два три");
    assert!(jaws.wait(10));
    assert_eq!(jaws.take_audio(), first);
    let settings = Settings { rate: Some(100), tune: Some(20), volume: 30, ..Settings::default() };
    assert_eq!(first, direct(&Utterance::from_text("раз два три"), &settings));
    jaws.session.send(&format!("{}раз два три", Command::Rate(0).encode()));
    assert!(jaws.wait(10));
    assert!(jaws.take_audio().len() > first.len() * 2);
}

#[test]
fn stop_silences_at_once_and_drops_the_rest() {
    let jaws = Test::new(true);
    let mut text = Command::Volume(0).encode();
    for index in 10..40 {
        text.push_str(LONG);
        text.push_str(&Command::Index(index).encode());
    }
    jaws.session.send(&text);
    let deadline = Instant::now() + Duration::from_secs(10);
    while jaws.indexes().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(jaws.indexes(), [10]);
    let stopped = Instant::now();
    jaws.session.stop();
    assert!(jaws.wait(1));
    assert!(stopped.elapsed() < Duration::from_millis(100), "{:?}", stopped.elapsed());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(jaws.indexes(), [10]);
    jaws.session.send(&format!("Снова.{}", Command::Index(99).encode()));
    assert!(jaws.wait(10));
    assert_eq!(jaws.indexes(), [10, 99]);
}

#[test]
fn pause_holds_the_indexes_until_resumed() {
    let jaws = Test::new(true);
    jaws.session.send(&format!("{}Раз два три.{}", Command::Volume(0).encode(), Command::Index(5).encode()));
    jaws.session.pause(true);
    std::thread::sleep(Duration::from_millis(2500));
    assert!(jaws.session.busy());
    assert_eq!(jaws.indexes(), []);
    jaws.session.pause(false);
    assert!(jaws.wait(10));
    assert_eq!(jaws.indexes(), [5]);
}

#[test]
fn speech_takes_as_long_as_its_audio_on_a_real_time_device() {
    let jaws = Test::new(true);
    let text = format!("{}{}{}", Command::Volume(0).encode(), LONG, Command::Index(1).encode());
    let samples = direct(&Utterance::from_text(LONG), &Settings { volume: 0, ..Settings::default() }).len();
    let began = Instant::now();
    jaws.session.send(&text);
    assert!(jaws.wait(30));
    let expected = Duration::from_millis(u64::try_from(samples).unwrap() * 1000 / u64::from(spm::SAMPLE_RATE));
    let took = began.elapsed();
    assert!(took >= expected && took < expected + Duration::from_millis(500), "{took:?} for {expected:?}");
    assert_eq!(jaws.indexes(), [1]);
}

fn home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("spm_jaws_session_{name}_{}", std::process::id()));
    drop(std::fs::remove_dir_all(&home));
    std::fs::create_dir_all(&home).unwrap();
    home
}

#[test]
fn spm_ini_settings_and_dictionaries_apply_and_reload() {
    let home = home("reload");
    std::fs::write(home.join("spm.ini"), "[Settings]\npauses=80\nstress=off\n[Dictionaries]\nFile=words.dic\n").unwrap();
    std::fs::write(home.join("words.dic"), "NVDA=эн вэ дэ а\n").unwrap();
    let jaws = Test::captured(home.clone());
    let text = "Читает NVDA, а не JAWS.";
    let mut heard = vec![jaws.say(text)];
    std::fs::write(home.join("spm.ini"), "[Settings]\npauses=40\n[Dictionaries]\nFile=words.dic\n").unwrap();
    std::fs::write(home.join("words.dic"), "JAWS=джоз\n").unwrap();
    std::thread::sleep(RELOAD_CHECK + Duration::from_millis(100));
    heard.push(jaws.say(text));
    std::fs::write(home.join("spm.ini"), "[Settings]\npauses=999\n").unwrap();
    std::thread::sleep(RELOAD_CHECK + Duration::from_millis(100));
    heard.push(jaws.say(text));
    let utterance = Utterance::from_text(text);
    let expected = sequence(&[
        (utterance.clone(), Settings { pauses: 80, stress: false, ..Settings::default() }, &["NVDA=эн вэ дэ а"][..]),
        (utterance.clone(), Settings { pauses: 40, ..Settings::default() }, &["JAWS=джоз"][..]),
        (utterance, Settings::default(), &[]),
    ]);
    for (step, (heard, expected)) in heard.iter().zip(&expected).enumerate() {
        assert!(heard == expected, "step {step}: {} samples, expected {}", heard.len(), expected.len());
    }
    drop(jaws);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_rate_boost_and_spelling_come_from_spm_ini() {
    let home = home("boost");
    std::fs::write(home.join("spm.ini"), "[Driver]\nRateBoost=on\n").unwrap();
    let jaws = Test::captured(home.clone());
    let boosted = Settings { rate: Some(100), tempo: 300, ..Settings::default() };
    let heard = [jaws.say(&format!("{}раз два", Command::Rate(100).encode())), jaws.say("ж")];
    let mut spelled = Utterance::new();
    spelled.spell("ж");
    let expected = sequence(&[(Utterance::from_text("раз два"), boosted.clone(), &[]), (spelled, boosted, &[])]);
    assert!(
        heard == *expected,
        "{:?} samples, expected {:?}",
        heard.iter().map(Vec::len).collect::<Vec<_>>(),
        expected.iter().map(Vec::len).collect::<Vec<_>>()
    );
    drop(jaws);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn playing_is_reported_and_released_after_a_hold() {
    let jaws = Test::new(true);
    jaws.session.send(&format!("{}Раз.", Command::Volume(0).encode()));
    assert!(jaws.wait(10));
    assert_eq!(*jaws.activity.lock().unwrap(), [true]);
    std::thread::sleep(HOLD + Duration::from_millis(200));
    assert_eq!(*jaws.activity.lock().unwrap(), [true, false]);
    jaws.session.send(&format!("{}Два.", Command::Volume(0).encode()));
    assert!(jaws.wait(10));
    drop(jaws.session);
    assert_eq!(*jaws.activity.lock().unwrap(), [true, false, true, false]);
}

struct Moving {
    capture: Capture,
    stale: Arc<AtomicBool>,
}

impl Device for Moving {
    fn free(&mut self) -> Result<usize, String> {
        self.capture.free()
    }
    fn write(&mut self, samples: &[i16]) -> Result<(), String> {
        self.capture.write(samples)
    }
    fn queued(&mut self) -> Result<usize, String> {
        self.capture.queued()
    }
    fn clear(&mut self) -> Result<(), String> {
        self.capture.clear()
    }
    fn pause(&mut self, paused: bool) -> Result<(), String> {
        self.capture.pause(paused)
    }
    fn idle(&mut self) -> Result<(), String> {
        self.capture.idle()
    }
    fn stale(&mut self) -> bool {
        self.stale.swap(false, Ordering::SeqCst)
    }
}

#[test]
fn a_device_that_goes_stale_is_opened_again() {
    let capture = Capture::default();
    let stale = Arc::new(AtomicBool::new(false));
    let opened = Arc::new(AtomicUsize::new(0));
    let (device, moved, count) = (capture.clone(), Arc::clone(&stale), Arc::clone(&opened));
    let open = Box::new(move || -> Result<Box<dyn Device>, String> {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Moving { capture: device.clone(), stale: Arc::clone(&moved) }))
    });
    let jaws = Test::with(open, capture, None);
    let first = jaws.say("раз");
    assert_eq!(opened.load(Ordering::SeqCst), 1);
    stale.store(true, Ordering::SeqCst);
    assert_eq!(jaws.say("раз"), first);
    assert_eq!(opened.load(Ordering::SeqCst), 2);
}
