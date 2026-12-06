use std::cell::Cell;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use spm::{Engine, Outcome, Resources, Sink, StopHandle, VERSION, Voice};

use crate::config::Config;
use crate::logger;
use crate::protocol::{AUDIO_PIECE, Output, audio_event, icon_event, mark_event, read_block, read_line};
use crate::speech::{Kind, Params, plan};

const LANGUAGE: &str = "ru-RU";
const VARIANT: &str = "none";
const PAUSE_MARK: &str = "__spd_";
const BAD_SYNTAX: &str = "302 ERROR BAD SYNTAX";
const BAD_PARAM: &str = "303 ERROR INVALID PARAMETER OR VALUE";
const CANT_SPEAK: &str = "301 ERROR CANT SPEAK";

#[derive(Debug)]
enum Job {
    Speak { kind: Kind, text: String, params: Params },
    Quit,
}

#[derive(Debug, Clone, Default)]
struct Shared {
    stop: StopHandle,
    pause: Arc<AtomicBool>,
    speaking: Arc<AtomicBool>,
}

fn open(config: Option<&Path>) -> Result<(Engine, Config), String> {
    let config = Config::load(config)?;
    let mut engine = Engine::new(Resources::embedded().map_err(|e| e.to_string())?);
    for dictionary in config.load_dictionaries()? {
        engine.add_dictionary(dictionary);
    }
    Ok((engine, config))
}

pub fn serve(mut input: impl BufRead + Send + 'static, output: impl Write + Send + 'static, config: Option<&Path>) -> Result<(), String> {
    let out = Output::new(output);
    let failed = |e: io::Error| format!("cannot talk to Speech Dispatcher: {e}");
    match read_line(&mut input).map_err(failed)? {
        Some(line) if line == "INIT" => {}
        other => return Err(format!("Speech Dispatcher did not start with INIT but with {other:?}")),
    }
    let (mut engine, config) = match open(config) {
        Ok(opened) => opened,
        Err(message) => {
            out.line(&format!("399-{}\n399 ERR CANT INIT MODULE", crate::protocol::one_line(&message))).map_err(failed)?;
            return Err(message);
        }
    };
    out.line(&format!("299-Speaking Mouse {VERSION}\n299 OK LOADED SUCCESSFULLY")).map_err(failed)?;
    let shared = Shared::default();
    let (jobs, queue) = channel();
    let reader = {
        let (out, shared) = (out.clone(), shared.clone());
        std::thread::Builder::new().name("spm commands".to_owned()).spawn(move || commands(&mut input, &out, &shared, &jobs)).map_err(|e| e.to_string())?
    };
    speak_all(&queue, &out, &shared, &mut engine, &config).map_err(failed)?;
    reader.join().map_err(|_| "the command reader failed".to_owned())?.map_err(failed)
}

fn speak_all(queue: &Receiver<Job>, out: &Output, shared: &Shared, engine: &mut Engine, config: &Config) -> io::Result<()> {
    for job in queue {
        match job {
            Job::Speak { kind, text, params } => speak(kind, &text, &params, out, shared, engine, config)?,
            Job::Quit => return out.line("210 OK QUIT"),
        }
    }
    Ok(())
}

fn speak(kind: Kind, text: &str, params: &Params, out: &Output, shared: &Shared, engine: &mut Engine, config: &Config) -> io::Result<()> {
    let plan = match plan(kind, text, params, config, engine) {
        Ok(plan) => plan,
        Err(message) => {
            log::warn!("cannot speak: {message}");
            shared.speaking.store(false, Ordering::SeqCst);
            return out.line(CANT_SPEAK);
        }
    };
    out.line("200 OK SPEAKING\n701 BEGIN")?;
    if let Some(icon) = &plan.icon {
        out.send(icon_event(icon).as_bytes())?;
    }
    let failure = Cell::new(None);
    let mut buffer = Vec::new();
    let mut audio = |chunk: &[i16]| {
        for piece in chunk.chunks(AUDIO_PIECE) {
            if shared.stop.is_stopped() {
                return false;
            }
            buffer.clear();
            audio_event(piece, &mut buffer);
            if let Err(e) = out.send(&buffer) {
                failure.set(Some(e));
                return false;
            }
        }
        true
    };
    let mut mark = |name: &str, _: u64| {
        if let Err(e) = out.send(mark_event(name).as_bytes()) {
            failure.set(Some(e));
            shared.stop.stop();
        } else if name.starts_with(PAUSE_MARK) && shared.pause.load(Ordering::SeqCst) {
            shared.stop.stop();
        }
    };
    let outcome = engine.speak(&plan.utterance, &plan.settings, Sink::new(&mut audio).marks(&mut mark).stop(&shared.stop));
    if let Some(e) = failure.take() {
        return Err(e);
    }
    shared.speaking.store(false, Ordering::SeqCst);
    let end = match outcome {
        Ok(Outcome::Completed) => "702 END",
        Ok(Outcome::Stopped) if shared.pause.load(Ordering::SeqCst) => "704 PAUSE",
        Ok(Outcome::Stopped) => "703 STOP",
        Err(e) => {
            log::warn!("speech failed: {e}");
            "703 STOP"
        }
    };
    out.line(end)
}

fn commands(input: &mut impl BufRead, out: &Output, shared: &Shared, jobs: &Sender<Job>) -> io::Result<()> {
    let mut params = Params::default();
    while let Some(line) = read_line(input)? {
        match line.as_str() {
            "SPEAK" => message(input, out, shared, jobs, Kind::Text, &params)?,
            "CHAR" => message(input, out, shared, jobs, Kind::Char, &params)?,
            "KEY" => message(input, out, shared, jobs, Kind::Key, &params)?,
            "SOUND_ICON" => message(input, out, shared, jobs, Kind::SoundIcon, &params)?,
            "STOP" => shared.stop.stop(),
            "PAUSE" => shared.pause.store(true, Ordering::SeqCst),
            "SET" => {
                let mut changed = params.clone();
                if settings(input, out, "203 OK RECEIVING SETTINGS", |name, value| changed.set(name, value))? {
                    params = changed;
                    out.line("203 OK SETTINGS RECEIVED")?;
                }
            }
            "AUDIO" => {
                let server = |name: &str, value: &str| {
                    if name == "audio_output_method" && value == "server" { Ok(()) } else { Err(format!("only server audio is supported, not {name}={value}")) }
                };
                if settings(input, out, "207 OK RECEIVING AUDIO SETTINGS", server)? {
                    out.line("203 OK AUDIO INITIALIZED")?;
                }
            }
            "LOGLEVEL" => {
                let level = |name: &str, value: &str| match (name, value.parse::<u8>()) {
                    ("log_level", Ok(level)) => {
                        logger::set_level(level);
                        Ok(())
                    }
                    _ => Err(format!("cannot set {name}={value}")),
                };
                if settings(input, out, "207 OK RECEIVING LOGLEVEL SETTINGS", level)? {
                    out.line("203 OK LOGLEVEL SET")?;
                }
            }
            "QUIT" => {
                shared.stop.stop();
                jobs.send(Job::Quit).ok();
                return Ok(());
            }
            _ if line.starts_with("LIST VOICES") => list_voices(&line, out)?,
            _ if line.starts_with("DEBUG") => debug(&line, out)?,
            _ => out.line("300 ERR UNKNOWN COMMAND")?,
        }
    }
    shared.stop.stop();
    Ok(())
}

fn message(input: &mut impl BufRead, out: &Output, shared: &Shared, jobs: &Sender<Job>, kind: Kind, params: &Params) -> io::Result<()> {
    out.line("202 OK RECEIVING MESSAGE")?;
    let Some(lines) = read_block(input)? else { return Ok(()) };
    let text = lines.join("\n");
    if text.is_empty() {
        return out.line(CANT_SPEAK);
    }
    if kind != Kind::Text && lines.len() > 1 {
        return out.line("305 DATA MORE THAN ONE LINE");
    }
    let text = if matches!(kind, Kind::Char | Kind::Key) && text == "space" { " ".to_owned() } else { text };
    if shared.speaking.swap(true, Ordering::SeqCst) {
        log::warn!("a message arrived while speaking");
        return out.line(CANT_SPEAK);
    }
    shared.stop.clear();
    shared.pause.store(false, Ordering::SeqCst);
    if jobs.send(Job::Speak { kind, text, params: params.clone() }).is_err() {
        shared.speaking.store(false, Ordering::SeqCst);
        return out.line(CANT_SPEAK);
    }
    Ok(())
}

fn settings(input: &mut impl BufRead, out: &Output, ready: &str, mut set: impl FnMut(&str, &str) -> Result<(), String>) -> io::Result<bool> {
    out.line(ready)?;
    let Some(lines) = read_block(input)? else { return Ok(false) };
    let mut error = None;
    for line in lines {
        let Some((name, value)) = line.split_once('=').filter(|(name, value)| !name.is_empty() && !value.is_empty()) else {
            error = Some(BAD_SYNTAX);
            continue;
        };
        if let Err(message) = set(name, value) {
            log::warn!("{message}");
            error.get_or_insert(BAD_PARAM);
        }
    }
    match error {
        Some(reply) => out.line(reply).map(|()| false),
        None => Ok(true),
    }
}

fn wanted(requested: Option<&str>, language: &str) -> bool {
    requested.is_none_or(|r| r.eq_ignore_ascii_case(language) || language.split('-').next().is_some_and(|l| r.eq_ignore_ascii_case(l)))
}

fn list_voices(line: &str, out: &Output) -> io::Result<()> {
    let mut words = line.split_whitespace().skip(2);
    let (language, variant) = (words.next(), words.next());
    if !wanted(language, LANGUAGE) || variant.is_some_and(|v| !v.eq_ignore_ascii_case(VARIANT)) {
        return out.line("304 CANT LIST VOICES");
    }
    let mut lines: Vec<String> = Voice::all().iter().map(|voice| format!("200-{}\t{LANGUAGE}\t{VARIANT}", voice.name)).collect();
    lines.push("200 OK VOICE LIST SENT".to_owned());
    out.line(&lines.join("\n"))
}

fn debug(line: &str, out: &Output) -> io::Result<()> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["DEBUG", "ON", file] => match logger::debug_to(Some(Path::new(file))) {
            Ok(()) => out.line("200 OK DEBUGGING ON"),
            Err(e) => {
                log::warn!("cannot open {file}: {e}");
                out.line("303 CANT OPEN CUSTOM DEBUG FILE")
            }
        },
        ["DEBUG", "OFF"] => {
            logger::debug_to(None).ok();
            out.line("200 OK DEBUGGING OFF")
        }
        _ => out.line(BAD_SYNTAX),
    }
}
