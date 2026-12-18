//! The log: append-only JSON Lines, one event per line, and the artefact of a sitting.
//!
//! The writer only ever appends and the file is created with `create_new`, so starting a
//! sitting can never overwrite an earlier one. Events are written and flushed before the loop
//! moves on, because a log that lags the canvas is a log that can lie after a crash.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::gate::CheckResult;
use crate::manifest::Author;
use crate::painter::{CostTotals, Usage};
use crate::sitting::Config;

/// Where the log's timestamps come from.
///
/// `Fixed` exists for scripted sittings: with no real clock in the log, two runs of the same
/// script produce the same bytes, which is a stronger determinism check than comparing hashes.
#[derive(Debug, Clone, Copy)]
pub enum Clock {
    System,
    Fixed(u64),
}

impl Clock {
    fn now(self) -> u64 {
        match self {
            Clock::Fixed(t) => t,
            // A clock set before 1970 reads as 0 rather than failing a sitting over a timestamp.
            Clock::System => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        }
    }
}

/// One line of the log. `seq` counts from 0 with no gaps; `t` is unix seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub t: u64,
    // `flatten` puts the body's fields on the same JSON object as `seq` and `t`, and the
    // `type` tag on `Body` says which variant to read back.
    #[serde(flatten)]
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaletteRef {
    pub name: String,
    pub version: u32,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasSpec {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Body {
    #[serde(rename = "sitting.start")]
    SittingStart {
        sitting: String,
        /// SHA-256 of the brief text, fixed for the whole sitting (K20).
        brief: String,
        persona: String,
        /// SHA-256 of the persona file's text (K47). Absent in logs from before personas
        /// were read from their files.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        persona_hash: String,
        palette: Box<PaletteRef>,
        canvas: CanvasSpec,
        config: Config,
        /// The asset format, when the sitting is making an asset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        /// The brief's name, and the other body an actor is checked against (C4).
        #[serde(default, skip_serializing_if = "String::is_empty")]
        brief_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counterpart: Option<String>,
        /// The ground the brief says this asset sits on, as ramp or colour names.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ground: Vec<String>,
        /// Hash of the layout (doors and walkable mask) the sitting was held to, if it had one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<String>,
        /// Who painted it: `scripted` or the model id. Absent in logs from before milestone 2's
        /// provider half.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        model: String,
        /// Who authored the drawing when a coding agent painted it (K51): tool, model, session
        /// id, revision rounds and the harness's cost estimate. Absent for a scripted sitting
        /// with no author recorded and for a provider-driven sitting. Boxed so the variant stays
        /// near the size of the others.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        author: Option<Box<Author>>,
        /// K23, stated in the artefact rather than implied by it.
        reproduces: String,
    },
    /// The start of a step: what the painter was shown (by hash) and which notes it was given.
    #[serde(rename = "step")]
    Step {
        step: u32,
        prompt_hash: String,
        notes: Vec<u64>,
    },
    /// A steering note, drained from the queue and consumed at `step`.
    #[serde(rename = "steer")]
    Steer { note: u64, text: String, step: u32 },
    /// A tool call that changed the canvas. `digest` is the canvas hash *after* the call.
    #[serde(rename = "op")]
    Op {
        tool: String,
        args: Value,
        digest: String,
        /// For `stamp`: the hash of the source canvas it copied from. Published assets are never
        /// overwritten, so this is what lets replay prove it is reading the same source.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
    /// A tool call that changed nothing. `digest` is the hash of what the painter was shown.
    #[serde(rename = "read")]
    Read {
        tool: String,
        args: Value,
        digest: String,
        /// Files this read wrote, relative to the sitting's output directory. Only `look`
        /// has any.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<String>,
    },
    /// The most recent op was reverted. `target` is that op's `seq`.
    #[serde(rename = "undo")]
    Undo { target: u64 },
    #[serde(rename = "refused")]
    Refused {
        tool: String,
        reason: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        detail: String,
    },
    /// A model that said something and called nothing is evidence about the prompt (spec).
    #[serde(rename = "empty_step")]
    EmptyStep { step: u32, text: String },
    /// One model response's token counts and cost, as the provider reported it (K48). Scripted
    /// sittings have none.
    #[serde(rename = "usage")]
    Usage {
        step: u32,
        #[serde(flatten)]
        usage: Usage,
    },
    #[serde(rename = "check")]
    Check {
        step: u32,
        failures: Vec<String>,
        results: Vec<CheckResult>,
    },
    /// The asset was written to the library. `failures` are the checks it failed when it was
    /// written: an asset with a failing check may be published, but the manifest says why it
    /// should not be used.
    #[serde(rename = "publish")]
    Publish {
        asset: String,
        kind: String,
        canvas_hash: String,
        failures: Vec<String>,
    },
    /// A line the painter wrote to its own journal, for later steps or later sittings.
    #[serde(rename = "note")]
    Note { text: String },
    /// The painter said it is finished. The gate still decides whether it is.
    #[serde(rename = "done")]
    Done { step: u32 },
    #[serde(rename = "sitting.end")]
    SittingEnd {
        canvas_hash: String,
        passed: bool,
        /// `done`, `max_steps` or `painter_exhausted`.
        reason: String,
        steps: u32,
        failures: Vec<String>,
        /// Totals across the sitting's model steps, absent for scripted sittings.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost: Option<CostTotals>,
    },
}

/// How many of the most recent lines a `LogWriter` keeps in memory for `read log`.
const TAIL: usize = 50;

pub struct LogWriter<W: Write> {
    out: W,
    next_seq: u64,
    clock: Clock,
    /// The last `TAIL` lines written, so the painter can read its own recent history without
    /// the writer ever reading the file back.
    recent: VecDeque<String>,
}

impl LogWriter<File> {
    /// Create a new log file. Fails if the file exists: a log is evidence and a second sitting
    /// must never be able to overwrite the first.
    pub fn create(path: &Path, clock: Clock) -> Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| {
                Error::io(
                    format!(
                        "cannot create log {} (it must not already exist)",
                        path.display()
                    ),
                    e,
                )
            })?;
        Ok(LogWriter::new(file, clock))
    }
}

impl<W: Write> LogWriter<W> {
    pub fn new(out: W, clock: Clock) -> Self {
        LogWriter {
            out,
            next_seq: 0,
            clock,
            recent: VecDeque::with_capacity(TAIL),
        }
    }

    /// Append one event and return its `seq`. Flushed before returning, so the line is with the
    /// OS before the loop acts on it. (A power cut can still lose it; a crashed process cannot.)
    pub fn append(&mut self, body: Body) -> Result<u64> {
        let seq = self.next_seq;
        let event = Event {
            seq,
            t: self.clock.now(),
            body,
        };
        let line =
            serde_json::to_string(&event).map_err(|e| Error::json("cannot encode an event", e))?;
        self.out
            .write_all(line.as_bytes())
            .and_then(|()| self.out.write_all(b"\n"))
            .and_then(|()| self.out.flush())
            .map_err(|e| Error::io("cannot write to the log", e))?;
        self.next_seq += 1;
        if self.recent.len() == TAIL {
            self.recent.pop_front();
        }
        self.recent.push_back(line);
        Ok(seq)
    }

    /// The log's clock, in unix seconds. A manifest takes its date from the same clock the
    /// events do, so a fixed clock gives a fixed date.
    pub fn now(&self) -> u64 {
        self.clock.now()
    }

    /// The `seq` the next event will get. Lets a caller name a file after an event before
    /// writing the event that mentions it.
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// The last `n` lines written (at most `TAIL`), oldest first.
    pub fn tail(&self, n: usize) -> Vec<&str> {
        let skip = self.recent.len().saturating_sub(n);
        self.recent.iter().skip(skip).map(String::as_str).collect()
    }

    pub fn into_inner(self) -> W {
        self.out
    }
}

/// Read a whole log back. Checks that `seq` runs 0, 1, 2… with no gaps, because a gap means a
/// line was lost or edited and nothing built on that log can be trusted.
pub fn read_events(text: &str) -> Result<Vec<Event>> {
    let mut events = Vec::new();
    for (line_number, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: Event = serde_json::from_str(line)
            .map_err(|e| Error::json(format!("log line {} is not an event", line_number + 1), e))?;
        let expected = events.len() as u64;
        if event.seq != expected {
            return Err(Error::Replay(format!(
                "log line {} has seq {}, expected {expected}: the log has a gap or was edited",
                line_number + 1,
                event.seq
            )));
        }
        events.push(event);
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write_all(bodies: Vec<Body>) -> String {
        let mut log = LogWriter::new(Vec::new(), Clock::Fixed(7));
        for body in bodies {
            log.append(body).unwrap();
        }
        String::from_utf8(log.into_inner()).unwrap()
    }

    #[test]
    fn events_round_trip_through_a_line_of_json() {
        let text = write_all(vec![
            Body::Op {
                tool: "px".into(),
                args: json!({"x": 1, "y": 2, "c": "rust"}),
                digest: "abc".into(),
                source: None,
            },
            Body::Undo { target: 0 },
            Body::Refused {
                tool: "undo".into(),
                reason: "undo_needs_new_op".into(),
                detail: String::new(),
            },
            Body::Done { step: 3 },
        ]);
        let events = read_events(&text).unwrap();
        assert_eq!(events.len(), 4);
        assert_eq!(events[1].body, Body::Undo { target: 0 });
        assert!(events.iter().all(|e| e.t == 7));
    }

    #[test]
    fn the_line_has_the_flat_shape_the_spec_shows() {
        let text = write_all(vec![Body::Undo { target: 4 }]);
        assert_eq!(text, "{\"seq\":0,\"t\":7,\"type\":\"undo\",\"target\":4}\n");
    }

    #[test]
    fn a_gap_in_seq_is_refused() {
        let text = write_all(vec![Body::Done { step: 1 }, Body::Done { step: 2 }]);
        let without_first: String = text.lines().skip(1).map(|l| format!("{l}\n")).collect();
        assert!(matches!(read_events(&without_first), Err(Error::Replay(_))));
    }

    #[test]
    fn a_garbled_line_names_its_line_number() {
        let message = read_events("not json\n").unwrap_err().to_string();
        assert!(message.contains("line 1"), "{message}");
    }

    #[test]
    fn create_refuses_to_overwrite_an_existing_log() {
        let path =
            std::env::temp_dir().join(format!("cinnabar-log-test-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        LogWriter::create(&path, Clock::Fixed(0)).expect("first create works");
        let second = LogWriter::create(&path, Clock::Fixed(0));
        let _ = std::fs::remove_file(&path);
        assert!(second.is_err());
    }
}
