use std::path::PathBuf;
use std::process::{Command, Output};

fn pack() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/speakingmouse.spmres"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(program: &str, args: &[&str]) -> Output {
    let path = match program {
        "spm-say" => env!("CARGO_BIN_EXE_spm-say"),
        "spm-unpack" => env!("CARGO_BIN_EXE_spm-unpack"),
        _ => env!("CARGO_BIN_EXE_spm-bench"),
    };
    Command::new(path).arg("-p").arg(pack()).args(args).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn spm_say_writes_a_wav_file() {
    let out = scratch("say").join("say.wav");
    let r = run("spm-say", &["-v", "mouse", "-s", "rate=70", "-s", "stress=off", "-o", out.to_str().unwrap(), "Привет, мир!"]);
    assert!(r.status.success(), "{}", text(&r.stderr));
    let wav = std::fs::read(&out).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(&wav[8..16], b"WAVEfmt ");
    assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 22050);
    assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize, wav.len() - 44);
    assert!(wav.len() > 44 + 22050);
    assert!(text(&r.stderr).ends_with(" s\n"));
}

#[test]
fn spm_say_writes_raw_pcm_to_standard_output_like_the_wav_data() {
    let out = scratch("raw").join("say.wav");
    run("spm-say", &["-o", out.to_str().unwrap(), "Раз два"]);
    let raw = run("spm-say", &["-o", "-", "Раз два"]);
    assert!(raw.status.success());
    assert_eq!(raw.stdout, std::fs::read(&out).unwrap()[44..]);
}

#[test]
fn spm_say_reports_ssml_marks() {
    let out = scratch("ssml").join("ssml.wav");
    let r = run("spm-say", &["--ssml", "--marks", "-o", out.to_str().unwrap(), "Раз <mark name=\"m\"/>два"]);
    assert!(r.status.success());
    assert!(text(&r.stderr).starts_with("mark m at 0."), "{}", text(&r.stderr));
}

#[test]
fn spm_say_prints_stress() {
    let r = run("spm-say", &["--stress", "мама мыла раму"]);
    assert!(r.status.success());
    assert_eq!(text(&r.stdout), "ма'ма мы'ла ра'му\n");
}

#[test]
fn spm_say_rejects_bad_settings_and_options() {
    let r = run("spm-say", &["-s", "speed=15", "текст"]);
    assert_eq!(r.status.code(), Some(2));
    assert_eq!(text(&r.stderr), "spm-say: setting speed is 15, outside 0..14; see --settings\n");
    let r = run("spm-say", &["-v", "nobody", "текст"]);
    assert_eq!(r.status.code(), Some(2));
    assert_eq!(text(&r.stderr), "spm-say: unknown voice \"nobody\"; see --voices\n");
    assert_eq!(run("spm-say", &["--log", "loud", "x"]).status.code(), Some(2));
    assert_eq!(run("spm-say", &["--unknown"]).status.code(), Some(2));
    let r = run("spm-say", &["--ssml", "<a>"]);
    assert_eq!(r.status.code(), Some(1));
    assert_eq!(text(&r.stderr), "spm-say: SSML: <a> is not closed\n");
}

#[test]
fn spm_say_lists_voices_and_settings() {
    let voices = text(&run("spm-say", &["--voices"]).stdout);
    let (count, last) = if spm::Voice::Dictor.is_built() { (11, "10  dictor") } else { (10, " 9  captain") };
    assert_eq!(voices.lines().count(), count);
    assert!(voices.lines().last().unwrap().starts_with(last));
    let settings = text(&run("spm-say", &["--settings"]).stdout);
    assert_eq!(settings.lines().count(), 18);
    assert!(settings.starts_with(&format!("{:<15} {:<9} default 2 ", "voice", format!("0..{}", count - 1))));
}

#[test]
fn spm_unpack_lists_prints_and_writes_sections() {
    let list = run("spm-unpack", &[]);
    assert!(list.status.success());
    let list = text(&list.stdout);
    assert!(list.lines().last().unwrap().ends_with(" sections, 2260940 bytes"), "{list}");
    let section = run("spm-unpack", &["-s", "dictor.records.vowels"]);
    assert!(section.status.success());
    assert_ne!(section.stdout.len(), 0);
    let missing = run("spm-unpack", &["-s", "nothing"]);
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(text(&missing.stderr), "spm-unpack: no section nothing; run without --section to list them\n");
    let dir = scratch("unpack");
    let r = run("spm-unpack", &["-o", dir.to_str().unwrap()]);
    assert!(r.status.success());
    let sections = list.lines().count() - 1;
    let bins = std::fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "bin")).count();
    assert_eq!(bins, sections);
    assert_eq!(run("spm-unpack", &["-o", "x", "-s", "y"]).status.code(), Some(2));
}

#[test]
fn spm_bench_runs_with_stops_and_a_sweep() {
    let r = run("spm-bench", &["-n", "3", "--sweep", "5", "--stop-after", "100", "Мама мыла раму, а папа читал газету."]);
    assert!(r.status.success(), "{}", text(&r.stdout));
    let out = text(&r.stdout);
    assert!(out.starts_with("resources loaded in "));
    assert_eq!(out.lines().filter(|l| l.starts_with("sweep ")).count(), 5);
    assert!(out.contains("run 0: stopped"));
    assert!(out.lines().last().unwrap().starts_with("2 full runs: "));
    assert_eq!(run("spm-bench", &[]).status.code(), Some(2));
}
