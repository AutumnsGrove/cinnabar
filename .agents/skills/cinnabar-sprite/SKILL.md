---
name: cinnabar-sprite
description: >
  Paint, preview, gate and publish one sprite asset with Cinnabar (palette, pixel-grid SVG, scripted
  sittings) from an LLM harness. Use when asked to make a game sprite, prop, actor, structure or
  icon for Rig/Cinnabar, or to drive Cinnabar's sprite room from pi, Claude Code or another harness.
license: MIT
---

# Cinnabar sprite

Cinnabar is the asset studio for Rig: one palette, one pixel density, a log that replays and an
arithmetic gate. This skill drives it from any harness that can run shell commands, write files and
**look at PNG images**. You are the painter. The harness does the looking and the deciding; Cinnabar
keeps the palette, the record and the gate.

Cinnabar's own rules still bind you: read `RULES.md` and `AGENTS.md` first if you are working in the
repo. The load-bearing ones here are **no tool computes the result** (rule 4) and **a passing gate
is not the verdict** (rules 6–7) — she judges the picture.

## 1. Read before drawing

In this order, from the Cinnabar repo root:

1. `personas/sprite-painter.md` — the standard: one small object, every pixel a decision, reads at
   game scale, "less digital, more bad painter".
2. `palettes/dusk-salvage.json` — the only colours allowed. 58 colours in eleven ramps. **Never edit
   it**: Rig owns the canonical copy (K31).
3. The brief, if there is one: `briefs/<brief>/brief.md` (world lines), `assets.md` (the asset
   list), `layout.png`, `refs/`. If the request came as text from Autumn, use *her* words; never
   invent world lines or opinions (rule 9).
4. The asset row you are making: `id`, `kind`, `size`, `ground`, `notes`.
5. The craft rules: [`references/pixel-craft.md`](references/pixel-craft.md) in this skill folder —
   the numeric brief, lighting, shade and outline rules, and the critique checklist. Read it before
   drawing. It is what turns a first render into a blockout instead of a deliverable.

**Legal sizes** (from `docs/SPEC.md`; C2 fails anything else):

| kind | sizes |
|---|---|
| `micro` | 8×8 |
| `prop` | 16×16, 24×16, 32×32 |
| `actor` | 16×24, 32×40 |
| `structure` | 64×64, 128×96, 192×144 |
| `room`, `map` | multiples of 8 (map room is not built yet) |

**View** is straight top-down (Rig D91). Bodies are simple; detail lives in dialogue (D117).
**Ground** is ramp or colour names from the palette, e.g. `ground` or `ground steel` — at least one,
because C5 measures against it. (The `ground` ramp runs from `night` up to `ground_6`.)

## 2. The medium: a pixel-grid SVG

Write the sprite to `sittings/<sitting>/<name>.svg` (`sittings/` is scratch and gitignored; keep
numbered versions `v1.svg`, `v2.svg` there so every iteration survives, K2).

The SVG subset is deliberately tiny, because it is **a pixel grid, not an illustration**:

- root `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 W H" width="W" height="H">`
  matching the asset size exactly
- children are `<rect x y width height fill="#RRGGBB"/>` only, with **integer** coordinates
- `fill` is an exact hex from `palettes/dusk-salvage.json`; transparent pixels are simply no rect
- no `<path>`, `<polygon>`, `<circle>`, `<ellipse>`, `<g>`, `<style>`, text or images
- no `transform`, `opacity`, `stroke`, `fill-opacity`, `rx`/`ry`, gradients or filters

What transfers from your SVG strength is composition, layering and geometry. Smoothness does not:
an antialiased edge is a mistake here. The tool **refuses** fractional coordinates, other elements
and off-palette colours — it does not snap, clean or approximate. If it refuses, fix the drawing.

## 3. Look, judge, repeat

```sh
python3 tools/sprite_from_svg.py preview sittings/<sitting>/<name>.svg --size 32x40 \
  --out sittings/<sitting> --ground ground
```

This validates the SVG, prints what colours and how many painted pixels it has, and writes three
PNGs into the same folder (default stem = the SVG's stem):

| file | what it is |
|---|---|
| `<name>-zoom.png` | the sprite at 8× on a checkerboard — check pixels and silhouette |
| `<name>-frame.png` | **true size** (1:1) centred on its ground in the 320×180 screen |
| `<name>-frame-3x.png` | the same frame magnified 3× **for viewing only** |

**Read the PNGs** — both the zoom and the frame — with your image-capable Read tool (or open them).
Then judge against the persona:

- Does it read at 1:1, in one glance, as the thing the brief asked for?
- Does its silhouette work? Block mass first, then structure, then detail.
- Is it the thing, or a plausible stand-in?
- Does it sit beside the published assets? Read `assets/<id>/<id>.png` (tiny) or the look images in
  `out/<sitting>/` from earlier sittings to compare.

Edit the SVG and run `preview` again. Say honestly what still doesn't read; do not stop at the
first render. Critique against every line of the checklist in `references/pixel-craft.md` and write
the answers — minimum two look passes before showing anything. Do not write code to loop over
pixels and compute the sprite — you make every pixel decision (rule 4).

Then:

```sh
python3 tools/sprite_from_svg.py script sittings/<sitting>/<name>.svg --size 32x40 \
  --sitting s-<name> --kind actor --ground ground \
  --brief-id <brief-id> --brief "<one-line brief, the same words the manifest should keep>" \
  --publish <asset-id> --out scripts/<asset-id>.json
```

Omit `--publish` for a dry run (the sitting paints, looks, checks and ends without writing an
asset) — ideal while the gate can still fail without taking the asset name. `--note "..."` adds a
journal note. For an actor, pass `--counterpart <asset-id>` to run C4 against an already-published
actor (the other body must already be in `assets/`). Never reuse an asset id: a published name is
taken for good and the canvas is fixed once published (K39). A revised asset is a new id.

## 4. Run it through Cinnabar

```sh
cargo build                       # only if target/debug/cinnabar does not exist yet
mkdir -p data
./target/debug/cinnabar run --script scripts/<asset-id>.json \
  --palette palettes/dusk-salvage.json \
  --log data/<sitting>.jsonl --out out --assets assets
```

- Exit codes: `0` gate passed, `1` gate failed, `2` the harness could not do its job. The log is
  written either way; **the log path must not already exist** (use a new sitting id per run).
- The run writes `out/<sitting>/look-<seq>-zoom.png` and `look-<seq>-frame.png`; read those to
  confirm what the sitting actually painted matches what you saw in preview.
- `publish` writes `assets/<asset-id>/<asset-id>.png` and `manifest.json`. A failing gate may still
  publish (the manifest records the failures) — that is for evidence and Autumn's call, not a pass.
- C5 fails a drawing whose **dominant colours** (the set covering half the painted pixels) sit
  inside the ground's luminance range. The `ground` ramp spans `night` to `ground_6`, so a dark
  `night` body on `ground` fails C5 with `measured 0.0`. Either pick a body colour clear of the
  ground or declare the ground the asset actually sits on; do not quietly ignore it.
- Replay is the proof the record is true:

```sh
./target/debug/cinnabar replay --log data/<sitting>.jsonl --palette palettes/dusk-salvage.json
```

## 5. Report, and let her judge

Tell Autumn: the asset id and size, the gate table as printed (each check, pass/FAIL, measured),
where the SVG/script/log/preview live, and what you think is weakest. Quote her verdict, don't write
one for her. If she wants changes after publish, make a **new** asset id and sitting; never edit a
published PNG or manifest by hand.

If you are working in the Cinnabar repo itself (not just using it): commit in small Conventional
Commits as `Autumn Brown <autumn@grove.place>`, straight to `main`. `scripts/<asset-id>.json` and
`assets/<asset-id>/` are committed; `out/`, `data/`, `sittings/` and `target/` are gitignored.
`manifest.json` says `"model": "scripted"` when you run the sitting by hand, because the authoring harness is not
recorded in Cinnabar's log on that route. **Prefer `cinnabar author --with claude-code`** when you are at a shell: it
drives `claude -p` through these same prompts and files, then prints the sitting, gates and publishes, and records
the real model, session id, revision rounds and list-price cost in the manifest and log (K51). Say which route made
an asset if provenance matters.

## Delegating the drawing (optional)

If you are a harness that would rather have Claude Opus paint the SVG (it is good at pixel-grid SVG
and can read its own renders), see the `claude-painter` skill beside this one. Keep the same medium
constraints in the prompt; render and look yourself before trusting its claim.

## Never

- Never edit the palette, a published PNG, `manifest.json` or `assets/` by hand.
- Never let a tool snap, clean, auto-palette or procedurally generate the sprite.
- Never touch `../rig` or `../homelab` from here; never spend API credits (Claude Code on her
  subscription, when she has asked for it, is not API spend).
- Never claim an asset works because the gate passed or because it rendered: look at it at 1:1 and
  hand it to her for the verdict.
