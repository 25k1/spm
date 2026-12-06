#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use clap::Parser;
use spm::{Engine, Outcome, Resources, Settings};
use spm_tools::{Failure, PACK_HELP, default_pack, finish, read_text, seconds, settings_from};

const SWEEP_SPACING: usize = 397;

#[derive(Debug, Parser)]
#[command(
    name = "spm-bench",
    version,
    about = "Measures start-up, synthesis speed and latency, and checks that speech after a stop completes.",
    disable_version_flag = true,
    disable_help_flag = true
)]
struct Options {
    #[arg(short, long, value_name = "FILE", help = PACK_HELP)]
    pack: Option<PathBuf>,
    #[arg(short, long, value_name = "FILE", help = "read the text from FILE; - reads standard input")]
    file: Option<String>,
    #[arg(short, long, value_name = "VOICE", help = "voice by id, Russian name or number")]
    voice: Option<String>,
    #[arg(short = 's', long = "set", value_name = "NAME=VALUE", help = "set any engine setting")]
    settings: Vec<String>,
    #[arg(short = 'n', long, value_name = "N", default_value_t = 10, help = "speak the text N times")]
    repeat: usize,
    #[arg(long, help = "create a new engine for every run instead of reusing one")]
    new_engine: bool,
    #[arg(long, value_name = "N", help = "stop the first --stop-runs runs after N samples")]
    stop_after: Option<usize>,
    #[arg(long, value_name = "N", default_value_t = 1, help = "how many runs --stop-after applies to")]
    stop_runs: usize,
    #[arg(long, value_name = "N", default_value_t = 0, help = "N pairs of a run stopped at a varying sample and a full run after it")]
    sweep: usize,
    #[arg(long, action = clap::ArgAction::Version, help = "print the version")]
    version: (),
    #[arg(short, long, action = clap::ArgAction::Help, help = "show this help")]
    help: (),
    #[arg(value_name = "TEXT", help = "the text to speak, joined with spaces")]
    text: Vec<String>,
}

struct Run {
    outcome: Outcome,
    samples: usize,
    milliseconds: f64,
    first_audio: f64,
}

fn since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn speak(engine: &mut Engine, text: &str, settings: &Settings, stop_after: Option<usize>) -> Result<Run, Failure> {
    let start = Instant::now();
    let (mut samples, mut first_audio) = (0, -1.0);
    let outcome = engine
        .speak_text(text, settings, &mut |s: &[i16]| {
            if first_audio < 0.0 {
                first_audio = since(start);
            }
            samples += s.len();
            stop_after.is_none_or(|stop| samples < stop)
        })
        .map_err(Failure::runtime)?;
    Ok(Run { outcome, samples, milliseconds: since(start), first_audio })
}

fn report(label: &str, r: &Run) {
    let audio = seconds(r.samples);
    let speed = if r.milliseconds > 0.0 { audio * 1000.0 / r.milliseconds } else { 0.0 };
    let outcome = if r.outcome == Outcome::Completed { "completed" } else { "stopped" };
    spm_tools::out!("{label}: {outcome}, {audio:.2} s of audio in {:.1} ms ({speed:.0}x real time), first audio after {:.1} ms", r.milliseconds, r.first_audio);
}

fn run(o: &Options) -> Result<(), Failure> {
    let settings = settings_from(o.voice.as_deref(), &o.settings).map_err(|e| Failure::Usage(e.to_string()))?;
    let text = match &o.file {
        Some(file) => read_text(file)?,
        None => o.text.join(" "),
    };
    if text.is_empty() {
        return Err(Failure::Usage("no text; give it as arguments or with --file".into()));
    }
    let load_start = Instant::now();
    let resources = Resources::load(&o.pack.clone().unwrap_or_else(default_pack)).map_err(Failure::runtime)?;
    let load = since(load_start);
    let create_start = Instant::now();
    let mut engine = Engine::new(Arc::clone(&resources));
    spm_tools::out!("resources loaded in {load:.1} ms, engine created in {:.3} ms", since(create_start));
    let mut failures = 0;
    if o.sweep > 0 {
        let total = speak(&mut engine, &text, &settings, None)?.samples;
        for k in 0..o.sweep {
            let stop = 1 + (k * SWEEP_SPACING) % total.max(1);
            speak(&mut engine, &text, &settings, Some(stop))?;
            let after = speak(&mut engine, &text, &settings, None)?;
            if after.outcome != Outcome::Completed || after.samples == 0 {
                failures += 1;
            }
            spm_tools::out!("sweep {k}: stopped after {stop} samples, then {:.2} s of audio in {:.1} ms", seconds(after.samples), after.milliseconds);
        }
    }
    let mut times = Vec::new();
    let mut audio = 0;
    for run in 0..o.repeat {
        if o.new_engine {
            engine = Engine::new(Arc::clone(&resources));
        }
        let stopped = o.stop_after.is_some() && run < o.stop_runs;
        let r = speak(&mut engine, &text, &settings, if stopped { o.stop_after } else { None })?;
        if !stopped && r.outcome != Outcome::Completed {
            failures += 1;
        }
        if run < 3 || run + 3 >= o.repeat {
            report(&format!("run {run}"), &r);
        }
        if !stopped {
            times.push(r.milliseconds);
            audio += r.samples;
        }
    }
    if !times.is_empty() {
        times.sort_by(f64::total_cmp);
        let total: f64 = times.iter().sum();
        spm_tools::out!(
            "{} full runs: {:.1} / {:.1} / {:.1} ms (min / median / max), {:.0}x real time overall",
            times.len(),
            times[0],
            times[times.len() / 2],
            times[times.len() - 1],
            seconds(audio) * 1000.0 / total
        );
    }
    if failures > 0 {
        spm_tools::out!("{failures} runs did not complete");
        return Err(Failure::Failed);
    }
    Ok(())
}

fn main() -> ExitCode {
    finish("spm-bench", run(&Options::parse()))
}
