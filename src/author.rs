//! `cinnabar author`: a coding agent paints the pixel-grid SVG, then Cinnabar's own scripted sitting
//! applies it and the gate decides (K50, K51).
//!
//! This is not a `Painter`. `claude -p` is one call per drawing pass, not one per tool call: it
//! paints a whole SVG, reads its own render and revises it, and Cinnabar then prints the final SVG
//! into scripted `rect` calls — so the log, replay and gate stay Cinnabar's real ones. The harness
//! gets `Read` and `Write` only, no `Bash`, so the model makes every pixel decision (rule 4).
//!
//! The harness is her Claude Code subscription, so this runs on the MacBook and never on the
//! potato (K50). No API key, no money: the JSON's `total_cost_usd` is a list-price estimate.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;
use serde_json::Value;

use crate::assets;
use crate::commands::{self, RunArgs};
use crate::error::{Error, Result};
use crate::manifest::Author;
use crate::palette::Palette;
use crate::sitting::Definition;

/// Revision passes after the first drawing unless `--rounds` says otherwise: a critique pass
/// that writes v2, then a second look that ships v2 or writes v3 — the shape the headless Haiku
/// test proved (K50).
pub const DEFAULT_ROUNDS: u32 = 2;

/// The skill files the painter is told to read, relative to the repo root the command runs in.
const SKILL: &str = ".agents/skills/cinnabar-sprite/SKILL.md";
const CRAFT: &str = ".agents/skills/cinnabar-sprite/references/pixel-craft.md";

pub struct AuthorArgs {
    /// Which authoring harness to drive. Only `claude-code` is built.
    pub with: String,
    /// The sitting definition (JSON), the same fields as a script without `steps`.
    pub sitting: PathBuf,
    pub palette: PathBuf,
    pub personas: PathBuf,
    /// The asset id to publish under.
    pub asset: String,
    /// The model for `claude -p`. `None` means the default by kind (K51).
    pub model: Option<String>,
    /// Revision passes after the first drawing.
    pub rounds: u32,
    pub log: PathBuf,
    pub canvas_out: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub assets: Option<PathBuf>,
    /// Folder for the working drawings (`<work>/<sitting>/`).
    pub work: PathBuf,
    /// Folder the scripted sitting JSON is written into (`<scripts>/<asset>.json`).
    pub scripts: PathBuf,
    /// The SVG printer, `tools/sprite_from_svg.py`.
    pub tool: PathBuf,
    /// The `claude` binary.
    pub claude_bin: String,
}

/// The model `cinnabar author` asks for when `--model` is not given: Sonnet for an actor, Haiku
/// for everything else (K51).
pub fn default_model(kind: &str) -> &'static str {
    if kind == "actor" { "sonnet" } else { "haiku" }
}

/// What `cinnabar author` produced, for printing and for tests.
pub struct Authored {
    pub author: Author,
    pub svg: PathBuf,
    pub version: u32,
    pub script_path: PathBuf,
    /// Whether the gate passed on the published asset.
    pub passed: bool,
}

/// One `claude -p --output-format json` reply. Only the fields the author route records are
/// typed; the raw JSON is kept beside the prompt as evidence.
#[derive(Debug, Clone, Deserialize)]
pub struct ClaudeReply {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub total_cost_usd: Option<f64>,
    #[serde(default, rename = "modelUsage")]
    pub model_usage: BTreeMap<String, Value>,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default)]
    pub subtype: String,
}

impl ClaudeReply {
    /// The model id Claude Code actually used, from `modelUsage`; the requested name if it
    /// reported none.
    pub fn model(&self, requested: &str) -> String {
        if self.model_usage.is_empty() {
            requested.to_string()
        } else {
            self.model_usage
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join("+")
        }
    }

    /// What the harness says `total_cost_usd` is (`costBasis`): `list` on her subscription, a
    /// list-price estimate rather than a bill.
    pub fn cost_basis(&self) -> String {
        self.model_usage
            .values()
            .find_map(|v| v.get("costBasis").and_then(Value::as_str))
            .unwrap_or("list")
            .to_string()
    }
}

fn parse_reply(raw: &str) -> Result<ClaudeReply> {
    let reply: ClaudeReply = serde_json::from_str(raw).map_err(|e| {
        let head: String = raw.chars().take(200).collect();
        Error::json(
            format!("claude -p did not print one JSON object (it started: {head:?})"),
            e,
        )
    })?;
    if reply.is_error {
        return Err(Error::Script(format!(
            "claude -p reported an error ({}): {}",
            reply.subtype, reply.result
        )));
    }
    Ok(reply)
}

/// The authoring harness: one call is one drawing pass.
pub trait Claude {
    /// Send `prompt` on stdin and return the raw JSON reply. `resume` continues an earlier
    /// session with all its context.
    fn ask(&mut self, prompt: &str, resume: Option<&str>) -> Result<String>;
}

/// Claude Code headless, on her subscription: `claude -p` with `Read`/`Write` only.
pub struct ClaudeCode {
    pub bin: String,
    pub model: String,
}

impl Claude for ClaudeCode {
    fn ask(&mut self, prompt: &str, resume: Option<&str>) -> Result<String> {
        let mut cmd = Command::new(&self.bin);
        // The prompt goes on stdin: `--allowedTools` is variadic and would swallow a positional
        // prompt argument, which fails with "Input must be provided" (claude-painter skill).
        cmd.arg("-p")
            .arg("--model")
            .arg(&self.model)
            .arg("--output-format")
            .arg("json")
            .arg("--permission-mode")
            .arg("acceptEdits")
            .arg("--allowedTools")
            .arg("Read,Write");
        if let Some(session) = resume {
            cmd.arg("--resume").arg(session);
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            Error::io(
                format!(
                    "cannot run `{}`; is Claude Code installed and logged in (`claude auth status`)?",
                    self.bin
                ),
                e,
            )
        })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(prompt.as_bytes())
                .map_err(|e| Error::io("cannot write the prompt to claude's stdin", e))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| Error::io("claude did not finish", e))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(Error::Script(format!(
                "claude exited with {}: {}",
                out.status,
                stderr.trim()
            )));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// The printer and the preview: `tools/sprite_from_svg.py`. It refuses off-palette colours,
/// fractional geometry and anything that is not an integer `<rect>`, and never snaps or chooses
/// a pixel — the painter does (rule 4).
pub trait Medium {
    /// Validate the SVG and write its zoom and frame PNGs beside it. A refusal is the printer's
    /// own message, for the next revision pass to fix.
    fn preview(&self, svg: &Path) -> std::result::Result<(), String>;
    /// Emit the scripted sitting JSON for the SVG, publishing under the asset id.
    fn script(&self, svg: &Path) -> Result<String>;
}

pub struct SpriteFromSvg {
    pub python: String,
    pub tool: PathBuf,
    pub palette: PathBuf,
    /// `WxH`, as `--size` takes it.
    pub size: String,
    pub ground: Vec<String>,
    pub kind: String,
    pub sitting: String,
    pub brief: String,
    pub brief_id: String,
    pub persona: String,
    pub asset: String,
    pub counterpart: Option<String>,
}

impl SpriteFromSvg {
    pub fn from_args(args: &AuthorArgs, definition: &Definition, kind: &str) -> Self {
        let ground = if definition.ground.is_empty() {
            vec!["ground".to_string()]
        } else {
            definition.ground.clone()
        };
        SpriteFromSvg {
            python: "python3".into(),
            tool: args.tool.clone(),
            palette: args.palette.clone(),
            size: format!("{}x{}", definition.canvas.width, definition.canvas.height),
            ground,
            kind: kind.to_string(),
            sitting: definition.sitting.clone(),
            brief: definition.brief.clone(),
            brief_id: if definition.brief_id.is_empty() {
                definition.sitting.clone()
            } else {
                definition.brief_id.clone()
            },
            persona: definition.persona.clone(),
            asset: args.asset.clone(),
            counterpart: definition.counterpart.clone(),
        }
    }

    fn command(&self, sub: &str, svg: &Path) -> Command {
        let mut cmd = Command::new(&self.python);
        cmd.arg(&self.tool)
            .arg("--palette")
            .arg(&self.palette)
            .arg(sub)
            .arg(svg)
            .arg("--size")
            .arg(&self.size)
            .arg("--ground");
        for ground in &self.ground {
            cmd.arg(ground);
        }
        cmd
    }
}

impl Medium for SpriteFromSvg {
    fn preview(&self, svg: &Path) -> std::result::Result<(), String> {
        let out = svg.parent().unwrap_or_else(|| Path::new("."));
        let mut cmd = self.command("preview", svg);
        cmd.arg("--out").arg(out);
        let output = cmd
            .output()
            .map_err(|e| format!("cannot run `{}`: {e}", self.python))?;
        if output.status.success() {
            Ok(())
        } else {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            Err(text.trim().to_string())
        }
    }

    fn script(&self, svg: &Path) -> Result<String> {
        let mut cmd = self.command("script", svg);
        cmd.arg("--sitting")
            .arg(&self.sitting)
            .arg("--kind")
            .arg(&self.kind)
            .arg("--brief-id")
            .arg(&self.brief_id)
            .arg("--brief")
            .arg(&self.brief)
            .arg("--persona")
            .arg(&self.persona)
            .arg("--publish")
            .arg(&self.asset);
        if let Some(counterpart) = &self.counterpart {
            cmd.arg("--counterpart").arg(counterpart);
        }
        let output = cmd
            .output()
            .map_err(|e| Error::io(format!("cannot run `{}`", self.python), e))?;
        if !output.status.success() {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            return Err(Error::Script(format!(
                "the SVG printer refused `{}`: {}",
                svg.display(),
                text.trim()
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// The real command: read the sitting definition, resolve the model, drive `claude -p`, run the
/// sitting, print who painted what. Returns whether the gate passed.
pub fn author(args: &AuthorArgs) -> Result<bool> {
    if args.with != "claude-code" {
        return Err(Error::Script(format!(
            "unknown authoring harness `{}`; the one built is claude-code",
            args.with
        )));
    }
    let text = std::fs::read_to_string(&args.sitting)
        .map_err(|e| Error::io(format!("cannot read sitting {}", args.sitting.display()), e))?;
    let definition: Definition = serde_json::from_str(&text).map_err(|e| {
        Error::json(
            format!("sitting definition {} is not valid", args.sitting.display()),
            e,
        )
    })?;
    let Some(kind) = definition.kind.clone() else {
        return Err(Error::Script(
            "authoring an asset needs a `kind` in the sitting definition".into(),
        ));
    };
    if !assets::valid_id(&args.asset) {
        return Err(Error::Script(format!(
            "asset id `{}` must be 1 to 64 characters of letters, digits, - _ and ., not starting with a dot",
            args.asset
        )));
    }
    if let Some(library) = &args.assets
        && library.join(&args.asset).exists()
    {
        return Err(Error::Script(format!(
            "asset `{}` is already in the library; a better one needs a new name",
            args.asset
        )));
    }
    Palette::load(&args.palette)?;

    let requested = args
        .model
        .clone()
        .unwrap_or_else(|| default_model(&kind).to_string());
    let mut claude = ClaudeCode {
        bin: args.claude_bin.clone(),
        model: requested.clone(),
    };
    let medium = SpriteFromSvg::from_args(args, &definition, &kind);
    let authored = author_with(args, &definition, &kind, &requested, &mut claude, &medium)?;

    println!("author: {}", authored.author.tool);
    println!("model: {}", authored.author.model);
    println!("session_id: {}", authored.author.session_id);
    println!("revisions: {}", authored.author.revisions);
    if let Some(cost) = authored.author.cost_usd {
        println!("author_cost_usd: {cost:.6}");
    }
    println!("author_cost_basis: {}", authored.author.cost_basis);
    println!("svg: {}", authored.svg.display());
    println!("script: {}", authored.script_path.display());
    Ok(authored.passed)
}

/// The authoring loop with its harness and printer passed in, so a test can drive it with a
/// fake `claude` and a fake printer and no network, no subscription and no python.
pub fn author_with(
    args: &AuthorArgs,
    definition: &Definition,
    kind: &str,
    requested_model: &str,
    claude: &mut dyn Claude,
    medium: &dyn Medium,
) -> Result<Authored> {
    let work = args.work.join(&definition.sitting);
    std::fs::create_dir_all(&work)
        .map_err(|e| Error::io(format!("cannot create {}", work.display()), e))?;
    if latest_svg(&work)?.is_some() {
        return Err(Error::Script(format!(
            "{} already holds drawings; use a new sitting id so the history is not mixed",
            work.display()
        )));
    }

    let total_calls = 1 + args.rounds;
    let mut calls: u32 = 0;
    let mut session: Option<String> = None;
    let mut next_prompt = blockout_prompt(args, definition, kind, &work);

    let (version, svg, last_reply) = loop {
        calls += 1;
        write_text(&work.join(format!("prompt{calls}.txt")), &next_prompt)?;

        let raw = claude.ask(&next_prompt, session.as_deref())?;
        write_text(&work.join(format!("v{calls}-reply.json")), &raw)?;
        let reply = parse_reply(&raw)?;
        if calls == 1 {
            if reply.session_id.is_empty() && total_calls > 1 {
                return Err(Error::Script(
                    "claude -p returned no session_id, so a revision pass cannot resume it".into(),
                ));
            }
            session = Some(reply.session_id.clone());
        }

        let Some((version, svg)) = latest_svg(&work)? else {
            return Err(Error::Script(format!(
                "claude -p finished pass {calls} but wrote no vN.svg in {}",
                work.display()
            )));
        };
        let last = calls >= total_calls;
        match medium.preview(&svg) {
            Ok(()) if last => break (version, svg, reply),
            Ok(()) => {
                let next_is_final = calls + 1 >= total_calls;
                next_prompt = review_prompt(args, definition, &work, version, next_is_final);
            }
            Err(refusal) if last => {
                return Err(Error::Script(format!(
                    "the SVG printer refused {}: {refusal}",
                    svg.display()
                )));
            }
            Err(refusal) => {
                next_prompt = fix_prompt(args, definition, &work, version, &refusal);
            }
        }
    };

    let author = Author {
        tool: args.with.clone(),
        model: last_reply.model(requested_model),
        session_id: last_reply.session_id.clone(),
        revisions: calls - 1,
        cost_usd: last_reply.total_cost_usd,
        cost_basis: last_reply.cost_basis(),
    };

    // The scripted sitting JSON, with the author block written into it so the log and manifest
    // say who painted the drawing (K51).
    let script_text = medium.script(&svg)?;
    let mut script: Value = serde_json::from_str(&script_text)
        .map_err(|e| Error::json("the SVG printer's script is not JSON", e))?;
    let Some(object) = script.as_object_mut() else {
        return Err(Error::Script(
            "the SVG printer's script is not a JSON object".into(),
        ));
    };
    object.insert(
        "author".into(),
        serde_json::to_value(&author)
            .map_err(|e| Error::json("the author block could not be serialised", e))?,
    );
    let script_text = serde_json::to_string_pretty(&script)
        .map_err(|e| Error::json("the script could not be serialised", e))?
        + "\n";
    let script_path = args.scripts.join(format!("{}.json", args.asset));
    if let Some(parent) = script_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Error::io(format!("cannot create {}", parent.display()), e))?;
    }
    write_text(&script_path, &script_text)?;

    // The sitting itself is the same run `cinnabar run` does: Cinnabar's real log, gate and publish.
    let passed = commands::run(&RunArgs {
        script: script_path.clone(),
        palette: args.palette.clone(),
        personas: args.personas.clone(),
        log: args.log.clone(),
        canvas_out: args.canvas_out.clone(),
        fixed_clock: None,
        out: args.out.clone(),
        assets: args.assets.clone(),
    })?;

    Ok(Authored {
        author,
        svg,
        version,
        script_path,
        passed,
    })
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    std::fs::write(path, text).map_err(|e| Error::io(format!("cannot write {}", path.display()), e))
}

/// The highest-numbered `vN.svg` in the working folder. The painter is asked for each revision
/// as a new file so the versions are the iteration history (K2).
fn latest_svg(work: &Path) -> Result<Option<(u32, PathBuf)>> {
    let entries = std::fs::read_dir(work)
        .map_err(|e| Error::io(format!("cannot list {}", work.display()), e))?;
    let mut best: Option<(u32, PathBuf)> = None;
    for entry in entries {
        let entry = entry.map_err(|e| Error::io(format!("cannot list {}", work.display()), e))?;
        let name = entry.file_name();
        let Some(number) = name
            .to_str()
            .and_then(|n| n.strip_prefix('v'))
            .and_then(|n| n.strip_suffix(".svg"))
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        if best.as_ref().is_none_or(|(b, _)| number > *b) {
            best = Some((number, entry.path()));
        }
    }
    Ok(best)
}

fn ground_text(definition: &Definition) -> String {
    if definition.ground.is_empty() {
        "ground".into()
    } else {
        definition.ground.join(", ")
    }
}

fn blockout_prompt(args: &AuthorArgs, definition: &Definition, kind: &str, work: &Path) -> String {
    let w = definition.canvas.width;
    let h = definition.canvas.height;
    let viewbox = format!("0 0 {w} {h}");
    let persona = args.personas.join(format!("{}.md", definition.persona));
    let v1 = work.join("v1.svg");
    let v2 = work.join("v2.svg");
    let mut text = format!(
        "You are painting one Cinnabar sprite asset, using the cinnabar-sprite skill. Work from the Cinnabar repo root (the current directory). Before drawing, read these files in this order:\n\
         1. `{SKILL}`\n\
         2. `{persona}`\n\
         3. `{palette}` (never edit it)\n\
         4. `{CRAFT}` (the craft rules; follow the critique checklist and process)\n\n\
         ASSET ROW\n\
         - id: `{asset}` (a new id; do NOT touch existing assets)\n\
         - kind: `{kind}`\n\
         - size: {w}×{h} (the SVG viewBox must be {viewbox})\n\
         - ground: `{ground}`\n\
         - sitting: `{sitting}`\n\
         - brief: \"{brief}\"\n",
        persona = persona.display(),
        palette = args.palette.display(),
        asset = args.asset,
        ground = ground_text(definition),
        sitting = definition.sitting,
        brief = definition.brief,
    );
    if let Some(counterpart) = &definition.counterpart {
        text.push_str(&format!(
            "- counterpart: `{counterpart}` (an actor this one must read differently from, C4; look at `assets/{counterpart}/{counterpart}.png`)\n"
        ));
    }
    text.push_str(&format!(
        "\nMEDIUM CONSTRAINTS (the converter refuses anything else)\n\
         - root `<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{viewbox}\" width=\"{w}\" height=\"{h}\">`\n\
         - children are `<rect x y width height fill=\"#RRGGBB\"/>` only, with integer coordinates\n\
         - `fill` is an exact hex from `{palette}`; transparent pixels are simply no rect\n\
         - no `<path>`, `<polygon>`, `<circle>`, `<ellipse>`, `<g>`, `<style>`, text or images; no transform, opacity, stroke, fill-opacity, rx/ry, gradients or filters\n\
         - straight top-down view; one light source, top-left unless the brief says otherwise\n\
         - Do not use Bash and do not write code to generate pixels; you make every pixel decision (Cinnabar rule 4).\n\n\
         This first pass is a blockout, not the deliverable: write it to `{v1}`. I will render the 8× zoom and the true-size frame on the ground to PNG, then resume this session so you can read them, critique against the craft checklist, and write a revised `{v2}`. Keep v1 untouched.\n\n\
         Reply with one short line: what you're unsure about.\n",
        palette = args.palette.display(),
        v1 = v1.display(),
        v2 = v2.display(),
    ));
    text
}

fn review_prompt(
    args: &AuthorArgs,
    definition: &Definition,
    work: &Path,
    version: u32,
    final_pass: bool,
) -> String {
    let w = definition.canvas.width;
    let h = definition.canvas.height;
    let stem = format!("v{version}");
    let images = format!(
        "- `{}` — the 8× zoom on a checkerboard\n\
         - `{}` — the true size (1:1) frame on the ground in the 320×180 screen\n\
         - `{}` — the frame magnified 3× for viewing only\n",
        work.join(format!("{stem}-zoom.png")).display(),
        work.join(format!("{stem}-frame.png")).display(),
        work.join(format!("{stem}-frame-3x.png")).display(),
    );
    let next = work.join(format!("v{}.svg", version + 1));
    if final_pass {
        format!(
            "Read the rendered images of your latest drawing (PNG files with your Read tool):\n{images}\n\
             This is the final look pass. Critique it honestly against every line of the craft checklist in `{CRAFT}` — silhouette at 1:1, value separation from the ground, clusters vs noise, one top-left light, cel shading, outline style, no banding/pillow shading/gradients/dither, curve stepping, and whether it is the thing rather than a stand-in. The gate's C5 fails dominant colours that sit inside the ground ramp's luminance range, so the big masses need to stand clear of `{ground}`.\n\n\
             If it still needs fixes, write a revised NEW file `{next}` (same {w}×{h} medium constraints: integer `<rect>`s only, palette hexes from `{palette}`, do not touch earlier versions) with the exact fixes. If it genuinely reads at 1:1 and you would SHIP it, leave `{stem}.svg` as the final and say so. Do not use Bash and do not write code to generate pixels.\n\n\
             Reply with your checklist verdict (SHIP or FIX with the exact fixes) and one line on what is weakest about the final drawing.\n",
            ground = ground_text(definition),
            next = next.display(),
            palette = args.palette.display(),
        )
    } else {
        format!(
            "Now read these three rendered images with your Read tool (they are PNGs):\n{images}\n\
             Judge the drawing honestly against the craft checklist in `{CRAFT}`: silhouette at 1:1, clusters vs noise, one top-left light, cel shading, selective outlines from the sprite's own ramp, no banding/pillow shading/gradients/dither, curves step smoothly, the thing vs a stand-in, and C5 value separation from the ground (`{ground}`). Reply with the short checklist critique (what is weakest and the exact fixes), then write a revised drawing as a NEW file `{next}` (same {w}×{h} medium constraints: integer `<rect>`s only, palette hexes from `{palette}`, do not touch earlier versions). Keep it the same subject and brief. Do not use Bash and do not write code to generate pixels.\n\n\
             Reply with one short line after writing it: what you changed and what still worries you.\n",
            ground = ground_text(definition),
            next = next.display(),
            palette = args.palette.display(),
        )
    }
}

fn fix_prompt(
    args: &AuthorArgs,
    definition: &Definition,
    work: &Path,
    version: u32,
    refusal: &str,
) -> String {
    let w = definition.canvas.width;
    let h = definition.canvas.height;
    let next = work.join(format!("v{}.svg", version + 1));
    format!(
        "The SVG printer refused `v{version}.svg`:\n{refusal}\n\n\
         Fix the drawing: write a corrected NEW file `{next}` (same {w}×{h} medium constraints: integer `<rect>`s only, palette hexes from `{palette}`, no other elements or attributes, do not touch earlier versions). Do not use Bash and do not write code to generate pixels.\n\n\
         Reply with one short line: what you fixed.\n",
        next = next.display(),
        palette = args.palette.display(),
    )
}
