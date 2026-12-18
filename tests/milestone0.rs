//! Milestone 0's acceptance, from `docs/PLAN.md`, driven through the built binary.
//!
//! Each test runs `cinnabar` as a user would and reads what it printed and wrote. None of them
//! trusts the library's own idea of success: determinism is byte equality of two log files,
//! replay is a hash from a separate process, and the gate is shown failing on a real file.

mod common;

use std::fs;
use std::path::Path;

use cinnabar::log::Body;
use common::*;

// --- 1. Determinism ---------------------------------------------------------------------

#[test]
fn the_same_script_twice_gives_the_same_canvas_and_the_same_log_bytes() {
    let dir = scratch("determinism");
    let text = fixture("basic.json");
    let (a, log_a, canvas_a) = run_script(&dir, "a", &text, true);
    let (b, log_b, canvas_b) = run_script(&dir, "b", &text, true);

    assert_eq!(a.code, 0, "{}", a.stderr);
    assert_eq!(a.field("canvas_hash"), b.field("canvas_hash"));
    assert_eq!(fs::read(&canvas_a).unwrap(), fs::read(&canvas_b).unwrap());
    // With a fixed clock nothing in the log varies, so the files are identical.
    assert_eq!(fs::read(&log_a).unwrap(), fs::read(&log_b).unwrap());
}

#[test]
fn the_canvas_hash_does_not_depend_on_the_clock() {
    let dir = scratch("clock");
    let text = fixture("basic.json");
    let (fixed, _, _) = run_script(&dir, "fixed", &text, true);
    let (system, _, _) = run_script(&dir, "system", &text, false);
    assert_eq!(fixed.field("canvas_hash"), system.field("canvas_hash"));
}

// --- 2. Replay --------------------------------------------------------------------------

#[test]
fn replay_from_the_log_alone_matches_the_live_canvas() {
    let dir = scratch("replay");
    let (live, log, live_canvas) = run_script(&dir, "live", &fixture("basic.json"), true);
    let replayed_canvas = dir.join("replayed.canvas.json");
    let replayed = replay(&log, &replayed_canvas);

    assert_eq!(replayed.code, 0, "{}", replayed.stderr);
    assert_eq!(replayed.field("canvas_hash"), live.field("canvas_hash"));
    assert_eq!(replayed.field("complete"), "true");
    // Not only the hash: the whole pixel buffer.
    assert_eq!(
        fs::read(&live_canvas).unwrap(),
        fs::read(&replayed_canvas).unwrap()
    );
}

#[test]
fn a_tampered_digest_is_caught_at_the_op_it_belongs_to() {
    let dir = scratch("tamper");
    let (_, log, _) = run_script(&dir, "t", &fixture("basic.json"), true);
    let text = fs::read_to_string(&log).unwrap();
    let digest = text
        .lines()
        .nth(2)
        .unwrap()
        .split(r#""digest":""#)
        .nth(1)
        .unwrap()[..64]
        .to_string();
    fs::write(&log, text.replace(&digest, &"0".repeat(64))).unwrap();

    let ran = replay(&log, &dir.join("out.json"));
    assert_eq!(ran.code, 2);
    assert!(ran.stderr.contains("op seq 2"), "{}", ran.stderr);
}

#[test]
fn a_log_with_a_line_removed_is_refused() {
    let dir = scratch("gap");
    let (_, log, _) = run_script(&dir, "g", &fixture("basic.json"), true);
    let text = fs::read_to_string(&log).unwrap();
    let without_third: String = text
        .lines()
        .enumerate()
        .filter(|(i, _)| *i != 2)
        .map(|(_, l)| format!("{l}\n"))
        .collect();
    fs::write(&log, without_third).unwrap();

    let ran = replay(&log, &dir.join("out.json"));
    assert_eq!(ran.code, 2);
    assert!(ran.stderr.contains("gap"), "{}", ran.stderr);
}

#[test]
fn a_log_is_never_overwritten_by_a_second_sitting() {
    let dir = scratch("clobber");
    let text = fixture("basic.json");
    let (first, log, _) = run_script(&dir, "same", &text, true);
    assert_eq!(first.code, 0);
    let before = fs::read(&log).unwrap();
    let (second, _, _) = run_script(&dir, "same", &text, true);
    assert_eq!(second.code, 2);
    assert_eq!(fs::read(&log).unwrap(), before);
}

// --- 3. Undo ----------------------------------------------------------------------------

#[test]
fn undo_leaves_the_canvas_as_it_was_before_the_undone_op() {
    let dir = scratch("undo-before");
    let (a, b) = (px(0, 0, "rust"), px(1, 1, "deep"));
    let with_undo = script("{}", &[&step(&[&a, &b, UNDO, DONE])]);
    let without = script("{}", &[&step(&[&a, DONE])]);

    let (undone, log, _) = run_script(&dir, "undone", &with_undo, true);
    let (never, _, _) = run_script(&dir, "never", &without, true);
    assert_eq!(undone.field("canvas_hash"), never.field("canvas_hash"));

    let replayed = replay(&log, &dir.join("r.json"));
    assert_eq!(replayed.field("canvas_hash"), never.field("canvas_hash"));
    assert_eq!(replayed.field("ops_undone"), "1");
}

#[test]
fn work_after_an_undo_lands_on_the_state_before_the_undone_op() {
    let dir = scratch("undo-then-more");
    let (a, b, c) = (px(0, 0, "rust"), px(1, 1, "deep"), px(2, 2, "rust-lit"));
    let with_undo = script("{}", &[&step(&[&a, &b, UNDO, &c, DONE])]);
    let without = script("{}", &[&step(&[&a, &c, DONE])]);

    let (undone, log, _) = run_script(&dir, "undone", &with_undo, true);
    let (never, _, _) = run_script(&dir, "never", &without, true);
    assert_eq!(undone.field("canvas_hash"), never.field("canvas_hash"));
    assert_eq!(
        replay(&log, &dir.join("r.json")).field("canvas_hash"),
        never.field("canvas_hash")
    );
}

#[test]
fn a_second_consecutive_undo_is_refused_logged_and_does_not_fire() {
    let dir = scratch("undo-twice");
    let (a, b) = (px(0, 0, "rust"), px(1, 1, "deep"));
    let twice = script("{}", &[&step(&[&a, &b, UNDO, UNDO, DONE])]);
    let once = script("{}", &[&step(&[&a, &b, UNDO, DONE])]);

    let (second, log, _) = run_script(&dir, "twice", &twice, true);
    let (first, _, _) = run_script(&dir, "once", &once, true);
    // The refused undo changed nothing: same canvas as a single undo.
    assert_eq!(second.field("canvas_hash"), first.field("canvas_hash"));

    let bodies = events_of(&log);
    let undos = bodies
        .iter()
        .filter(|b| matches!(b, Body::Undo { .. }))
        .count();
    assert_eq!(undos, 1, "the second undo must not fire");
    assert!(bodies.iter().any(|b| matches!(
        b,
        Body::Refused { tool, reason, .. } if tool == "undo" && reason == "undo_needs_new_op"
    )));
    assert_eq!(replay(&log, &dir.join("r.json")).code, 0);
}

#[test]
fn undo_is_available_again_after_a_new_op() {
    let dir = scratch("undo-again");
    let (a, b, c) = (px(0, 0, "rust"), px(1, 1, "deep"), px(2, 2, "rust-lit"));
    let text = script("{}", &[&step(&[&a, &b, UNDO, &c, UNDO, DONE])]);
    let only_a = script("{}", &[&step(&[&a, DONE])]);

    let (ran, log, _) = run_script(&dir, "again", &text, true);
    let (expected, _, _) = run_script(&dir, "expected", &only_a, true);
    assert_eq!(ran.field("canvas_hash"), expected.field("canvas_hash"));
    assert_eq!(
        events_of(&log)
            .iter()
            .filter(|b| matches!(b, Body::Undo { .. }))
            .count(),
        2
    );
    assert_eq!(
        replay(&log, &dir.join("r.json")).field("canvas_hash"),
        expected.field("canvas_hash")
    );
}

#[test]
fn with_the_toggle_off_undo_answers_with_a_refusal_and_changes_nothing() {
    let dir = scratch("undo-off");
    let (a, b) = (px(0, 0, "rust"), px(1, 1, "deep"));
    let off = script(r#"{"undo_enabled":false}"#, &[&step(&[&a, &b, UNDO, DONE])]);
    let plain = script("{}", &[&step(&[&a, &b, DONE])]);

    let (ran, log, _) = run_script(&dir, "off", &off, true);
    let (expected, _, _) = run_script(&dir, "plain", &plain, true);
    assert_eq!(ran.field("canvas_hash"), expected.field("canvas_hash"));
    assert!(events_of(&log).iter().any(|b| matches!(
        b,
        Body::Refused { tool, reason, .. } if tool == "undo" && reason == "undo_disabled"
    )));
}

#[test]
fn undo_with_nothing_painted_is_refused() {
    let dir = scratch("undo-empty");
    let (_, log, _) = run_script(&dir, "e", &script("{}", &[&step(&[UNDO, DONE])]), true);
    assert!(events_of(&log).iter().any(|b| matches!(
        b,
        Body::Refused { reason, .. } if reason == "nothing_to_undo"
    )));
}

// --- 4. The gate bites ------------------------------------------------------------------

fn canvas_json(pixels: &[u8]) -> String {
    format!(r#"{{"width":2,"height":2,"pixels":{pixels:?}}}"#)
}

#[test]
fn one_off_palette_pixel_fails_the_gate_with_c1() {
    let dir = scratch("gate");
    let broken = dir.join("broken.json");
    // Index 200 is not one of the palette's 58 colours, and is not the empty marker (255).
    fs::write(&broken, canvas_json(&[0, 1, 200, 255])).unwrap();

    let ran = cinnabar(&["gate", "--canvas", s(&broken), "--palette", PALETTE]);
    assert_eq!(ran.code, 1);
    assert!(
        ran.stdout.contains("C1 palette conformance: FAIL (1)"),
        "{}",
        ran.stdout
    );
    assert_eq!(ran.field("passed"), "false");
}

#[test]
fn a_clean_canvas_passes_the_same_gate() {
    let dir = scratch("gate-clean");
    let clean = dir.join("clean.json");
    fs::write(&clean, canvas_json(&[0, 1, 57, 255])).unwrap();

    let ran = cinnabar(&["gate", "--canvas", s(&clean), "--palette", PALETTE]);
    assert_eq!(ran.code, 0, "{}", ran.stdout);
    assert_eq!(ran.field("passed"), "true");
}

// --- The rest of the loop ---------------------------------------------------------------

#[test]
fn a_refused_call_is_an_event_and_the_sitting_goes_on() {
    let dir = scratch("refusals");
    let text = script(
        "{}",
        &[&step(&[
            &px(0, 0, "no-such-colour"),
            &px(99, 0, "rust"),
            // The sprite room has no brush (ROOMS.md), so this stays an unknown tool.
            r#"{"tool":"brush"}"#,
            r#"{"tool":"px","args":{"x":0,"y":0,"colour":"rust"}}"#,
            &px(0, 0, "rust"),
            DONE,
        ])],
    );
    let (ran, log, _) = run_script(&dir, "r", &text, true);
    assert_eq!(ran.code, 0, "{}", ran.stderr);

    let reasons: Vec<String> = events_of(&log)
        .into_iter()
        .filter_map(|b| match b {
            Body::Refused { reason, .. } => Some(reason),
            _ => None,
        })
        .collect();
    assert_eq!(
        reasons,
        [
            "unknown_colour",
            "out_of_bounds",
            "unknown_tool",
            "bad_args"
        ]
    );
    assert_eq!(replay(&log, &dir.join("r.json")).code, 0);
}

#[test]
fn a_burst_of_notes_is_drained_three_per_step() {
    let dir = scratch("queue");
    let burst = r#"{"notes":["one","two","three","four","five"]}"#;
    let text = script("{}", &[burst, r#"{}"#, &step(&[DONE])]);
    let (ran, log, _) = run_script(&dir, "q", &text, true);
    assert_eq!(ran.code, 0, "{}", ran.stderr);

    let consumed: Vec<(u64, u32)> = events_of(&log)
        .into_iter()
        .filter_map(|b| match b {
            Body::Steer { note, step, .. } => Some((note, step)),
            _ => None,
        })
        .collect();
    // FIFO, three on the first step, the other two on the next.
    assert_eq!(consumed, [(1, 1), (2, 1), (3, 1), (4, 2), (5, 2)]);
}

#[test]
fn a_step_with_no_calls_is_logged_with_what_the_painter_said() {
    let dir = scratch("empty");
    let text = script("{}", &[r#"{"text":"hmm, the lid"}"#, &step(&[DONE])]);
    let (_, log, _) = run_script(&dir, "e", &text, true);
    assert!(events_of(&log).iter().any(|b| matches!(
        b,
        Body::EmptyStep { text, .. } if text == "hmm, the lid"
    )));
}

#[test]
fn max_steps_bounds_a_sitting_and_the_painter_running_out_ends_it() {
    let dir = scratch("bounds");
    let idle = r#"{"text":"."}"#;
    let (capped, _, _) = run_script(
        &dir,
        "capped",
        &script(r#"{"max_steps":3}"#, &[idle, idle, idle, idle, idle]),
        true,
    );
    assert_eq!(capped.field("ended"), "max_steps");
    assert_eq!(capped.field("steps"), "3");

    let (short, _, _) = run_script(&dir, "short", &script("{}", &[idle]), true);
    assert_eq!(short.field("ended"), "painter_exhausted");
}

#[test]
fn the_gate_runs_during_the_sitting_and_not_only_at_the_end() {
    // A check that only runs at the end is a post-mortem, so one must appear mid-sitting. The
    // tools only paint on-palette, so it reports no failures; C1's failure is shown in the gate tests.
    let dir = scratch("check");
    let text = script(
        r#"{"check_every":1}"#,
        &[&step(&[&px(0, 0, "rust")]), &step(&[DONE])],
    );
    let (_, log, _) = run_script(&dir, "c", &text, true);
    let checks = events_of(&log)
        .into_iter()
        .filter(|b| matches!(b, Body::Check { failures, .. } if failures.is_empty()))
        .count();
    assert_eq!(checks, 1);
}

// --- 4, the door half: C6 ---------------------------------------------------------------

/// A 2x2 layout with one door across the top row. `top` is that row of the walkable mask.
fn layout_json(top: &str) -> String {
    format!(r###"{{"doors":[{{"x":0,"y":0,"w":2,"h":1}}],"walkable":["{top}","##"]}}"###)
}

fn gate_with_layout(dir: &Path, canvas: &str, top: &str) -> Ran {
    let (canvas_path, layout_path) = (dir.join("canvas.json"), dir.join("layout.json"));
    fs::write(&canvas_path, canvas).unwrap();
    fs::write(&layout_path, layout_json(top)).unwrap();
    cinnabar(&[
        "gate",
        "--canvas",
        s(&canvas_path),
        "--palette",
        PALETTE,
        "--layout",
        s(&layout_path),
    ])
}

#[test]
fn a_door_with_no_walkable_cell_behind_it_fails_the_gate_with_c6() {
    let dir = scratch("c6-fail");
    let ran = gate_with_layout(&dir, &canvas_json(&[0, 1, 2, 3]), "##");
    assert_eq!(ran.code, 1);
    assert!(
        ran.stdout.contains("C6 door and mask agreement: FAIL (1)"),
        "{}",
        ran.stdout
    );
    assert!(
        ran.stdout.contains("C1 palette conformance: pass (0)"),
        "{}",
        ran.stdout
    );
}

#[test]
fn the_same_door_passes_once_one_cell_behind_it_is_walkable() {
    let dir = scratch("c6-pass");
    let ran = gate_with_layout(&dir, &canvas_json(&[0, 1, 2, 3]), ".#");
    assert_eq!(ran.code, 0, "{}", ran.stdout);
    assert!(
        ran.stdout.contains("C6 door and mask agreement: pass (0)"),
        "{}",
        ran.stdout
    );
}

#[test]
fn an_off_palette_pixel_and_a_dead_door_fail_together_with_both_ids() {
    let dir = scratch("c6-both");
    let ran = gate_with_layout(&dir, &canvas_json(&[0, 1, 200, 255]), "##");
    assert_eq!(ran.code, 1);
    assert!(
        ran.stdout.contains("C1 palette conformance: FAIL (1)"),
        "{}",
        ran.stdout
    );
    assert!(
        ran.stdout.contains("C6 door and mask agreement: FAIL (1)"),
        "{}",
        ran.stdout
    );
}

#[test]
fn a_layout_that_does_not_fit_the_canvas_is_an_error_not_a_pass() {
    let dir = scratch("c6-size");
    let canvas = dir.join("canvas.json");
    let layout = dir.join("layout.json");
    fs::write(&canvas, canvas_json(&[0, 1, 2, 3])).unwrap();
    // Three mask rows for a canvas that is two tall.
    fs::write(&layout, r#"{"doors":[],"walkable":["..","..",".."]}"#).unwrap();
    let ran = cinnabar(&[
        "gate",
        "--canvas",
        s(&canvas),
        "--palette",
        PALETTE,
        "--layout",
        s(&layout),
    ]);
    assert_eq!(ran.code, 2);
    assert!(ran.stderr.contains("mask rows"), "{}", ran.stderr);
}

/// A 16x16 layout with a door at (6, 2) size 3x4 and the given cells walkable.
fn layout16(walkable: &[(usize, usize)]) -> String {
    let rows: Vec<String> = (0..16)
        .map(|y| {
            let row: String = (0..16)
                .map(|x| if walkable.contains(&(x, y)) { '.' } else { '#' })
                .collect();
            format!("\"{row}\"")
        })
        .collect();
    format!(
        r#"{{"doors":[{{"x":6,"y":2,"w":3,"h":4}}],"walkable":[{}]}}"#,
        rows.join(",")
    )
}

fn sitting_with_layout(layout: &str) -> String {
    format!(
        r#"{{"sitting":"s-door","persona":"sprite-painter","brief":"a door","canvas":{{"width":16,"height":16}},
            "config":{{"check_every":1}},"layout":{layout},
            "steps":[{},{}]}}"#,
        step(&[&px(7, 3, "rust")]),
        step(&[DONE])
    )
}

#[test]
fn a_sitting_with_a_dead_door_fails_with_c6_in_the_log_and_the_exit_code() {
    let dir = scratch("c6-sitting");
    let (ran, log, _) = run_script(
        &dir,
        "dead",
        &sitting_with_layout(&layout16(&[(0, 0)])),
        true,
    );
    assert_eq!(ran.code, 1, "{}", ran.stdout);

    let bodies = events_of(&log);
    assert!(bodies.iter().any(|b| matches!(
        b,
        Body::Check { failures, .. } if failures == &["C6".to_string()]
    )));
    assert!(bodies.iter().any(|b| matches!(
        b,
        Body::SittingEnd { passed: false, failures, .. } if failures == &["C6".to_string()]
    )));
    assert!(bodies.iter().any(|b| matches!(
        b,
        Body::SittingStart {
            layout: Some(_),
            ..
        }
    )));
    // A failed sitting still replays: failing the gate is not a broken log.
    assert_eq!(replay(&log, &dir.join("r.json")).code, 0);
}

#[test]
fn a_sitting_whose_door_has_a_walkable_cell_passes() {
    let dir = scratch("c6-sitting-ok");
    let (ran, _, _) = run_script(&dir, "ok", &sitting_with_layout(&layout16(&[(7, 3)])), true);
    assert_eq!(ran.code, 0, "{}", ran.stdout);
    assert_eq!(ran.field("passed"), "true");
}
