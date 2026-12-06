mod common;

use std::cell::RefCell;

use common::engine;
use spm::{Event, SAMPLE_RATE, Settings, Sink, UserDictionary, Utterance, Voice, WordPosition};

const RATE: u64 = SAMPLE_RATE as u64;

fn spoken(utterance: &Utterance, settings: &Settings) -> (Vec<WordPosition>, Vec<i16>, Vec<u64>) {
    let samples = RefCell::new(Vec::new());
    let mut words = Vec::new();
    let mut delivered = Vec::new();
    let mut audio = |s: &[i16]| {
        samples.borrow_mut().extend_from_slice(s);
        true
    };
    let mut word = |w: &WordPosition| {
        words.push(w.clone());
        delivered.push(samples.borrow().len() as u64);
    };
    engine().speak(utterance, settings, Sink::new(&mut audio).words(&mut word)).unwrap();
    (words, samples.into_inner(), delivered)
}

fn texts(text: &str, settings: &Settings) -> Vec<String> {
    spoken(&Utterance::from_text(text), settings).0.iter().map(|w| text[w.text.clone()].to_owned()).collect()
}

fn dictor() -> Settings {
    Settings { voice: Voice::Dictor, ..Settings::default() }
}

fn built<const N: usize>(settings: [Settings; N]) -> impl Iterator<Item = Settings> {
    settings.into_iter().filter(|s| s.voice.is_built())
}

fn loudness(samples: &[i16]) -> f64 {
    samples.iter().map(|&s| f64::from(s).abs()).sum::<f64>() / f64::from(u32::try_from(samples.len().max(1)).unwrap())
}

fn seconds(sample: u64) -> f64 {
    f64::from(u32::try_from(sample).unwrap()) / f64::from(SAMPLE_RATE)
}

#[test]
fn every_word_of_the_text_is_reported_in_order_for_both_kinds_of_voice() {
    let text = "Мама мыла раму, а папа читал газету.";
    let expected = ["Мама", "мыла", "раму", "а", "папа", "читал", "газету"];
    for settings in built([Settings::default(), dictor(), Settings { voice: Voice::Mouse, rate: Some(90), ..Settings::default() }]) {
        let (words, samples, _) = spoken(&Utterance::from_text(text), &settings);
        assert_eq!(words.iter().map(|w| &text[w.text.clone()]).collect::<Vec<_>>(), expected, "{settings:?}");
        assert!(words.iter().all(|w| w.item == 0));
        assert!(words.windows(2).all(|p| p[0].sample < p[1].sample), "{words:?}");
        assert!(words.last().unwrap().sample < samples.len() as u64);
    }
}

#[test]
fn numbers_latin_words_and_dictionary_entries_belong_to_the_word_written() {
    assert_eq!(texts("У меня 25 кошек и Windows 10.", &Settings::default()), ["У", "меня", "25", "кошек", "и", "Windows", "10"]);
    for settings in built([dictor()]) {
        assert_eq!(texts("У меня 25 кошек и Windows 10.", &settings), ["У", "меня", "25", "кошек", "и", "Windows", "10"]);
    }
    let mut engine = engine();
    engine.add_dictionary(UserDictionary::parse("NVDA=эн вэ дэ а").unwrap());
    let text = "Запусти NVDA сейчас.";
    let mut words = Vec::new();
    let mut word = |w: &WordPosition| words.push(text[w.text.clone()].to_owned());
    engine.speak(&Utterance::from_text(text), &Settings::default(), Sink::new(&mut |_: &[i16]| true).words(&mut word)).unwrap();
    assert_eq!(words, ["Запусти", "NVDA", "сейчас"]);
}

#[test]
fn a_word_starts_where_its_sound_starts() {
    for settings in built([Settings { trim: false, ..Settings::default() }, Settings { trim: false, ..dictor() }, Settings::default()]) {
        let (words, samples, _) = spoken(&Utterance::from_text("Раз. Два. Три."), &settings);
        assert_eq!(words.len(), 3, "{settings:?}");
        let window = usize::try_from(RATE / 10).unwrap();
        for w in &words[1..] {
            let at = usize::try_from(w.sample).unwrap();
            let before = loudness(&samples[at.saturating_sub(window)..at]);
            let after = loudness(&samples[at..(at + window).min(samples.len())]);
            assert!(after > before * 3.0, "{settings:?} {w:?}: {before:.0} before, {after:.0} after");
        }
    }
}

#[test]
fn positions_follow_the_tempo() {
    let text = "Один два три четыре пять шесть семь восемь.";
    let normal = spoken(&Utterance::from_text(text), &Settings::default()).0;
    let fast = spoken(&Utterance::from_text(text), &Settings { tempo: 200, ..Settings::default() }).0;
    let ratio = seconds(fast.last().unwrap().sample) / seconds(normal.last().unwrap().sample);
    assert!((0.45..0.55).contains(&ratio), "{ratio}");
}

#[test]
fn words_name_their_item_and_spelled_items_are_1_word() {
    let mut utterance = Utterance::new();
    utterance.text("Привет.").mark("m").pause(200).spell("NVDA").text("Пока, друг.");
    for settings in built([Settings::default(), dictor()]) {
        let (words, _, _) = spoken(&utterance, &settings);
        let named: Vec<(usize, std::ops::Range<usize>)> = words.iter().map(|w| (w.item, w.text.clone())).collect();
        assert_eq!(named, [(0, 0..12), (3, 0..4), (4, 0..8), (4, 10..18)], "{settings:?}");
    }
}

#[test]
fn words_come_before_the_audio_they_start_in() {
    let text = "Синхронизация слов с речью проверяется на длинной фразе из многих слов, чтобы позиции шли по порядку.";
    for settings in built([Settings::default(), dictor()]) {
        let (words, _, delivered) = spoken(&Utterance::from_text(text), &settings);
        let late = words.iter().zip(&delivered).filter(|(w, d)| w.sample < **d).count();
        if settings.voice == Voice::Dictor {
            assert!(late < words.len(), "{late}");
        } else {
            assert_eq!(late, 0);
        }
        let mut stream = Vec::new();
        let mut engine = engine();
        let mut heard = 0;
        for event in engine.start(&Utterance::from_text(text), &settings, None).unwrap() {
            match event {
                Event::Audio(samples) => heard += samples.len() as u64,
                Event::Word(word) => {
                    assert!(word.sample >= heard, "{settings:?}: {word:?} after {heard}");
                    stream.push(word);
                }
                Event::Mark { .. } => {}
            }
        }
        assert_eq!(stream, words);
    }
}

#[test]
fn stopping_ends_the_words_too() {
    let text = "Один два три четыре пять шесть семь восемь девять десять.";
    let mut words = Vec::new();
    let mut heard = 0;
    let mut audio = |s: &[i16]| {
        heard += s.len();
        heard < 8000
    };
    let mut word = |w: &WordPosition| words.push(w.sample);
    engine().speak(&Utterance::from_text(text), &Settings::default(), Sink::new(&mut audio).words(&mut word)).unwrap();
    assert!(!words.is_empty() && words.len() < 10, "{words:?}");
    assert!(words.iter().all(|&s| s < 8000 + 4096), "{words:?}");
}
