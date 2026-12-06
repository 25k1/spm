mod common;

use std::collections::HashMap;

use spm::{Engine, Outcome, Settings, Sink, Utterance, Voice, WordPosition};
use spm_testing::{audio_goldens, audio_goldens_path, corpus, sha256_hex};

fn speak(engine: &mut Engine, text: &str, settings: &Settings, track: bool, audio: &mut dyn FnMut(&[i16]) -> bool) -> Outcome {
    if !track {
        return engine.speak_text(text, settings, audio).unwrap();
    }
    let mut words: Vec<WordPosition> = Vec::new();
    let mut word = |w: &WordPosition| words.push(w.clone());
    let outcome = engine.speak(&Utterance::from_text(text), settings, Sink::new(audio).words(&mut word)).unwrap();
    assert!(
        words.windows(2).all(|pair| pair[0].sample <= pair[1].sample && pair[0].text.end <= pair[1].text.start),
        "{}: {:?}",
        text.chars().take(60).collect::<String>(),
        words.windows(2).find(|p| !(p[0].sample <= p[1].sample && p[0].text.end <= p[1].text.start)).map(|p| (
            &text[p[0].text.clone()],
            p[0].sample,
            &text[p[1].text.clone()],
            p[1].sample
        ))
    );
    assert!(words.iter().all(|w| text.is_char_boundary(w.text.start) && text.is_char_boundary(w.text.end) && !w.text.is_empty()), "{text}");
    outcome
}

#[test]
fn every_row_of_the_audio_goldens_passes() {
    check_goldens(false);
}

#[test]
fn every_row_of_the_audio_goldens_passes_while_word_positions_are_reported() {
    check_goldens(true);
}

fn check_goldens(track: bool) {
    let (header, rows) = audio_goldens();
    let record = !track && std::env::var_os("SPM_RECORD").is_some();
    let mut recorded = vec![header];
    let mut corpora: HashMap<String, Vec<String>> = HashMap::new();
    let mut engine = None;
    let mut group = String::new();
    let (mut passed, mut skipped, mut failures) = (0, 0, Vec::new());
    for row in &rows {
        let Some(voice) = Voice::from_id(&row.voice) else {
            recorded.push(row.line());
            skipped += 1;
            continue;
        };
        let key = format!("{}|{}|{}|{}|{}", row.corpus, row.voice, row.params, row.cancel_after, row.engine);
        if engine.is_none() || key != group || row.engine == "fresh" {
            engine = Some(common::engine());
            group = key;
        }
        let engine = engine.as_mut().unwrap();
        let text = &corpora.entry(row.corpus.clone()).or_insert_with(|| corpus(&row.corpus))[row.line];
        let mut settings = Settings { voice, ..Settings::default() };
        if row.params != "-" {
            for p in row.params.split(',') {
                let (k, v) = p.split_once('=').unwrap();
                settings.set(k, v.parse().unwrap()).unwrap();
            }
        }
        if row.cancel_after != "-" {
            let stop: usize = row.cancel_after.parse().unwrap();
            let mut n = 0;
            speak(engine, text, &settings, track, &mut |x: &[i16]| {
                n += x.len();
                n < stop
            });
        }
        let mut out = Vec::new();
        let outcome = speak(engine, text, &settings, track, &mut |x: &[i16]| {
            out.extend_from_slice(x);
            true
        });
        let digest_now = sha256_hex(&out);
        recorded.push(if row.check == "completes" { row.line() } else { row.with_audio(out.len(), &digest_now) });
        let exact = out.len().to_string() == row.samples && digest_now == row.sha256;
        if outcome == Outcome::Completed && (row.check == "completes" || exact) {
            passed += 1;
        } else {
            failures.push(format!("{}:{} {} {}: {} samples, expected {}", row.corpus, row.line, row.voice, row.params, out.len(), row.samples));
        }
    }
    if record {
        assert_eq!(skipped, 0, "recording needs every voice");
        std::fs::write(audio_goldens_path(), recorded.join("\n") + "\n").unwrap();
        return;
    }
    assert!(failures.is_empty(), "{passed} passed, {} failed: {:?}", failures.len(), &failures[..failures.len().min(10)]);
    assert_eq!(passed + skipped, 880);
    assert_eq!(skipped == 0, cfg!(all(feature = "builtin", feature = "dictor")));
    assert!(passed > 0);
}
