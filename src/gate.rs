//! The gate: arithmetic, not opinion (rule 6).
//!
//! Each check has an id, returns a number and passes or fails against a limit written down
//! here, next to the check. A limit is changed deliberately and the change is recorded in
//! `DECISIONS.md`; it is never loosened to let an asset through.
//!
//! Which checks run depends on what is being measured. C1 runs on any canvas. The asset checks
//! (C2, C3, C5, C9, and C4 for actors with a counterpart) run when a sitting is producing an
//! asset, and C6 when it carries a layout. A check that has nothing to measure is left out of
//! the results rather than reported as a pass that checked nothing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::canvas::{Canvas, EMPTY};
use crate::formats;
use crate::layout::Layout;
use crate::manifest::{Manifest, PROVENANCE_FIELDS};
use crate::palette::Palette;
use crate::silhouette;

/// C3: at most this much of the shape may be lost when it is shrunk 4x and enlarged back.
/// A proposal, not a measured fact, to be calibrated against the first real assets.
pub const C3_LIMIT: f64 = 0.20;
/// How far C3 shrinks the shape. The spec says 4x.
pub const C3_SHRINK: u32 = 4;
/// C4: two bodies must be at least this far apart as silhouettes. Also a proposal.
pub const C4_LIMIT: f64 = 0.25;
/// C5: the dominant colours must sit at least this far, as a fraction of the 0-255 luminance
/// range, outside the ground's own luminance range. 0.06 is about 15 levels. Also a proposal.
pub const C5_LIMIT: f64 = 0.06;
/// C5 looks at the colours that together make up at least this share of the painted pixels.
/// An outline round a crate is a lot of its pixels but not most of them, and what has to read
/// against the ground is the body.
const C5_DOMINANT_SHARE: u32 = 2; // one half: cumulative * 2 >= painted

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckResult {
    pub id: String,
    pub name: String,
    pub passed: bool,
    /// The number the check measured.
    pub measured: f64,
    /// Why, in a sentence, when it fails. A failing number says that something is wrong; this
    /// says what, so a painter can fix the failure rather than the number.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

impl CheckResult {
    fn new(id: &str, name: &str, passed: bool, measured: f64) -> CheckResult {
        CheckResult {
            id: id.into(),
            name: name.into(),
            passed,
            measured,
            detail: String::new(),
        }
    }

    /// Attach the reason, but only to a failure: a pass has nothing to explain.
    fn because(mut self, detail: impl FnOnce() -> String) -> CheckResult {
        if !self.passed {
            self.detail = detail();
        }
        self
    }
}

/// What the gate needs to know besides the canvas.
pub struct Context<'a> {
    pub palette: &'a Palette,
    pub layout: Option<&'a Layout>,
    /// Present when the sitting is producing an asset.
    pub asset: Option<AssetContext<'a>>,
}

pub struct AssetContext<'a> {
    pub kind: &'a str,
    /// What the asset sits on, as ramp or colour names (C5).
    pub ground: &'a [String],
    /// The manifest, once the asset is published (C9).
    pub manifest: Option<&'a Manifest>,
    /// The other body, for an actor (C4).
    pub counterpart: Option<&'a Canvas>,
}

impl<'a> Context<'a> {
    pub fn new(palette: &'a Palette) -> Context<'a> {
        Context {
            palette,
            layout: None,
            asset: None,
        }
    }

    pub fn with_layout(mut self, layout: Option<&'a Layout>) -> Context<'a> {
        self.layout = layout;
        self
    }

    pub fn with_asset(mut self, asset: Option<AssetContext<'a>>) -> Context<'a> {
        self.asset = asset;
        self
    }
}

/// Run every check that applies, in id order.
pub fn run(canvas: &Canvas, context: &Context<'_>) -> Vec<CheckResult> {
    let palette = context.palette;
    let mut results = vec![c1_palette_conformance(canvas, palette)];
    if let Some(asset) = &context.asset {
        results.push(c2_dimensions_and_scale(canvas, asset.kind));
        results.push(c3_thumbnail_readability(canvas));
        if asset.kind == "actor"
            && let Some(other) = asset.counterpart
        {
            results.push(c4_two_body_distinctness(canvas, other));
        }
        results.push(c5_contrast_against_ground(canvas, palette, asset.ground));
    }
    if let Some(layout) = context.layout {
        results.push(c6_door_agreement(layout));
    }
    if let Some(asset) = &context.asset {
        results.push(c9_provenance(asset.manifest));
    }
    results
}

pub fn failures(results: &[CheckResult]) -> Vec<String> {
    results
        .iter()
        .filter(|r| !r.passed)
        .map(|r| r.id.clone())
        .collect()
}

pub fn passed(results: &[CheckResult]) -> bool {
    results.iter().all(|r| r.passed)
}

/// C1: pixels that are neither empty nor a colour the palette has. The limit is zero.
fn c1_palette_conformance(canvas: &Canvas, palette: &Palette) -> CheckResult {
    let off_palette = canvas
        .pixels()
        .iter()
        .filter(|&&p| p != EMPTY && palette.colour(p).is_none())
        .count();
    CheckResult::new(
        "C1",
        "palette conformance",
        off_palette == 0,
        off_palette as f64,
    )
    .because(|| format!("{off_palette} pixels are not in the palette"))
}

/// C2: the canvas is a size its format allows, and fits the screen at least once. The number is
/// the scale factor: how many times over it fits the 320x180 screen. Rooms and maps scroll, so
/// being bigger than the screen is what they are for.
fn c2_dimensions_and_scale(canvas: &Canvas, kind: &str) -> CheckResult {
    let (w, h) = (canvas.width(), canvas.height());
    let scale = formats::scale_factor(w, h);
    let size_ok = formats::allows(kind, w, h);
    let fits = scale >= 1 || formats::scrolls(kind);
    CheckResult::new(
        "C2",
        "dimensions and scale",
        size_ok && fits,
        f64::from(scale),
    )
    .because(|| {
        if !size_ok {
            format!(
                "{w}x{h} is not a {kind} size; a {kind} is {}",
                formats::describe(kind)
            )
        } else {
            format!("{w}x{h} does not fit the 320x180 screen even once")
        }
    })
}

/// C3: does the shape survive being looked at from further away? The shape is shrunk and
/// enlarged back, and the number is how much of it was lost: 0 if none, 1 if it vanished.
fn c3_thumbnail_readability(canvas: &Canvas) -> CheckResult {
    let lost = silhouette::lost_when_shrunk(&silhouette::of(canvas), C3_SHRINK);
    CheckResult::new("C3", "thumbnail readability", lost <= C3_LIMIT, lost).because(|| {
        format!(
            "{:.0}% of the silhouette is gone at a quarter of the size, and the limit is {:.0}%; \
             thin parts and small gaps are what disappear",
            lost * 100.0,
            C3_LIMIT * 100.0
        )
    })
}

/// C4, the thesis test (K12): two bodies must read as two bodies. Both silhouettes stand on the
/// same floor, are shrunk the way C3 shrinks them, and the number is how far apart they are.
fn c4_two_body_distinctness(canvas: &Canvas, other: &Canvas) -> CheckResult {
    let (a, b) = silhouette::stand_together(&silhouette::of(canvas), &silhouette::of(other));
    let (a, b) = (
        silhouette::downscale(&a, C3_SHRINK),
        silhouette::downscale(&b, C3_SHRINK),
    );
    let apart = silhouette::jaccard_distance(&a, &b);
    CheckResult::new("C4", "two-body distinctness", apart >= C4_LIMIT, apart).because(|| {
        format!(
            "the two silhouettes are only {:.0}% different at a glance, and they need {:.0}%",
            apart * 100.0,
            C4_LIMIT * 100.0
        )
    })
}

/// The darkest and lightest luminance among the colours named, which may be ramps or single
/// colours. `None` if none of the names is in the palette.
fn ground_range(palette: &Palette, names: &[String]) -> Option<(u8, u8)> {
    let mut lums: Vec<u8> = Vec::new();
    for name in names {
        if let Some(ramp) = palette.ramp(name) {
            lums.extend(
                ramp.iter()
                    .filter_map(|&i| palette.colour(i))
                    .map(|c| c.luminance()),
            );
        } else if let Some(colour) = palette.index_of(name).and_then(|i| palette.colour(i)) {
            lums.push(colour.luminance());
        }
    }
    Some((*lums.iter().min()?, *lums.iter().max()?))
}

/// C5: does the asset stand out from what it sits on? The dominant colours are the biggest ones
/// that together make up half the painted pixels. Each is measured by how far its luminance is
/// from the ground's *range*, and the number is the smallest of those gaps over 255.
///
/// Against the range, not against every ground colour: a six-step ground ramp always has a step
/// near any colour, so a minimum over its colours would read about zero for everything, and a
/// check that always fails measures nothing.
fn c5_contrast_against_ground(
    canvas: &Canvas,
    palette: &Palette,
    ground: &[String],
) -> CheckResult {
    let fail = |measured: f64, why: String| {
        let mut r = CheckResult::new("C5", "contrast against ground", false, measured);
        r.detail = why;
        r
    };
    let Some((lo, hi)) = ground_range(palette, ground) else {
        return fail(
            0.0,
            "no ground is declared, so there is nothing to stand out from".into(),
        );
    };

    let mut counts: BTreeMap<u8, u32> = BTreeMap::new();
    for &p in canvas.pixels() {
        if p != EMPTY && palette.colour(p).is_some() {
            *counts.entry(p).or_default() += 1;
        }
    }
    let painted: u32 = counts.values().sum();
    if painted == 0 {
        return fail(0.0, "nothing is painted".into());
    }

    // Biggest first, ties by palette order, so the same canvas always picks the same colours.
    let mut by_size: Vec<(u8, u32)> = counts.into_iter().collect();
    by_size.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let (mut covered, mut tightest) = (0u32, None::<(u8, u8, u8)>); // (gap, luminance, index)
    for (index, count) in by_size {
        let Some(colour) = palette.colour(index) else {
            continue;
        };
        let lum = colour.luminance();
        let gap = if lum < lo {
            lo - lum
        } else {
            lum.saturating_sub(hi)
        };
        if tightest.is_none_or(|(g, _, _)| gap < g) {
            tightest = Some((gap, lum, index));
        }
        covered += count;
        if covered * C5_DOMINANT_SHARE >= painted {
            break;
        }
    }
    let (gap, lum, index) = tightest.unwrap_or((0, 0, 0));
    let measured = f64::from(gap) / 255.0;
    let name = palette.colour(index).map_or("?", |c| c.name.as_str());
    CheckResult::new(
        "C5",
        "contrast against ground",
        measured >= C5_LIMIT,
        measured,
    )
    .because(|| {
        format!(
            "dominant colour `{name}` (luminance {lum}) is {gap} from the ground's luminance range \
             {lo}-{hi}, and it needs at least {:.0}",
            C5_LIMIT * 255.0
        )
    })
}

/// C6, the door half: a door whose rectangle has no walkable cell under it leads nowhere. The
/// measure is the count of such doors and the limit is zero. (The other half, every wall in the
/// mask painted as an obstacle, needs a definition of "painted as an obstacle" and waits for the
/// map room.)
fn c6_door_agreement(layout: &Layout) -> CheckResult {
    let disagreements = layout
        .doors
        .iter()
        .filter(|door| {
            !(door.y..door.y + door.h)
                .any(|y| (door.x..door.x + door.w).any(|x| layout.is_walkable(x, y)))
        })
        .count();
    CheckResult::new(
        "C6",
        "door and mask agreement",
        disagreements == 0,
        disagreements as f64,
    )
    .because(|| format!("{disagreements} doors have nothing walkable under them"))
}

/// C9: a manifest exists and says who made the asset, when, from what brief and in which
/// sitting. The number is how many of those five it is missing.
fn c9_provenance(manifest: Option<&Manifest>) -> CheckResult {
    let Some(manifest) = manifest else {
        return CheckResult::new("C9", "provenance", false, PROVENANCE_FIELDS as f64)
            .because(|| "the asset has not been published, so there is no manifest".into());
    };
    let missing = manifest.missing_provenance();
    CheckResult::new("C9", "provenance", missing.is_empty(), missing.len() as f64)
        .because(|| format!("the manifest is missing {}", missing.join(", ")))
}

/// One check result as a readable line: id, name, verdict, measured number, and the reason when
/// it failed. The same shape the gate prints and the prompt shows, so a painter reads the same
/// words a person does.
pub fn describe(r: &CheckResult) -> String {
    let verdict = if r.passed { "pass" } else { "FAIL" };
    let mut line = format!("{} {}: {verdict} ({:.3})", r.id, r.name, r.measured);
    if !r.detail.is_empty() {
        line.push_str(&format!(" - {}", r.detail));
    }
    line
}

/// Every result, one per line.
pub fn describe_results(results: &[CheckResult]) -> String {
    results.iter().map(describe).collect::<Vec<_>>().join("\n")
}

/// The gate rules as plain text for the painter's prompt: every check, what it measures and the
/// limit it is held to. Facts only, straight from the code that runs the checks, so a limit
/// cannot drift between the prompt and the gate.
pub fn rules_text() -> String {
    let limits = format!(
        "C3 limit {:.2}, C4 limit {:.2}, C5 limit {:.2} ({} levels of 255)",
        C3_LIMIT,
        C4_LIMIT,
        C5_LIMIT,
        (C5_LIMIT * 255.0).round() as u32
    );
    format!(
        "C1 palette conformance: pixels that are neither empty nor in the palette; limit 0.\n\
         C2 dimensions and scale: the size is allowed by the asset's format and fits the 320x180 screen at least once; the number is the whole-number scale factor.\n\
         C3 thumbnail readability: share of the silhouette lost when shrunk {C3_SHRINK}x; limit at most {:.2}.\n\
         C4 two-body distinctness: Jaccard distance between two actors' {C3_SHRINK}x-shrunk silhouettes; limit at least {:.2}; runs only for an actor with a counterpart.\n\
         C5 contrast against ground: smallest luminance gap between the dominant colours (the colours covering half the painted pixels) and the ground's luminance range; limit at least {:.2} (about {} of 255).\n\
         C6 door and mask agreement: declared doors with no walkable cell under them; limit 0; runs only with a layout.\n\
         C9 provenance: empty fields among model, date, persona, brief and sitting; limit 0; runs for an asset sitting at publish, once a manifest exists.\n\
         Limits: {limits}.",
        C3_LIMIT,
        C4_LIMIT,
        C5_LIMIT,
        (C5_LIMIT * 255.0).round() as u32
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        Palette::from_json(
            r##"{"name":"t","version":1,"colours":[{"name":"a","hex":"#000000"},{"name":"b","hex":"#111111"}]}"##,
        )
        .unwrap()
    }

    fn real_palette() -> Palette {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("palettes/dusk-salvage.json");
        Palette::load(&path).unwrap()
    }

    fn ids(results: &[CheckResult]) -> Vec<&str> {
        results.iter().map(|r| r.id.as_str()).collect()
    }

    // --- C1 and C6, as before -------------------------------------------------------------

    #[test]
    fn a_painted_and_a_blank_canvas_both_pass_c1() {
        let canvas = Canvas::from_pixels(2, 2, vec![0, 1, EMPTY, 0]).unwrap();
        let p = palette();
        let results = run(&canvas, &Context::new(&p));
        assert!(passed(&results));
        assert_eq!(ids(&results), ["C1"]);
        assert_eq!(results[0].measured, 0.0);
    }

    #[test]
    fn one_off_palette_pixel_fails_c1_and_is_counted() {
        // 2 is not a colour in a two-colour palette, and is not EMPTY either.
        let canvas = Canvas::from_pixels(2, 2, vec![0, 1, 2, 0]).unwrap();
        let p = palette();
        let results = run(&canvas, &Context::new(&p));
        assert_eq!(failures(&results), vec!["C1"]);
        assert_eq!(results[0].measured, 1.0);
        assert!(results[0].detail.contains("1 pixels"));
    }

    fn layout(mask: [&str; 2]) -> Layout {
        Layout {
            doors: vec![crate::layout::Door {
                x: 1,
                y: 0,
                w: 2,
                h: 1,
            }],
            walkable: mask.iter().map(|r| r.to_string()).collect(),
        }
    }

    #[test]
    fn c6_is_absent_without_a_layout_and_present_with_one() {
        let canvas = Canvas::blank(4, 2).unwrap();
        let p = palette();
        assert_eq!(run(&canvas, &Context::new(&p)).len(), 1);
        let l = layout(["#..#", "####"]);
        assert_eq!(
            run(&canvas, &Context::new(&p).with_layout(Some(&l))).len(),
            2
        );
    }

    #[test]
    fn a_door_with_one_walkable_cell_under_it_passes_c6() {
        let canvas = Canvas::blank(4, 2).unwrap();
        let p = palette();
        let l = layout(["##.#", "####"]);
        assert!(passed(&run(
            &canvas,
            &Context::new(&p).with_layout(Some(&l))
        )));
    }

    #[test]
    fn a_door_with_no_walkable_cell_under_it_fails_c6_and_is_counted() {
        let canvas = Canvas::blank(4, 2).unwrap();
        let p = palette();
        let l = layout(["####", "..#."]);
        let results = run(&canvas, &Context::new(&p).with_layout(Some(&l)));
        assert_eq!(failures(&results), vec!["C6"]);
        assert_eq!(results[1].measured, 1.0);
    }

    // --- the asset checks -----------------------------------------------------------------

    /// A canvas of the given size painted from rows of colour names, `.` for empty.
    fn paint(p: &Palette, rows: &[&[&str]]) -> Canvas {
        let (h, w) = (rows.len() as u32, rows[0].len() as u32);
        let pixels = rows
            .iter()
            .flat_map(|row| row.iter())
            .map(|name| {
                if *name == "." {
                    EMPTY
                } else {
                    p.index_of(name).expect(name)
                }
            })
            .collect();
        Canvas::from_pixels(w, h, pixels).unwrap()
    }

    fn filled(p: &Palette, w: u32, h: u32, colour: &str) -> Canvas {
        let index = p.index_of(colour).unwrap();
        Canvas::from_pixels(w, h, vec![index; (w * h) as usize]).unwrap()
    }

    fn asset<'a>(kind: &'a str, ground: &'a [String]) -> AssetContext<'a> {
        AssetContext {
            kind,
            ground,
            manifest: None,
            counterpart: None,
        }
    }

    fn only(results: &[CheckResult], id: &str) -> CheckResult {
        results
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("no {id} in {:?}", ids(results)))
            .clone()
    }

    #[test]
    fn asset_checks_run_only_for_an_asset_and_come_out_in_id_order() {
        let p = real_palette();
        let canvas = filled(&p, 16, 16, "rust");
        let ground = vec!["ground".to_string()];
        let none = run(&canvas, &Context::new(&p));
        assert_eq!(ids(&none), ["C1"]);
        let ctx = Context::new(&p).with_asset(Some(asset("prop", &ground)));
        assert_eq!(ids(&run(&canvas, &ctx)), ["C1", "C2", "C3", "C5", "C9"]);
    }

    #[test]
    fn c2_passes_a_listed_size_and_reports_the_scale() {
        let p = real_palette();
        let result = only(
            &run(
                &filled(&p, 24, 16, "rust"),
                &Context::new(&p).with_asset(Some(asset("prop", &[]))),
            ),
            "C2",
        );
        assert!(result.passed);
        assert_eq!(result.measured, 11.0);
    }

    #[test]
    fn c2_fails_a_size_that_belongs_to_another_format_and_says_which() {
        let p = real_palette();
        let result = only(
            &run(
                &filled(&p, 16, 24, "rust"),
                &Context::new(&p).with_asset(Some(asset("prop", &[]))),
            ),
            "C2",
        );
        assert!(!result.passed);
        assert!(
            result.detail.contains("16x24 is not a prop size"),
            "{}",
            result.detail
        );
        assert!(
            result.detail.contains("16x16, 24x16, 32x32"),
            "{}",
            result.detail
        );
    }

    #[test]
    fn c2_fails_an_unknown_format() {
        let p = real_palette();
        let result = only(
            &run(
                &filled(&p, 16, 16, "rust"),
                &Context::new(&p).with_asset(Some(asset("blob", &[]))),
            ),
            "C2",
        );
        assert!(!result.passed);
        assert!(
            result.detail.contains("no such format"),
            "{}",
            result.detail
        );
    }

    #[test]
    fn c3_passes_a_solid_shape_and_fails_one_made_of_thin_lines() {
        let p = real_palette();
        let ctx = Context::new(&p).with_asset(Some(asset("prop", &[])));
        let solid = only(&run(&filled(&p, 16, 16, "rust"), &ctx), "C3");
        assert!(solid.passed);
        assert_eq!(solid.measured, 0.0);

        // Four single-pixel vertical lines: each fills a quarter of the blocks it crosses.
        let line = [
            "rust", ".", ".", ".", "rust", ".", ".", ".", "rust", ".", ".", ".", "rust", ".", ".",
            ".",
        ];
        let rows: Vec<&[&str]> = (0..16).map(|_| &line[..]).collect();
        let thin = only(&run(&paint(&p, &rows), &ctx), "C3");
        assert!(!thin.passed);
        assert_eq!(
            thin.measured, 1.0,
            "the whole shape vanishes at a quarter of the size"
        );
        assert!(
            thin.detail.contains("100% of the silhouette"),
            "{}",
            thin.detail
        );
    }

    #[test]
    fn c4_runs_only_for_an_actor_with_a_counterpart_and_wants_two_different_bodies() {
        let p = real_palette();
        let ground: Vec<String> = vec![];
        let tall = filled(&p, 16, 24, "skin_3");
        // A body half as wide, standing on the same floor.
        let mut thin_rows: Vec<Vec<&str>> = Vec::new();
        for _ in 0..24 {
            let mut row = vec!["."; 4];
            row.extend(vec!["metal_3"; 8]);
            row.extend(vec!["."; 4]);
            thin_rows.push(row);
        }
        let thin_refs: Vec<&[&str]> = thin_rows.iter().map(|r| r.as_slice()).collect();
        let thin = paint(&p, &thin_refs);

        let with = |other: &Canvas| {
            let ctx = Context::new(&p).with_asset(Some(AssetContext {
                kind: "actor",
                ground: &ground,
                manifest: None,
                counterpart: Some(other),
            }));
            only(&run(&tall, &ctx), "C4")
        };
        let apart = with(&thin);
        assert!(apart.passed, "{} / {}", apart.measured, apart.detail);
        let same = with(&tall);
        assert!(!same.passed);
        assert_eq!(same.measured, 0.0);
        assert!(same.detail.contains("0% different"), "{}", same.detail);

        // No counterpart, or not an actor: C4 is simply not part of the gate.
        let alone = Context::new(&p).with_asset(Some(asset("actor", &ground)));
        assert!(!ids(&run(&tall, &alone)).contains(&"C4"));
        let prop = Context::new(&p).with_asset(Some(AssetContext {
            kind: "prop",
            ground: &ground,
            manifest: None,
            counterpart: Some(&thin),
        }));
        assert!(!ids(&run(&filled(&p, 16, 16, "rust"), &prop)).contains(&"C4"));
    }

    #[test]
    fn c5_passes_light_paint_on_a_dark_ground_and_fails_paint_that_matches_it() {
        let p = real_palette();
        let ground = vec!["ground".to_string()];
        let ctx = Context::new(&p).with_asset(Some(asset("prop", &ground)));

        let light = only(&run(&filled(&p, 16, 16, "plaster_6"), &ctx), "C5");
        assert!(light.passed, "{}", light.detail);
        assert!(light.measured > C5_LIMIT);

        // `ground_6` is the lightest step of the ground ramp, inside the range by definition.
        let blended = only(&run(&filled(&p, 16, 16, "ground_6"), &ctx), "C5");
        assert!(!blended.passed);
        assert_eq!(blended.measured, 0.0);
        assert!(blended.detail.contains("ground_6"), "{}", blended.detail);
    }

    #[test]
    fn c5_judges_the_body_not_a_dark_outline_that_blends_into_the_ground() {
        let p = real_palette();
        let ground = vec!["ground".to_string()];
        let ctx = Context::new(&p).with_asset(Some(asset("prop", &ground)));
        // An 8x8 with a one-pixel outline in a colour as dark as the ground, round a light body.
        // The body is 49 of the 64 pixels, more than half, so it is the dominant colour and
        // the outline, which blends into the ground, is not what is being judged.
        let rows: Vec<Vec<&str>> = (0..8)
            .map(|y| {
                (0..8)
                    .map(|x| {
                        if y == 0 || x == 0 {
                            "night"
                        } else {
                            "plaster_6"
                        }
                    })
                    .collect()
            })
            .collect();
        let refs: Vec<&[&str]> = rows.iter().map(|r| r.as_slice()).collect();
        let result = only(&run(&paint(&p, &refs), &ctx), "C5");
        assert!(result.passed, "{}", result.detail);
    }

    #[test]
    fn c5_needs_a_ground_and_something_painted() {
        let p = real_palette();
        let none: Vec<String> = vec![];
        let no_ground = only(
            &run(
                &filled(&p, 16, 16, "rust"),
                &Context::new(&p).with_asset(Some(asset("prop", &none))),
            ),
            "C5",
        );
        assert!(!no_ground.passed);
        assert!(
            no_ground.detail.contains("no ground"),
            "{}",
            no_ground.detail
        );

        let ground = vec!["ground".to_string()];
        let blank = Canvas::blank(16, 16).unwrap();
        let empty = only(
            &run(
                &blank,
                &Context::new(&p).with_asset(Some(asset("prop", &ground))),
            ),
            "C5",
        );
        assert!(!empty.passed);
        assert!(
            empty.detail.contains("nothing is painted"),
            "{}",
            empty.detail
        );
    }

    #[test]
    fn c9_fails_without_a_manifest_and_names_what_a_thin_one_lacks() {
        let p = real_palette();
        let canvas = filled(&p, 16, 16, "rust");
        let ground = vec!["ground".to_string()];

        let none = only(
            &run(
                &canvas,
                &Context::new(&p).with_asset(Some(asset("prop", &ground))),
            ),
            "C9",
        );
        assert!(!none.passed);
        assert_eq!(none.measured, 5.0);

        let mut manifest = Manifest::sample();
        let with = |m: &Manifest| {
            let ctx = Context::new(&p).with_asset(Some(AssetContext {
                kind: "prop",
                ground: &ground,
                manifest: Some(m),
                counterpart: None,
            }));
            only(&run(&canvas, &ctx), "C9")
        };
        assert!(with(&manifest).passed);
        manifest.model = String::new();
        let thin = with(&manifest);
        assert!(!thin.passed);
        assert_eq!(thin.measured, 1.0);
        assert!(thin.detail.contains("model"), "{}", thin.detail);
    }
    #[test]
    fn the_rules_text_names_every_check_and_its_limit_from_the_constants() {
        let text = rules_text();
        for id in ["C1", "C2", "C3", "C4", "C5", "C6", "C9"] {
            assert!(text.contains(id), "{id} missing from:\n{text}");
        }
        assert!(text.contains(&format!("{:.2}", C3_LIMIT)), "{text}");
        assert!(text.contains(&format!("{:.2}", C4_LIMIT)), "{text}");
        assert!(text.contains(&format!("{:.2}", C5_LIMIT)), "{text}");
    }
}
