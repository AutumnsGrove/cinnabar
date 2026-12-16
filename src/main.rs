//! The `ochre` binary. Thin on purpose: parse arguments, call a function, map the result to an
//! exit code. Nothing outside this file calls `process::exit`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use ochre::commands::{self, GateArgs, PaintArgs, ReplayArgs, RunArgs};
use ochre::error::Result;

#[derive(Parser)]
#[command(
    version,
    about = "A studio that makes game assets with a palette, a log and a gate"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a scripted sitting (no model, no network) and write its log. Exits 1 if the gate fails.
    Run {
        /// The sitting script (JSON)
        #[arg(long)]
        script: PathBuf,
        #[arg(long)]
        palette: PathBuf,
        /// Where the persona markdown files live (`personas/<name>.md`)
        #[arg(long, value_name = "DIR", default_value = "personas")]
        personas: PathBuf,
        /// Where to write the log. Must not already exist.
        #[arg(long)]
        log: PathBuf,
        /// Also write the final canvas here, as JSON
        #[arg(long)]
        canvas_out: Option<PathBuf>,
        /// Stamp every event with this unix time, so two runs write identical logs
        #[arg(long, value_name = "SECONDS")]
        fixed_clock: Option<u64>,
        /// Where `look` writes its pictures, in a folder named for the sitting
        #[arg(long, value_name = "DIR", default_value = "out")]
        out: PathBuf,
        /// The asset library: where `publish` writes, and `read assets` looks
        #[arg(long, value_name = "DIR", default_value = "assets")]
        assets: PathBuf,
    },
    /// Run a sitting with the OpenCode Go model provider (DeepSeek V4.1 Flash by default).
    /// Reads OPENCODE_GO_API_KEY from the environment or from ~/Ochre/.env (mode 0600).
    Paint {
        /// The sitting definition (JSON), the same fields as a script without `steps`
        #[arg(long)]
        sitting: PathBuf,
        #[arg(long)]
        palette: PathBuf,
        /// Where the persona markdown files live (`personas/<name>.md`)
        #[arg(long, value_name = "DIR", default_value = "personas")]
        personas: PathBuf,
        /// Where to write the log. Must not already exist.
        #[arg(long)]
        log: PathBuf,
        /// Also write the final canvas here, as JSON
        #[arg(long)]
        canvas_out: Option<PathBuf>,
        /// Where `look` writes its pictures, in a folder named for the sitting
        #[arg(long, value_name = "DIR", default_value = "out")]
        out: PathBuf,
        /// The asset library: where `publish` writes, and `read assets` looks
        #[arg(long, value_name = "DIR", default_value = "assets")]
        assets: PathBuf,
        /// The model id on OpenCode Go
        #[arg(long, default_value = "deepseek-v4.1-flash")]
        model: String,
        /// The API root for the OpenAI-compatible Chat Completions endpoint
        #[arg(long, default_value = "https://opencode.ai/inference/go/openai/v1")]
        base_url: String,
        /// The env file holding OPENCODE_GO_API_KEY (default: the environment, then ~/Ochre/.env)
        #[arg(long, value_name = "FILE")]
        env_file: Option<PathBuf>,
    },
    /// Rebuild a canvas from a log alone and check it against what the log recorded
    Replay {
        #[arg(long)]
        log: PathBuf,
        #[arg(long)]
        palette: PathBuf,
        #[arg(long)]
        canvas_out: Option<PathBuf>,
        /// The asset library, needed only by a log that stamps a published asset
        #[arg(long, value_name = "DIR")]
        assets: Option<PathBuf>,
    },
    /// Run the gate on a canvas file. Exits 1 if any check fails.
    Gate {
        #[arg(long)]
        canvas: PathBuf,
        #[arg(long)]
        palette: PathBuf,
        /// Doors and a walkable mask (JSON). Without one, C6 is not run
        #[arg(long)]
        layout: Option<PathBuf>,
    },
}

/// Exit codes: 0 ok, 1 the gate failed, 2 the harness itself could not do its job.
fn dispatch(command: Command) -> Result<ExitCode> {
    let verdict = |passed: bool| {
        if passed {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        }
    };
    match command {
        Command::Run {
            script,
            palette,
            personas,
            log,
            canvas_out,
            fixed_clock,
            out,
            assets,
        } => commands::run(&RunArgs {
            script,
            palette,
            personas,
            log,
            canvas_out,
            fixed_clock,
            out: Some(out),
            assets: Some(assets),
        })
        .map(verdict),
        Command::Paint {
            sitting,
            palette,
            personas,
            log,
            canvas_out,
            out,
            assets,
            model,
            base_url,
            env_file,
        } => commands::paint(&PaintArgs {
            sitting,
            palette,
            personas,
            log,
            canvas_out,
            out: Some(out),
            assets: Some(assets),
            model,
            base_url,
            env_file,
        })
        .map(verdict),
        Command::Replay {
            log,
            palette,
            canvas_out,
            assets,
        } => commands::replay(&ReplayArgs {
            log,
            palette,
            canvas_out,
            assets,
        })
        .map(|()| ExitCode::SUCCESS),
        Command::Gate {
            canvas,
            palette,
            layout,
        } => commands::gate(&GateArgs {
            canvas,
            palette,
            layout,
        })
        .map(verdict),
    }
}

fn main() -> ExitCode {
    match dispatch(Cli::parse().command) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("ochre: {error}");
            ExitCode::from(2)
        }
    }
}
