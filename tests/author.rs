//! `cinnabar author`: the Claude Code authoring route, driven offline with a fake `claude` and a
//! fake printer — no network, no subscription, no python — plus one test that drives the real
//! SVG printer so its flags are checked.

mod common;

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use cinnabar::author::{self, AuthorArgs, Claude, Medium, SpriteFromSvg};
use cinnabar::error::Result;
use cinnabar::log::{Body, read_events};
use cinnabar::manifest::{Author, Manifest};
use cinnabar::sitting::Definition;
use common::{PALETTE, PERSONAS, cinnabar as cinnabar_bin, scratch};

const SITTING: &str = "s-author-test";
const ASSET: &str = "author-crate";
const SESSION: &str = "11111111-2222-3333-4444-555555555555";

/// A stand-in for `claude -p`: writes each pass's drawing into the working folder and returns
/// the canned JSON replies.
struct FakeClaude {
    work: PathBuf,
    /// What each pass writes: `Some(svg)` writes `v<pass>.svg`, `None` writes nothing (a SHIP
    /// pass that leaves the previous version as the final).
    writes: Vec<Option<&'static str>>,
    replies: Vec<String>,
    /// Every call: the prompt and the session it was resumed with (`None` for the first pass).
    calls: Vec<(String, Option<String>)>,
}

impl Claude for FakeClaude {
    fn ask(&mut self, prompt: &str, resume: Option<&str>) -> Result<String> {
        self.calls
            .push((prompt.to_string(), resume.map(str::to_string)));
        let index = self.calls.len() - 1;
        if let Some(Some(svg)) = self.writes.get(index) {
            fs::write(self.work.join(format!("v{}.svg", index + 1)), svg).unwrap();
        }
        Ok(self
            .replies
            .get(index)
            .cloned()
            .unwrap_or_else(|| reply_json(0.0, "done")))
    }
}

/// A stand-in for `tools/sprite_from_svg.py`: records what it previewed, refuses the stems it
/// was told to refuse, and returns a canned scripted sitting.
struct FakeMedium {
    refuse: Vec<String>,
    script: String,
    previewed: RefCell<Vec<String>>,
}

impl Medium for FakeMedium {
    fn preview(&self, svg: &Path) -> std::result::Result<(), String> {
        let stem = svg.file_stem().unwrap().to_str().unwrap().to_string();
        self.previewed.borrow_mut().push(stem.clone());
        if self.refuse.contains(&stem) {
            Err(format!("{stem}.svg: off-palette colour #123456 at 3,4"))
        } else {
            Ok(())
        }
    }

    fn script(&self, _svg: &Path) -> Result<String> {
        Ok(self.script.clone())
    }
}

fn reply_json(cost: f64, result: &str) -> String {
    serde_json::json!({
        "type": "result",
        "subtype": "success",
        "is_error": false,
        "session_id": SESSION,
        "result": result,
        "total_cost_usd": cost,
        "modelUsage": {
            "claude-haiku-5-5": {"costUSD": cost, "costBasis": "list"}
        }
    })
    .to_string()
}

fn definition() -> Definition {
    serde_json::from_value(serde_json::json!({
        "sitting": SITTING,
        "persona": "sprite-painter",
        "brief": "a 16x16 crate with a clasp",
        "brief_id": "m2-crate",
        "canvas": {"width": 16, "height": 16},
        "kind": "prop",
        "ground": ["ground"]
    }))
    .unwrap()
}

fn args(dir: &Path, rounds: u32) -> AuthorArgs {
    fs::create_dir_all(dir.join("data")).unwrap();
    AuthorArgs {
        with: "claude-code".into(),
        sitting: dir.join("sitting.json"),
        palette: PathBuf::from(PALETTE),
        personas: PathBuf::from(PERSONAS),
        asset: ASSET.into(),
        model: None,
        rounds,
        log: dir.join("data/author.jsonl"),
        canvas_out: None,
        out: Some(dir.join("out")),
        assets: Some(dir.join("assets")),
        work: dir.join("sittings"),
        scripts: dir.join("scripts"),
        tool: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/sprite_from_svg.py"),
        claude_bin: "claude".into(),
    }
}

/// The scripted sitting the fake printer emits: paint one pixel, publish, done.
fn canned_script() -> String {
    serde_json::json!({
        "sitting": SITTING,
        "persona": "sprite-painter",
        "brief": "a 16x16 crate with a clasp",
        "brief_id": "m2-crate",
        "canvas": {"width": 16, "height": 16},
        "kind": "prop",
        "ground": ["ground"],
        "steps": [
            {"calls": [{"tool": "px", "args": {"x": 0, "y": 0, "c": "clay_4"}}]},
            {"calls": [
                {"tool": "publish", "args": {"name": ASSET}},
                {"tool": "done", "args": {}}
            ]}
        ]
    })
    .to_string()
}

fn fake_medium() -> FakeMedium {
    FakeMedium {
        refuse: vec![],
        script: canned_script(),
        previewed: RefCell::new(vec![]),
    }
}

#[test]
fn the_author_loop_paints_revises_and_records_the_real_model_session_and_cost() {
    let dir = scratch("author-loop");
    let a = args(&dir, 2);
    let mut claude = FakeClaude {
        work: a.work.join(SITTING),
        writes: vec![Some("v1"), Some("v2"), None],
        replies: vec![
            reply_json(0.0228, "unsure about the clasp"),
            reply_json(0.028, "changed the clasp and the shading"),
            reply_json(0.0325, "SHIP. weakest is the lid."),
        ],
        calls: vec![],
    };
    let medium = fake_medium();

    let authored =
        author::author_with(&a, &definition(), "prop", "haiku", &mut claude, &medium).unwrap();

    // Three passes: blockout, critique, final look. The last one ships v2 without a v3.
    assert_eq!(claude.calls.len(), 3);
    assert_eq!(claude.calls[0].1, None, "the first pass starts a session");
    assert_eq!(claude.calls[1].1.as_deref(), Some(SESSION));
    assert_eq!(claude.calls[2].1.as_deref(), Some(SESSION));
    assert_eq!(*medium.previewed.borrow(), ["v1", "v2", "v2"]);

    let first = &claude.calls[0].0;
    for expected in [
        "a 16x16 crate with a clasp",
        ASSET,
        "viewBox=\"0 0 16 16\"",
        "v1.svg",
        "Do not use Bash",
        ".agents/skills/cinnabar-sprite/SKILL.md",
        "references/pixel-craft.md",
        "personas/sprite-painter.md",
    ] {
        assert!(
            first.contains(expected),
            "prompt1 lacks {expected:?}:\n{first}"
        );
    }
    let second = &claude.calls[1].0;
    assert!(second.contains("v1-zoom.png"), "{second}");
    assert!(second.contains("v1-frame.png"), "{second}");
    assert!(second.contains("v2.svg"), "{second}");
    assert!(
        !second.contains("SHIP"),
        "the critique pass is not the last"
    );
    let third = &claude.calls[2].0;
    assert!(third.contains("v2-zoom.png"), "{third}");
    assert!(third.contains("v3.svg"), "{third}");
    assert!(third.contains("SHIP"), "{third}");

    // What was recorded: the resolved model, session, revision passes and cumulative cost.
    let expected_author = Author {
        tool: "claude-code".into(),
        model: "claude-haiku-5-5".into(),
        session_id: SESSION.into(),
        revisions: 2,
        cost_usd: Some(0.0325),
        cost_basis: "list".into(),
    };
    assert_eq!(authored.author, expected_author);
    assert_eq!(authored.version, 2);
    assert!(
        authored.svg.ends_with("v2.svg"),
        "{}",
        authored.svg.display()
    );

    // The script the printer emitted carries the author block.
    let script_path = a.scripts.join(format!("{ASSET}.json"));
    assert_eq!(authored.script_path, script_path);
    let script: Value = serde_json::from_str(&fs::read_to_string(&script_path).unwrap()).unwrap();
    assert_eq!(script["author"]["model"], "claude-haiku-5-5");
    assert_eq!(script["author"]["session_id"], SESSION);
    assert_eq!(script["author"]["revisions"], 2);

    // The log's sitting.start names the model and carries the author block.
    let events = read_events(&fs::read_to_string(&a.log).unwrap()).unwrap();
    let (model, logged_author) = events
        .iter()
        .find_map(|e| match &e.body {
            Body::SittingStart { model, author, .. } => Some((model.clone(), author.clone())),
            _ => None,
        })
        .expect("the log starts with sitting.start");
    assert_eq!(model, "claude-haiku-5-5");
    assert_eq!(logged_author.as_deref(), Some(&expected_author));

    // The manifest the publish wrote says the same.
    let manifest: Manifest = serde_json::from_str(
        &fs::read_to_string(dir.join("assets").join(ASSET).join("manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest.model, "claude-haiku-5-5");
    assert_eq!(manifest.author, Some(expected_author));
    assert!(manifest.missing_provenance().is_empty());

    // Every prompt and reply is kept in the working folder as evidence.
    let work = a.work.join(SITTING);
    for name in [
        "prompt1.txt",
        "prompt2.txt",
        "prompt3.txt",
        "v1-reply.json",
        "v2-reply.json",
        "v3-reply.json",
        "v1.svg",
        "v2.svg",
    ] {
        assert!(work.join(name).exists(), "{name} was not kept");
    }
}

#[test]
fn a_refused_drawing_is_sent_back_for_a_fix() {
    let dir = scratch("author-refused");
    let a = args(&dir, 1);
    let mut claude = FakeClaude {
        work: a.work.join(SITTING),
        writes: vec![Some("v1"), Some("v2")],
        replies: vec![
            reply_json(0.02, "v1 drawn"),
            reply_json(0.03, "fixed the colour"),
        ],
        calls: vec![],
    };
    let medium = FakeMedium {
        refuse: vec!["v1".into()],
        script: canned_script(),
        previewed: RefCell::new(vec![]),
    };

    let authored =
        author::author_with(&a, &definition(), "prop", "haiku", &mut claude, &medium).unwrap();

    assert_eq!(claude.calls.len(), 2);
    let fix = &claude.calls[1].0;
    assert!(fix.contains("off-palette colour #123456 at 3,4"), "{fix}");
    assert!(fix.contains("v2.svg"), "{fix}");
    assert_eq!(authored.version, 2);
    assert_eq!(authored.author.revisions, 1);
}

#[test]
fn a_drawing_still_refused_on_the_last_pass_is_an_error_not_a_publish() {
    let dir = scratch("author-still-refused");
    let a = args(&dir, 1);
    let mut claude = FakeClaude {
        work: a.work.join(SITTING),
        writes: vec![Some("v1"), Some("v2")],
        replies: vec![reply_json(0.02, "v1"), reply_json(0.03, "v2")],
        calls: vec![],
    };
    let medium = FakeMedium {
        refuse: vec!["v1".into(), "v2".into()],
        script: canned_script(),
        previewed: RefCell::new(vec![]),
    };

    let error = author::author_with(&a, &definition(), "prop", "haiku", &mut claude, &medium)
        .err()
        .expect("a refused final drawing is an error")
        .to_string();
    assert!(error.contains("refused"), "{error}");
    assert!(
        !dir.join("assets").join(ASSET).exists(),
        "nothing should be published from a refused drawing"
    );
}

#[test]
fn a_session_id_is_needed_to_resume_for_a_revision() {
    let dir = scratch("author-no-session");
    let a = args(&dir, 1);
    let mut claude = FakeClaude {
        work: a.work.join(SITTING),
        writes: vec![Some("v1")],
        replies: vec![
            serde_json::json!({"is_error": false, "result": "drawn", "session_id": ""}).to_string(),
        ],
        calls: vec![],
    };
    let medium = fake_medium();

    let error = author::author_with(&a, &definition(), "prop", "haiku", &mut claude, &medium)
        .err()
        .expect("a revision pass needs a session to resume")
        .to_string();
    assert!(error.contains("session_id"), "{error}");
}

#[test]
fn an_error_reply_from_claude_is_an_error_not_a_drawing() {
    let dir = scratch("author-is-error");
    let a = args(&dir, 0);
    let mut claude = FakeClaude {
        work: a.work.join(SITTING),
        writes: vec![Some("v1")],
        replies: vec![
            serde_json::json!({
                "is_error": true,
                "subtype": "error_during_execution",
                "result": "rate limited",
                "session_id": SESSION
            })
            .to_string(),
        ],
        calls: vec![],
    };
    let medium = fake_medium();

    let error = author::author_with(&a, &definition(), "prop", "haiku", &mut claude, &medium)
        .err()
        .expect("an error reply stops the author route")
        .to_string();
    assert!(error.contains("rate limited"), "{error}");
}

#[test]
fn a_working_folder_with_drawings_is_not_reused() {
    let dir = scratch("author-reused-work");
    let a = args(&dir, 0);
    let work = a.work.join(SITTING);
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join("v1.svg"), "stale").unwrap();
    let mut claude = FakeClaude {
        work,
        writes: vec![],
        replies: vec![],
        calls: vec![],
    };
    let medium = fake_medium();

    let error = author::author_with(&a, &definition(), "prop", "haiku", &mut claude, &medium)
        .err()
        .expect("a folder that already holds drawings is refused")
        .to_string();
    assert!(error.contains("already holds drawings"), "{error}");
    assert!(
        claude.calls.is_empty(),
        "claude should never have been asked"
    );
}

#[test]
fn the_default_model_is_sonnet_for_actors_and_haiku_for_props() {
    assert_eq!(author::default_model("actor"), "sonnet");
    assert_eq!(author::default_model("prop"), "haiku");
    assert_eq!(author::default_model("micro"), "haiku");
    assert_eq!(author::default_model("structure"), "haiku");
}

#[test]
fn the_medium_drives_the_real_svg_printer_with_the_right_flags() {
    // The one test that runs python: it catches a wrong flag before a live run spends a pass.
    let dir = scratch("author-medium");
    let svg = dir.join("v1.svg");
    fs::write(
        &svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" width=\"16\" height=\"16\">\
         <rect x=\"0\" y=\"0\" width=\"16\" height=\"16\" fill=\"#A57B3C\"/></svg>",
    )
    .unwrap();
    let a = args(&dir, 0);
    let medium = SpriteFromSvg::from_args(&a, &definition(), "prop");

    medium.preview(&svg).expect("the printer accepts the SVG");
    for name in ["v1-zoom.png", "v1-frame.png", "v1-frame-3x.png"] {
        assert!(dir.join(name).exists(), "{name} was not written");
    }

    let script: Value = serde_json::from_str(&medium.script(&svg).unwrap()).unwrap();
    assert_eq!(script["sitting"], SITTING);
    assert_eq!(script["kind"], "prop");
    assert_eq!(script["canvas"]["width"], 16);
    assert_eq!(script["ground"][0], "ground");
    assert_eq!(script["brief"], "a 16x16 crate with a clasp");
    assert_eq!(script["brief_id"], "m2-crate");
    let steps = script["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    let last = steps[1]["calls"].as_array().unwrap();
    assert_eq!(last[0]["tool"], "publish");
    assert_eq!(last[0]["args"]["name"], ASSET);
    assert_eq!(last[1]["tool"], "done");

    // An off-palette colour is a refusal with the printer's own message, not a crash.
    let bad = dir.join("bad.svg");
    fs::write(
        &bad,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" width=\"16\" height=\"16\">\
         <rect x=\"0\" y=\"0\" width=\"16\" height=\"16\" fill=\"#123456\"/></svg>",
    )
    .unwrap();
    let refusal = medium
        .preview(&bad)
        .expect_err("off-palette must be refused");
    assert!(refusal.contains("123456"), "{refusal}");
}

#[test]
fn the_command_refuses_an_unknown_harness_and_a_taken_asset_name() {
    let dir = scratch("author-cli");
    let palette = PALETTE;
    let sitting = dir.join("sitting.json");
    fs::write(
        &sitting,
        serde_json::to_string(&serde_json::json!({
            "sitting": SITTING,
            "persona": "sprite-painter",
            "brief": "a 16x16 crate with a clasp",
            "brief_id": "m2-crate",
            "canvas": {"width": 16, "height": 16},
            "kind": "prop",
            "ground": ["ground"]
        }))
        .unwrap(),
    )
    .unwrap();

    let ran = cinnabar_bin(&[
        "author",
        "--with",
        "nobody",
        "--sitting",
        sitting.to_str().unwrap(),
        "--palette",
        palette,
        "--asset",
        ASSET,
        "--log",
        dir.join("data/a.jsonl").to_str().unwrap(),
    ]);
    assert_eq!(ran.code, 2, "{}", ran.stderr);
    assert!(ran.stderr.contains("nobody"), "{}", ran.stderr);

    // An asset already in the library is refused before claude is ever called.
    fs::create_dir_all(dir.join("assets").join(ASSET)).unwrap();
    let ran = cinnabar_bin(&[
        "author",
        "--sitting",
        sitting.to_str().unwrap(),
        "--palette",
        palette,
        "--asset",
        ASSET,
        "--log",
        dir.join("data/b.jsonl").to_str().unwrap(),
        "--assets",
        dir.join("assets").to_str().unwrap(),
        "--work",
        dir.join("sittings").to_str().unwrap(),
        "--scripts",
        dir.join("scripts").to_str().unwrap(),
        "--claude-bin",
        "/nonexistent/claude",
    ]);
    assert_eq!(ran.code, 2, "{}", ran.stderr);
    assert!(
        ran.stderr.contains("already in the library"),
        "{}",
        ran.stderr
    );
}
