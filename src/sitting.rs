//! The loop: one sitting, from `sitting.start` to `sitting.end`.
//!
//! The order follows `docs/SPEC.md` § The loop. The thing to keep in mind while reading is that
//! every branch writes to the log, including the ones that do nothing: a refusal, an empty step
//! and a refused undo are events, because the log records what happened, not what was meant.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::assets;
use crate::canvas::Canvas;
use crate::error::{Error, Result};
use crate::formats;
use crate::gate::{self, CheckResult};
use crate::hash::sha256_hex;
use crate::layout::Layout;
use crate::log::{Body, CanvasSpec, LogWriter, PaletteRef};
use crate::manifest::{Author, Manifest};
use crate::observe;
use crate::painter::{CostTotals, Observation, Painter, RawCall, ScriptStep, Turn};
use crate::palette::Palette;
use crate::persona::{self, Persona};
use crate::prompt::{self, HistoryStep, PromptInput};
use crate::render;
use crate::tools::{self, Outcome, Refusal};

// `publish` and the asset library reads live in a child module, which can see this module's
// private fields and keeps this file about the loop.
mod publish;

/// Written into every log, because K23 says the artefact must not imply more than it delivers.
const REPRODUCES: &str = "canvas, ops, decisions, queue and gate results; not the model";

/// The settings of a sitting. All of them are logged with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// A script may set only the fields it cares about; the rest come from `Default` below.
#[serde(default)]
pub struct Config {
    /// A sitting that loops forever is a runaway bill, so it is bounded and the bound is logged.
    pub max_steps: u32,
    /// The undo toggle (K3). Off, `undo` still answers, with a refusal.
    pub undo_enabled: bool,
    /// Run the gate after every this-many steps. 0 means only at the end.
    pub check_every: u32,
    /// Most steering notes a single step may consume, so a burst cannot drown the brief.
    pub queue_cap: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            max_steps: 100,
            undo_enabled: true,
            check_every: 5,
            queue_cap: 3,
        }
    }
}

/// The immutable inputs of a sitting (K20): none of this changes once the sitting starts.
#[derive(Debug, Clone, Deserialize)]
pub struct Definition {
    pub sitting: String,
    pub persona: String,
    #[serde(default)]
    pub brief: String,
    pub canvas: CanvasSpec,
    #[serde(default)]
    pub config: Config,
    /// Doors and a walkable mask. Without one there is nothing for C6 to measure.
    #[serde(default)]
    pub layout: Option<Layout>,
    /// What the brief says this asset sits on, as ramp or colour names. `look` draws its frame
    /// on the first of them, and C5 measures against all of them.
    #[serde(default)]
    pub ground: Vec<String>,
    /// The asset format (`prop`, `actor`...). A sitting that declares one is making an asset,
    /// which is what switches on the asset checks and makes `publish` available.
    #[serde(default)]
    pub kind: Option<String>,
    /// The brief's name, for the manifest. C9 insists on one.
    #[serde(default)]
    pub brief_id: String,
    /// For an actor: the id of the published asset it must read differently from (C4).
    #[serde(default)]
    pub counterpart: Option<String>,
    /// Who authored the drawing, when a coding agent painted the pixel-grid SVG this scripted
    /// sitting applies (K51). Absent for a script written by hand.
    #[serde(default)]
    pub author: Option<Author>,
}

/// What a run needs that is not part of the sitting itself.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Where `look` writes its pictures, in a folder named for the sitting. `None` renders and
    /// logs them but writes no files, which is what the unit tests want.
    pub out_dir: Option<PathBuf>,
    /// The asset library, where `publish` writes and `read assets` looks. `None` means there
    /// is no library, and those tools say so rather than guess.
    pub assets_dir: Option<PathBuf>,
    /// Where the persona markdown files live. A sitting needs its persona file: the text is
    /// the system prompt and its hash is provenance (K47), so `None` is an error.
    pub personas_dir: Option<PathBuf>,
}

/// A sitting id becomes a folder name, so it is held to a short, boring alphabet. Otherwise a
/// script with `"sitting": "../../x"` could write pictures outside the output directory.
fn check_sitting_id(id: &str) -> Result<()> {
    if !assets::valid_id(id) {
        return Err(Error::Script(format!(
            "sitting id `{id}` must be 1 to 64 characters of letters, digits, - _ and ., not starting with a dot"
        )));
    }
    Ok(())
}

/// A scripted sitting file: a definition plus what the scripted painter does at each step.
#[derive(Debug, Clone, Deserialize)]
pub struct Script {
    #[serde(flatten)]
    pub definition: Definition,
    #[serde(default)]
    pub steps: Vec<ScriptStep>,
}

impl Script {
    pub fn from_json(text: &str) -> Result<Script> {
        serde_json::from_str(text).map_err(|e| Error::json("script is not a valid sitting", e))
    }
}

/// How a sitting ended.
#[derive(Debug)]
pub struct Finished {
    pub canvas: Canvas,
    pub passed: bool,
    /// `done`, `max_steps` or `painter_exhausted`.
    pub reason: &'static str,
    pub steps: u32,
    pub results: Vec<CheckResult>,
    /// What the sitting's model steps cost, when the painter reported usage.
    pub cost: Option<CostTotals>,
}

/// The steering queue: FIFO, drained and never peeked (spec § The steering queue).
#[derive(Default)]
struct Queue {
    waiting: VecDeque<(u64, String)>,
    next_id: u64,
}

impl Queue {
    fn push(&mut self, text: String) {
        self.next_id += 1;
        self.waiting.push_back((self.next_id, text));
    }

    fn drain(&mut self, cap: usize) -> Vec<(u64, String)> {
        let take = cap.min(self.waiting.len());
        self.waiting.drain(..take).collect()
    }
}

/// How many of its own most recent log lines `read log` shows.
const READ_LOG_LINES: usize = 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteArgs {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LookArgs {
    zoom: Option<u32>,
}

fn write_png(folder: &Path, name: &str, image: &render::Image) -> Result<()> {
    let path = folder.join(name);
    std::fs::write(&path, render::encode_png(image)?)
        .map_err(|e| Error::io(format!("cannot write {}", path.display()), e))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    what: String,
}

/// Read a tool's arguments into a struct. A call with no arguments at all arrives as JSON
/// `null`, which a struct cannot be read from even when every field is optional, so it is
/// treated as `{}`: `look` with nothing means "look with the defaults", and a tool with a
/// required field says which field is missing instead of "invalid type: null".
fn parse_args<T: for<'de> Deserialize<'de>>(
    tool: &str,
    args: &Value,
) -> std::result::Result<T, Refusal> {
    let args = if args.is_null() {
        Value::Object(Default::default())
    } else {
        args.clone()
    };
    serde_json::from_value(args).map_err(|e| Refusal::BadArgs(format!("`{tool}` arguments: {e}")))
}

/// The one-step undo record: the most recent op, and the pixels it overwrote.
type PendingUndo = (u64, Vec<(usize, u8)>);

/// What one tool call returns to the painter: the text it reads back, and any picture files.
#[derive(Debug, Clone, Default)]
struct ToolReturn {
    text: String,
    images: Vec<String>,
}

impl ToolReturn {
    fn text(text: impl Into<String>) -> Self {
        ToolReturn {
            text: text.into(),
            images: Vec::new(),
        }
    }
}

struct Sitting<'a, W: Write> {
    /// The persona read from its file at the start: its text is the prompt and its hash is
    /// recorded in the log and the manifest.
    persona: Persona,
    /// Who is painting, for the manifest.
    model: String,
    /// Who authored the drawing when a coding agent painted it, for the log and the manifest.
    author: Option<Author>,
    brief_hash: String,
    /// Set by `publish`. From then on the canvas is fixed, so the manifest stays true.
    published: Option<Manifest>,
    /// The other body, for an actor's C4.
    counterpart: Option<Canvas>,
    options: &'a Options,
    ground: [u8; 3],
    definition: &'a Definition,
    palette: &'a Palette,
    layout: Option<&'a Layout>,
    log: &'a mut LogWriter<W>,
    canvas: Canvas,
    /// Check ids that failed the last time the gate ran, by the loop or by the painter.
    failing: Vec<String>,
    /// The full result of the last gate run, for the prompt and for `check`'s reply.
    last_check: Option<Vec<CheckResult>>,
    /// What the painter has written to itself with `note`, oldest first.
    journal: Vec<String>,
    undo_enabled: bool,
    /// `Some` only while there is an op that `undo` may revert.
    pending_undo: Option<PendingUndo>,
    /// True from an undo until the next op. It is what tells "nothing to undo yet" apart from
    /// "you already used your undo", which have different refusal reasons.
    just_undone: bool,
}

pub fn run<W: Write>(
    definition: &Definition,
    painter: &mut dyn Painter,
    palette: &Palette,
    log: &mut LogWriter<W>,
    options: &Options,
) -> Result<Finished> {
    let config = &definition.config;
    check_sitting_id(&definition.sitting)?;
    let Some(personas_dir) = &options.personas_dir else {
        return Err(Error::Script(format!(
            "persona `{}` cannot be read: no personas directory is configured",
            definition.persona
        )));
    };
    let persona = persona::load(personas_dir, &definition.persona)?;
    let persona_name = persona.name.clone();
    let persona_hash = persona.hash.clone();
    let ground = render::ground_colour(palette, &definition.ground)?;
    if let Some(kind) = &definition.kind
        && !formats::is_kind(kind)
    {
        return Err(Error::Script(format!(
            "kind `{kind}` is not a format; the formats are {}",
            formats::KINDS.join(", ")
        )));
    }
    let counterpart = match (&definition.counterpart, &options.assets_dir) {
        (None, _) => None,
        (Some(id), Some(library)) => Some(assets::load(library, id)?),
        (Some(id), None) => {
            return Err(Error::Script(format!(
                "counterpart `{id}` needs an asset library to be read from"
            )));
        }
    };
    if config.queue_cap == 0 {
        // Otherwise a note would be accepted and then never consumed.
        return Err(Error::Script("queue_cap must be at least 1".into()));
    }

    // Refuse a layout that does not fit the canvas before anything is logged, so a sitting never
    // starts against a mask it cannot be measured by.
    let layout = definition.layout.as_ref();
    if let Some(layout) = layout {
        layout.check(definition.canvas.width, definition.canvas.height)?;
    }

    let brief_hash = sha256_hex(&[definition.brief.as_bytes()]);
    // When a coding agent authored the drawing, the manifest and the log name it: the resolved
    // model replaces `scripted`, and the author block carries the session, revision rounds and
    // cost (K51). Otherwise the painter names itself.
    let author = definition.author.clone();
    let model = author
        .as_ref()
        .map(|a| a.model.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| painter.model());
    let mut sitting = Sitting {
        persona,
        model,
        author,
        brief_hash: brief_hash.clone(),
        published: None,
        counterpart,
        options,
        ground,
        definition,
        palette,
        layout,
        log,
        canvas: Canvas::blank(definition.canvas.width, definition.canvas.height)?,
        failing: Vec::new(),
        last_check: None,
        journal: Vec::new(),
        undo_enabled: config.undo_enabled,
        pending_undo: None,
        just_undone: false,
    };

    sitting.log.append(Body::SittingStart {
        sitting: definition.sitting.clone(),
        brief: brief_hash.clone(),
        persona: persona_name,
        persona_hash,
        palette: Box::new(PaletteRef {
            name: palette.name.clone(),
            version: palette.version,
            hash: palette.hash.clone(),
        }),
        canvas: definition.canvas.clone(),
        config: config.clone(),
        kind: definition.kind.clone(),
        brief_id: definition.brief_id.clone(),
        counterpart: definition.counterpart.clone(),
        ground: definition.ground.clone(),
        layout: layout.map(Layout::hash),
        model: sitting.model.clone(),
        author: sitting.author.clone().map(Box::new),
        reproduces: REPRODUCES.to_string(),
    })?;

    let mut queue = Queue::default();
    let mut step = 0;
    // Prefix pieces that do not change during a sitting are built once.
    let palette_text = observe::describe_palette(palette);
    let gate_rules = gate::rules_text();
    let tool_schemas = serde_json::to_string_pretty(&tools::schemas())
        .map_err(|e| Error::json("the tool schemas could not be serialised for the prompt", e))?;
    let mut history: Vec<HistoryStep> = Vec::new();
    // What the previous step's calls returned, handed to the painter with its next turn.
    let mut observations: Vec<Observation> = Vec::new();
    // What the model steps have cost so far; `None` until a painter reports usage.
    let mut totals: Option<CostTotals> = None;

    // `loop` is an expression: the value of the `break` is how the sitting ended.
    let reason = loop {
        if step >= config.max_steps {
            break "max_steps";
        }
        step += 1;

        for text in painter.arrivals(step) {
            queue.push(text);
        }
        let notes = queue.drain(config.queue_cap);
        for (id, text) in &notes {
            sitting.log.append(Body::Steer {
                note: *id,
                text: text.clone(),
                step,
            })?;
        }

        let note_refs: Vec<(u64, &str)> = notes.iter().map(|(id, t)| (*id, t.as_str())).collect();
        let canvas_hash = sitting.canvas.hash();
        let canvas_text = observe::describe_canvas(&sitting.canvas, palette);
        let prompt = prompt::build(&PromptInput {
            persona_name: &sitting.persona.name,
            persona_text: &sitting.persona.text,
            persona_hash: &sitting.persona.hash,
            brief_id: &definition.brief_id,
            brief: &definition.brief,
            brief_hash: &brief_hash,
            kind: definition.kind.as_deref(),
            ground: &definition.ground,
            canvas: &canvas_text,
            canvas_hash: &canvas_hash,
            palette: &palette_text,
            gate_rules: &gate_rules,
            last_check: sitting.last_check.as_deref(),
            tools: &tool_schemas,
            step,
            max_steps: config.max_steps,
            history: &history,
            notes: &note_refs,
        });
        sitting.log.append(Body::Step {
            step,
            prompt_hash: sha256_hex(&[prompt.as_bytes()]),
            notes: notes.iter().map(|(id, _)| *id).collect(),
        })?;

        let turn = Turn {
            step,
            prompt: &prompt,
            observations: &observations,
        };
        let Some(reply) = painter.step(&turn)? else {
            break "painter_exhausted";
        };

        // The reply's usage is evidence and money: log it and add it to the sitting's totals
        // before anything the painter asked for is done.
        if let Some(usage) = &reply.usage {
            sitting.log.append(Body::Usage {
                step,
                usage: usage.clone(),
            })?;
            totals.get_or_insert_with(CostTotals::default).add(usage);
        }

        // The next step starts with a fresh slate of results; the previous ones live on in
        // `history` inside the prompt.
        observations = Vec::new();

        if reply.calls.is_empty() {
            let text = reply.text;
            sitting.log.append(Body::EmptyStep {
                step,
                text: text.clone(),
            })?;
            history.push(HistoryStep {
                step,
                calls: Vec::new(),
                observations: vec![format!("(no tool calls) {text}")],
            });
            continue;
        }

        let mut done = false;
        let mut step_calls = Vec::new();
        for call in &reply.calls {
            let (is_done, returned) = sitting.handle(step, call)?;
            let args = if call.args.is_null() {
                String::new()
            } else {
                format!(" {}", call.args)
            };
            step_calls.push(format!("{}{args}", call.tool));
            observations.push(Observation {
                tool: call.tool.clone(),
                args: call.args.clone(),
                text: returned.text.clone(),
                images: returned.images,
            });
            if is_done {
                done = true;
                break;
            }
        }
        history.push(HistoryStep {
            step,
            calls: step_calls,
            observations: observations.iter().map(|o| o.text.clone()).collect(),
        });
        if done {
            break "done";
        }

        if config.check_every > 0 && step % config.check_every == 0 {
            sitting.check(step)?;
        }
    };

    // The gate always runs once more at the end: a sitting that ends with failing checks is a
    // sitting that failed, however it ended.
    let results = sitting.gate_results();
    let passed = gate::passed(&results);
    sitting.log.append(Body::SittingEnd {
        canvas_hash: sitting.canvas.hash(),
        passed,
        reason: reason.to_string(),
        steps: step,
        failures: gate::failures(&results),
        cost: totals.clone(),
    })?;

    Ok(Finished {
        canvas: sitting.canvas,
        passed,
        reason,
        steps: step,
        results,
        cost: totals,
    })
}

impl<W: Write> Sitting<'_, W> {
    /// Handle one tool call. Returns whether it was `done`, and what the painter is told back.
    fn handle(&mut self, step: u32, call: &RawCall) -> Result<(bool, ToolReturn)> {
        match call.tool.as_str() {
            "done" => {
                self.log.append(Body::Done { step })?;
                Ok((true, ToolReturn::text("done")))
            }
            "undo" => Ok((false, self.undo()?)),
            "look" => Ok((false, self.look(step, &call.args)?)),
            "publish" => Ok((false, self.publish(&call.args)?)),
            "note" => Ok((false, self.note(&call.args)?)),
            "read" => Ok((false, self.read(&call.args)?)),
            // These three take no arguments, and one that is given some is refused rather than
            // ignored: an argument that does nothing is a painter that believes it did something.
            "check" => {
                if let Some(refused) = self.expect_no_args("check", &call.args)? {
                    return Ok((false, refused));
                }
                self.check(step)?;
                Ok((false, ToolReturn::text(self.gate_summary())))
            }
            "palette" => {
                if let Some(refused) = self.expect_no_args("palette", &call.args)? {
                    return Ok((false, refused));
                }
                let text = observe::describe_palette(self.palette);
                self.observed("palette", &call.args, &text)?;
                Ok((false, ToolReturn::text(text)))
            }
            "canvas" => {
                if let Some(refused) = self.expect_no_args("canvas", &call.args)? {
                    return Ok((false, refused));
                }
                let text = observe::describe_canvas(&self.canvas, self.palette);
                self.observed("canvas", &call.args, &text)?;
                Ok((false, ToolReturn::text(text)))
            }
            name => {
                let returned = self.tool(name, &call.args)?;
                Ok((false, returned))
            }
        }
    }

    /// What the gate needs to know about this sitting. For an asset sitting that includes its
    /// format, its ground, the manifest once published, and the other body for an actor.
    fn context<'s>(
        &'s self,
        ground: &'s [String],
        manifest: Option<&'s Manifest>,
    ) -> gate::Context<'s> {
        let asset = self
            .definition
            .kind
            .as_deref()
            .map(|kind| gate::AssetContext {
                kind,
                ground,
                manifest,
                counterpart: self.counterpart.as_ref(),
            });
        gate::Context::new(self.palette)
            .with_layout(self.layout)
            .with_asset(asset)
    }

    /// The gate as it stands: against the ground the painter declared when it published, or the
    /// brief's ground before that.
    fn gate_results(&self) -> Vec<CheckResult> {
        let ground = match &self.published {
            Some(manifest) => manifest.ground.as_slice(),
            None => self.definition.ground.as_slice(),
        };
        gate::run(&self.canvas, &self.context(ground, self.published.as_ref()))
    }

    /// The last gate run in words.
    fn gate_summary(&self) -> String {
        match &self.last_check {
            Some(results) => gate::describe_results(results),
            None => "the gate has not run".to_string(),
        }
    }

    /// Run the gate now and log the result. The loop does this on a timer and the painter can
    /// do it on demand with `check`; either way it is the same event, so a reader of the log
    /// sees one kind of record however the gate came to run.
    fn check(&mut self, step: u32) -> Result<()> {
        let results = self.gate_results();
        self.failing = gate::failures(&results);
        self.last_check = Some(results.clone());
        self.log.append(Body::Check {
            step,
            failures: self.failing.clone(),
            results,
        })?;
        Ok(())
    }

    /// Log a read-only observation: what was asked, and a hash of what the painter was shown.
    fn observed(&mut self, tool: &str, args: &Value, text: &str) -> Result<()> {
        self.log.append(Body::Read {
            tool: tool.to_string(),
            args: args.clone(),
            digest: sha256_hex(&[text.as_bytes()]),
            images: Vec::new(),
        })?;
        Ok(())
    }

    /// `Some(refusal)` when arguments were given to a tool that takes none. Otherwise `None`.
    fn expect_no_args(&mut self, tool: &str, args: &Value) -> Result<Option<ToolReturn>> {
        let empty = args.is_null() || args.as_object().is_some_and(|o| o.is_empty());
        if empty {
            Ok(None)
        } else {
            Ok(Some(self.refuse(
                tool,
                &Refusal::BadArgs(format!("`{tool}` takes no arguments")),
            )?))
        }
    }

    /// `look`: what the canvas looks like, and what the gate says about it right now.
    ///
    /// The gate runs first and is logged as an ordinary `check`, so "the picture plus the current
    /// failures" is literally what happens and nothing the painter was shown is missing from the
    /// log. Two pictures come back: a magnified one for checking pixels, and the asset at true
    /// size on its ground inside the project screen, which is the one that matters.
    fn look(&mut self, step: u32, args: &Value) -> Result<ToolReturn> {
        let requested = match parse_args::<LookArgs>("look", args) {
            Ok(a) => a.zoom,
            Err(refusal) => return self.refuse("look", &refusal),
        };
        let factor = requested.unwrap_or_else(|| render::default_zoom(&self.canvas));
        if factor == 0 || factor > render::MAX_ZOOM {
            let bad = Refusal::BadArgs(format!("`look` zoom must be 1 to {}", render::MAX_ZOOM));
            return self.refuse("look", &bad);
        }
        if render::zoomed_side(&self.canvas, factor).is_none() {
            let too_big = Refusal::OutOfBounds(format!(
                "zoom {factor} would make a picture over {} pixels a side; try a smaller zoom",
                render::MAX_SIDE
            ));
            return self.refuse("look", &too_big);
        }

        self.check(step)?;
        let zoomed = render::zoom(&self.canvas, self.palette, factor);
        let framed = render::frame(&self.canvas, self.palette, self.ground);

        // Hash the pixels and the failures, not the PNG bytes: an encoder may compress the same
        // picture differently from one version to the next, and a replay must not care.
        let failures = self.failing.join(",");
        let digest = sha256_hex(&[&zoomed.rgb, &framed.rgb, failures.as_bytes()]);

        // The files are named for the event that mentions them, so the log says where to look.
        let seq = self.log.next_seq();
        let names = vec![
            format!("look-{seq}-zoom.png"),
            format!("look-{seq}-frame.png"),
        ];
        self.log.append(Body::Read {
            tool: "look".to_string(),
            args: args.clone(),
            digest,
            images: names.clone(),
        })?;

        let mut images = Vec::new();
        if let Some(out) = &self.options.out_dir {
            let folder = out.join(&self.definition.sitting);
            std::fs::create_dir_all(&folder)
                .map_err(|e| Error::io(format!("cannot create {}", folder.display()), e))?;
            write_png(&folder, &names[0], &zoomed)?;
            write_png(&folder, &names[1], &framed)?;
            images.extend(
                names
                    .iter()
                    .map(|name| folder.join(name).display().to_string()),
            );
        }
        // The text names the files by their log names, not their full paths, so the prompt does
        // not depend on where the output folder happens to be. `images` carries the real paths.
        let pictures = if images.is_empty() {
            "no picture files written (no output directory)".to_string()
        } else {
            format!(
                "pictures: {} (in the sitting's output folder)",
                names.join(", ")
            )
        };
        let text = format!(
            "looked at the canvas: zoom {factor}x (pixels) and true size on the ground in the \
             320x180 screen; {pictures}\n{}",
            self.gate_summary()
        );
        Ok(ToolReturn { text, images })
    }

    fn note(&mut self, args: &Value) -> Result<ToolReturn> {
        match parse_args::<NoteArgs>("note", args) {
            Ok(a) if !a.text.trim().is_empty() => {
                self.journal.push(a.text.clone());
                self.log.append(Body::Note { text: a.text })?;
                Ok(ToolReturn::text("noted"))
            }
            Ok(_) => self.refuse(
                "note",
                &Refusal::BadArgs("`note` needs some text".to_string()),
            ),
            Err(refusal) => self.refuse("note", &refusal),
        }
    }

    /// `read`: the painter reading its own inputs. Plain text, hashed into the log and returned.
    fn read(&mut self, args: &Value) -> Result<ToolReturn> {
        let what = match parse_args::<ReadArgs>("read", args) {
            Ok(a) => a.what,
            Err(refusal) => return self.refuse("read", &refusal),
        };
        let text = match what.as_str() {
            "brief" if self.definition.brief.is_empty() => "(the brief is empty)".to_string(),
            "brief" => self.definition.brief.clone(),
            "this" => self.describe_sitting(),
            "journal" if self.journal.is_empty() => "(the journal is empty)".to_string(),
            "journal" => self
                .journal
                .iter()
                .enumerate()
                .map(|(i, line)| format!("{}. {line}", i + 1))
                .collect::<Vec<_>>()
                .join("\n"),
            "log" => self.log.tail(READ_LOG_LINES).join("\n"),
            "assets" => match self.assets_text()? {
                Ok(text) => text,
                Err(refusal) => return self.refuse("read", &refusal),
            },
            other => {
                return self.refuse(
                    "read",
                    &Refusal::BadArgs(format!(
                        "`read` what must be brief, assets, this, journal or log, not `{other}`"
                    )),
                );
            }
        };
        self.observed("read", args, &text)?;
        Ok(ToolReturn::text(text))
    }

    fn describe_sitting(&self) -> String {
        let d = self.definition;
        format!(
            "sitting {}\npersona {} (sha256 {})\n{}\nmax_steps {}, undo {}, check every {} steps\nlayout: {}",
            d.sitting,
            self.persona.name,
            self.persona.hash,
            observe::describe_canvas(&self.canvas, self.palette),
            d.config.max_steps,
            if d.config.undo_enabled { "on" } else { "off" },
            d.config.check_every,
            if self.layout.is_some() { "yes" } else { "none" },
        )
    }

    fn tool(&mut self, name: &str, args: &Value) -> Result<ToolReturn> {
        let parsed = tools::parse(name, args);
        if let Ok(call) = &parsed
            && call.mutates()
            && let Some(done) = &self.published
        {
            let fixed = Refusal::Unsupported(format!(
                "`{}` is published and fixed; changing the canvas now would make its manifest untrue",
                done.id
            ));
            return self.refuse(name, &fixed);
        }
        // A stamp copies from a published asset, which has to be fetched first. Its hash goes in
        // the log with the op, so replay can prove it is reading the very same source.
        let source = match parsed.as_ref().ok().and_then(|call| call.stamp_source()) {
            Some(id) => match self.stamp_source(id) {
                Ok(canvas) => Some(canvas),
                Err(refusal) => return self.refuse(name, &refusal),
            },
            None => None,
        };
        let source_hash = source.as_ref().map(Canvas::hash);
        let outcome = parsed.and_then(|call| {
            tools::apply_with(&mut self.canvas, self.palette, &call, source.as_ref())
        });
        match outcome {
            Err(refusal) => self.refuse(name, &refusal),
            Ok(Outcome::Mutated { previous }) => {
                // Count only the pixels whose value actually differs, so "changed" is true even
                // when a tool paints the colour that was already there.
                let changed = previous
                    .iter()
                    .filter(|(index, old)| self.canvas.pixels()[*index] != *old)
                    .count();
                let seq = self.log.append(Body::Op {
                    tool: name.to_string(),
                    args: args.clone(),
                    digest: self.canvas.hash(),
                    source: source_hash,
                })?;
                self.pending_undo = Some((seq, previous));
                self.just_undone = false;
                Ok(ToolReturn::text(format!("changed {changed} pixels")))
            }
            Ok(Outcome::Observed(shown)) => {
                self.log.append(Body::Read {
                    tool: name.to_string(),
                    args: args.clone(),
                    digest: sha256_hex(&[shown.as_bytes()]),
                    images: Vec::new(),
                })?;
                Ok(ToolReturn::text(shown))
            }
        }
    }

    fn refuse(&mut self, tool: &str, refusal: &Refusal) -> Result<ToolReturn> {
        self.log.append(Body::Refused {
            tool: tool.to_string(),
            reason: refusal.reason().to_string(),
            detail: refusal.detail().to_string(),
        })?;
        let text = if refusal.detail().is_empty() {
            format!("refused ({})", refusal.reason())
        } else {
            format!("refused ({}): {}", refusal.reason(), refusal.detail())
        };
        Ok(ToolReturn::text(text))
    }

    /// One small undo (K3, spec § Undo). It reverts the most recent op and only that: after it,
    /// the painter must make a new op before it may undo again, so repeated `undo` cannot become
    /// a history scrub by the back door.
    fn undo(&mut self) -> Result<ToolReturn> {
        if let Some(done) = &self.published {
            let fixed = Refusal::Unsupported(format!(
                "`{}` is published and fixed, so there is nothing to undo",
                done.id
            ));
            return self.refuse("undo", &fixed);
        }
        let reason = if !self.undo_enabled {
            "undo_disabled"
        } else if self.just_undone {
            "undo_needs_new_op"
        } else {
            "nothing_to_undo"
        };

        // `take` moves the record out and leaves `None`, which is what makes a second undo
        // impossible without a new op putting one back.
        let pending = if self.undo_enabled {
            self.pending_undo.take()
        } else {
            None
        };
        match pending {
            None => {
                self.log.append(Body::Refused {
                    tool: "undo".to_string(),
                    reason: reason.to_string(),
                    detail: String::new(),
                })?;
                Ok(ToolReturn::text(format!("refused ({reason})")))
            }
            Some((target, previous)) => {
                self.canvas.restore(&previous);
                self.log.append(Body::Undo { target })?;
                self.just_undone = true;
                Ok(ToolReturn::text(format!("undid op seq {target}")))
            }
        }
    }
}
