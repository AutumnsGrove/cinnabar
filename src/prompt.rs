//! The prompt string for one step.
//!
//! The full prefix the painter reads: persona, brief, palette, gate rules and the last gate
//! result, the tool schemas, the last few steps with what each returned, and the notes drained
//! for this step. It is built the same way every time from the same inputs: its hash goes in
//! the log (`prompt_hash`), and that hash is how someone can later say what the painter was
//! shown without us storing every prompt.

use std::fmt::Write;

use crate::gate::CheckResult;

/// How many recent steps the prompt shows. Enough to remember what was tried and what it
/// returned; short enough that the prompt does not grow with the sitting (K47).
pub const HISTORY_STEPS: usize = 5;

/// Longest observation text kept verbatim in the history. A `read log` can be long; the painter
/// is told it was cut rather than silently given half a sentence (K47).
pub const OBSERVATION_CAP: usize = 1000;

/// One completed step: the calls it made and what each returned.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryStep {
    pub step: u32,
    pub calls: Vec<String>,
    pub observations: Vec<String>,
}

pub struct PromptInput<'a> {
    pub persona_name: &'a str,
    pub persona_text: &'a str,
    pub persona_hash: &'a str,
    pub brief_id: &'a str,
    pub brief: &'a str,
    pub brief_hash: &'a str,
    pub kind: Option<&'a str>,
    pub ground: &'a [String],
    pub canvas: &'a str,
    pub canvas_hash: &'a str,
    pub palette: &'a str,
    pub gate_rules: &'a str,
    /// The results of the most recent gate run, if it has run yet.
    pub last_check: Option<&'a [CheckResult]>,
    /// The tool surface as JSON Schema text.
    pub tools: &'a str,
    pub step: u32,
    pub max_steps: u32,
    pub history: &'a [HistoryStep],
    /// Notes drained for this step, oldest first, as `(id, text)`.
    pub notes: &'a [(u64, &'a str)],
}

/// Cut a long observation to `OBSERVATION_CAP` characters, saying so when it happens. Counted
/// in characters rather than bytes so a multi-byte character is never split in half.
fn capped(text: &str) -> String {
    let count = text.chars().count();
    if count <= OBSERVATION_CAP {
        return text.to_string();
    }
    let head: String = text.chars().take(OBSERVATION_CAP).collect();
    format!("{head}\n... (truncated; {count} characters in full)")
}

pub fn build(input: &PromptInput<'_>) -> String {
    let mut out = String::new();
    // `write!` into a `String` cannot fail, so the `Result` is ignored. Anything that wrote to
    // a file here would have to handle it.
    let _ = writeln!(
        out,
        "## persona: {} (sha256 {})",
        input.persona_name, input.persona_hash
    );
    let _ = writeln!(out, "{}\n", input.persona_text.trim_end());

    let _ = writeln!(out, "## brief");
    let _ = writeln!(
        out,
        "id: {}",
        if input.brief_id.is_empty() {
            "(none)"
        } else {
            input.brief_id
        }
    );
    let _ = writeln!(out, "sha256: {}", input.brief_hash);
    if input.brief.is_empty() {
        let _ = writeln!(out, "(the brief is empty)\n");
    } else {
        let _ = writeln!(out, "{}\n", input.brief.trim_end());
    }

    let _ = writeln!(out, "## asset");
    let _ = writeln!(
        out,
        "kind: {}",
        input
            .kind
            .unwrap_or("(none: this sitting is not making an asset)")
    );
    let _ = writeln!(
        out,
        "ground: {}",
        if input.ground.is_empty() {
            "(none declared)".to_string()
        } else {
            input.ground.join(", ")
        }
    );
    let _ = writeln!(out, "canvas: {}", input.canvas);
    let _ = writeln!(out, "canvas hash: {}\n", input.canvas_hash);

    let _ = writeln!(out, "## palette");
    let _ = writeln!(out, "{}", input.palette.trim_end());

    let _ = writeln!(out, "\n## gate rules");
    let _ = writeln!(out, "{}", input.gate_rules.trim_end());
    let _ = writeln!(
        out,
        "step: {} of {} ({} steps left)",
        input.step,
        input.max_steps,
        input.max_steps.saturating_sub(input.step)
    );
    match input.last_check {
        None => {
            let _ = writeln!(out, "last run: not run yet");
        }
        Some(results) if results.iter().all(|r| r.passed) => {
            let _ = writeln!(out, "last run: no failures");
            for r in results {
                let _ = writeln!(out, "  {}", crate::gate::describe(r));
            }
        }
        Some(results) => {
            let failing: Vec<&str> = results
                .iter()
                .filter(|r| !r.passed)
                .map(|r| r.id.as_str())
                .collect();
            let _ = writeln!(out, "last run: failing {}", failing.join(", "));
            for r in results {
                let _ = writeln!(out, "  {}", crate::gate::describe(r));
            }
        }
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## tools (JSON Schema)");
    let _ = writeln!(out, "{}\n", input.tools.trim_end());

    let _ = writeln!(
        out,
        "## history (last {} steps, oldest first)",
        HISTORY_STEPS
    );
    let start = input.history.len().saturating_sub(HISTORY_STEPS);
    if input.history.is_empty() {
        let _ = writeln!(out, "(nothing yet: this is the first step)");
    }
    for entry in &input.history[start..] {
        let _ = writeln!(out, "step {}:", entry.step);
        for call in &entry.calls {
            let _ = writeln!(out, "  call: {call}");
        }
        for observation in &entry.observations {
            let _ = writeln!(out, "  result: {}", capped(observation));
        }
    }

    let _ = writeln!(out, "\n## notes for this step");
    if input.notes.is_empty() {
        let _ = writeln!(out, "(no notes)");
    }
    for (id, text) in input.notes {
        let _ = writeln!(out, "note {id}: {text}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(id: &str, passed: bool, detail: &str) -> CheckResult {
        CheckResult {
            id: id.into(),
            name: "check".into(),
            passed,
            measured: 0.5,
            detail: detail.into(),
        }
    }

    fn input<'a>(
        notes: &'a [(u64, &'a str)],
        history: &'a [HistoryStep],
        last_check: Option<&'a [CheckResult]>,
    ) -> PromptInput<'a> {
        PromptInput {
            persona_name: "sprite-painter",
            persona_text: "You are painting one small object.",
            persona_hash: "ph",
            brief_id: "valley-01",
            brief: "a crate",
            brief_hash: "bh",
            kind: Some("prop"),
            ground: &[],
            canvas: "canvas 16x16, palette p v2 (1 colours in 0 ramps)",
            canvas_hash: "ch",
            palette: "palette p v2 (final): 1 colours",
            gate_rules: "C1 palette conformance: ...",
            last_check,
            tools: "[{\"name\":\"px\"}]",
            step: 3,
            max_steps: 10,
            history,
            notes,
        }
    }

    #[test]
    fn same_inputs_same_prompt() {
        let notes = [(7, "wider handle")];
        assert_eq!(
            build(&input(&notes, &[], None)),
            build(&input(&notes, &[], None))
        );
    }

    #[test]
    fn the_prefix_is_the_persona_brief_palette_gate_and_tools() {
        let prompt = build(&input(&[], &[], None));
        assert!(prompt.contains("## persona: sprite-painter (sha256 ph)"));
        assert!(prompt.contains("You are painting one small object."));
        assert!(prompt.contains("a crate"));
        assert!(prompt.contains("kind: prop"));
        assert!(prompt.contains("canvas 16x16"));
        assert!(prompt.contains("palette p v2"));
        assert!(prompt.contains("C1 palette conformance"));
        assert!(prompt.contains("\"name\":\"px\""));
        assert!(prompt.contains("last run: not run yet"));
        assert!(prompt.contains("(no notes)"));
    }

    #[test]
    fn notes_and_failures_appear_in_the_prompt() {
        let failures = [check("C1", false, "2 pixels are not in the palette")];
        let prompt = build(&input(&[(7, "wider handle")], &[], Some(&failures)));
        assert!(prompt.contains("note 7: wider handle"));
        assert!(prompt.contains("last run: failing C1"));
        assert!(prompt.contains("2 pixels are not in the palette"));
    }

    #[test]
    fn history_shows_calls_and_results_and_keeps_only_the_last_few() {
        let history: Vec<HistoryStep> = (1..=HISTORY_STEPS + 2)
            .map(|step| HistoryStep {
                step: step as u32,
                calls: vec![format!("probe {{\"x\":{step},\"y\":0}}")],
                observations: vec![format!("({step}, 0) empty")],
            })
            .collect();
        let prompt = build(&input(&[], &history, None));
        assert!(!prompt.contains("step 1:"), "{prompt}");
        assert!(!prompt.contains("step 2:"), "{prompt}");
        assert!(prompt.contains("step 3:"), "{prompt}");
        assert!(
            prompt.contains(&format!("step {}:", HISTORY_STEPS + 2)),
            "{prompt}"
        );
        assert!(prompt.contains("result: (7, 0) empty"), "{prompt}");
    }

    #[test]
    fn a_long_observation_is_cut_and_says_so() {
        let history = [HistoryStep {
            step: 1,
            calls: vec!["read {\"what\":\"log\"}".into()],
            observations: vec!["x".repeat(OBSERVATION_CAP + 50)],
        }];
        let prompt = build(&input(&[], &history, None));
        assert!(
            prompt.contains("truncated; 1050 characters in full"),
            "{prompt}"
        );
        assert!(!prompt.contains(&"x".repeat(OBSERVATION_CAP + 1)));
    }
}
