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
use crate::provider::{OpenCodeGo, load_key};
use crate::replay;
use crate::sitting::{self, Definition, Options, Script};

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

    print_finished(&script.definition.sitting, &finished);
    Ok(finished.passed)
}

/// A sitting painted by a model through OpenCode Go. The sitting's definition is the same JSON
/// as a script's, minus the `steps`; the model supplies the steps.
pub struct PaintArgs {
    pub sitting: PathBuf,
    pub palette: PathBuf,
    pub personas: PathBuf,
    pub log: PathBuf,
    pub canvas_out: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub assets: Option<PathBuf>,
    pub model: String,
    pub base_url: String,
    /// The env file holding OPENCODE_GO_API_KEY. `None` means the process environment, then
    /// `~/Cinnabar/.env`.
    pub env_file: Option<PathBuf>,
}

/// Run a sitting with the real model provider. Returns whether it passed the gate.
pub fn paint(args: &PaintArgs) -> Result<bool> {
    let definition: Definition =
        serde_json::from_str(&read(&args.sitting, "sitting")?).map_err(|e| {
            Error::json(
                format!("sitting definition {} is not valid", args.sitting.display()),
                e,
            )
        })?;
    let palette = Palette::load(&args.palette)?;
    let key = load_key(args.env_file.as_deref())?;
    let mut painter = OpenCodeGo::new(&args.model, &args.base_url, key)?;
    let mut log = LogWriter::create(&args.log, Clock::System)?;
    let finished = sitting::run(
        &definition,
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

    print_finished(&definition.sitting, &finished);
    Ok(finished.passed)
}

fn print_finished(sitting: &str, finished: &sitting::Finished) {
    println!("sitting: {sitting}");
    println!("ended: {}", finished.reason);
    println!("steps: {}", finished.steps);
    println!("canvas_hash: {}", finished.canvas.hash());
    if let Some(cost) = &finished.cost {
        println!("model: {}", cost.model);
        println!("prompt_tokens: {}", cost.prompt_tokens);
        println!("completion_tokens: {}", cost.completion_tokens);
        for (name, value) in [
            ("cost_usd", cost.cost_usd),
            ("allowance_usd", cost.allowance_usd),
            ("list_cost_usd", cost.list_cost_usd),
            ("estimated_cost_usd", cost.estimated_cost_usd()),
        ] {
            if let Some(value) = value {
                println!("{name}: {value:.6}");
            }
        }
    }
    print_results(&finished.results);
    println!("passed: {}", finished.passed);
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
