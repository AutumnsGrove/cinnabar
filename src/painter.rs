//! Painters: whatever produces a step's tool calls.
//!
//! Milestone 0 has one, `ScriptedPainter`, which reads its calls from a file. That is the whole
//! point of the milestone: with no model in it, a wrong canvas is the harness's fault and nobody
//! else's. A model provider arrives in milestone 2 by implementing the same trait.

use serde::Deserialize;
use serde_json::Value;

/// A tool call as the painter wrote it: a name and untyped arguments. Understanding it is the
/// harness's job (`tools::parse`), not the painter's.
#[derive(Debug, Clone, Deserialize)]
pub struct RawCall {
    pub tool: String,
    #[serde(default)]
    pub args: Value,
}

/// What one tool call showed the painter: the text it gets back, and any picture files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Observation {
    pub tool: String,
    pub args: Value,
    /// What the tool returned, as plain text. This is what the painter reads, not just what
    /// the log hashed.
    pub text: String,
    /// Files `look` wrote, when it wrote them.
    pub images: Vec<String>,
}

/// Everything a painter is given at the start of a step: the step number, the full prompt
/// (persona, brief, palette, gate, tools, history, notes) and the structured results of the
/// previous step's tool calls.
pub struct Turn<'a> {
    pub step: u32,
    pub prompt: &'a str,
    pub observations: &'a [Observation],
}

/// What a painter returned for one step.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Reply {
    /// Anything it said besides calling tools. Logged when there are no calls.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub calls: Vec<RawCall>,
}

pub trait Painter {
    /// Produce the next step's reply, or `None` if this painter has nothing more to say.
    fn step(&mut self, turn: &Turn<'_>) -> Option<Reply>;

    /// Who or what is painting, for the manifest. A model reports its model id.
    fn model(&self) -> String {
        "unknown".to_string()
    }

    /// Steering notes that arrive just before `step`. Stands in for the web surface and the
    /// note file of milestone 3; a painter that has no notes keeps the default.
    fn arrivals(&mut self, _step: u32) -> Vec<String> {
        Vec::new()
    }
}

/// One scripted step: notes that arrive before it, and what the painter does in it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScriptStep {
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(flatten)]
    pub reply: Reply,
}

pub struct ScriptedPainter {
    steps: Vec<ScriptStep>,
}

impl ScriptedPainter {
    pub fn new(steps: Vec<ScriptStep>) -> Self {
        ScriptedPainter { steps }
    }

    fn at(&self, step: u32) -> Option<&ScriptStep> {
        // Steps are numbered from 1; the script is a 0-based list.
        self.steps.get((step as usize).checked_sub(1)?)
    }
}

impl Painter for ScriptedPainter {
    fn step(&mut self, turn: &Turn<'_>) -> Option<Reply> {
        self.at(turn.step).map(|s| s.reply.clone())
    }

    fn arrivals(&mut self, step: u32) -> Vec<String> {
        self.at(step).map(|s| s.notes.clone()).unwrap_or_default()
    }

    fn model(&self) -> String {
        "scripted".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_step_reads_notes_text_and_calls() {
        let step: ScriptStep = serde_json::from_str(
            r#"{"notes":["lower"],"text":"hm","calls":[{"tool":"px","args":{"x":0,"y":0,"c":"a"}}]}"#,
        )
        .unwrap();
        assert_eq!(step.notes, vec!["lower"]);
        assert_eq!(step.reply.text, "hm");
        assert_eq!(step.reply.calls[0].tool, "px");
    }

    fn turn(step: u32) -> Turn<'static> {
        Turn {
            step,
            prompt: "",
            observations: &[],
        }
    }

    #[test]
    fn the_painter_runs_out() {
        let mut painter = ScriptedPainter::new(vec![ScriptStep::default()]);
        assert!(painter.step(&turn(1)).is_some());
        assert!(painter.step(&turn(2)).is_none());
        assert!(painter.step(&turn(0)).is_none());
    }
}
