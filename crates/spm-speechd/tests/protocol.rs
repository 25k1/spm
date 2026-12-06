use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use spm::{Engine, Resources, Sink, Utterance};
use spm_speechd::config::Config;
use spm_speechd::speech::{Kind, Params, plan};

const LONG: &str = "Раз два три четыре пять шесть семь восемь девять десять. ";

#[derive(Debug, Default)]
struct Spoken {
    samples: Vec<i16>,
    events: Vec<String>,
}

impl Spoken {
    fn marks(&self) -> Vec<&str> {
        self.events.iter().filter_map(|e| e.strip_prefix("mark ")).collect()
    }
}

enum Event {
    Audio(Vec<i16>),
    Other(String),
}

struct Module {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

fn decoded(escaped: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(escaped.len());
    let mut bytes = escaped.iter();
    while let Some(&byte) = bytes.next() {
        if byte == 0x7d {
            out.push(bytes.next().unwrap() ^ 0x20);
        } else {
            out.push(byte);
        }
    }
    out
}

impl Module {
    fn start(config: Option<&Path>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sd_spm"));
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if let Some(config) = config {
            command.arg(config);
        }
        let mut child = command.spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self { child, input, output }
    }

    fn ready() -> Self {
        let mut module = Self::start(Some(&fresh()));
        assert_eq!(module.ask("INIT"), ["299-Speaking Mouse 0.1.0", "299 OK LOADED SUCCESSFULLY"]);
        assert_eq!(module.ask("AUDIO"), ["207 OK RECEIVING AUDIO SETTINGS"]);
        assert_eq!(module.ask("audio_output_method=server\n."), ["203 OK AUDIO INITIALIZED"]);
        module
    }

    fn send(&mut self, text: &str) {
        self.input.write_all(text.as_bytes()).unwrap();
        self.input.write_all(b"\n").unwrap();
        self.input.flush().unwrap();
    }

    fn line(&mut self) -> Vec<u8> {
        let mut line = Vec::new();
        assert_ne!(self.output.read_until(b'\n', &mut line).unwrap(), 0, "the module closed its output");
        line.pop();
        line
    }

    fn reply(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        loop {
            let line = String::from_utf8(self.line()).unwrap();
            let last = line.as_bytes().get(3) == Some(&b' ');
            lines.push(line);
            if last {
                return lines;
            }
        }
    }

    fn ask(&mut self, text: &str) -> Vec<String> {
        self.send(text);
        self.reply()
    }

    fn set(&mut self, settings: &str) -> Vec<String> {
        assert_eq!(self.ask("SET"), ["203 OK RECEIVING SETTINGS"]);
        self.ask(&format!("{settings}\n."))
    }

    fn message(&mut self, command: &str, text: &str) -> Vec<String> {
        assert_eq!(self.ask(command), ["202 OK RECEIVING MESSAGE"]);
        self.ask(&format!("{text}\n."))
    }

    fn event(&mut self) -> Event {
        let line = self.line();
        if line.starts_with(b"705-") {
            let mut count = 0;
            let mut header = line;
            loop {
                if let Some(rest) = header.strip_prefix(b"705-num_samples=") {
                    count = std::str::from_utf8(rest).unwrap().parse::<usize>().unwrap();
                }
                if let Some(data) = header.strip_prefix(b"705-AUDIO\0") {
                    let bytes = decoded(data);
                    assert_eq!(bytes.len(), count * 2);
                    assert_eq!(self.line(), b"705 AUDIO");
                    return Event::Audio(bytes.chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect());
                }
                header = self.line();
            }
        }
        let line = String::from_utf8(line).unwrap();
        if let Some(name) = line.strip_prefix("700-") {
            assert_eq!(String::from_utf8(self.line()).unwrap(), "700 INDEX MARK");
            return Event::Other(format!("mark {name}"));
        }
        if let Some(name) = line.strip_prefix("706-") {
            assert_eq!(String::from_utf8(self.line()).unwrap(), "706 ICON");
            return Event::Other(format!("icon {name}"));
        }
        Event::Other(line)
    }

    fn until_end(&mut self, mut on_audio: impl FnMut(&mut Self, usize)) -> Spoken {
        let mut spoken = Spoken::default();
        let mut pieces = 0;
        loop {
            let event = match self.event() {
                Event::Audio(samples) => {
                    spoken.samples.extend(samples);
                    pieces += 1;
                    on_audio(self, pieces);
                    continue;
                }
                Event::Other(event) => event,
            };
            let end = matches!(event.as_str(), "702 END" | "703 STOP" | "704 PAUSE");
            spoken.events.push(event);
            if end {
                return spoken;
            }
        }
    }

    fn speak(&mut self, command: &str, text: &str) -> Spoken {
        assert_eq!(self.message(command, text), ["200 OK SPEAKING"]);
        self.until_end(|_, _| {})
    }

    fn quit(mut self) {
        assert_eq!(self.ask("QUIT"), ["210 OK QUIT"]);
        assert!(self.child.wait().unwrap().success());
    }
}

fn fresh() -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("speechd-fresh");
    std::fs::create_dir_all(&folder).unwrap();
    let config = folder.join("spm.conf");
    std::fs::write(&config, "SpmSetting \"fresh=1\"\n").unwrap();
    config
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn expected(kind: Kind, text: &str, params: &Params) -> Vec<i16> {
    let mut engine = Engine::new(Resources::embedded().unwrap());
    let config = Config::load(Some(&fresh())).unwrap();
    let plan = plan(kind, text, params, &config, &engine).unwrap();
    let mut samples = Vec::new();
    let mut audio = |chunk: &[i16]| {
        samples.extend_from_slice(chunk);
        true
    };
    engine.speak(&plan.utterance, &plan.settings, Sink::new(&mut audio)).unwrap();
    samples
}

fn peak(samples: &[i16]) -> i32 {
    samples.iter().map(|s| i32::from(*s).abs()).max().unwrap_or(0)
}

#[test]
fn commands_are_answered_like_a_speech_dispatcher_module() {
    let mut module = Module::ready();
    let voices = module.ask("LIST VOICES");
    let count = spm::Voice::all().len();
    assert_eq!(voices.len(), count + 1);
    assert_eq!(voices[2], "200-Петрович\tru-RU\tnone");
    assert_eq!(voices[count], "200 OK VOICE LIST SENT");
    assert_eq!(module.ask("LIST VOICES ru").len(), count + 1);
    assert_eq!(module.ask("LIST VOICES RU-ru none").len(), count + 1);
    assert_eq!(module.ask("LIST VOICES en"), ["304 CANT LIST VOICES"]);
    assert_eq!(module.ask("LIST VOICES ru male"), ["304 CANT LIST VOICES"]);
    assert_eq!(module.ask("AUDIO"), ["207 OK RECEIVING AUDIO SETTINGS"]);
    assert_eq!(module.ask("audio_output_method=pulse\naudio_pulse_device=default\n."), ["303 ERROR INVALID PARAMETER OR VALUE"]);
    assert_eq!(module.ask("LOGLEVEL"), ["207 OK RECEIVING LOGLEVEL SETTINGS"]);
    assert_eq!(module.ask("log_level=3\n."), ["203 OK LOGLEVEL SET"]);
    assert_eq!(module.ask("DEBUG OFF"), ["200 OK DEBUGGING OFF"]);
    assert_eq!(module.ask("DEBUG"), ["302 ERROR BAD SYNTAX"]);
    assert_eq!(module.ask("HELLO"), ["300 ERR UNKNOWN COMMAND"]);
    assert_eq!(module.set("rate=10\npitch=-20\npitch_range=0\nvolume=100\npunctuation_mode=most\nspelling_mode=off\ncap_let_recogn=none\nvoice=male1\nlanguage=ru\nsynthesis_voice=NULL"), ["203 OK SETTINGS RECEIVED"]);
    for wrong in ["rate=101", "pitch=high", "volume=-101", "punctuation_mode=many", "spelling_mode=yes", "cap_let_recogn=beep", "voice=robot", "colour=red"] {
        assert_eq!(module.set(wrong), ["303 ERROR INVALID PARAMETER OR VALUE"], "{wrong}");
    }
    assert_eq!(module.set("rate"), ["302 ERROR BAD SYNTAX"]);
    assert_eq!(module.message("SPEAK", ""), ["301 ERROR CANT SPEAK"]);
    assert_eq!(module.message("SPEAK", "<speak>раз"), ["301 ERROR CANT SPEAK"]);
    assert_eq!(module.message("CHAR", "а\nб"), ["305 DATA MORE THAN ONE LINE"]);
    module.quit();
}

#[test]
fn a_message_gives_the_audio_of_the_golden_files() {
    let row = spm_testing::first_golden();
    let mut module = Module::ready();
    assert_eq!(module.set(&format!("synthesis_voice={}", row.voice)), ["203 OK SETTINGS RECEIVED"]);
    let spoken = module.speak("SPEAK", &format!("<speak>{}</speak>", escaped(&row.text())));
    assert_eq!(spoken.events, ["701 BEGIN", "702 END"]);
    assert_eq!(spoken.samples.len().to_string(), row.samples);
    assert_eq!(spm_testing::sha256_hex(&spoken.samples), row.sha256);
    module.quit();
}

#[test]
fn marks_and_settings_shape_the_speech() {
    let mut module = Module::ready();
    let ssml = "<speak><mark name=\"a\"/>раз два<mark name=\"b\"/> три <mark name=\"c\"/></speak>";
    let plain = module.speak("SPEAK", ssml);
    assert_eq!(plain.marks(), ["a", "b", "c"]);
    assert_eq!(plain.events.first().map(String::as_str), Some("701 BEGIN"));
    assert_eq!(plain.samples, expected(Kind::Text, ssml, &Params::default()));
    let text = format!("<speak>{}</speak>", LONG.repeat(2));
    let normal = module.speak("SPEAK", &text).samples;
    let settings = "rate=50\npitch=40\nvolume=-50\nsynthesis_voice=captain";
    assert_eq!(module.set(settings), ["203 OK SETTINGS RECEIVED"]);
    let mut params = Params::default();
    for line in settings.lines() {
        let (name, value) = line.split_once('=').unwrap();
        params.set(name, value).unwrap();
    }
    let changed = module.speak("SPEAK", &text).samples;
    assert_eq!(changed, expected(Kind::Text, &text, &params));
    assert!(changed.len() * 10 < normal.len() * 9, "{} {}", changed.len(), normal.len());
    assert_eq!(module.set("rate=-50\npitch=0\nvolume=-50\nsynthesis_voice=NULL\nvoice=male1"), ["203 OK SETTINGS RECEIVED"]);
    let slow = module.speak("SPEAK", &text).samples;
    assert!(slow.len() * 10 > normal.len() * 11, "{} {}", slow.len(), normal.len());
    assert!(peak(&slow) * 10 < peak(&normal) * 6);
    assert_eq!(module.set("rate=0\nvolume=0\nspelling_mode=on"), ["203 OK SETTINGS RECEIVED"]);
    let spelled = module.speak("SPEAK", "<speak>кот</speak>").samples;
    assert_eq!(module.set("spelling_mode=off"), ["203 OK SETTINGS RECEIVED"]);
    assert_ne!(spelled, module.speak("SPEAK", "<speak>кот</speak>").samples);
    assert_eq!(spelled, expected(Kind::Char, "кот", &Params::default()));
    module.quit();
}

#[test]
fn stop_and_pause_end_speech_early() {
    let mut module = Module::ready();
    let text = format!("<speak>{}</speak>", LONG.repeat(20));
    let whole = expected(Kind::Text, &text, &Params::default()).len();
    assert_eq!(module.message("SPEAK", &text), ["200 OK SPEAKING"]);
    let stopped = module.until_end(|module, pieces| {
        if pieces == 1 {
            module.send("STOP");
        }
    });
    assert_eq!(stopped.events.last().map(String::as_str), Some("703 STOP"));
    assert!(stopped.samples.len() * 4 < whole, "{} {whole}", stopped.samples.len());
    assert_eq!(module.speak("SPEAK", "<speak>раз</speak>").events.last().map(String::as_str), Some("702 END"));
    let phrases = format!("<speak>{LONG}<mark name=\"__spd_1\"/>{LONG}<mark name=\"__spd_2\"/>{LONG}</speak>");
    let phrase = expected(Kind::Text, &format!("<speak>{LONG}</speak>"), &Params::default()).len();
    assert_eq!(module.message("SPEAK", &phrases), ["200 OK SPEAKING"]);
    let paused = module.until_end(|module, pieces| {
        if pieces == 1 {
            module.send("PAUSE");
        }
    });
    assert_eq!(paused.marks(), ["__spd_1"]);
    assert_eq!(paused.events.last().map(String::as_str), Some("704 PAUSE"));
    assert!(paused.samples.len() < phrase + phrase / 4, "{} {phrase}", paused.samples.len());
    let resumed = module.speak("SPEAK", &format!("<speak>{LONG}<mark name=\"__spd_2\"/>раз</speak>"));
    assert_eq!(resumed.marks(), ["__spd_2"]);
    assert_eq!(resumed.events.last().map(String::as_str), Some("702 END"));
    module.quit();
}

#[test]
fn a_message_while_speaking_is_refused() {
    let mut module = Module::ready();
    assert_eq!(module.message("SPEAK", &format!("<speak>{}</speak>", LONG.repeat(10))), ["200 OK SPEAKING"]);
    module.send("SPEAK");
    let mut replies = Vec::new();
    let spoken = module.until_end(|module, pieces| {
        if pieces == 1 {
            module.send("раз\n.");
        }
    });
    replies.extend(spoken.events.iter().filter(|e| e.starts_with("20") || e.starts_with("30")).cloned());
    assert_eq!(replies, ["202 OK RECEIVING MESSAGE", "301 ERROR CANT SPEAK"]);
    module.quit();
}

#[test]
fn characters_keys_and_sound_icons() {
    let mut module = Module::ready();
    let letter = module.speak("CHAR", "а");
    assert_eq!(letter.samples, expected(Kind::Char, "а", &Params::default()));
    assert_eq!(letter.events, ["701 BEGIN", "702 END"]);
    let capital = module.speak("CHAR", "А");
    assert_eq!(capital.events, ["701 BEGIN", "702 END"]);
    assert_eq!(module.set("cap_let_recogn=icon"), ["203 OK SETTINGS RECEIVED"]);
    assert_eq!(module.speak("CHAR", "А").events, ["701 BEGIN", "icon capital", "702 END"]);
    assert_eq!(module.speak("CHAR", "а").events, ["701 BEGIN", "702 END"]);
    assert_eq!(module.set("cap_let_recogn=spell"), ["203 OK SETTINGS RECEIVED"]);
    assert!(module.speak("CHAR", "А").samples.len() > capital.samples.len() * 2);
    let space = module.speak("CHAR", "space").samples;
    assert_eq!(space, expected(Kind::Key, "space", &Params::default()));
    assert_eq!(space, module.speak("KEY", "space").samples);
    let shift = module.speak("KEY", "shift_a").samples;
    assert!(shift.len() > letter.samples.len());
    assert_ne!(module.speak("KEY", "kp-enter").samples, []);
    assert_ne!(module.speak("KEY", "f12").samples, []);
    let icon = module.speak("SOUND_ICON", "message");
    assert_eq!(icon.events, ["701 BEGIN", "icon message", "702 END"]);
    assert_eq!(icon.samples, []);
    module.quit();
}

#[test]
fn the_configuration_file_sets_the_defaults() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("speechd-config");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("words.dic"), "пока=привет\n").unwrap();
    let config = folder.join("spm.conf");
    std::fs::write(&config, "# Speaking Mouse\nSpmVoice \"captain\"\nSpmSetting \"trim=0\"\nSpmVoiceType male2 mouse\nSpmDictionary words.dic\n").unwrap();
    let mut module = Module::start(Some(&config));
    assert_eq!(module.ask("INIT")[1], "299 OK LOADED SUCCESSFULLY");
    let parsed = Config::load(Some(&config)).unwrap();
    let mut engine = Engine::new(Resources::embedded().unwrap());
    for dictionary in parsed.load_dictionaries().unwrap() {
        engine.add_dictionary(dictionary);
    }
    let mut samples = Vec::new();
    let mut audio = |chunk: &[i16]| {
        samples.extend_from_slice(chunk);
        true
    };
    engine.speak(&Utterance::from_text("привет"), &parsed.settings, Sink::new(&mut audio)).unwrap();
    assert_eq!(module.speak("SPEAK", "<speak>пока</speak>").samples, samples);
    assert_eq!(module.set("voice=male2"), ["203 OK SETTINGS RECEIVED"]);
    let mouse = module.speak("SPEAK", "<speak>пока</speak>").samples;
    assert_ne!(mouse, samples);
    module.quit();

    std::fs::write(&config, "SpmVoice nobody\n").unwrap();
    let mut module = Module::start(Some(&config));
    let reply = module.ask("INIT");
    assert_eq!(reply, [format!("399-{}: line 1: unknown voice nobody", config.display()), "399 ERR CANT INIT MODULE".to_owned()]);
    assert!(!module.child.wait().unwrap().success());
}

#[test]
fn configuration_errors_name_the_line() {
    let folder = Path::new("/etc/speech-dispatcher/modules");
    let parse = |text: &str| Config::parse(text, folder);
    assert_eq!(parse("SpmColour red").unwrap_err(), "line 1: unknown option SpmColour");
    assert_eq!(parse("\nSpmVoice").unwrap_err(), "line 2: SpmVoice takes 1 value");
    assert_eq!(parse("SpmVoiceType male1").unwrap_err(), "line 1: SpmVoiceType takes 2 values");
    assert_eq!(parse("SpmVoiceType robot dictor").unwrap_err(), "line 1: unknown voice type robot");
    assert_eq!(parse("SpmSetting \"rate=101\"").unwrap_err(), "line 1: setting rate is 101, outside 0..100");
    assert_eq!(parse("SpmVoice \"dictor").unwrap_err(), "line 1: a quote is not closed");
    let config = parse("SpmVoice Капитан # the default\nSpmDictionary \"my words.dic\"\nSpmDictionary /usr/share/words.dic\nSpmCapitalWord большая").unwrap();
    assert_eq!(config.settings.voice, spm::Voice::Captain);
    assert_eq!(config.dictionaries, [folder.join("my words.dic"), PathBuf::from("/usr/share/words.dic")]);
    assert_eq!(config.capital, "большая");
    assert_eq!(Config::load(Some(Path::new("/nonexistent/spm.conf"))).unwrap().settings, spm::Settings::default());
}
