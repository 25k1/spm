mod common;

use std::cell::RefCell;
use std::sync::Arc;

use common::engine;
use spm::{Engine, Event, Item, ItemProblem, Outcome, Pace, SAMPLE_RATE, Settings, Sink, StopHandle, Stream, UserDictionary, Utterance, Voice, parse_ssml};

const RATE: usize = SAMPLE_RATE as usize;

fn speak(engine: &mut Engine, text: &str, settings: &Settings) -> (Outcome, Vec<i16>) {
    let mut samples = Vec::new();
    let outcome = engine
        .speak_text(text, settings, &mut |s: &[i16]| {
            samples.extend_from_slice(s);
            true
        })
        .unwrap();
    (outcome, samples)
}

#[derive(Debug, Default)]
struct Recorded {
    samples: Vec<i16>,
    marks: Vec<(String, u64)>,
    delivered_at_mark: Vec<u64>,
}

fn speak_utterance(engine: &mut Engine, utterance: &Utterance, settings: &Settings) -> Recorded {
    let samples = RefCell::new(Vec::new());
    let mut marks = Vec::new();
    let mut delivered = Vec::new();
    let mut audio = |s: &[i16]| {
        samples.borrow_mut().extend_from_slice(s);
        true
    };
    let mut mark = |name: &str, at: u64| {
        marks.push((name.to_owned(), at));
        delivered.push(samples.borrow().len() as u64);
    };
    let outcome = engine.speak(utterance, settings, Sink::new(&mut audio).marks(&mut mark)).unwrap();
    assert_eq!(outcome, Outcome::Completed);
    Recorded { samples: samples.into_inner(), marks, delivered_at_mark: delivered }
}

fn untrimmed() -> Settings {
    Settings { trim: false, ..Settings::default() }
}

fn last_voice() -> Settings {
    Settings { voice: Voice::all().last().unwrap().voice, ..Settings::default() }
}

#[cfg(feature = "dictor")]
fn dictor() -> Settings {
    Settings { voice: Voice::Dictor, ..Settings::default() }
}

fn both_kinds() -> impl Iterator<Item = Voice> {
    [Voice::Petrovich, Voice::Dictor].into_iter().filter(|v| v.is_built())
}

fn u(build: impl FnOnce(&mut Utterance) -> &mut Utterance) -> Utterance {
    let mut utterance = Utterance::new();
    build(&mut utterance);
    utterance
}

#[test]
fn engines_created_from_shared_resources_speak_identically_and_independently() {
    let mut first = Engine::new(common::resources());
    let mut second = Engine::new(Arc::clone(&common::resources()));
    let reference = speak(&mut first, "Проверка общих ресурсов.", &last_voice()).1;
    speak(&mut first, "Другой текст, чтобы изменить состояние.", &last_voice());
    assert_eq!(speak(&mut second, "Проверка общих ресурсов.", &last_voice()).1, reference);
    assert_ne!(reference.len(), 0);
}

#[test]
fn opening_a_missing_pack_reports_an_error() {
    let error = Engine::open(std::path::Path::new("/nonexistent/speakingmouse.spmres")).unwrap_err();
    assert_ne!(error.to_string().len(), 0);
}

#[test]
fn every_voice_speaks() {
    let mut engine = engine();
    for info in Voice::all() {
        let (outcome, samples) = speak(&mut engine, "Привет, мир.", &Settings { voice: info.voice, ..Settings::default() });
        assert_eq!(outcome, Outcome::Completed, "{}", info.id);
        assert!(samples.len() > RATE / 10, "{}", info.id);
    }
}

#[test]
fn empty_text_produces_no_speech() {
    let (outcome, samples) = speak(&mut engine(), "", &Settings::default());
    assert_eq!(outcome, Outcome::Completed);
    assert!(samples.len() < RATE / 5);
}

#[cfg(feature = "dictor")]
#[test]
fn dictor_skips_a_phrase_without_a_stressed_syllable_instead_of_hanging() {
    let mut engine = engine();
    for text in ["лиА", "А-А"] {
        assert_eq!(speak(&mut engine, text, &dictor()).0, Outcome::Completed);
    }
    assert_ne!(speak(&mut engine, "ли а-а", &dictor()).1.len(), 0);
}

#[test]
fn a_requested_stop_ends_speech_early() {
    let stop = StopHandle::new();
    stop.stop();
    let mut samples = Vec::new();
    let mut audio = |s: &[i16]| {
        samples.extend_from_slice(s);
        true
    };
    let utterance = Utterance::from_text("Это длинный текст, который не должен прозвучать.");
    let outcome = engine().speak(&utterance, &Settings::default(), Sink::new(&mut audio).stop(&stop)).unwrap();
    assert_eq!(outcome, Outcome::Stopped);
    assert_eq!(samples.len(), 0);
}

#[test]
fn a_stop_from_another_thread_ends_speech() {
    let stop = StopHandle::new();
    let remote = stop.clone();
    let mut calls = 0;
    let mut audio = |_: &[i16]| {
        calls += 1;
        if calls == 2 {
            std::thread::scope(|s| {
                s.spawn(|| remote.stop());
            });
        }
        true
    };
    let utterance = Utterance::from_text("Раз два три четыре пять шесть семь восемь девять десять. Одиннадцать двенадцать.");
    let outcome = engine().speak(&utterance, &Settings::default(), Sink::new(&mut audio).stop(&stop)).unwrap();
    assert_eq!(outcome, Outcome::Stopped);
    assert!(stop.is_stopped());
}

#[test]
fn a_sink_returning_false_stops_speech() {
    let mut calls = 0;
    let outcome = engine()
        .speak_text(
            "Раз два три четыре пять шесть семь восемь девять десять.",
            &Settings::default(),
            &mut |_: &[i16]| {
                calls += 1;
                false
            },
        )
        .unwrap();
    assert_eq!(outcome, Outcome::Stopped);
    assert_eq!(calls, 1);
}

#[test]
fn settings_out_of_range_are_rejected_before_speaking() {
    let mut calls = 0;
    let settings = Settings { speed: Some(15), ..Settings::default() };
    let error = engine()
        .speak_text("Текст.", &settings, &mut |_: &[i16]| {
            calls += 1;
            true
        })
        .unwrap_err();
    assert_eq!(error.to_string(), "setting speed is 15, outside 0..14");
    assert_eq!(calls, 0);
}

#[test]
fn louder_volume_never_makes_samples_quieter() {
    let a = speak(&mut engine(), "Мама мыла раму.", &Settings { volume: 30, ..Settings::default() }).1;
    let b = speak(&mut engine(), "Мама мыла раму.", &Settings::default()).1;
    assert_eq!(a.len(), b.len());
    assert!(a.iter().zip(&b).all(|(x, y)| x.unsigned_abs() <= y.unsigned_abs()));
}

#[test]
fn the_stress_api_marks_dictionary_stress() {
    let engine = engine();
    assert_eq!(engine.stress("молоко"), "молоко'");
    assert_eq!(engine.stress("Мама мыла раму"), "Ма'ма мы'ла ра'му");
}

#[test]
fn presets_are_within_the_documented_ranges_and_only_built_in_voices_may_have_a_melody_level() {
    let engine = engine();
    for info in Voice::all() {
        let p = engine.preset(info.voice);
        assert!((0..=9).contains(&p.speed));
        assert!((0..=9).contains(&p.timbre));
        if info.voice == Voice::Dictor {
            assert_eq!(p.melody, None);
        }
        assert!(p.melody.is_none_or(|m| (0..=9).contains(&m)));
    }
}

#[test]
fn marks_arrive_in_order_at_the_number_of_samples_delivered_before_them() {
    let r = speak_utterance(&mut engine(), &u(|u| u.mark("start").text("Раз два.").mark("middle").text("Три четыре.").mark("end")), &Settings::default());
    let names: Vec<&str> = r.marks.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["start", "middle", "end"]);
    for (i, (_, at)) in r.marks.iter().enumerate() {
        assert_eq!(*at, r.delivered_at_mark[i]);
    }
    assert_eq!(r.marks[0].1, 0);
    assert!(r.marks[0].1 < r.marks[1].1 && r.marks[1].1 < r.marks[2].1);
    assert!(r.marks[2].1 <= r.samples.len() as u64);
}

#[test]
fn a_break_adds_exactly_its_length_of_silence() {
    let without = speak_utterance(&mut engine(), &Utterance::from_text("Раз."), &untrimmed()).samples;
    let with = speak_utterance(&mut engine(), &u(|u| u.text("Раз.").pause(500)), &untrimmed()).samples;
    assert_eq!(with.len(), without.len() + RATE / 2);
    assert_eq!(with[..without.len()], without[..]);
    assert!(with[without.len()..].iter().all(|&s| s == 0));
}

#[cfg(all(feature = "builtin", feature = "dictor"))]
#[test]
fn a_setting_change_applies_to_the_text_after_it() {
    let mut separate = engine();
    let mut expected = speak_utterance(&mut separate, &Utterance::from_text("Раз."), &untrimmed()).samples;
    expected.extend(speak_utterance(&mut separate, &Utterance::from_text("Два."), &Settings { voice: Voice::Dictor, ..untrimmed() }).samples);
    assert_eq!(speak_utterance(&mut engine(), &u(|u| u.text("Раз.").set("voice", 10).text("Два.")), &untrimmed()).samples, expected);
}

#[test]
fn volume_can_change_within_an_utterance() {
    let first = speak_utterance(&mut engine(), &Utterance::from_text("Раз."), &untrimmed()).samples;
    let r = speak_utterance(&mut engine(), &u(|u| u.text("Раз.").set("volume", 0).text("Два.").reset("volume")), &untrimmed()).samples;
    assert!(r.len() > first.len());
    assert_eq!(r[..first.len()], first[..]);
    assert!(r[first.len()..].iter().all(|&s| s == 0));
}

#[test]
fn invalid_utterance_items_are_rejected_before_any_audio() {
    let mut engine = engine();
    let calls = RefCell::new(0);
    let mut error = |utterance: Utterance| {
        let mut audio = |_: &[i16]| {
            *calls.borrow_mut() += 1;
            true
        };
        let mut mark = |_: &str, _: u64| *calls.borrow_mut() += 1;
        engine.speak(&utterance, &Settings::default(), Sink::new(&mut audio).marks(&mut mark)).unwrap_err().to_string()
    };
    assert_eq!(error(u(|u| u.text("Раз.").mark("m").set("speed", 15))), "item 3: setting speed is 15, outside 0..14");
    assert_eq!(error(u(|u| u.text("Раз.").set("pitch", 1))), "item 2: unknown setting pitch");
    assert_eq!(error(u(|u| u.text("Раз.").set("trim", 0))), "item 2: trim applies to the whole utterance and cannot change within it");
    assert_eq!(error(u(|u| u.pause(-1))), "item 1: a break of -1 ms is outside 0..60000");
    assert_eq!(error(u(|u| u.push().pop().pop())), "item 3: pop without a matching push");
    assert_eq!(error(u(|u| u.set("trim_silence", 10))), "item 1: trim_silence applies to the whole utterance and cannot change within it");
    assert_eq!(error(u(|u| u.adjust("voice", 10))), "item 1: setting voice is not a number and cannot be adjusted");
    assert_eq!(error(u(|u| u.adjust("speed", 101))), "item 1: an adjustment of speed by 101% is outside -100..100");
    assert_eq!(error(u(|u| u.adjust("pace", 1))), "item 1: unknown setting pace");
    assert_eq!(error(u(|u| u.push().set("speed", 9).pop().set("speed", 15))), "item 4: setting speed is 15, outside 0..14");
    assert_eq!(error(u(|u| u.reset("pace"))), "item 1: unknown setting pace");
    assert_eq!(*calls.borrow(), 0);
}

#[test]
fn marks_after_a_stop_are_not_reported() {
    let mut marks = Vec::new();
    let mut audio = |_: &[i16]| false;
    let mut mark = |name: &str, _: u64| marks.push(name.to_owned());
    let utterance = u(|u| u.mark("a").text("Раз два три четыре пять.").mark("b"));
    let outcome = engine().speak(&utterance, &Settings::default(), Sink::new(&mut audio).marks(&mut mark)).unwrap();
    assert_eq!(outcome, Outcome::Stopped);
    assert_eq!(marks, ["a"]);
}

#[test]
fn spelling_speaks_the_letter_names() {
    let a = speak_utterance(&mut engine(), &u(|u| u.spell("Ж7")), &untrimmed()).samples;
    let b = speak_utterance(&mut engine(), &Utterance::from_text("жэ', се'мь"), &Settings { stress: false, ..untrimmed() }).samples;
    assert_ne!(a.len(), 0);
    assert_eq!(a, b);
}

#[test]
fn reading_switches_are_settings_that_change_the_speech() {
    let mut engine = engine();
    let words = untrimmed();
    let mut digits = untrimmed();
    digits.set("numbers", 0).unwrap();
    let mut said = |text: &str, s: &Settings| speak_utterance(&mut engine, &Utterance::from_text(text), s).samples;
    assert_ne!(said("125", &words), said("125", &digits));
    let mut spelled = untrimmed();
    spelled.set("latin", 0).unwrap();
    assert_ne!(said("cat", &words), said("cat", &spelled));
    assert_eq!(said("Windows", &words), said("виндовс", &words));
    assert_eq!(said("café", &words), said("цафе", &words));
}

#[cfg(feature = "builtin")]
#[test]
fn state_carried_between_utterances_can_be_reset() {
    let first = Utterance::from_text("Мама мыла раму, а папа читал газету.");
    let second = Utterance::from_text("Проверка связи. Ёлка горит.");
    let mut engine = engine();
    let alone = speak_utterance(&mut engine, &second, &untrimmed()).samples;
    speak_utterance(&mut engine, &first, &untrimmed());
    assert_ne!(speak_utterance(&mut engine, &second, &untrimmed()).samples, alone);
    speak_utterance(&mut engine, &first, &untrimmed());
    engine.reset_state();
    assert_eq!(speak_utterance(&mut engine, &second, &untrimmed()).samples, alone);
    speak_utterance(&mut engine, &first, &untrimmed());
    assert_eq!(speak_utterance(&mut engine, &second, &Settings { fresh: true, ..untrimmed() }).samples, alone);
}

#[test]
fn user_dictionaries_replace_text_before_it_is_read_in_the_order_added() {
    let mut engine = engine();
    let settings = Settings { fresh: true, ..untrimmed() };
    let plain = speak_utterance(&mut engine, &Utterance::from_text("Привет, мир."), &settings).samples;
    let original = speak_utterance(&mut engine, &Utterance::from_text("Пока, мир."), &settings).samples;
    engine.add_dictionary(UserDictionary::parse("пока=здравствуй").unwrap());
    engine.add_dictionary(UserDictionary::parse("здравствуй=привет").unwrap());
    assert_eq!(speak_utterance(&mut engine, &Utterance::from_text("Пока, мир."), &settings).samples, plain);
    let off = Settings { dictionary: false, ..settings.clone() };
    assert_eq!(speak_utterance(&mut engine, &Utterance::from_text("Пока, мир."), &off).samples, original);
    engine.clear_dictionaries();
    assert_eq!(speak_utterance(&mut engine, &Utterance::from_text("Пока, мир."), &settings).samples, original);
}

#[test]
fn push_and_pop_restore_the_settings_in_effect_before() {
    let mut engine = engine();
    let caller = Settings { fresh: true, speed: Some(7), ..untrimmed() };
    let plain = speak_utterance(&mut engine, &Utterance::from_text("Раз два."), &caller).samples;
    let nested = u(|u| u.push().set("speed", 1).push().set("volume", 10).pop().pop().text("Раз два."));
    assert_eq!(speak_utterance(&mut engine, &nested, &caller).samples, plain);
    assert_eq!(speak_utterance(&mut engine, &u(|u| u.push().text("Раз два.")), &caller).samples, plain);
}

#[test]
fn adjustments_move_a_setting_by_a_share_of_its_range_from_its_effective_value() {
    let mut engine = engine();
    let base = Settings { fresh: true, ..untrimmed() };
    let preset_speed = engine.preset(base.voice).speed;
    let mut with = |speed: i32, tune: i32| {
        speak_utterance(&mut engine, &Utterance::from_text("Раз два."), &Settings { speed: Some(speed), tune: Some(tune), ..base.clone() }).samples
    };
    let expected = [with(14, 50), with(0, 50), with(preset_speed + 3, 40)];
    let mut engine = common::engine();
    assert_eq!(speak_utterance(&mut engine, &u(|u| u.adjust("speed", 100).text("Раз два.")), &base).samples, expected[0]);
    assert_eq!(speak_utterance(&mut engine, &u(|u| u.adjust("speed", -100).text("Раз два.")), &base).samples, expected[1]);
    assert_eq!(speak_utterance(&mut engine, &u(|u| u.adjust("speed", 22).adjust("tune", -10).text("Раз два.")), &base).samples, expected[2]);
}

#[test]
fn ssml_speaks_like_the_equivalent_plain_utterance() {
    let mut engine = engine();
    let settings = Settings { fresh: true, ..untrimmed() };
    let ssml = parse_ssml(
        "<speak>Раз.<break time=\"100ms\"/><prosody volume=\"x-soft\" rate=\"x-fast\"></prosody><say-as interpret-as=\"characters\">ab</say-as><mark name=\"m\"/></speak>",
    )
    .unwrap();
    let spoken = speak_utterance(&mut engine, &ssml, &settings);
    let plain = speak_utterance(&mut engine, &u(|u| u.text("Раз.").pause(100).spell("ab").mark("m")), &settings);
    assert_eq!(spoken.samples, plain.samples);
    assert_eq!(spoken.marks, plain.marks);
}

#[test]
fn trimming_keeps_the_configured_silence_around_the_speech() {
    let mut engine = engine();
    let mut settings = Settings { fresh: true, ..Settings::default() };
    let mut length = |s: &Settings| speak_utterance(&mut engine, &Utterance::from_text("Раз."), s).samples.len();
    let standard = length(&settings);
    settings.trim_silence = 0;
    let tight = length(&settings);
    settings.trim_silence = 200;
    let loose = length(&settings);
    assert!(tight < standard && loose > standard);
    assert!(standard - tight <= 2 * 1764);
    settings.trim_silence = 0;
    settings.trim_threshold = 3000;
    assert!(length(&settings) < tight);
}

#[test]
fn tempo_stretches_speech_but_not_breaks_and_marks_stay_exact() {
    let mut engine = engine();
    let mut settings = Settings { fresh: true, ..untrimmed() };
    let normal = speak_utterance(&mut engine, &Utterance::from_text("Мама мыла раму."), &settings).samples.len();
    settings.tempo = 200;
    let fast = speak_utterance(&mut engine, &Utterance::from_text("Мама мыла раму."), &settings).samples.len();
    assert!((fast * 2).abs_diff(normal) <= normal / 100);
    let with_break = speak_utterance(&mut engine, &u(|u| u.text("Мама мыла раму.").pause(500)), &settings).samples.len();
    assert_eq!(with_break, fast + 500 * RATE / 1000);
    let r = speak_utterance(&mut engine, &u(|u| u.text("Раз два.").mark("a").set("tempo", 50).text("Три.").mark("b")), &settings);
    assert_eq!(r.marks.len(), 2);
    assert_eq!(r.marks[0].1, r.delivered_at_mark[0]);
    assert_eq!(r.marks[1].1, r.samples.len() as u64);
}

fn longest_quiet_run(samples: &[i16]) -> usize {
    let loud = |v: &i16| v.unsigned_abs() >= 300;
    let Some(first) = samples.iter().position(loud) else { return 0 };
    let last = samples.iter().rposition(loud).unwrap_or(first);
    let (mut longest, mut run) = (0, 0);
    for v in &samples[first..=last] {
        run = if loud(v) { 0 } else { run + 1 };
        longest = longest.max(run);
    }
    longest
}

#[test]
fn pause_control_scales_the_voices_own_pauses_and_removes_them_at_0() {
    let longest_gap_in_words = RATE / 10;
    let text = Utterance::from_text("Раз, два. Три; четыре! Пять?");
    for voice in both_kinds() {
        let mut engine = engine();
        let mut settings = Settings { voice, speed: Some(9), fresh: true, ..untrimmed() };
        let normal = speak_utterance(&mut engine, &text, &settings).samples;
        settings.pauses = 0;
        let none = speak_utterance(&mut engine, &text, &settings).samples;
        settings.pauses = 300;
        let long = speak_utterance(&mut engine, &text, &settings).samples;
        assert!(none.len() < normal.len() && long.len() > normal.len(), "{voice:?}");
        assert!(longest_quiet_run(&normal) > longest_gap_in_words, "{voice:?}");
        assert!(longest_quiet_run(&none) < longest_gap_in_words, "{voice:?}");
    }
}

#[test]
fn speed_levels_above_9_are_faster_step_by_step() {
    let text = Utterance::from_text("Мама мыла раму, а папа читал газету.");
    for voice in both_kinds() {
        let mut engine = engine();
        let mut previous = usize::MAX;
        for speed in 9..=14 {
            let current = speak_utterance(&mut engine, &text, &Settings { voice, fresh: true, speed: Some(speed), ..untrimmed() }).samples.len();
            assert!(current < previous, "{voice:?} {speed}");
            previous = current;
        }
    }
}

#[test]
fn fine_rate_matches_the_speed_levels_at_its_ends_and_grows_smoothly_between() {
    let mut engine = engine();
    let mut length = |speed: Option<i32>, rate: Option<i32>| {
        speak_utterance(&mut engine, &Utterance::from_text("Мама мыла раму, а папа читал газету."), &Settings { fresh: true, speed, rate, ..untrimmed() })
            .samples
    };
    assert_eq!(length(Some(0), None), length(None, Some(0)));
    assert_eq!(length(Some(14), None), length(None, Some(100)));
    assert_eq!(length(Some(14), None), length(Some(2), Some(100)));
    let mut previous = length(None, Some(0)).len();
    for rate in (5..=100).step_by(5) {
        let current = length(None, Some(rate)).len();
        assert!(current < previous, "{rate}");
        previous = current;
    }
}

#[test]
fn adjusting_an_unset_rate_starts_from_the_current_speed_level() {
    let mut engine = engine();
    let settings = Settings { fresh: true, speed: Some(9), ..untrimmed() };
    let top = speak_utterance(&mut engine, &Utterance::from_text("Раз два."), &settings).samples;
    assert_eq!(speak_utterance(&mut engine, &u(|u| u.adjust("rate", 0).text("Раз два.")), &settings).samples, top);
}

#[test]
fn a_pulled_stream_gives_the_same_audio_and_marks_as_the_callbacks() {
    let utterance = u(|u| u.mark("a").text("Раз два три.").pause(100).mark("b").spell("Ж7").mark("c"));
    let expected = speak_utterance(&mut engine(), &utterance, &Settings::default());
    let mut engine = engine();
    let mut stream = engine.start(&utterance, &Settings::default(), None).unwrap();
    let (mut samples, mut marks) = (Vec::new(), Vec::new());
    for event in stream.by_ref() {
        match event {
            Event::Audio(chunk) => {
                assert_ne!(chunk.len(), 0);
                samples.extend_from_slice(&chunk);
            }
            Event::Mark { name, sample } => {
                assert_eq!(sample, samples.len() as u64);
                marks.push((name, sample));
            }
            Event::Word(_) => {}
        }
    }
    assert_eq!(stream.outcome(), Some(Outcome::Completed));
    assert_eq!(stream.next_event(), None);
    assert_eq!(samples, expected.samples);
    assert_eq!(marks, expected.marks);
}

#[test]
fn a_stream_rejects_invalid_utterances_and_stops_on_request() {
    let mut engine = engine();
    let error = engine.start(&u(|u| u.pop()), &Settings::default(), None).unwrap_err();
    assert_eq!(error.to_string(), "item 1: pop without a matching push");
    let stop = StopHandle::new();
    let text = Utterance::from_text("Раз два три четыре пять шесть семь восемь девять десять. Одиннадцать двенадцать тринадцать.");
    let mut stream = engine.start(&text, &Settings::default(), Some(&stop)).unwrap();
    assert!(matches!(stream.next_event(), Some(Event::Word(_))));
    assert!(matches!(stream.next_event(), Some(Event::Audio(_))));
    stop.stop();
    assert_eq!(stream.by_ref().count(), 0);
    assert_eq!(stream.outcome(), Some(Outcome::Stopped));
}

#[test]
fn the_engine_speaks_normally_after_a_dropped_stream() {
    let mut engine = engine();
    let settings = Settings { fresh: true, ..untrimmed() };
    let expected = speak_utterance(&mut engine, &Utterance::from_text("Раз два."), &settings).samples;
    let mut stream = engine.start(&Utterance::from_text("Мама мыла раму, а папа читал газету."), &settings, None).unwrap();
    stream.next_event();
    drop(stream);
    assert_eq!(speak_utterance(&mut engine, &Utterance::from_text("Раз два."), &settings).samples, expected);
}

#[test]
fn a_stream_can_own_its_engine_and_give_it_back() {
    let utterance = Utterance::from_text("Мама мыла раму.");
    let settings = Settings { fresh: true, ..untrimmed() };
    let expected = speak_utterance(&mut engine(), &utterance, &settings).samples;
    let (engine, error) = Stream::start(Box::new(engine()), &u(|u| u.pop()), &settings, None).unwrap_err();
    assert_eq!(error.to_string(), "item 1: pop without a matching push");
    let mut stream = Stream::start(engine, &utterance, &settings, None).unwrap();
    let samples: Vec<i16> = stream.by_ref().flat_map(|e| if let Event::Audio(chunk) = e { chunk } else { Vec::new() }).collect();
    assert_eq!(samples, expected);
    let mut engine = stream.into_engine();
    assert_eq!(speak_utterance(&mut engine, &utterance, &settings).samples, expected);
}

#[test]
fn a_pace_scales_the_duration_of_speech() {
    let engine = engine();
    let text = Utterance::from_text("раз два три четыре пять шесть семь восемь девять десять");
    for voice in both_kinds() {
        let settings = Settings { voice, fresh: true, ..untrimmed() };
        assert_eq!(engine.pace(&settings, 1.0), Pace { rate: None, tempo: 100 });
        assert_eq!(engine.pace(&Settings { rate: Some(30), tempo: 120, ..settings.clone() }, 1.0), Pace { rate: Some(30), tempo: 120 });
        assert_eq!(engine.pace(&settings, 1000.0), Pace { rate: Some(100), tempo: 300 });
        assert_eq!(engine.pace(&settings, 0.001), Pace { rate: Some(0), tempo: 50 });
        let normal = f64::from(u32::try_from(speak_utterance(&mut self::engine(), &text, &settings).samples.len()).unwrap());
        for factor in [0.4, 0.7, 1.5, 2.0, 3.0, 6.0] {
            let pace = engine.pace(&settings, factor);
            let paced = Settings { rate: pace.rate, tempo: pace.tempo, ..settings.clone() };
            let length = f64::from(u32::try_from(speak_utterance(&mut self::engine(), &text, &paced).samples.len()).unwrap());
            let ratio = normal / length / factor;
            assert!((0.9..1.2).contains(&ratio), "{voice:?} at {factor}: {pace:?} gives {ratio}");
        }
    }
}

#[test]
fn items_and_utterances_are_checked_without_speaking() {
    assert_eq!(Item::Break(60001).problem().map(|p| p.to_string()), Some("a break of 60001 ms is outside 0..60000".to_owned()));
    assert_eq!(Item::Change { setting: "pitch".into(), value: Some(1) }.problem(), Some(ItemProblem::UnknownSetting("pitch".into())));
    assert_eq!(Item::Change { setting: "pitch".into(), value: None }.problem(), Some(ItemProblem::UnknownSetting("pitch".into())));
    assert_eq!(
        Item::Change { setting: "speed".into(), value: Some(15) }.problem().map(|p| p.to_string()),
        Some("setting speed is 15, outside 0..14".to_owned())
    );
    assert_eq!(Item::Adjust { setting: "voice".into(), percent: 1 }.problem(), Some(ItemProblem::NotANumber("voice".into())));
    assert_eq!(Item::Change { setting: "trim".into(), value: Some(0) }.problem(), None);
    assert_eq!(Item::Pop.problem(), None);
    let mut utterance = Utterance::new();
    assert!(utterance.try_add(Item::Break(-1)).is_err());
    utterance.try_add(Item::Text("Раз.".into())).unwrap().try_add(Item::Pop).unwrap();
    assert_eq!(utterance.items().len(), 2);
    assert_eq!(utterance.check(&Settings::default()).unwrap_err().to_string(), "item 2: pop without a matching push");
    assert!(Utterance::from_text("Раз.").check(&Settings::default()).is_ok());
    assert!(Utterance::from_text("Раз.").check(&Settings { volume: 101, ..Settings::default() }).is_err());
}
