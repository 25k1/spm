#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::process::ExitCode;

use clap::Parser;
use spm::{AssignError, Engine, Settings, Sink, UserDictionary, Utterance, parse_log_level, parse_ssml};
use spm_tools::{Failure, PACK_HELP, default_pack, finish, log_to_stderr, raw, read_text, seconds, settings_from, wav, write_stdout};

#[expect(clippy::struct_excessive_bools)]
#[derive(Debug, Parser)]
#[command(
    name = "spm-say",
    version,
    about = "Speaks the text (or the --file, or standard input when neither is given) into a WAV file.",
    disable_version_flag = true,
    disable_help_flag = true
)]
struct Options {
    #[arg(short, long, value_name = "FILE", default_value = "out.wav", help = "WAV file to write; - writes raw 16-bit PCM to standard output")]
    output: String,
    #[arg(short, long, value_name = "FILE", help = "read the text from FILE; - reads standard input")]
    file: Option<String>,
    #[arg(short, long, value_name = "FILE", help = PACK_HELP)]
    pack: Option<std::path::PathBuf>,
    #[arg(short, long, value_name = "VOICE", help = "voice by id, Russian name or number")]
    voice: Option<String>,
    #[arg(
        short = 's',
        long = "set",
        value_name = "NAME=VALUE",
        help = "set any engine setting; booleans take on/off; an empty value or \"default\" resets it"
    )]
    settings: Vec<String>,
    #[arg(short = 'd', long = "dictionary", value_name = "FILE", help = "apply a user dictionary; may be repeated, applied in order")]
    dictionaries: Vec<String>,
    #[arg(long, conflicts_with = "spell", help = "the text is SSML")]
    ssml: bool,
    #[arg(long, help = "spell the text character by character")]
    spell: bool,
    #[arg(long, help = "print the text with stress marks instead of speaking it")]
    stress: bool,
    #[arg(long, help = "print each mark with its time")]
    marks: bool,
    #[arg(long, value_name = "LEVEL", help = "print engine messages at LEVEL and above (trace, debug, info, warning, error or off)")]
    log: Option<String>,
    #[arg(long, help = "list the voices")]
    voices: bool,
    #[arg(long = "settings", help = "list the settings with their ranges and defaults")]
    list_settings: bool,
    #[arg(long, action = clap::ArgAction::Version, help = "print the version")]
    version: (),
    #[arg(short, long, action = clap::ArgAction::Help, help = "show this help")]
    help: (),
    #[arg(value_name = "TEXT", help = "the text to speak, joined with spaces")]
    text: Vec<String>,
}

fn settings(o: &Options) -> Result<Settings, Failure> {
    settings_from(o.voice.as_deref(), &o.settings).map_err(|e| {
        let hint = if matches!(e, AssignError::UnknownVoice(_)) { "--voices" } else { "--settings" };
        Failure::Usage(format!("{e}; see {hint}"))
    })
}

fn utterance(o: &Options, text: &str) -> Result<Utterance, Failure> {
    if o.ssml {
        return parse_ssml(text).map_err(|e| Failure::Runtime(format!("SSML: {e}")));
    }
    if o.spell {
        let mut u = Utterance::new();
        u.spell(text);
        return Ok(u);
    }
    Ok(Utterance::from_text(text))
}

fn run(o: &Options) -> Result<(), Failure> {
    if o.voices {
        spm_tools::print_voices();
        return Ok(());
    }
    if o.list_settings {
        spm_tools::print_settings();
        return Ok(());
    }
    let settings = settings(o)?;
    if let Some(level) = &o.log {
        log_to_stderr(parse_log_level(level).ok_or_else(|| Failure::Usage(format!("unknown log level {level}")))?);
    }
    let source = match (&o.file, o.text.is_empty()) {
        (Some(_), false) => return Err(Failure::Usage("give the text either as arguments or with --file, not both".into())),
        (Some(file), true) => Some(file.as_str()),
        (None, true) => Some("-"),
        (None, false) => None,
    };
    let text = match source {
        Some(file) => read_text(file)?,
        None => o.text.join(" "),
    };
    let mut engine = Engine::open(&o.pack.clone().unwrap_or_else(default_pack)).map_err(Failure::runtime)?;
    if o.stress {
        spm_tools::out!("{}", engine.stress(&text));
        return Ok(());
    }
    for file in &o.dictionaries {
        engine.add_dictionary(UserDictionary::load(file.as_ref()).map_err(Failure::runtime)?);
    }
    let samples = RefCell::new(Vec::new());
    let mut audio = |s: &[i16]| {
        samples.borrow_mut().extend_from_slice(s);
        true
    };
    let mut mark = |name: &str, at: u64| {
        if o.marks {
            eprintln!("mark {name} at {:.3} s", seconds(usize::try_from(at).unwrap_or(usize::MAX)));
        }
    };
    engine.speak(&utterance(o, &text)?, &settings, Sink::new(&mut audio).marks(&mut mark)).map_err(Failure::runtime)?;
    let samples = samples.into_inner();
    if o.output == "-" {
        return write_stdout(&raw(&samples));
    }
    std::fs::write(&o.output, wav(&samples)).map_err(|_| Failure::Runtime(format!("cannot write {}", o.output)))?;
    eprintln!("{}: {:.2} s", o.output, seconds(samples.len()));
    Ok(())
}

fn main() -> ExitCode {
    finish("spm-say", run(&Options::parse()))
}
