//! What each subcommand does. `main` parses arguments and calls one of these.
//!
//! Output is plain `key: value` lines on stdout so a person can read it and a test can grep it.
//! Errors are returned, never printed here: `main` is the one place that prints them.

use std::path::{Path, PathBuf};

use crate::canvas::Canvas;
use crate::error::{Error, Result};
use crate::gate::{self, CheckResult};
use crate::layout::Layout;
use crate::log::{self, Clock, LogWriter};
use crate::painter::ScriptedPainter;
use crate::palette::Palette;
use crate::replay;
use crate::sitting::{self, Options, Script};

pub struct RunArgs {
    pub script: PathBuf,
    pub palette: PathBuf,
    /// Where the persona markdown files live (`personas/<name>.md`).
    pub personas: PathBuf,
    pub log: PathBuf,
    pub canvas_out: Option<PathBuf>,
    /// Use this timestamp for every event instead of the system clock.
    pub fixed_clock: Option<u64>,
    /// Where `look` writes its pictures. Nothing is written when this is `None`.
    pub out: Option<PathBuf>,
    /// The asset library. `publish` and `read assets` say so when this is `None`.
    pub assets: Option<PathBuf>,
}

/// Run a scripted sitting. Returns whether it passed the gate.
pub fn run(args: &RunArgs) -> Result<bool> {
    let script = Script::from_json(&read(&args.script, "script")?)?;
    let palette = Palette::load(&args.palette)?;
    let clock = args.fixed_clock.map_or(Clock::System, Clock::Fixed);

    let mut log = LogWriter::create(&args.log, clock)?;
    let mut painter = ScriptedPainter::new(script.steps);
    let finished = sitting::run(
        &script.definition,
        &mut painter,
        &palette,
        &mut log,
        &Options {
            out_dir: args.out.clone(),
            assets_dir: args.assets.clone(),
            personas_dir: Some(args.personas.clone()),
        },
    )?;

    if let Some(path) = &args.canvas_out {
        write(path, &finished.canvas.to_json()?, "canvas")?;
    }

    println!("sitting: {}", script.definition.sitting);
    println!("ended: {}", finished.reason);
    println!("steps: {}", finished.steps);
    println!("canvas_hash: {}", finished.canvas.hash());
    print_results(&finished.results);
    println!("passed: {}", finished.passed);
    Ok(finished.passed)
}

pub struct ReplayArgs {
    pub log: PathBuf,
    pub palette: PathBuf,
    pub canvas_out: Option<PathBuf>,
    /// The asset library, needed only by a log that stamps a published asset.
    pub assets: Option<PathBuf>,
}

/// Rebuild a canvas from a log alone and check it against what the log recorded.
pub fn replay(args: &ReplayArgs) -> Result<()> {
    let events = log::read_events(&read(&args.log, "log")?)?;
    let palette = Palette::load(&args.palette)?;
    let replayed = replay::replay(&events, &palette, args.assets.as_deref())?;

    if let Some(path) = &args.canvas_out {
        write(path, &replayed.canvas.to_json()?, "canvas")?;
    }

    println!("canvas_hash: {}", replayed.hash);
    println!("ops_applied: {}", replayed.ops_applied);
    println!("ops_undone: {}", replayed.ops_undone);
    println!("complete: {}", replayed.complete);
    Ok(())
}

pub struct GateArgs {
    pub canvas: PathBuf,
    pub palette: PathBuf,
    /// Doors and a walkable mask. Without one, C6 is not run.
    pub layout: Option<PathBuf>,
}

/// Run the gate on a canvas file. Returns whether every check passed.
pub fn gate(args: &GateArgs) -> Result<bool> {
    let canvas = Canvas::from_json(&read(&args.canvas, "canvas")?)?;
    let palette = Palette::load(&args.palette)?;
    let layout = match &args.layout {
        Some(path) => {
            let layout = Layout::from_json(&read(path, "layout")?)?;
            layout.check(canvas.width(), canvas.height())?;
            Some(layout)
        }
        None => None,
    };
    let results = gate::run(
        &canvas,
        &gate::Context::new(&palette).with_layout(layout.as_ref()),
    );
    let passed = gate::passed(&results);
    print_results(&results);
    println!("passed: {passed}");
    Ok(passed)
}

fn print_results(results: &[CheckResult]) {
    for r in results {
        let verdict = if r.passed { "pass" } else { "FAIL" };
        println!("{} {}: {verdict} ({})", r.id, r.name, r.measured);
    }
}

fn read(path: &Path, what: &str) -> Result<String> {
    std::fs::read_to_string(path)
        .map_err(|e| Error::io(format!("cannot read {what} {}", path.display()), e))
}

fn write(path: &Path, text: &str, what: &str) -> Result<()> {
    std::fs::write(path, text)
        .map_err(|e| Error::io(format!("cannot write {what} {}", path.display()), e))
}
