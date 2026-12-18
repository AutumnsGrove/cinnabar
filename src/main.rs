//! The `cinnabar` binary. Thin on purpose: parse arguments, call a function, map the result to an
//! exit code. Nothing outside this file calls `process::exit`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use cinnabar::author::{self, AuthorArgs};
use cinnabar::commands::{self, GateArgs, PaintArgs, ReplayArgs, RunArgs};
use cinnabar::doctor::{self, DoctorArgs};
use cinnabar::error::Result;
use cinnabar::web::{self, ServeArgs};

#[derive(Parser)]
#[command(
    version = cinnabar::version::VERSION,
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
    /// Reads OPENCODE_GO_API_KEY from the environment or from ~/Cinnabar/.env (mode 0600).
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
        /// The env file holding OPENCODE_GO_API_KEY (default: the environment, then ~/Cinnabar/.env)
        #[arg(long, value_name = "FILE")]
        env_file: Option<PathBuf>,
    },
    /// Let Claude Code headless paint the pixel-grid SVG, then run Cinnabar's own scripted sitting,
    /// gate and publish. Runs on the MacBook (K50); needs `claude` logged in. Exits 1 if the gate fails.
    Author {
        /// Which authoring harness to drive
        #[arg(long = "with", default_value = "claude-code")]
        r#with: String,
        /// The sitting definition (JSON), the same fields as a script without `steps`
        #[arg(long)]
        sitting: PathBuf,
        #[arg(long)]
        palette: PathBuf,
        /// Where the persona markdown files live (`personas/<name>.md`)
        #[arg(long, value_name = "DIR", default_value = "personas")]
        personas: PathBuf,
        /// The asset id to publish under (a new id; a published name is taken for good)
        #[arg(long)]
        asset: String,
        /// The model for `claude -p` (default: sonnet for an actor, haiku otherwise)
        #[arg(long)]
        model: Option<String>,
        /// Revision passes after the first drawing
        #[arg(long, default_value_t = author::DEFAULT_ROUNDS)]
        rounds: u32,
        /// Where to write the log. Must not already exist.
        #[arg(long)]
        log: PathBuf,
        /// Also write the final canvas here, as JSON
        #[arg(long)]
        canvas_out: Option<PathBuf>,
        /// Where the sitting's `look` writes its pictures, in a folder named for the sitting
        #[arg(long, value_name = "DIR", default_value = "out")]
        out: PathBuf,
        /// The asset library: where `publish` writes, and `read assets` looks
        #[arg(long, value_name = "DIR", default_value = "assets")]
        assets: PathBuf,
        /// Where the working drawings, prompts and replies go (`<work>/<sitting>/`)
        #[arg(long, value_name = "DIR", default_value = "sittings")]
        work: PathBuf,
        /// Where the scripted sitting JSON is written (`<scripts>/<asset>.json`)
        #[arg(long, value_name = "DIR", default_value = "scripts")]
        scripts: PathBuf,
        /// The SVG printer
        #[arg(long, value_name = "FILE", default_value = "tools/sprite_from_svg.py")]
        tool: PathBuf,
        /// The Claude Code binary
        #[arg(long, value_name = "BIN", default_value = "claude")]
        claude_bin: String,
    },
    /// Serve the read-only viewer: the asset library and sitting log tails over HTTP (K51).
    /// Loopback only; `tailscale serve` puts it on the tailnet (K28). No writes, no run trigger.
    Serve {
        /// Address to listen on (loopback only; never 0.0.0.0 — DEPLOY.md)
        #[arg(long, default_value = "127.0.0.1:8898")]
        bind: String,
        /// The asset library
        #[arg(long, value_name = "DIR", default_value = "assets")]
        assets: PathBuf,
        /// Where the sitting logs live (`*.jsonl`)
        #[arg(long, value_name = "DIR", default_value = "data")]
        logs: PathBuf,
        /// The palette, for each asset's ground colour
        #[arg(
            long,
            value_name = "FILE",
            default_value = "palettes/dusk-salvage.json"
        )]
        palette: PathBuf,
        /// A host name to answer besides loopback (the tailnet name `tailscale serve` sends)
        #[arg(long = "allow-host", value_name = "NAME")]
        allow_hosts: Vec<String>,
    },
    /// Check the installation: palette, assets, logs, loopback bind and the key file's mode.
    /// Reports the key by presence, empty or missing, never by value. Exits 1 if a check fails.
    Doctor {
        /// The palette file the viewer loads
        #[arg(long, default_value = "palettes/dusk-salvage.json")]
        palette: PathBuf,
        #[arg(long, value_name = "DIR", default_value = "assets")]
        assets: PathBuf,
        #[arg(long, value_name = "DIR", default_value = "data")]
        logs: PathBuf,
        /// The address the viewer binds; checked to be loopback, and where --probe connects
        #[arg(long, default_value = "127.0.0.1:8898")]
        bind: String,
        /// The env file to check for the key, instead of ~/Cinnabar/.env
        #[arg(long, value_name = "FILE")]
        env_file: Option<PathBuf>,
        /// Ask a running viewer's /healthz instead of checking files (the container health check)
        #[arg(long)]
        probe: bool,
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
        Command::Author {
            r#with,
            sitting,
            palette,
            personas,
            asset,
            model,
            rounds,
            log,
            canvas_out,
            out,
            assets,
            work,
            scripts,
            tool,
            claude_bin,
        } => author::author(&AuthorArgs {
            with,
            sitting,
            palette,
            personas,
            asset,
            model,
            rounds,
            log,
            canvas_out,
            out: Some(out),
            assets: Some(assets),
            work,
            scripts,
            tool,
            claude_bin,
        })
        .map(verdict),
        Command::Serve {
            bind,
            assets,
            logs,
            palette,
            allow_hosts,
        } => web::serve(&ServeArgs {
            bind,
            assets,
            logs,
            palette,
            allow_hosts,
        })
        .map(|()| ExitCode::SUCCESS),
        Command::Doctor {
            palette,
            assets,
            logs,
            bind,
            env_file,
            probe,
        } => doctor::doctor(&DoctorArgs {
            palette,
            assets,
            logs,
            bind,
            env_file,
            probe,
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
            eprintln!("cinnabar: {error}");
            ExitCode::from(2)
        }
    }
}
