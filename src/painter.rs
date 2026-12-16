//! Painters: whatever produces a step's tool calls.
//!
//! Milestone 0 has one, `ScriptedPainter`, which reads its calls from a file. That is the whole
//! point of the milestone: with no model in it, a wrong canvas is the harness's fault and nobody
//! else's. A model provider arrives in milestone 2 by implementing the same trait.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Result;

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

/// What one model request cost and used. Every field the provider reports is kept, plus our own
/// estimate from the published rate card where the provider reports tokens but no list cost, so
/// a sitting's cost is a recorded number and not a guess afterwards (K48).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub model: String,
    #[serde(default)]
    pub prompt_tokens: u64,
    #[serde(default)]
    pub completion_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
    /// US dollars the API says it charged (`usage.cost`). On a Go subscription this is 0 while
    /// the request is inside the plan's allowance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// US dollars at the model's list prices, from `usage.opencode.list_cost`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_cost_usd: Option<f64>,
    /// US dollars of the Go plan's monthly allowance this request counted
    /// (`usage.opencode.allowance`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowance_usd: Option<f64>,
    /// Our own estimate from the token counts and the published rate card, so there is a number
    /// even if the provider omits its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billing_source: Option<String>,
    /// `usage.opencode.estimated`: true when OpenCode says its cost is an estimate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_by_api: Option<bool>,
}

/// The totals a sitting accumulated over its steps.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CostTotals {
    pub model: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowance_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_usd: Option<f64>,
}

impl CostTotals {
    /// Add one step's usage, summing the optional money fields only if they were reported.
    pub fn add(&mut self, usage: &Usage) {
        if self.model.is_empty() {
            self.model = usage.model.clone();
        }
        self.prompt_tokens += usage.prompt_tokens;
        self.completion_tokens += usage.completion_tokens;
        fn add_money(total: &mut Option<f64>, value: Option<f64>) {
            if let Some(value) = value {
                *total = Some(total.unwrap_or(0.0) + value);
            }
        }
        add_money(&mut self.cost_usd, usage.cost_usd);
        add_money(&mut self.list_cost_usd, usage.list_cost_usd);
        add_money(&mut self.allowance_usd, usage.allowance_usd);
        add_money(&mut self.estimated_usd, usage.estimated_usd);
    }

    /// The best per-sitting cost estimate: the provider's list cost when it gave one, our own
    /// estimate otherwise, and `None` if no step reported tokens or money at all.
    pub fn estimated_cost_usd(&self) -> Option<f64> {
        match (self.list_cost_usd, self.estimated_usd) {
            (Some(list), _) => Some(list),
            (None, Some(est)) => Some(est),
            (None, None) => None,
        }
    }
}

/// What a painter returned for one step.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Reply {
    /// Anything it said besides calling tools. Logged when there are no calls.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub calls: Vec<RawCall>,
    /// What this step cost, when the painter is a model that reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
}

pub trait Painter {
    /// Produce the next step's reply, or `None` if this painter has nothing more to say. A
    /// provider that cannot be reached returns an error: the sitting stops, and the log is left
    /// without `sitting.end` rather than quietly claiming it ended normally.
    fn step(&mut self, turn: &Turn<'_>) -> Result<Option<Reply>>;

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
    fn step(&mut self, turn: &Turn<'_>) -> Result<Option<Reply>> {
        Ok(self.at(turn.step).map(|s| s.reply.clone()))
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
        assert!(painter.step(&turn(1)).unwrap().is_some());
        assert!(painter.step(&turn(2)).unwrap().is_none());
        assert!(painter.step(&turn(0)).unwrap().is_none());
    }
    #[test]
    fn cost_totals_sum_only_reported_money_and_prefer_the_api_list_cost() {
        let mut totals = CostTotals::default();
        totals.add(&Usage {
            model: "m".into(),
            prompt_tokens: 100,
            completion_tokens: 20,
            cache_read_tokens: Some(50),
            cost_usd: Some(0.0),
            list_cost_usd: None,
            allowance_usd: Some(0.001),
            estimated_usd: Some(0.002),
            billing_source: Some("go".into()),
            ..Usage::default()
        });
        totals.add(&Usage {
            model: "m".into(),
            prompt_tokens: 10,
            completion_tokens: 5,
            cost_usd: Some(0.0),
            list_cost_usd: Some(0.003),
            allowance_usd: Some(0.003),
            estimated_usd: Some(0.004),
            ..Usage::default()
        });
        assert_eq!(totals.prompt_tokens, 110);
        assert_eq!(totals.completion_tokens, 25);
        assert_eq!(totals.cost_usd, Some(0.0));
        assert_eq!(totals.allowance_usd, Some(0.004));
        assert_eq!(totals.estimated_cost_usd(), Some(0.003));
        assert_eq!(CostTotals::default().estimated_cost_usd(), None);
    }
}
