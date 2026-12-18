//! Milestone 2, the model-free half: the prompt is real, observations come back to the painter,
//! and the persona is a file whose hash is recorded. No key, no network, no money.
//!
//! These tests drive `sitting::run` directly with a `Recorder` painter that captures the turns
//! it was given, because what matters is not the canvas but what the painter was shown.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use cinnabar::error::Result;
use cinnabar::hash::sha256_hex;
use cinnabar::log::{Body, Clock, LogWriter, read_events};
use cinnabar::manifest::Manifest;
use cinnabar::painter::{Observation, Painter, RawCall, Reply, Turn, Usage};
use cinnabar::palette::Palette;
use cinnabar::sitting::{self, Definition, Options};
use common::{PALETTE, PERSONAS, scratch};

/// A painter that records every turn it is given and replays canned replies.
struct Recorder {
    replies: Vec<Reply>,
    next: usize,
    turns: Vec<(u32, String, Vec<Observation>)>,
}

impl Recorder {
    fn new(replies: Vec<Reply>) -> Self {
        Recorder {
            replies,
            next: 0,
            turns: Vec::new(),
        }
    }
}

impl Painter for Recorder {
    fn step(&mut self, turn: &Turn<'_>) -> Result<Option<Reply>> {
        self.turns.push((
            turn.step,
            turn.prompt.to_string(),
            turn.observations.to_vec(),
        ));
        let reply = self.replies.get(self.next).cloned();
        self.next += 1;
        Ok(reply)
    }

    fn model(&self) -> String {
        "recorder".into()
    }
}

fn call(tool: &str, args: serde_json::Value) -> RawCall {
    RawCall {
        tool: tool.into(),
        args,
    }
}

fn reply(calls: Vec<RawCall>) -> Reply {
    Reply {
        text: String::new(),
        calls,
        usage: None,
    }
}

fn definition(persona: &str) -> Definition {
    serde_json::from_value(json!({
        "sitting": "m2-test",
        "persona": persona,
        "brief": "a 16x16 crate with a clasp",
        "brief_id": "m2-crate",
        "canvas": {"width": 16, "height": 16},
        "kind": "prop",
        "ground": ["ground"]
    }))
    .unwrap()
}

fn palette() -> Palette {
    Palette::load(Path::new(PALETTE)).unwrap()
}

fn personas() -> PathBuf {
    PathBuf::from(PERSONAS)
}

fn run(
    dir: &Path,
    definition: &Definition,
    painter: &mut Recorder,
) -> Result<(sitting::Finished, String, Vec<Body>)> {
    let mut log = LogWriter::new(Vec::new(), Clock::Fixed(0));
    let finished = sitting::run(
        definition,
        painter,
        &palette(),
        &mut log,
        &Options {
            out_dir: Some(dir.join("out")),
            assets_dir: Some(dir.join("assets")),
            personas_dir: Some(personas()),
        },
    )?;
    let text = String::from_utf8(log.into_inner()).unwrap();
    let bodies = read_events(&text)
        .unwrap()
        .into_iter()
        .map(|e| e.body)
        .collect();
    Ok((finished, text, bodies))
}

#[test]
fn the_prompt_carries_the_persona_brief_palette_gate_rules_and_tool_schemas() {
    let dir = scratch("m2-prompt");
    let mut painter = Recorder::new(vec![reply(vec![call("done", json!(null))])]);
    run(&dir, &definition("sprite-painter"), &mut painter).unwrap();

    assert_eq!(painter.turns.len(), 1);
    let (step, prompt, observations) = &painter.turns[0];
    assert_eq!(*step, 1);
    assert!(observations.is_empty(), "nothing has been observed yet");

    let persona_text = fs::read_to_string(personas().join("sprite-painter.md")).unwrap();
    let persona_hash = sha256_hex(&[persona_text.as_bytes()]);
    assert!(
        prompt.contains(persona_text.trim_end()),
        "the persona file's text is not the system prompt"
    );
    assert!(prompt.contains(&format!(
        "## persona: sprite-painter (sha256 {persona_hash})"
    )));
    assert!(prompt.contains("a 16x16 crate with a clasp"), "{prompt}");
    assert!(prompt.contains("id: m2-crate"));
    assert!(prompt.contains("kind: prop"));
    assert!(prompt.contains("ground: ground"));
    assert!(prompt.contains("palette dusk-salvage"), "{prompt}");
    assert!(prompt.contains("## gate rules"));
    assert!(prompt.contains("C1 palette conformance"));
    assert!(prompt.contains("## tools (JSON Schema)"));
    assert!(prompt.contains("\"name\": \"probe\""), "{prompt}");
    assert!(prompt.contains("last run: not run yet"));
    assert!(prompt.contains("(nothing yet: this is the first step)"));
    assert!(prompt.contains("step: 1 of "));
}

#[test]
fn observations_come_back_to_the_painter_and_into_the_next_prompt() {
    let dir = scratch("m2-observations");
    let mut painter = Recorder::new(vec![
        reply(vec![
            call("px", json!({"x": 0, "y": 0, "c": "clay_4"})),
            call("probe", json!({"x": 0, "y": 0})),
            call("read", json!({"what": "brief"})),
            call("check", json!(null)),
            call("look", json!(null)),
        ]),
        reply(vec![call("done", json!(null))]),
    ]);
    run(&dir, &definition("sprite-painter"), &mut painter).unwrap();

    assert_eq!(painter.turns.len(), 2);
    let (_, second_prompt, observed) = &painter.turns[1];
    assert_eq!(observed.len(), 5);
    assert_eq!(observed[0].tool, "px");
    assert_eq!(observed[0].text, "changed 1 pixels");
    assert_eq!(observed[1].tool, "probe");
    assert!(
        observed[1].text.contains("clay_4 luminance"),
        "{:?}",
        observed[1]
    );
    assert_eq!(observed[2].tool, "read");
    assert_eq!(observed[2].text, "a 16x16 crate with a clasp");
    assert_eq!(observed[3].tool, "check");
    assert!(observed[3].text.contains("C1 palette conformance: pass"));
    assert!(observed[3].text.contains("C5 contrast against ground"));
    assert_eq!(observed[4].tool, "look");
    assert!(observed[4].text.contains("zoom"), "{}", observed[4].text);
    assert!(observed[4].text.contains("look-"));
    assert_eq!(observed[4].images.len(), 2);
    for path in &observed[4].images {
        assert!(Path::new(path).exists(), "{path} was not written");
    }

    // The same observations are in the next prompt, as the previous step's history.
    for expected in [
        "call: probe {\"x\":0,\"y\":0}",
        "result: (0, 0) clay_4 luminance",
        "result: a 16x16 crate with a clasp",
        "result: C1 palette conformance: pass",
        "step 1:",
    ] {
        assert!(
            second_prompt.contains(expected),
            "{expected} missing:\n{second_prompt}"
        );
    }
}

#[test]
fn the_prompt_shows_only_the_last_few_steps() {
    let dir = scratch("m2-history");
    let mut replies: Vec<Reply> = (0..8)
        .map(|i| reply(vec![call("note", json!({"text": format!("line {i}")}))]))
        .collect();
    replies.push(reply(vec![call("done", json!(null))]));
    let mut painter = Recorder::new(replies);
    run(&dir, &definition("sprite-painter"), &mut painter).unwrap();

    let last_prompt = &painter.turns.last().unwrap().1;
    assert!(last_prompt.contains("step 8:"), "{}", &last_prompt);
    assert!(
        last_prompt.contains("step 4:"),
        "the last 5 steps should be shown"
    );
    assert!(
        !last_prompt.contains("step 3:"),
        "older steps should fall off"
    );
    assert!(!last_prompt.contains("step 1:"));
}

#[test]
fn the_persona_hash_is_logged_and_written_into_the_manifest() {
    let dir = scratch("m2-persona-hash");
    let mut painter = Recorder::new(vec![reply(vec![
        call("px", json!({"x": 0, "y": 0, "c": "clay_4"})),
        call("publish", json!({"name": "m2-crate"})),
        call("done", json!(null)),
    ])]);
    let (_, _, bodies) = run(&dir, &definition("sprite-painter"), &mut painter).unwrap();

    let persona_text = fs::read_to_string(personas().join("sprite-painter.md")).unwrap();
    let expected = sha256_hex(&[persona_text.as_bytes()]);
    let logged = bodies
        .iter()
        .find_map(|b| match b {
            Body::SittingStart {
                persona,
                persona_hash,
                ..
            } => Some((persona.clone(), persona_hash.clone())),
            _ => None,
        })
        .expect("the log starts with sitting.start");
    assert_eq!(logged, ("sprite-painter".to_string(), expected.clone()));

    let manifest: Manifest = serde_json::from_str(
        &fs::read_to_string(dir.join("assets/m2-crate/manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest.persona, "sprite-painter");
    assert_eq!(manifest.persona_hash, expected);
    assert!(manifest.missing_provenance().is_empty());
}

#[test]
fn a_missing_persona_file_stops_the_sitting_before_anything_is_logged() {
    let dir = scratch("m2-missing-persona");
    let mut painter = Recorder::new(vec![reply(vec![call("done", json!(null))])]);
    let error = run(&dir, &definition("nobody"), &mut painter)
        .unwrap_err()
        .to_string();
    assert!(error.contains("nobody.md"), "{error}");
    assert!(
        painter.turns.is_empty(),
        "the painter should never have been asked"
    );

    let error = run(&dir, &definition("../sprite-painter"), &mut painter)
        .unwrap_err()
        .to_string();
    assert!(error.contains("persona"), "{error}");
}

#[test]
fn a_scripted_sitting_still_replays_and_records_the_same_prompt_hash() {
    // The model-free half must not change what ScriptedPainter does: same script, same log.
    use cinnabar::painter::ScriptedPainter;
    use cinnabar::sitting::Script;

    let dir = scratch("m2-scripted");
    let script: Script = Script::from_json(
        r#"{"sitting":"m2-scripted","persona":"sprite-painter","brief":"a thing",
            "canvas":{"width":16,"height":16},"kind":"prop","ground":["ground"],"brief_id":"b",
            "steps":[{"calls":[{"tool":"px","args":{"x":0,"y":0,"c":"clay_4"}}]},
                     {"calls":[{"tool":"done"}]}]}"#,
    )
    .unwrap();
    let pal = palette();
    let mut hashes = Vec::new();
    for n in 0..2 {
        let mut log = LogWriter::new(Vec::new(), Clock::Fixed(0));
        let mut painter = ScriptedPainter::new(script.steps.clone());
        sitting::run(
            &script.definition,
            &mut painter,
            &pal,
            &mut log,
            &Options {
                out_dir: Some(dir.join(format!("out{n}"))),
                assets_dir: Some(dir.join("assets")),
                personas_dir: Some(personas()),
            },
        )
        .unwrap();
        let text = String::from_utf8(log.into_inner()).unwrap();
        let events = read_events(&text).unwrap();
        let prompt_hash = events
            .iter()
            .find_map(|e| match &e.body {
                Body::Step { prompt_hash, .. } => Some(prompt_hash.clone()),
                _ => None,
            })
            .unwrap();
        hashes.push((text, prompt_hash));
    }
    assert_eq!(hashes[0].0, hashes[1].0, "two scripted runs differed");
    assert_eq!(hashes[0].1, hashes[1].1);
}

#[test]
fn model_usage_is_logged_per_step_and_totalled_at_the_end() {
    let dir = scratch("m2-usage");
    let first = Reply {
        text: String::new(),
        calls: vec![call("note", json!({"text": "thinking"}))],
        usage: Some(Usage {
            model: "deepseek-v4.1-flash".into(),
            prompt_tokens: 100,
            completion_tokens: 20,
            reasoning_tokens: Some(5),
            cache_read_tokens: Some(40),
            cache_write_tokens: None,
            cost_usd: Some(0.0),
            list_cost_usd: Some(0.001),
            allowance_usd: Some(0.001),
            estimated_usd: Some(0.0008),
            billing_source: Some("go".into()),
            estimated_by_api: Some(false),
        }),
    };
    let second = Reply {
        text: String::new(),
        calls: vec![call("done", json!(null))],
        usage: Some(Usage {
            model: "deepseek-v4.1-flash".into(),
            prompt_tokens: 50,
            completion_tokens: 10,
            cost_usd: Some(0.0),
            list_cost_usd: None,
            allowance_usd: Some(0.002),
            estimated_usd: Some(0.0004),
            ..Usage::default()
        }),
    };
    let mut painter = Recorder::new(vec![first, second]);
    let (finished, _, bodies) = run(&dir, &definition("sprite-painter"), &mut painter).unwrap();

    let usage_events: Vec<&Usage> = bodies
        .iter()
        .filter_map(|b| match b {
            Body::Usage { usage, .. } => Some(usage),
            _ => None,
        })
        .collect();
    assert_eq!(usage_events.len(), 2);
    assert_eq!(usage_events[0].list_cost_usd, Some(0.001));
    assert_eq!(usage_events[1].allowance_usd, Some(0.002));

    let cost = finished.cost.expect("the sitting totals its usage");
    assert_eq!(cost.model, "deepseek-v4.1-flash");
    assert_eq!(cost.prompt_tokens, 150);
    assert_eq!(cost.completion_tokens, 30);
    assert_eq!(cost.cost_usd, Some(0.0));
    assert_eq!(cost.allowance_usd, Some(0.003));
    assert_eq!(cost.list_cost_usd, Some(0.001));
    assert!((cost.estimated_usd.unwrap() - 0.0012).abs() < 1e-12);
    assert_eq!(cost.estimated_cost_usd(), Some(0.001));

    let ended = bodies
        .iter()
        .find_map(|b| match b {
            Body::SittingEnd { cost, .. } => Some(cost.clone()),
            _ => None,
        })
        .unwrap();
    let ended = ended.expect("sitting.end carries the totals");
    assert_eq!(ended.prompt_tokens, cost.prompt_tokens);
    assert_eq!(ended.completion_tokens, cost.completion_tokens);
    assert_eq!(ended.list_cost_usd, cost.list_cost_usd);
    assert!((ended.estimated_usd.unwrap() - cost.estimated_usd.unwrap()).abs() < 1e-12);
}
