use spm::{Engine, Outcome, Settings, Sink, StopHandle, Utterance, Voice, WordPosition, setting_catalog};
use spmandroid::session::{Session, Utf16Words, catalog, check_dictionary, parse_settings, voice_list};

fn pack() -> Vec<u8> {
    std::fs::read(spm_testing::pack_path()).unwrap()
}

fn session() -> Session {
    Session::open(pack()).unwrap()
}

fn speak(session: &mut Session, text: &str, ssml: bool, settings: &str, speech_rate: i32) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut audio = |chunk: &[i16]| {
        out.extend(chunk.iter().flat_map(|s| s.to_le_bytes()));
        true
    };
    let outcome = session.speak(text, ssml, settings, speech_rate, &StopHandle::new(), Sink::new(&mut audio))?;
    assert_eq!(outcome, Outcome::Completed);
    Ok(out)
}

fn spoken(text: &str, settings: &Settings) -> Vec<u8> {
    let mut engine = Engine::new(spm::Resources::from_pack(&spm::ResourcePack::parse(pack()).unwrap()).unwrap());
    let mut out = Vec::new();
    let mut audio = |chunk: &[i16]| {
        out.extend(chunk.iter().flat_map(|s| s.to_le_bytes()));
        true
    };
    engine.speak(&Utterance::from_text(text), settings, Sink::new(&mut audio)).unwrap();
    out
}

#[test]
fn catalogues_list_voices_and_settings() {
    let voices = voice_list();
    let count = if spm::Voice::Dictor.is_built() { 11 } else { 10 };
    assert_eq!(voices.lines().count(), count);
    assert_eq!(voices.lines().last(), Some(if spm::Voice::Dictor.is_built() { "dictor\tДиктор" } else { "captain\tКапитан" }));
    let settings = catalog();
    assert_eq!(settings.lines().count(), setting_catalog().len());
    assert!(settings.lines().any(|l| l.starts_with(&format!("voice\tvoice\t0\t{}\t2\t", count - 1))));
    assert!(settings.lines().any(|l| l.starts_with("rate\tinteger\t0\t100\t\t")));
    assert!(settings.lines().any(|l| l.starts_with("stress\tboolean\t0\t1\t1\t")));
}

#[test]
fn settings_are_parsed_and_rejected_like_elsewhere() {
    let settings = parse_settings("voice=mouse\n rate = 70 \n\nstress=0").unwrap();
    assert_eq!((settings.voice, settings.rate, settings.stress), (Voice::Mouse, Some(70), false));
    if spm::Voice::Dictor.is_built() {
        assert_eq!(parse_settings("voice=Диктор").unwrap().voice, Voice::Dictor);
    } else {
        assert_eq!(parse_settings("voice=Диктор").unwrap_err(), "unknown voice \"Диктор\"");
    }
    assert_eq!(parse_settings("voice=4").unwrap().voice, Voice::Mouse);
    for (text, message) in [
        ("pitch=1", "unknown setting pitch"),
        ("rate=101", "setting rate is 101, outside 0..100"),
        ("rate=fast", "setting rate takes an integer, not \"fast\""),
        ("rate=99999999999", "setting rate is 99999999999, outside 0..100"),
        ("voice=nobody", "unknown voice \"nobody\""),
        ("voice=11", "unknown voice \"11\""),
        ("rate", "expected name=value, not \"rate\""),
    ] {
        assert_eq!(parse_settings(text).unwrap_err(), message, "{text}");
    }
}

#[test]
fn a_session_gives_the_audio_of_the_golden_files() {
    let row = spm_testing::first_golden();
    let audio = speak(&mut session(), &row.text(), false, &format!("voice={}", row.voice), 100).unwrap();
    assert_eq!((audio.len() / 2).to_string(), row.samples);
    assert_eq!(spm_testing::sha256_bytes_hex(&audio), row.sha256);
}

#[test]
fn speech_rate_ssml_and_errors() {
    let mut session = session();
    let text = "раз два три четыре пять шесть семь восемь девять десять";
    let normal = speak(&mut session, text, false, "fresh=1\ntrim=0", 100).unwrap();
    assert_eq!(normal, spoken(text, &parse_settings("fresh=1\ntrim=0").unwrap()));
    let fast = speak(&mut session, text, false, "fresh=1\ntrim=0", 200).unwrap().len();
    assert!((0.4..0.6).contains(&(f64::from(u32::try_from(fast).unwrap()) / f64::from(u32::try_from(normal.len()).unwrap()))));
    assert_eq!(speak(&mut session, &format!("<speak>{text}</speak>"), true, "fresh=1\ntrim=0", 100).unwrap(), normal);
    assert_eq!(speak(&mut session, "<speak>", true, "", 100).unwrap_err(), "<speak> is not closed");
    assert_eq!(speak(&mut session, "<speak><prosody>раз</prosody></speak>", true, "pitch=1", 100).unwrap_err(), "unknown setting pitch");
    assert_eq!(speak(&mut session, "раз", false, "", 0).unwrap_err(), "the speech rate 0 is not positive");
    assert_ne!(speak(&mut session, "<speak>раз</speak>", true, "trim=0", 100).unwrap().len(), 0);
}

#[test]
fn marks_arrive_in_order_with_their_samples() {
    let mut session = session();
    let mut samples = 0_u64;
    let mut marks = Vec::new();
    let mut audio = |chunk: &[i16]| {
        samples += u64::try_from(chunk.len()).unwrap();
        true
    };
    let mut mark = |name: &str, sample: u64| marks.push((name.to_owned(), sample));
    let ssml = "<speak><mark name=\"a\"/>раз два<mark name=\"b\"/> три<mark name=\"c\"/></speak>";
    let outcome = session.speak(ssml, true, "fresh=1", 100, &StopHandle::new(), Sink::new(&mut audio).marks(&mut mark)).unwrap();
    assert_eq!(outcome, Outcome::Completed);
    let names: Vec<&str> = marks.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["a", "b", "c"]);
    assert!(marks[0].1 < marks[1].1 && marks[1].1 < marks[2].1 && marks[2].1 <= samples, "{marks:?} {samples}");
}

#[test]
fn stop_and_a_refusing_callback_end_speech() {
    let mut session = session();
    let long = "Раз два три четыре пять шесть семь восемь девять десять. ".repeat(30);
    let stop = StopHandle::new();
    let mut chunks = 0;
    let mut audio = |_: &[i16]| {
        chunks += 1;
        if chunks == 2 {
            stop.stop();
        }
        true
    };
    assert_eq!(session.speak(&long, false, "", 100, &stop, Sink::new(&mut audio)).unwrap(), Outcome::Stopped);
    assert!(chunks < 20, "{chunks}");
    let mut refused = 0;
    let mut refuse = |_: &[i16]| {
        refused += 1;
        false
    };
    assert_eq!(session.speak(&long, false, "", 100, &stop, Sink::new(&mut refuse)).unwrap(), Outcome::Stopped);
    assert_eq!(refused, 1);
    assert_eq!(speak(&mut session, "Раз.", false, "fresh=1", 100).unwrap(), spoken("Раз.", &parse_settings("fresh=1").unwrap()));
}

#[test]
fn dictionaries_change_the_text() {
    let mut session = session();
    assert_eq!(check_dictionary("кот=кошка\nre:(\\d+) руб=$1 рублей"), Ok(2));
    assert_eq!(check_dictionary("x"), Err("line 1: expected word=replacement".to_owned()));
    assert_eq!(session.add_dictionary("пока=привет"), Ok(1));
    let expected = spoken("Привет.", &parse_settings("fresh=1").unwrap());
    assert_eq!(speak(&mut session, "Пока.", false, "fresh=1", 100).unwrap(), expected);
    assert!(session.add_dictionary("x").is_err());
    session.clear_dictionaries();
    assert_ne!(speak(&mut session, "Пока.", false, "fresh=1", 100).unwrap(), expected);
}

#[test]
fn a_bad_pack_is_refused() {
    assert!(Session::open(vec![0; 10]).is_err());
}

#[test]
fn words_come_as_utf16_ranges_of_the_text_with_their_samples() {
    let text = "Ёж \u{1d11e} и NVDA, 25 кошек.";
    let mut session = session();
    session.add_dictionary("NVDA=эн вэ дэ а").unwrap();
    let units: Vec<u16> = text.encode_utf16().collect();
    let map = Utf16Words::new(text);
    let mut words = Vec::new();
    let mut heard = 0;
    let mut audio = |chunk: &[i16]| {
        heard += chunk.len() as u64;
        true
    };
    let mut word = |w: &WordPosition| {
        let (start, end) = map.range(w).unwrap();
        words.push((String::from_utf16(&units[usize::try_from(start).unwrap()..usize::try_from(end).unwrap()]).unwrap(), w.sample));
    };
    session.speak(text, false, "fresh=1", 100, &StopHandle::new(), Sink::new(&mut audio).words(&mut word)).unwrap();
    assert_eq!(words.iter().map(|(w, _)| w.as_str()).collect::<Vec<_>>(), ["Ёж", "и", "NVDA", "25", "кошек"]);
    assert!(words.windows(2).all(|p| p[0].1 < p[1].1), "{words:?}");
    assert!(words.last().unwrap().1 < heard);
    assert_eq!(map.range(&WordPosition { item: 1, text: 0..2, sample: 0 }), None);
    assert_eq!(map.range(&WordPosition { item: 0, text: 0..99, sample: 0 }), None);
}
