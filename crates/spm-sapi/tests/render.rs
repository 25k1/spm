use spm::{Engine, Resources, Settings, Voice};
use spmsapi::render::{Actions, CHUNK, Happening, Site, speak};
use spmsapi::speech::{Action, Fragment};

#[derive(Default)]
struct Fake {
    pcm: Vec<i16>,
    happenings: Vec<Happening>,
    rate: i32,
    volume: u32,
    skip: Option<(usize, i32)>,
    skipped: Vec<i32>,
    abort_at: Option<usize>,
    rate_at: Option<(usize, i32)>,
    volume_at: Option<(usize, u32)>,
}

impl Fake {
    fn new() -> Self {
        Self { volume: 100, ..Self::default() }
    }

    fn words(&self, text: &str) -> Vec<String> {
        let units: Vec<u16> = text.encode_utf16().collect();
        self.happenings
            .iter()
            .filter_map(|h| match h {
                Happening::Word { offset, length, .. } => Some(String::from_utf16_lossy(&units[*offset as usize..(*offset + *length) as usize])),
                _ => None,
            })
            .collect()
    }

    fn sentences(&self) -> usize {
        self.happenings.iter().filter(|h| matches!(h, Happening::Sentence { .. })).count()
    }
}

impl Site for Fake {
    fn actions(&mut self) -> Actions {
        let at = self.pcm.len();
        Actions::default()
            .with(Actions::ABORT, self.abort_at.is_some_and(|a| at >= a))
            .with(Actions::SKIP, self.skip.is_some_and(|(a, _)| at >= a))
            .with(Actions::RATE, self.rate_at.is_some_and(|(a, _)| at >= a))
            .with(Actions::VOLUME, self.volume_at.is_some_and(|(a, _)| at >= a))
    }

    fn rate(&mut self) -> i32 {
        if let Some((at, rate)) = self.rate_at
            && self.pcm.len() >= at
        {
            (self.rate, self.rate_at) = (rate, None);
        }
        self.rate
    }

    fn volume(&mut self) -> u32 {
        if let Some((at, volume)) = self.volume_at
            && self.pcm.len() >= at
        {
            (self.volume, self.volume_at) = (volume, None);
        }
        self.volume
    }

    fn skip(&mut self) -> i32 {
        self.skip.map_or(0, |(_, count)| count)
    }

    fn skipped(&mut self, count: i32) {
        self.skip = None;
        self.skipped.push(count);
    }

    fn write(&mut self, pcm: &[i16]) -> bool {
        assert!(pcm.len() <= CHUNK);
        self.pcm.extend_from_slice(pcm);
        true
    }

    fn happen(&mut self, happening: Happening) {
        self.happenings.push(happening);
    }
}

fn engine() -> Engine {
    Engine::new(Resources::embedded().unwrap())
}

fn settings() -> Settings {
    Settings { voice: Voice::Petrovich, ..Settings::default() }
}

const TEXT: &str = "Первое предложение здесь. Второе предложение тут! Третье, последнее.";

#[test]
fn a_golden_row_comes_out_exactly_through_a_site() {
    let row = spm_testing::first_golden();
    let settings = Settings { voice: Voice::from_id(&row.voice).unwrap(), ..Settings::default() };
    let mut site = Fake::new();
    speak(&mut engine(), &[Fragment::speak(&row.text())], &settings, &mut site).unwrap();
    assert_eq!(site.pcm.len().to_string(), row.samples);
    assert_eq!(spm_testing::sha256_hex(&site.pcm), row.sha256);
}

#[test]
fn words_sentences_and_bookmarks_come_in_order_with_their_text() {
    let fragments = [
        Fragment { offset: 3, ..Fragment::speak("Раз два.") },
        Fragment { action: Action::Bookmark, offset: 30, ..Fragment::speak("42") },
        Fragment { offset: 40, ..Fragment::speak("Три 15 четыре.") },
    ];
    let source = format!("{:3}{:27}{:10}{}", "", fragments[0].text, "", fragments[2].text);
    let mut site = Fake::new();
    speak(&mut engine(), &fragments, &settings(), &mut site).unwrap();
    assert_eq!(site.words(&source), ["Раз", "два", "Три", "15", "четыре"]);
    assert_eq!(site.sentences(), 2);
    let samples: Vec<u64> = site
        .happenings
        .iter()
        .map(|h| match h {
            Happening::Sentence { sample, .. } | Happening::Word { sample, .. } | Happening::Bookmark { sample, .. } => *sample,
        })
        .collect();
    assert!(samples.is_sorted(), "{samples:?}");
    assert!(samples.last().is_some_and(|&s| s < site.pcm.len() as u64));
    let bookmark = site.happenings.iter().position(|h| *h == Happening::Bookmark { sample: samples[3], name: "42".into() });
    assert_eq!(bookmark, Some(3));
}

#[test]
fn a_faster_rate_is_shorter_and_a_rate_change_starts_with_the_next_sentence() {
    let length = |rate: i32| {
        let mut site = Fake { rate, ..Fake::new() };
        speak(&mut engine(), &[Fragment::speak(TEXT)], &settings(), &mut site).unwrap();
        site.pcm.len()
    };
    let (slow, plain, fast) = (length(-5), length(0), length(5));
    assert!(slow > plain && plain > fast, "{slow} {plain} {fast}");
    let mut site = Fake { rate_at: Some((CHUNK, 5)), ..Fake::new() };
    speak(&mut engine(), &[Fragment::speak(TEXT)], &settings(), &mut site).unwrap();
    assert_eq!(site.words(TEXT).len(), 8);
    assert_eq!(site.sentences(), 3);
    assert!(site.pcm.len() < plain && site.pcm.len() > fast, "{} {plain} {fast}", site.pcm.len());
}

#[test]
fn abort_stops_at_once() {
    let mut site = Fake { abort_at: Some(3 * CHUNK), ..Fake::new() };
    speak(&mut engine(), &[Fragment::speak(TEXT)], &settings(), &mut site).unwrap();
    assert_eq!(site.pcm.len(), 3 * CHUNK);
}

#[test]
fn skipping_moves_by_sentences_and_reports_how_far() {
    let mut site = Fake { skip: Some((CHUNK, 1)), ..Fake::new() };
    speak(&mut engine(), &[Fragment::speak(TEXT)], &settings(), &mut site).unwrap();
    assert_eq!(site.skipped, [1]);
    assert_eq!(site.words(TEXT), ["Первое", "Второе", "предложение", "тут", "Третье", "последнее"]);
    let mut site = Fake { skip: Some((CHUNK, 5)), ..Fake::new() };
    speak(&mut engine(), &[Fragment::speak(TEXT)], &settings(), &mut site).unwrap();
    assert_eq!(site.skipped, [3]);
    let mut site = Fake { skip: Some((CHUNK, -2)), ..Fake::new() };
    speak(&mut engine(), &[Fragment::speak(TEXT)], &settings(), &mut site).unwrap();
    assert_eq!(site.skipped, [0]);
    assert_eq!(site.words(TEXT)[..2], ["Первое", "Первое"]);
}

#[test]
fn a_volume_change_scales_the_samples_from_then_on() {
    let mut plain = Fake::new();
    speak(&mut engine(), &[Fragment::speak(TEXT)], &settings(), &mut plain).unwrap();
    let mut site = Fake { volume_at: Some((CHUNK * 4, 50)), ..Fake::new() };
    speak(&mut engine(), &[Fragment::speak(TEXT)], &settings(), &mut site).unwrap();
    assert_eq!(site.pcm.len(), plain.pcm.len());
    let change = site.pcm.iter().zip(&plain.pcm).position(|(a, b)| a != b).unwrap();
    assert!((CHUNK * 4..CHUNK * 5).contains(&change), "{change}");
    assert!(site.pcm[change..].iter().zip(&plain.pcm[change..]).all(|(&a, &b)| i32::from(a) == i32::from(b) * 50 / 100));
}
