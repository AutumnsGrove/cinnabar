//! Milestone 1's acceptance, from `docs/PLAN.md`, driven through the built binary.
//!
//! This file grows with the milestone: the painting tools first, then `look`, the gate's other
//! checks, `publish`, and finally the crate and the cart.

mod common;

use std::fs;

use cinnabar::log::Body;
use common::*;

/// A call for every painting tool, each chosen so it changes the canvas that `BASE` leaves.
const EVERY_TOOL: &[(&str, &str)] = &[
    ("px", r#"{"tool":"px","args":{"x":9,"y":9,"c":"deep"}}"#),
    (
        "line",
        r#"{"tool":"line","args":{"x0":0,"y0":0,"x1":15,"y1":7,"c":"steel"}}"#,
    ),
    (
        "rect fill",
        r#"{"tool":"rect","args":{"x":8,"y":8,"w":6,"h":5,"c":"moss"}}"#,
    ),
    (
        "rect outline",
        r#"{"tool":"rect","args":{"x":1,"y":1,"w":10,"h":10,"c":"amber","fill":false}}"#,
    ),
    (
        "ellipse",
        r#"{"tool":"ellipse","args":{"x":6,"y":6,"w":9,"h":7,"c":"oxide"}}"#,
    ),
    (
        "ellipse outline",
        r#"{"tool":"ellipse","args":{"x":2,"y":2,"w":12,"h":12,"c":"pale","fill":false}}"#,
    ),
    (
        "fill",
        r#"{"tool":"fill","args":{"x":0,"y":15,"c":"cool"}}"#,
    ),
    (
        "flip horizontal",
        r#"{"tool":"flip","args":{"axis":"horizontal"}}"#,
    ),
    (
        "flip vertical",
        r#"{"tool":"flip","args":{"axis":"vertical"}}"#,
    ),
    ("rotate 90", r#"{"tool":"rotate","args":{"deg":90}}"#),
    ("rotate 180", r#"{"tool":"rotate","args":{"deg":180}}"#),
    ("clear", r#"{"tool":"clear","args":{"c":"night"}}"#),
];

/// Something asymmetric to act on, so flips and rotations visibly change it.
fn base() -> String {
    [
        r#"{"tool":"rect","args":{"x":2,"y":2,"w":4,"h":3,"c":"rust"}}"#,
        r#"{"tool":"px","args":{"x":3,"y":8,"c":"rust-lit"}}"#,
        r#"{"tool":"px","args":{"x":12,"y":1,"c":"copper"}}"#,
    ]
    .join(",")
}

#[test]
fn every_tool_replays_to_the_canvas_it_made() {
    let dir = scratch("m1-replay-all");
    let calls: Vec<&str> = EVERY_TOOL.iter().map(|(_, call)| *call).collect();
    let text = script("{}", &[&step(&[&base()]), &step(&calls), &step(&[DONE])]);

    let (live, log, live_canvas) = run_script(&dir, "all", &text, true);
    assert_eq!(live.code, 0, "{}{}", live.stdout, live.stderr);
    let replayed_canvas = dir.join("replayed.json");
    let replayed = replay(&log, &replayed_canvas);

    assert_eq!(replayed.code, 0, "{}", replayed.stderr);
    assert_eq!(replayed.field("canvas_hash"), live.field("canvas_hash"));
    assert_eq!(
        fs::read(&live_canvas).unwrap(),
        fs::read(&replayed_canvas).unwrap()
    );
}

#[test]
fn a_sitting_using_every_tool_is_deterministic() {
    let dir = scratch("m1-determinism");
    let calls: Vec<&str> = EVERY_TOOL.iter().map(|(_, call)| *call).collect();
    let text = script("{}", &[&step(&[&base()]), &step(&calls), &step(&[DONE])]);
    let (_, log_a, _) = run_script(&dir, "a", &text, true);
    let (_, log_b, _) = run_script(&dir, "b", &text, true);
    assert_eq!(fs::read(log_a).unwrap(), fs::read(log_b).unwrap());
}

#[test]
fn undoing_any_tool_leaves_the_canvas_as_if_it_never_ran() {
    let dir = scratch("m1-undo-each");
    for (name, call) in EVERY_TOOL {
        let base = base();
        let with = script("{}", &[&step(&[&base, call, UNDO, DONE])]);
        let without = script("{}", &[&step(&[&base, DONE])]);
        let (undone, log, _) = run_script(
            &dir,
            &format!("with-{}", name.replace(' ', "-")),
            &with,
            true,
        );
        let (never, _, _) = run_script(
            &dir,
            &format!("without-{}", name.replace(' ', "-")),
            &without,
            true,
        );

        assert_eq!(
            undone.field("canvas_hash"),
            never.field("canvas_hash"),
            "undo of `{name}` did not restore the canvas"
        );
        let replayed = replay(&log, &dir.join("r.json"));
        assert_eq!(
            replayed.field("canvas_hash"),
            never.field("canvas_hash"),
            "replay of `{name}` then undo disagrees"
        );
    }
}

#[test]
fn each_tool_actually_changes_the_canvas() {
    // Guards the test above: if a tool were a silent no-op, "undo restores it" would pass
    // trivially. Each one must move the hash away from the base.
    let dir = scratch("m1-each-changes");
    let (base_only, _, _) = run_script(
        &dir,
        "base",
        &script("{}", &[&step(&[&base(), DONE])]),
        true,
    );
    for (name, call) in EVERY_TOOL {
        let text = script("{}", &[&step(&[&base(), call, DONE])]);
        let (ran, _, _) = run_script(&dir, &format!("t-{}", name.replace(' ', "-")), &text, true);
        assert_ne!(
            ran.field("canvas_hash"),
            base_only.field("canvas_hash"),
            "`{name}` changed nothing"
        );
    }
}

#[test]
fn refusals_from_the_new_tools_are_logged_and_change_nothing() {
    let dir = scratch("m1-refusals");
    let wide = r#"{"sitting":"s-wide","persona":"sprite-painter","brief":"x","canvas":{"width":8,"height":4},
        "steps":[{"calls":[
            {"tool":"px","args":{"x":1,"y":1,"c":"rust"}},
            {"tool":"rotate","args":{"deg":90}},
            {"tool":"rotate","args":{"deg":45}},
            {"tool":"flip","args":{"axis":"sideways"}},
            {"tool":"line","args":{"x0":0,"y0":0,"x1":8,"y1":0,"c":"rust"}},
            {"tool":"ellipse","args":{"x":6,"y":0,"w":4,"h":4,"c":"rust"}},
            {"tool":"fill","args":{"x":8,"y":0,"c":"rust"}},
            {"tool":"done"}]}]}"#;
    let (ran, log, _) = run_script(&dir, "w", wide, true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);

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
            "unsupported",
            "bad_args",
            "bad_args",
            "out_of_bounds",
            "out_of_bounds",
            "out_of_bounds"
        ]
    );

    // Only the one px landed, and the log still replays to it.
    let only_px = r#"{"sitting":"s-wide","persona":"sprite-painter","brief":"x","canvas":{"width":8,"height":4},
        "steps":[{"calls":[{"tool":"px","args":{"x":1,"y":1,"c":"rust"}},{"tool":"done"}]}]}"#;
    let (expected, _, _) = run_script(&dir, "px", only_px, true);
    assert_eq!(ran.field("canvas_hash"), expected.field("canvas_hash"));
    assert_eq!(
        replay(&log, &dir.join("r.json")).field("canvas_hash"),
        expected.field("canvas_hash")
    );
}

#[test]
fn the_empty_colour_erases_and_a_palette_never_defines_it() {
    let dir = scratch("m1-empty");
    let erased = script(
        "{}",
        &[&step(&[
            &px(3, 3, "rust"),
            r#"{"tool":"px","args":{"x":3,"y":3,"c":"empty"}}"#,
            DONE,
        ])],
    );
    let blank = script("{}", &[&step(&[DONE])]);
    let (a, _, _) = run_script(&dir, "erased", &erased, true);
    let (b, _, _) = run_script(&dir, "blank", &blank, true);
    assert_eq!(a.field("canvas_hash"), b.field("canvas_hash"));
}

// --- The reading tools: palette, canvas, probe, check, note, read ------------------------

/// The digest of each `read` the log recorded for `tool`, in order.
fn read_digests(log: &std::path::Path, tool: &str) -> Vec<String> {
    events_of(log)
        .into_iter()
        .filter_map(|b| match b {
            Body::Read {
                tool: t, digest, ..
            } if t == tool => Some(digest),
            _ => None,
        })
        .collect()
}

fn refusals(log: &std::path::Path) -> Vec<(String, String)> {
    events_of(log)
        .into_iter()
        .filter_map(|b| match b {
            Body::Refused { tool, reason, .. } => Some((tool, reason)),
            _ => None,
        })
        .collect()
}

#[test]
fn palette_and_canvas_are_reads_that_change_nothing() {
    let dir = scratch("m1-palette");
    let text = script(
        "{}",
        &[&step(&[
            r#"{"tool":"palette"}"#,
            r#"{"tool":"canvas","args":{}}"#,
            r#"{"tool":"palette"}"#,
            DONE,
        ])],
    );
    let (ran, log, _) = run_script(&dir, "p", &text, true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);

    let palettes = read_digests(&log, "palette");
    assert_eq!(palettes.len(), 2);
    assert_eq!(
        palettes[0], palettes[1],
        "the same palette reads the same twice"
    );
    assert_eq!(read_digests(&log, "canvas").len(), 1);

    let blank = script("{}", &[&step(&[DONE])]);
    let (b, _, _) = run_script(&dir, "blank", &blank, true);
    assert_eq!(ran.field("canvas_hash"), b.field("canvas_hash"));
    assert_eq!(replay(&log, &dir.join("r.json")).code, 0);
}

#[test]
fn the_journal_is_read_back_and_a_note_is_an_event() {
    let dir = scratch("m1-journal");
    let note = |t: &str| format!(r#"{{"tool":"note","args":{{"text":"{t}"}}}}"#);
    let read = r#"{"tool":"read","args":{"what":"journal"}}"#;
    let text = script(
        "{}",
        &[&step(&[
            read,
            &note("the lid is too dark"),
            read,
            &note("try rust-lit"),
            read,
            DONE,
        ])],
    );
    let (ran, log, _) = run_script(&dir, "j", &text, true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);

    let notes: Vec<String> = events_of(&log)
        .into_iter()
        .filter_map(|b| match b {
            Body::Note { text } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(notes, ["the lid is too dark", "try rust-lit"]);

    // Three reads of a journal that grew twice: three different things were shown.
    let digests = read_digests(&log, "read");
    assert_eq!(digests.len(), 3);
    assert!(digests[0] != digests[1] && digests[1] != digests[2] && digests[0] != digests[2]);
}

#[test]
fn read_answers_for_brief_this_log_and_assets_and_says_no_to_nonsense() {
    let dir = scratch("m1-read");
    let read = |what: &str| format!(r#"{{"tool":"read","args":{{"what":"{what}"}}}}"#);
    let text = script(
        "{}",
        &[&step(&[
            &read("brief"),
            &read("this"),
            &read("log"),
            &read("assets"),
            &read("secrets"),
            r#"{"tool":"read","args":{}}"#,
            DONE,
        ])],
    );
    let (ran, log, _) = run_script(&dir, "r", &text, true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);

    // brief, this, log and assets all answer; an empty library reads as an empty library.
    assert_eq!(read_digests(&log, "read").len(), 4);
    assert_eq!(
        refusals(&log),
        [
            ("read".to_string(), "bad_args".to_string()),
            ("read".to_string(), "bad_args".to_string()),
        ]
    );
}

#[test]
fn what_the_brief_says_is_what_read_brief_shows() {
    let dir = scratch("m1-brief");
    let with = |brief: &str| {
        format!(
            r#"{{"sitting":"s","persona":"sprite-painter","brief":"{brief}","canvas":{{"width":4,"height":4}},
                "steps":[{{"calls":[{{"tool":"read","args":{{"what":"brief"}}}},{{"tool":"done"}}]}}]}}"#
        )
    };
    let (_, log_a, _) = run_script(&dir, "a", &with("a crate"), true);
    let (_, log_b, _) = run_script(&dir, "b", &with("a cart"), true);
    assert_ne!(read_digests(&log_a, "read"), read_digests(&log_b, "read"));
}

#[test]
fn tools_that_take_no_arguments_refuse_any_and_an_empty_note_is_refused() {
    let dir = scratch("m1-noargs");
    let text = script(
        "{}",
        &[&step(&[
            r#"{"tool":"palette","args":{"ramp":"stone"}}"#,
            r#"{"tool":"check","args":{"now":true}}"#,
            r#"{"tool":"canvas","args":{"w":4}}"#,
            r#"{"tool":"note","args":{"text":"   "}}"#,
            r#"{"tool":"note","args":{}}"#,
            DONE,
        ])],
    );
    let (_, log, _) = run_script(&dir, "n", &text, true);
    let reasons: Vec<(String, String)> = refusals(&log);
    assert_eq!(
        reasons,
        [
            ("palette", "bad_args"),
            ("check", "bad_args"),
            ("canvas", "bad_args"),
            ("note", "bad_args"),
            ("note", "bad_args"),
        ]
        .map(|(t, r)| (t.to_string(), r.to_string()))
    );
}

#[test]
fn check_on_demand_logs_the_same_event_the_periodic_gate_does() {
    let dir = scratch("m1-check");
    // A 2x2 canvas with one door over a blocked mask: C6 fails whenever the gate runs.
    let text = r###"{"sitting":"s","persona":"sprite-painter","brief":"","canvas":{"width":2,"height":2},
        "config":{"check_every":0},
        "layout":{"doors":[{"x":0,"y":0,"w":2,"h":1}],"walkable":["##","##"]},
        "steps":[{"calls":[{"tool":"check"},{"tool":"done"}]}]}"###;
    let (ran, log, _) = run_script(&dir, "c", text, true);
    assert_eq!(ran.code, 1, "the sitting fails its gate: {}", ran.stdout);

    let checks: Vec<(u32, Vec<String>)> = events_of(&log)
        .into_iter()
        .filter_map(|b| match b {
            Body::Check { step, failures, .. } => Some((step, failures)),
            _ => None,
        })
        .collect();
    // check_every is 0, so the only Check in the log is the one the painter asked for.
    assert_eq!(checks, [(1, vec!["C6".to_string()])]);
}

#[test]
fn probe_numbers_follow_the_palette_and_reading_a_region_is_a_read() {
    let dir = scratch("m1-probe");
    let text = script(
        "{}",
        &[&step(&[
            &px(2, 2, "rust"),
            r#"{"tool":"probe","args":{"x":2,"y":2}}"#,
            r#"{"tool":"probe","args":{"x":0,"y":0,"w":4,"h":4}}"#,
            r#"{"tool":"probe","args":{"x":0,"y":0,"w":4}}"#,
            r#"{"tool":"probe","args":{"x":14,"y":14,"w":4,"h":4}}"#,
            DONE,
        ])],
    );
    let (ran, log, _) = run_script(&dir, "p", &text, true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);
    assert_eq!(read_digests(&log, "probe").len(), 2);
    assert_eq!(
        refusals(&log),
        [
            ("probe".to_string(), "bad_args".to_string()),
            ("probe".to_string(), "out_of_bounds".to_string()),
        ]
    );
}

// --- look --------------------------------------------------------------------------------

/// A 16x16 sitting that paints two pixels, looks, and ends. `extra` is spliced into the
/// definition, for `ground`.
fn looking(extra: &str, look: &str) -> String {
    format!(
        r#"{{"sitting":"s-look","persona":"sprite-painter","brief":"x","canvas":{{"width":16,"height":16}}{extra},
            "steps":[{{"calls":[
                {{"tool":"px","args":{{"x":0,"y":0,"c":"rust"}}}},
                {{"tool":"px","args":{{"x":15,"y":15,"c":"rust-lit"}}}},
                {look},{{"tool":"done"}}]}}]}}"#
    )
}

/// The images the log says a `look` wrote, as full paths under the run's `out` directory.
fn look_images(dir: &std::path::Path, log: &std::path::Path) -> Vec<std::path::PathBuf> {
    let names = events_of(log)
        .into_iter()
        .find_map(|b| match b {
            Body::Read { tool, images, .. } if tool == "look" => Some(images),
            _ => None,
        })
        .expect("the log has a look");
    names
        .iter()
        .map(|n| dir.join("out").join("s-look").join(n))
        .collect()
}

#[test]
fn look_writes_a_zoom_and_a_true_size_frame_on_the_ground() {
    let dir = scratch("m1-look");
    let (ran, log, _) = run_script(&dir, "l", &looking("", r#"{"tool":"look"}"#), true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);

    let images = look_images(&dir, &log);
    assert_eq!(images.len(), 2);

    // The zoom: 16x16 at the default 8x, with the painted cell filling its 8x8 square.
    let (zw, zh, zoom) = decode_png(&images[0]);
    assert_eq!((zw, zh), (128, 128));
    assert_eq!(pixel_at(&zoom, zw, 0, 0), rgb_of("rust"));
    assert_eq!(pixel_at(&zoom, zw, 7, 7), rgb_of("rust"));
    assert_eq!(pixel_at(&zoom, zw, 127, 127), rgb_of("rust-lit"));

    // The frame: the project screen, the asset at 1:1 in the middle, ground everywhere else.
    let (fw, fh, frame) = decode_png(&images[1]);
    assert_eq!((fw, fh), (320, 180));
    let (left, top) = ((320 - 16) / 2, (180 - 16) / 2);
    assert_eq!(pixel_at(&frame, fw, left, top), rgb_of("rust"));
    assert_eq!(
        pixel_at(&frame, fw, left + 15, top + 15),
        rgb_of("rust-lit")
    );
    let ground = pixel_at(&frame, fw, 0, 0);
    assert_eq!(pixel_at(&frame, fw, 319, 179), ground);
    assert_eq!(
        pixel_at(&frame, fw, left + 1, top),
        ground,
        "an empty pixel shows the ground"
    );
    let not_ground = frame.chunks(3).filter(|p| *p != ground.as_slice()).count();
    assert_eq!(
        not_ground, 2,
        "at true size the two painted pixels are all there is to see"
    );
}

#[test]
fn look_runs_the_gate_first_and_logs_it_so_nothing_shown_is_missing_from_the_log() {
    let dir = scratch("m1-look-check");
    let (_, log, _) = run_script(&dir, "l", &looking("", r#"{"tool":"look"}"#), true);
    let bodies = events_of(&log);
    let at = bodies
        .iter()
        .position(|b| matches!(b, Body::Read { tool, .. } if tool == "look"))
        .unwrap();
    assert!(
        matches!(bodies[at - 1], Body::Check { step: 1, .. }),
        "{:?}",
        bodies[at - 1]
    );
}

#[test]
fn look_changes_nothing_replays_and_is_deterministic() {
    // Two directories, so each run has its own `out` and the pictures can be compared.
    let (dir_a, dir_b) = (scratch("m1-look-pure-a"), scratch("m1-look-pure-b"));
    let with = looking("", r#"{"tool":"look"}"#);
    let without = looking("", r#"{"tool":"canvas"}"#);
    let (a, log_a, _) = run_script(&dir_a, "a", &with, true);
    let (_, log_b, _) = run_script(&dir_b, "b", &with, true);
    let (plain, _, _) = run_script(&dir_a, "plain", &without, true);

    // Looking is a read: the canvas is what it would have been without it.
    assert_eq!(a.field("canvas_hash"), plain.field("canvas_hash"));
    assert_eq!(fs::read(&log_a).unwrap(), fs::read(&log_b).unwrap());
    assert_eq!(
        replay(&log_a, &dir_a.join("r.json")).field("canvas_hash"),
        a.field("canvas_hash")
    );

    // The same sitting draws the same pictures, byte for byte.
    let (images_a, images_b) = (look_images(&dir_a, &log_a), look_images(&dir_b, &log_b));
    for (x, y) in images_a.iter().zip(&images_b) {
        assert_eq!(
            fs::read(x).unwrap(),
            fs::read(y).unwrap(),
            "{}",
            x.display()
        );
    }
}

#[test]
fn zoom_is_the_painters_to_choose_within_limits() {
    let dir = scratch("m1-look-zoom");
    let (ran, log, _) = run_script(
        &dir,
        "z",
        &looking("", r#"{"tool":"look","args":{"zoom":2}}"#),
        true,
    );
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);
    let (w, h, _) = decode_png(&look_images(&dir, &log)[0]);
    assert_eq!((w, h), (32, 32));

    for bad in [
        r#"{"zoom":0}"#,
        r#"{"zoom":33}"#,
        r#"{"zoom":-1}"#,
        r#"{"scale":2}"#,
    ] {
        let text = looking("", &format!(r#"{{"tool":"look","args":{bad}}}"#));
        let (_, log, _) = run_script(&dir, "bad", &text, true);
        assert_eq!(
            refusals(&log),
            [("look".to_string(), "bad_args".to_string())],
            "{bad}"
        );
        let _ = fs::remove_file(&log);
    }
}

#[test]
fn a_zoom_that_would_be_too_large_is_refused_and_the_default_adapts() {
    let dir = scratch("m1-look-big");
    let wide = |args: &str| {
        format!(
            r#"{{"sitting":"s-look","persona":"sprite-painter","brief":"","canvas":{{"width":1000,"height":10}},
                "steps":[{{"calls":[{{"tool":"look","args":{args}}},{{"tool":"done"}}]}}]}}"#
        )
    };
    let (_, log, _) = run_script(&dir, "explicit", &wide(r#"{"zoom":8}"#), true);
    assert_eq!(
        refusals(&log),
        [("look".to_string(), "out_of_bounds".to_string())]
    );

    let (ran, log, _) = run_script(&dir, "default", &wide("null"), true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);
    let (w, _, _) = decode_png(&look_images(&dir, &log)[0]);
    assert_eq!(w, 4000, "the default dropped to 4x so the picture fits");
}

#[test]
fn the_declared_ground_is_the_colour_the_frame_is_drawn_on() {
    let dir = scratch("m1-look-ground");
    let on = |ground: &str| {
        let extra = format!(r#","ground":["{ground}"]"#);
        let (_, log, _) = run_script(&dir, ground, &looking(&extra, r#"{"tool":"look"}"#), true);
        let (w, _, frame) = decode_png(&look_images(&dir, &log)[1]);
        pixel_at(&frame, w, 0, 0)
    };
    let (stone, foliage) = (on("stone"), on("foliage"));
    assert_ne!(stone, foliage);
    // A ramp gives its middle colour by luminance, which is one of that ramp's own colours.
    assert!(
        ["deep", "shadow", "cool", "steel", "steel-lit", "pale"]
            .iter()
            .any(|n| rgb_of(n) == stone)
    );
}

#[test]
fn a_ground_the_palette_does_not_have_stops_the_sitting_before_it_starts() {
    let dir = scratch("m1-look-badground");
    let (ran, log, _) = run_script(
        &dir,
        "g",
        &looking(r#","ground":["lava"]"#, r#"{"tool":"look"}"#),
        true,
    );
    assert_eq!(ran.code, 2);
    assert!(ran.stderr.contains("lava"), "{}", ran.stderr);
    assert!(
        !log.exists() || fs::read_to_string(&log).unwrap().is_empty(),
        "nothing was logged"
    );
}

#[test]
fn a_sitting_id_cannot_escape_the_output_directory() {
    let dir = scratch("m1-look-traversal");
    // `../../escape` from `<dir>/out/` lands beside `dir`. Clear any leftover so this run is
    // the only thing that could have put something there.
    let escaped = dir.parent().unwrap().join("escape");
    let _ = fs::remove_dir_all(&escaped);
    for id in ["../../escape", "a/b", ".hidden", "", "has space"] {
        let text = format!(
            r#"{{"sitting":"{id}","persona":"sprite-painter","brief":"","canvas":{{"width":4,"height":4}},
                "steps":[{{"calls":[{{"tool":"look"}},{{"tool":"done"}}]}}]}}"#
        );
        let (ran, _, _) = run_script(&dir, "t", &text, true);
        assert_eq!(ran.code, 2, "`{id}` should be refused: {}", ran.stdout);
        assert!(ran.stderr.contains("sitting id"), "{}", ran.stderr);
        let _ = fs::remove_file(dir.join("t.jsonl"));
    }
    assert!(
        !escaped.exists(),
        "a sitting id wrote outside the output directory"
    );
}

// --- publish, the manifest and the asset checks ------------------------------------------

use cinnabar::manifest::Manifest;

/// An asset sitting: a `kind`, a ground and a brief name, then the calls in one step.
fn asset_sitting(id: &str, kind: &str, size: (u32, u32), extra: &str, calls: &[&str]) -> String {
    format!(
        r#"{{"sitting":"{id}","persona":"sprite-painter","brief":"a thing","brief_id":"valley-01",
            "canvas":{{"width":{},"height":{}}},"kind":"{kind}","ground":["ground"]{extra},
            "steps":[{{"calls":[{}]}}]}}"#,
        size.0,
        size.1,
        calls.join(",")
    )
}

const CHECK: &str = r#"{"tool":"check"}"#;

fn rect(x: u32, y: u32, w: u32, h: u32, c: &str) -> String {
    format!(r#"{{"tool":"rect","args":{{"x":{x},"y":{y},"w":{w},"h":{h},"c":"{c}"}}}}"#)
}

fn publish(name: &str) -> String {
    format!(r#"{{"tool":"publish","args":{{"name":"{name}"}}}}"#)
}

/// A 16x16 prop that passes every check: a solid clay body in an outline, on the dark ground.
fn good_crate(sitting: &str, name: &str) -> String {
    asset_sitting(
        sitting,
        "prop",
        (16, 16),
        "",
        &[
            &rect(0, 0, 16, 16, "rust-dark"),
            &rect(1, 1, 14, 14, "clay_4"),
            &publish(name),
            DONE,
        ],
    )
}

fn manifest_of(dir: &std::path::Path, id: &str) -> Manifest {
    let path = dir.join("assets").join(id).join("manifest.json");
    serde_json::from_str(
        &fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
    )
    .unwrap()
}

fn check_results(log: &std::path::Path) -> Vec<cinnabar::gate::CheckResult> {
    events_of(log)
        .into_iter()
        .filter_map(|b| match b {
            Body::Check { results, .. } => Some(results),
            _ => None,
        })
        .next_back()
        .expect("the log has a check")
}

#[test]
fn a_good_asset_publishes_passes_every_check_and_exits_zero() {
    let dir = scratch("m1-publish-good");
    let (ran, log, _) = run_script(&dir, "s", &good_crate("s-crate", "crate-01"), true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);
    assert!(
        ran.stdout.contains("C9 provenance: pass (0)"),
        "{}",
        ran.stdout
    );
    for id in ["C1", "C2", "C3", "C5", "C9"] {
        assert!(
            ran.stdout.contains(&format!("{id} ")),
            "{id} missing from:\n{}",
            ran.stdout
        );
    }
    assert!(events_of(&log).iter().any(|b| matches!(
        b,
        Body::Publish { asset, kind, failures, .. } if asset == "crate-01" && kind == "prop" && failures.is_empty()
    )));
    assert_eq!(
        replay(&log, &dir.join("r.json")).field("canvas_hash"),
        ran.field("canvas_hash")
    );
}

#[test]
fn the_manifest_says_who_what_when_and_against_which_palette() {
    let dir = scratch("m1-publish-manifest");
    let (_, log, _) = run_script(&dir, "s", &good_crate("s-crate", "crate-01"), true);
    let m = manifest_of(&dir, "crate-01");

    assert_eq!(
        (m.id.as_str(), m.kind.as_str(), m.w, m.h),
        ("crate-01", "prop", 16, 16)
    );
    assert_eq!(
        (m.sitting.as_str(), m.persona.as_str()),
        ("s-crate", "sprite-painter")
    );
    assert_eq!(
        (m.brief.as_str(), m.model.as_str()),
        ("valley-01", "scripted")
    );
    assert_eq!(
        m.date, "1970-01-01",
        "a fixed clock of 0 gives the epoch, honestly"
    );
    assert_eq!(m.ground, ["ground"]);
    assert_eq!(m.scale, 11);
    assert!(m.missing_provenance().is_empty());

    // The palette hash is the one the log recorded, which is the hash of the palette file.
    let logged = events_of(&log)
        .into_iter()
        .find_map(|b| match b {
            Body::SittingStart { palette, .. } => Some(palette),
            _ => None,
        })
        .unwrap();
    // Whatever version the palette file says now; hard-coding it went stale when it became 3.
    let on_disk = cinnabar::palette::Palette::load(std::path::Path::new(PALETTE)).unwrap();
    assert_eq!(
        (m.palette.as_str(), m.palette_version),
        ("dusk-salvage", on_disk.version)
    );
    assert_eq!(m.palette_hash, logged.hash);
    // The checks are recorded, all of them but C9, which is about this very file.
    let ids: Vec<&str> = m.checks.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["C1", "C2", "C3", "C5"]);
    assert!(m.checks.iter().all(|c| c.passed));
}

#[test]
fn the_published_png_is_the_canvas_as_indexed_pixels() {
    let dir = scratch("m1-publish-png");
    let (ran, _, _) = run_script(&dir, "s", &good_crate("s-crate", "crate-01"), true);
    let png_path = dir.join("assets/crate-01/crate-01.png");
    let canvas = cinnabar::assets::read_canvas(&png_path).unwrap();
    assert_eq!(canvas.hash(), ran.field("canvas_hash"));

    // A real PNG, readable by anything: palette and transparency are in the file.
    let reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(&png_path).unwrap()))
        .read_info()
        .unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Indexed);
    assert_eq!(reader.info().palette.as_ref().unwrap().len(), 256 * 3);
    assert_eq!(reader.info().trns.as_ref().unwrap()[255], 0);
}

#[test]
fn without_publishing_an_asset_sitting_fails_c9() {
    let dir = scratch("m1-publish-missing");
    let text = asset_sitting(
        "s",
        "prop",
        (16, 16),
        "",
        &[&rect(0, 0, 16, 16, "clay_4"), DONE],
    );
    let (ran, log, _) = run_script(&dir, "s", &text, true);
    assert_eq!(ran.code, 1, "{}", ran.stdout);
    assert!(
        ran.stdout.contains("C9 provenance: FAIL (5)"),
        "{}",
        ran.stdout
    );
    assert!(events_of(&log).iter().any(|b| matches!(
        b,
        Body::SittingEnd { passed: false, failures, .. } if failures == &["C9".to_string()]
    )));
}

#[test]
fn a_failing_asset_can_be_published_and_the_manifest_records_why() {
    let dir = scratch("m1-publish-failing");
    // Dark paint on a dark ground: it blends in, so C5 fails.
    let text = asset_sitting(
        "s",
        "prop",
        (16, 16),
        "",
        &[&rect(0, 0, 16, 16, "ground_6"), &publish("ghost-01"), DONE],
    );
    let (ran, log, _) = run_script(&dir, "s", &text, true);
    assert_eq!(ran.code, 1);

    let m = manifest_of(&dir, "ghost-01");
    let c5 = m.checks.iter().find(|c| c.id == "C5").unwrap();
    assert!(!c5.passed);
    assert!(c5.detail.contains("ground_6"), "{}", c5.detail);
    assert!(events_of(&log).iter().any(|b| matches!(
        b,
        Body::Publish { failures, .. } if failures == &["C5".to_string()]
    )));

    // A later sitting can read the library and sees the failure.
    let reader = script_reading_assets();
    let (_, log2, _) = run_script(&dir, "reader", &reader, true);
    assert_eq!(read_digests(&log2, "read").len(), 1);
}

fn script_reading_assets() -> String {
    script(
        "{}",
        &[&step(&[
            r#"{"tool":"read","args":{"what":"assets"}}"#,
            DONE,
        ])],
    )
}

#[test]
fn read_assets_changes_once_something_is_published() {
    let dir = scratch("m1-read-assets");
    let (_, before, _) = run_script(&dir, "before", &script_reading_assets(), true);
    let (_, _, _) = run_script(&dir, "maker", &good_crate("s-maker", "crate-01"), true);
    let (_, after, _) = run_script(&dir, "after", &script_reading_assets(), true);
    assert_ne!(read_digests(&before, "read"), read_digests(&after, "read"));
}

#[test]
fn after_publishing_the_canvas_is_fixed_and_the_manifest_stays_true() {
    let dir = scratch("m1-publish-frozen");
    let text = asset_sitting(
        "s",
        "prop",
        (16, 16),
        "",
        &[
            &rect(0, 0, 16, 16, "clay_4"),
            &publish("crate-01"),
            &px(0, 0, "deep"),
            &rect(0, 0, 4, 4, "deep"),
            UNDO,
            DONE,
        ],
    );
    let (ran, log, _) = run_script(&dir, "s", &text, true);
    assert_eq!(
        refusals(&log),
        [
            ("px".to_string(), "unsupported".to_string()),
            ("rect".to_string(), "unsupported".to_string()),
            ("undo".to_string(), "unsupported".to_string()),
        ]
    );
    // What was published is what the sitting ended with.
    let published =
        cinnabar::assets::read_canvas(&dir.join("assets/crate-01/crate-01.png")).unwrap();
    assert_eq!(published.hash(), ran.field("canvas_hash"));
}

#[test]
fn publish_refuses_what_it_should() {
    let dir = scratch("m1-publish-refusals");
    let refused = |name: &str, text: String| {
        let (ran, log, _) = run_script(&dir, name, &text, true);
        assert_eq!(ran.code.min(1), ran.code, "{}{}", ran.stdout, ran.stderr);
        refusals(&log)
    };
    let p = |args: &str| format!(r#"{{"tool":"publish","args":{args}}}"#);
    let make = |calls: &[&str]| asset_sitting("s", "prop", (16, 16), "", calls);
    let bad = |reason: &str| vec![("publish".to_string(), reason.to_string())];

    assert_eq!(
        refused(
            "no-name",
            make(&[&rect(0, 0, 4, 4, "clay_4"), &p("{}"), DONE])
        ),
        bad("bad_args")
    );
    assert_eq!(
        refused("path-name", make(&[&p(r#"{"name":"../x"}"#), DONE])),
        bad("bad_args")
    );
    assert_eq!(
        refused("extra", make(&[&p(r#"{"name":"a","scale":2}"#), DONE])),
        bad("bad_args")
    );
    assert_eq!(
        refused(
            "bad-ground",
            make(&[&p(r#"{"name":"a","ground":["lava"]}"#), DONE])
        ),
        bad("bad_args")
    );
    assert_eq!(
        refused(
            "empty-ground",
            make(&[&p(r#"{"name":"a","ground":[]}"#), DONE])
        ),
        bad("bad_args")
    );

    // A sitting that is not making an asset has nothing to publish.
    let plain = script("{}", &[&step(&[&p(r#"{"name":"a"}"#), DONE])]);
    assert_eq!(refused("not-an-asset", plain), bad("unsupported"));

    // One sitting, one asset.
    let twice = make(&[&publish("one"), &publish("two"), DONE]);
    assert_eq!(refused("twice", twice), bad("unsupported"));
    assert!(dir.join("assets/one").is_dir() && !dir.join("assets/two").exists());
    assert!(!dir.parent().unwrap().join("x").exists());
}

#[test]
fn a_published_name_is_taken_for_good() {
    let dir = scratch("m1-publish-taken");
    run_script(&dir, "first", &good_crate("s-first", "crate-01"), true);
    let before = fs::read(dir.join("assets/crate-01/crate-01.png")).unwrap();

    let other = asset_sitting(
        "s-second",
        "prop",
        (16, 16),
        "",
        &[&rect(0, 0, 16, 16, "moss"), &publish("crate-01"), DONE],
    );
    let (_, log, _) = run_script(&dir, "second", &other, true);
    assert_eq!(
        refusals(&log),
        [("publish".to_string(), "exists".to_string())]
    );
    assert_eq!(
        fs::read(dir.join("assets/crate-01/crate-01.png")).unwrap(),
        before
    );
}

#[test]
fn an_unknown_kind_stops_the_sitting_before_it_starts() {
    let dir = scratch("m1-publish-kind");
    let text = asset_sitting("s", "blob", (16, 16), "", &[DONE]);
    let (ran, _, _) = run_script(&dir, "k", &text, true);
    assert_eq!(ran.code, 2);
    assert!(
        ran.stderr.contains("blob") && ran.stderr.contains("prop"),
        "{}",
        ran.stderr
    );
}

#[test]
fn a_size_that_belongs_to_another_format_fails_c2_with_the_reason() {
    let dir = scratch("m1-publish-c2");
    let text = asset_sitting(
        "s",
        "prop",
        (16, 24),
        "",
        &[&rect(0, 0, 16, 24, "clay_4"), CHECK, DONE],
    );
    let (_, log, _) = run_script(&dir, "c2", &text, true);
    let results = check_results(&log);
    let c2 = results.iter().find(|r| r.id == "C2").unwrap();
    assert!(!c2.passed);
    assert!(
        c2.detail.contains("16x24 is not a prop size"),
        "{}",
        c2.detail
    );
}

#[test]
fn an_actor_is_checked_against_its_counterpart_and_a_clone_fails_c4() {
    let dir = scratch("m1-publish-c4");
    let body = |sitting: &str, name: &str, w: u32, extra: &str| {
        let left = (16 - w) / 2;
        asset_sitting(
            sitting,
            "actor",
            (16, 24),
            extra,
            &[&rect(left, 0, w, 24, "clay_4"), &publish(name), CHECK, DONE],
        )
    };
    let (first, _, _) = run_script(&dir, "a", &body("s-a", "actor-a", 16, ""), true);
    assert_eq!(first.code, 0, "{}{}", first.stdout, first.stderr);

    // Half as wide: clearly another body.
    let (_, log, _) = run_script(
        &dir,
        "b",
        &body("s-b", "actor-b", 8, r#","counterpart":"actor-a""#),
        true,
    );
    let c4 = cinnabar::log::read_events(&fs::read_to_string(&log).unwrap())
        .unwrap()
        .into_iter()
        .filter_map(|e| match e.body {
            Body::Check { results, .. } => results.into_iter().find(|r| r.id == "C4"),
            _ => None,
        })
        .next_back()
        .expect("the actor's gate includes C4");
    assert!(c4.passed, "{} / {}", c4.measured, c4.detail);

    // The same body again: not separable, so it fails the thesis test.
    let (clone, log, _) = run_script(
        &dir,
        "c",
        &body("s-c", "actor-c", 16, r#","counterpart":"actor-a""#),
        true,
    );
    assert_eq!(clone.code, 1);
    assert!(
        clone.stdout.contains("C4 two-body distinctness: FAIL (0)"),
        "{}",
        clone.stdout
    );
    assert!(events_of(&log).iter().any(|b| matches!(
        b,
        Body::SittingEnd { failures, .. } if failures == &["C4".to_string()]
    )));
}

#[test]
fn a_counterpart_that_is_not_in_the_library_stops_the_sitting() {
    let dir = scratch("m1-publish-nocounterpart");
    let text = asset_sitting(
        "s",
        "actor",
        (16, 24),
        r#","counterpart":"nobody""#,
        &[DONE],
    );
    let (ran, _, _) = run_script(&dir, "n", &text, true);
    assert_eq!(ran.code, 2, "{}", ran.stdout);
}

// --- the first two assets: a crate and a cart ---------------------------------------------

/// The assets milestone 1 committed, and the scripts that painted them.
const FIRST_ASSETS: &[&str] = &["crate-01", "cart-01"];

fn in_repo(path: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

#[test]
fn each_committed_asset_is_exactly_what_its_script_paints() {
    // The scripts are the evidence of how the assets were made. If a script changes, or the
    // tools or the palette change what it paints, the committed PNG stops matching and this
    // says so, instead of the repo quietly holding an asset nobody can reproduce.
    for id in FIRST_ASSETS {
        let script = fs::read_to_string(in_repo(&format!("scripts/{id}.json"))).unwrap();
        let dir = scratch(&format!("m1-reproduce-{id}"));
        let (ran, _, _) = run_script(&dir, "s", &script, true);
        assert_eq!(ran.code, 0, "{id}: {}{}", ran.stdout, ran.stderr);

        let made =
            cinnabar::assets::read_canvas(&dir.join(format!("assets/{id}/{id}.png"))).unwrap();
        let committed =
            cinnabar::assets::read_canvas(&in_repo(&format!("assets/{id}/{id}.png"))).unwrap();
        assert_eq!(
            made.hash(),
            committed.hash(),
            "{id}: the committed PNG is not what the script paints"
        );
        assert_eq!(made.hash(), ran.field("canvas_hash"));
    }
}

#[test]
fn each_committed_manifest_is_complete_passed_every_check_and_names_its_script() {
    for id in FIRST_ASSETS {
        let text = fs::read_to_string(in_repo(&format!("assets/{id}/manifest.json"))).unwrap();
        let manifest: Manifest = serde_json::from_str(&text).unwrap();
        let script: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(in_repo(&format!("scripts/{id}.json"))).unwrap(),
        )
        .unwrap();

        assert_eq!(manifest.id, *id);
        assert!(
            manifest.missing_provenance().is_empty(),
            "{id}: {:?}",
            manifest.missing_provenance()
        );
        assert!(
            manifest.checks.iter().all(|c| c.passed),
            "{id}: a recorded check failed"
        );
        assert_eq!(
            manifest.sitting,
            script["sitting"].as_str().unwrap(),
            "{id}"
        );
        assert_eq!(manifest.persona, "sprite-painter");
        assert_eq!(manifest.model, "scripted");
        assert_eq!(manifest.palette, "dusk-salvage");

        // A real date, not the epoch a fixed clock would give.
        assert!(
            manifest.date.starts_with("20") && manifest.date.len() == 10,
            "{id}: {}",
            manifest.date
        );

        // The manifest describes the PNG it sits beside.
        let png =
            cinnabar::assets::read_canvas(&in_repo(&format!("assets/{id}/{id}.png"))).unwrap();
        assert_eq!(
            (png.width(), png.height()),
            (manifest.w, manifest.h),
            "{id}"
        );
    }
}

#[test]
fn the_crate_and_the_cart_are_the_sizes_the_plan_asked_for() {
    let size = |id: &str| {
        let png =
            cinnabar::assets::read_canvas(&in_repo(&format!("assets/{id}/{id}.png"))).unwrap();
        (png.width(), png.height())
    };
    assert_eq!(size("crate-01"), (16, 16));
    assert_eq!(size("cart-01"), (24, 16));
}

#[test]
fn a_sitting_can_read_the_committed_library_and_finds_both() {
    // `read assets` against the real `assets/`: the digest must differ from an empty library's.
    let dir = scratch("m1-read-real-library");
    let script_path = dir.join("s.json");
    fs::write(&script_path, script_reading_assets()).unwrap();
    let log = dir.join("l.jsonl");
    let ran = cinnabar(&[
        "run",
        "--script",
        s(&script_path),
        "--palette",
        PALETTE,
        "--log",
        s(&log),
        "--out",
        s(&dir.join("out")),
        "--assets",
        s(&in_repo("assets")),
        "--fixed-clock",
        "0",
    ]);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);

    let (_, empty_log, _) = run_script(&dir, "empty", &script_reading_assets(), true);
    assert_ne!(read_digests(&log, "read"), read_digests(&empty_log, "read"));
}

// --- stamp: a published sprite onto a bigger canvas ---------------------------------------

fn replay_with(
    log: &std::path::Path,
    canvas_out: &std::path::Path,
    assets: &std::path::Path,
) -> Ran {
    cinnabar(&[
        "replay",
        "--log",
        s(log),
        "--palette",
        PALETTE,
        "--canvas-out",
        s(canvas_out),
        "--assets",
        s(assets),
    ])
}

/// A plain 40x24 canvas with the given calls, no asset kind.
fn wide_sitting(id: &str, calls: &[&str]) -> String {
    format!(
        r#"{{"sitting":"{id}","persona":"sprite-painter","brief":"","canvas":{{"width":40,"height":24}},
            "steps":[{{"calls":[{}]}}]}}"#,
        calls.join(",")
    )
}

fn stamp_at(x: u32, y: u32, extra: &str) -> String {
    format!(
        r#"{{"tool":"stamp","args":{{"src":"crate-01","sx":0,"sy":0,"sw":16,"sh":16,"x":{x},"y":{y}{extra}}}}}"#
    )
}

/// A library with the crate in it, made by a real sitting, and that crate's canvas.
fn library_with_crate(name: &str) -> (std::path::PathBuf, cinnabar::canvas::Canvas) {
    let dir = scratch(name);
    // A crate with its four corners knocked out, as the real one has, so stamping has
    // transparent pixels to leave alone.
    let corner =
        |x: u32, y: u32| format!(r#"{{"tool":"px","args":{{"x":{x},"y":{y},"c":"empty"}}}}"#);
    let cornered = asset_sitting(
        "s-maker",
        "prop",
        (16, 16),
        "",
        &[
            &rect(0, 0, 16, 16, "rust-dark"),
            &rect(1, 1, 14, 14, "clay_4"),
            &corner(0, 0),
            &corner(15, 0),
            &corner(0, 15),
            &corner(15, 15),
            &publish("crate-01"),
            DONE,
        ],
    );
    let (made, _, _) = run_script(&dir, "maker", &cornered, true);
    assert_eq!(made.code, 0, "{}{}", made.stdout, made.stderr);
    let crate_canvas =
        cinnabar::assets::read_canvas(&dir.join("assets/crate-01/crate-01.png")).unwrap();
    (dir, crate_canvas)
}

fn canvas_at(path: &std::path::Path) -> cinnabar::canvas::Canvas {
    cinnabar::canvas::Canvas::from_json(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn a_stamp_places_the_published_sprite_and_keeps_its_transparent_corners() {
    let (dir, krate) = library_with_crate("m1-stamp-place");
    let text = wide_sitting(
        "s-stamp",
        &[&stamp_at(4, 4, ""), &stamp_at(22, 6, ""), DONE],
    );
    let (ran, _, canvas_path) = run_script(&dir, "stamp", &text, true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);
    let canvas = canvas_at(&canvas_path);

    // Inside the sprite, every pixel is the crate's, at its offset.
    for (dx, dy) in [(1, 1), (7, 7), (14, 3), (8, 14)] {
        assert_eq!(
            canvas.get(4 + dx, 4 + dy),
            krate.get(dx, dy),
            "first crate ({dx}, {dy})"
        );
        assert_eq!(
            canvas.get(22 + dx, 6 + dy),
            krate.get(dx, dy),
            "second crate ({dx}, {dy})"
        );
    }
    // The crate's corners are transparent, so they stayed empty instead of becoming a box.
    assert_eq!(krate.get(0, 0), Some(cinnabar::canvas::EMPTY));
    assert_eq!(canvas.get(4, 4), Some(cinnabar::canvas::EMPTY));
    assert_eq!(
        canvas.get(0, 0),
        Some(cinnabar::canvas::EMPTY),
        "nothing outside the stamps"
    );
}

#[test]
fn a_flipped_stamp_is_the_mirror_of_the_sprite() {
    let (dir, krate) = library_with_crate("m1-stamp-flip");
    let text = wide_sitting(
        "s-flip",
        &[
            &stamp_at(0, 0, r#","flip":"horizontal""#),
            &stamp_at(20, 0, r#","flip":"vertical""#),
            DONE,
        ],
    );
    let (_, _, canvas_path) = run_script(&dir, "flip", &text, true);
    let canvas = canvas_at(&canvas_path);
    // Left-right mirror: destination column dx holds the sprite's column 15 - dx.
    for (dx, dy) in [(1, 3), (14, 2), (5, 9)] {
        assert_eq!(
            canvas.get(dx, dy),
            krate.get(15 - dx, dy),
            "horizontal ({dx}, {dy})"
        );
        assert_eq!(
            canvas.get(20 + dx, dy),
            krate.get(dx, 15 - dy),
            "vertical ({dx}, {dy})"
        );
    }
}

#[test]
fn replay_rebuilds_a_stamped_canvas_from_the_log_and_the_library() {
    let (dir, krate) = library_with_crate("m1-stamp-replay");
    let text = wide_sitting(
        "s-stamp",
        &[
            &stamp_at(4, 4, ""),
            &stamp_at(22, 6, r#","flip":"horizontal""#),
            DONE,
        ],
    );
    let (ran, log, _) = run_script(&dir, "stamp", &text, true);

    let again = replay_with(&log, &dir.join("r.json"), &dir.join("assets"));
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.field("canvas_hash"), ran.field("canvas_hash"));

    // The log says which source it copied, by hash.
    let hashes: Vec<String> = cinnabar::log::read_events(&fs::read_to_string(&log).unwrap())
        .unwrap()
        .into_iter()
        .filter_map(|e| match e.body {
            Body::Op { tool, source, .. } if tool == "stamp" => source,
            _ => None,
        })
        .collect();
    assert_eq!(hashes, [krate.hash(), krate.hash()]);

    // Without the library there is nothing to copy from, and replay says so.
    let alone = replay(&log, &dir.join("r2.json"));
    assert_eq!(alone.code, 2);
    assert!(alone.stderr.contains("asset library"), "{}", alone.stderr);
}

#[test]
fn replay_refuses_a_library_whose_asset_is_not_the_one_that_was_stamped() {
    let (dir, _) = library_with_crate("m1-stamp-swapped");
    let text = wide_sitting("s-stamp", &[&stamp_at(4, 4, ""), DONE]);
    let (_, log, _) = run_script(&dir, "stamp", &text, true);

    // Another library whose `crate-01` is a different picture.
    let other = scratch("m1-stamp-swapped-other");
    let different = asset_sitting(
        "s-other",
        "prop",
        (16, 16),
        "",
        &[&rect(0, 0, 16, 16, "moss"), &publish("crate-01"), DONE],
    );
    run_script(&other, "other", &different, true);

    let ran = replay_with(&log, &dir.join("r.json"), &other.join("assets"));
    assert_eq!(ran.code, 2);
    assert!(ran.stderr.contains("not the same asset"), "{}", ran.stderr);
}

#[test]
fn undoing_a_stamp_leaves_the_canvas_as_if_it_never_happened() {
    let (dir, _) = library_with_crate("m1-stamp-undo");
    let with = wide_sitting(
        "s-undo",
        &[&px(0, 0, "rust"), &stamp_at(4, 4, ""), UNDO, DONE],
    );
    let without = wide_sitting("s-undo", &[&px(0, 0, "rust"), DONE]);
    let (a, log, _) = run_script(&dir, "with", &with, true);
    let (b, _, _) = run_script(&dir, "without", &without, true);
    assert_eq!(a.field("canvas_hash"), b.field("canvas_hash"));
    let again = replay_with(&log, &dir.join("r.json"), &dir.join("assets"));
    assert_eq!(again.field("canvas_hash"), b.field("canvas_hash"));
}

#[test]
fn a_stamp_is_deterministic() {
    let (dir_a, _) = library_with_crate("m1-stamp-det-a");
    let (dir_b, _) = library_with_crate("m1-stamp-det-b");
    let text = wide_sitting(
        "s-stamp",
        &[
            &stamp_at(4, 4, ""),
            &stamp_at(22, 6, r#","flip":"vertical""#),
            DONE,
        ],
    );
    let (_, log_a, _) = run_script(&dir_a, "s", &text, true);
    let (_, log_b, _) = run_script(&dir_b, "s", &text, true);
    assert_eq!(fs::read(log_a).unwrap(), fs::read(log_b).unwrap());
}

#[test]
fn a_stamp_that_cannot_happen_is_refused_and_logged() {
    let (dir, _) = library_with_crate("m1-stamp-refusals");
    let text = wide_sitting(
        "s-refuse",
        &[
            // A source that is not in the library.
            r#"{"tool":"stamp","args":{"src":"ghost","sx":0,"sy":0,"sw":4,"sh":4,"x":0,"y":0}}"#,
            // A source id that could name a path.
            r#"{"tool":"stamp","args":{"src":"../x","sx":0,"sy":0,"sw":4,"sh":4,"x":0,"y":0}}"#,
            // Off the destination, and off the source.
            &stamp_at(30, 0, ""),
            r#"{"tool":"stamp","args":{"src":"crate-01","sx":10,"sy":0,"sw":16,"sh":16,"x":0,"y":0}}"#,
            // Bad arguments.
            r#"{"tool":"stamp","args":{"src":"crate-01","sx":0,"sy":0,"sw":0,"sh":4,"x":0,"y":0}}"#,
            DONE,
        ],
    );
    let (ran, log, _) = run_script(&dir, "r", &text, true);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);
    let reasons: Vec<String> = refusals(&log).into_iter().map(|(_, r)| r).collect();
    assert_eq!(
        reasons,
        [
            "unknown_asset",
            "bad_args",
            "out_of_bounds",
            "out_of_bounds",
            "bad_args"
        ]
    );

    // Nothing landed.
    let blank = wide_sitting("s-refuse", &[DONE]);
    let (b, _, _) = run_script(&dir, "blank", &blank, true);
    assert_eq!(ran.field("canvas_hash"), b.field("canvas_hash"));
}

#[test]
fn a_sprite_from_another_palette_is_refused_because_its_pixels_would_mean_other_colours() {
    let (dir, _) = library_with_crate("m1-stamp-palette");
    // Make a second asset whose manifest says it was painted in a different palette.
    fs::create_dir_all(dir.join("assets/alien-01")).unwrap();
    fs::copy(
        dir.join("assets/crate-01/crate-01.png"),
        dir.join("assets/alien-01/alien-01.png"),
    )
    .unwrap();
    let manifest = fs::read_to_string(dir.join("assets/crate-01/manifest.json"))
        .unwrap()
        .replace(
            "\"palette\": \"dusk-salvage\"",
            "\"palette\": \"someone-elses\"",
        );
    fs::write(dir.join("assets/alien-01/manifest.json"), manifest).unwrap();

    let text = wide_sitting(
        "s-alien",
        &[
            r#"{"tool":"stamp","args":{"src":"alien-01","sx":0,"sy":0,"sw":16,"sh":16,"x":0,"y":0}}"#,
            DONE,
        ],
    );
    let (_, log, _) = run_script(&dir, "a", &text, true);
    assert_eq!(
        refusals(&log),
        [("stamp".to_string(), "unsupported".to_string())]
    );
}
