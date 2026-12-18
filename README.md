# Cinnabar

A studio where a model makes game assets deliberately, over a long sitting, with tools instead of one prompt.

**Cinnabar**, because Autumn liked the sound of it. Her words: *"wait cinnabar sounds cool as fuck actually. its
unique."* It happens to be the red mineral that is ground into vermilion, which sits well beside a dusk palette and a
worn industrial valley, but that is a coincidence and not the reason. Chosen 2026-12-17, replacing `Ochre` (K54); `Ochre`
had replaced the working title `kiln`. The name is shared with a handful of unrelated tools (`git-cinnabar`, two 2026
Rust game projects) — none of them is a studio that paints assets, and she took the name knowing that.

This is **not** the game. The game is [Rig](https://github.com/AutumnsGrove/rig), and nothing here is built inside it.
Rig keeps the decisions that constrain this tool; this tool makes the artefacts Rig needs.

## Reading this outside our machines

This repo is public. Two things it talks about are not on GitHub in the same checkout:

- **Rig** is public, and is linked by URL above.
- **The homelab** this is meant to run on is documented privately. [`docs/DEPLOY.md`](docs/DEPLOY.md) therefore describes
  the *shape* of a deployment — watchdog, log file, loopback, backups, a cap on scratch space — and leaves hostnames,
  addresses, ports and paths to be filled in where it actually lands. Nothing here identifies anybody's network.

## What it is

Two rooms, one palette, one log.

- **The sprite room** paints one small thing at a time — a cart, a crate, a shop front, a character, a machine. Pixel
  by pixel, with a named palette and a hand. Tried first, because it is small enough to get right.
- **The map room** paints a place — a big canvas, a layout authored by Autumn, a collision mask, layers. Comes after
  the loop is proven.

And the bridge between them: **a finished sprite can be placed onto a map**, so a cart painted alone in the sprite room
gets put down in a street in the map room. Two ways of making things, one library of results.

## Why it exists

Rig decided its look on 2026-12-07: **top-down 2D, pre-rendered-era, painted places and simple actors** (Rig D91, D92).
It also decided the assets cannot be bought and cannot be hand-drawn, and that a one-shot image generation prompt
produces a plausible picture that is wrong on inspection. So the assets have to be *made*, slowly, by a model with
tools and a medium — the approach stillwet documented in
[Rig's note on stillwet](https://github.com/AutumnsGrove/rig/blob/main/inspiration/stillwet.md).

The difference from stillwet is the goal, and it is Autumn's own framing:

> we are not trying to see "how good of art can it make" we are tryign to get it to help us generate assets for our
> game. kind of a different goal.

So: art is not the output, an *asset* is — something the right size, in the right palette, that reads at a glance, that
sits beside the other assets, and that can be used in the game without being fixed by hand.

## Status

**Milestones 0 and 1 are built.** The loop, the log, replay, one small undo and the gate run with a scripted painter
and no model, and the sprite room has its tools: painting, `look`, `probe`, `check`, `note`, `read`, `stamp` and
`publish`.

**Seventeen assets are published in [`assets/`](assets/)**: a crate and a cart from the milestone's hand-written
[scripts](scripts), ten more — Amanda (three passes), Seth (two), a hatch, drum, scrap heap, field pump and a
shed — painted as pixel-grid SVGs by Claude models driven through the harness skills and published through scripted
sittings (K45–K46). Milestone 2's model-free half is built (K47): the painter now gets the real prompt — persona text
from `personas/<name>.md` (hashed into the log and manifest), brief, palette, gate rules, tool schemas, the last few
steps — and every tool returns its observation to the painter, not only to the log. The provider half of milestone 2 is built (K48): `cinnabar paint` calls OpenCode Go's OpenAI-compatible endpoint with
DeepSeek V4.1 Flash, attaches `look` pictures, sends the tool schemas, and records per-step tokens, `cost`,
`list_cost`, `allowance` and a rate-card `estimated_usd` in the log. Three live sittings published (`amanda-04`, `seth-03`, `painting-01`) and one provider is proven; her direction is that
DeepSeek stays optional and Claude Code headless on the laptop is the default authoring route, with a shared viewer on
the potato (K50). **`cinnabar author --with claude-code` is built (K51):** it drives `claude -p` over the skills for a
blockout and bounded revision passes, prints the final SVG into a scripted sitting, and runs Cinnabar's real log, gate and
publish — recording the resolved Claude model, session id, revision rounds and list-price cost in the manifest and log.
The default model is Sonnet for actors and Haiku for props. `painting-02` was authored this way (by hand, before the
command existed), and `stool-01` is the first asset authored end-to-end by the command — it passes C1/C2/C3/C9 and
fails C5, which its manifest records (K52). **The viewer v1 is built (K53):** `cinnabar serve` is a read-only, server-rendered HTTP surface — the asset gallery, an asset page with its checks and provenance, the sittings index and readable log tails, plus `/healthz` — bound to loopback `127.0.0.1:8898` (K28) with a `Host` check and an `--allow-host` flag for the tailnet name. It is **not deployed to the potato yet**; next is getting it there,
in [`docs/PLAN.md`](docs/PLAN.md). The deploy shape is built (K55): `Dockerfile` (two stages, distroless,
`/healthz` answering `{"status":"ok","version":"r<count>.<sha>"}`), `docker-compose.yml`, a
`docker-publish` workflow that compiles amd64 and arm64 on native runners, scans and then moves `:latest`,
and `cinnabar doctor` (file checks, and `--probe` for the image's own `HEALTHCHECK`). Animation is not solved;
the first experiment is [`experiments/seth-walk/`](experiments/seth-walk/) and the notes are [`docs/ANIMATION.md`](docs/ANIMATION.md)
(O3).

```
cargo build
# a scratch library, because crate-01 is already published in assets/ and a name is taken for good
cinnabar run --script scripts/crate-01.json --palette palettes/dusk-salvage.json \
  --log data/crate.jsonl --assets /tmp/cinnabar-assets   # --personas personas is the default
cinnabar author --sitting sittings/<name>/sitting.json --asset <new-id> \
  --palette palettes/dusk-salvage.json --log data/<sitting>.jsonl   # needs `claude` logged in (K51)
cinnabar serve --bind 127.0.0.1:8898 --assets assets --logs data   # the read-only viewer (K53)
cinnabar doctor      # the install check; `cinnabar doctor --probe` asks a running viewer's /healthz (K55)
cinnabar replay --log data/crate.jsonl --palette palettes/dusk-salvage.json
cinnabar gate --canvas canvas.json --palette palettes/dusk-salvage.json
cargo test
```

`run` writes pictures to `out/` and publishes to `assets/` by default (`--out`, `--assets`); both `out/` and `data/` are
git-ignored. Exit codes: 0 passed, 1 the gate failed, 2 the harness could not do its job.

The homelab half is settled and written down before any code, which is the only time it is cheap: [`PLAN.md`](docs/PLAN.md)
§ Intake is filled (Rust, a digest-pinned container behind the existing host watcher, port 8898 reserved, backups to its
own bucket), [`STACK.md`](STACK.md) is the crate list, and [`docs/DEPLOY.md`](docs/DEPLOY.md) describes the shape it has to
fit.

## Driving it from an agent harness

An LLM harness (pi, Claude Code, anything that can run shell commands and look at images) can drive
the studio with the skills in [`.agents/skills/`](.agents/skills/) — `.claude/skills` links to the same
folder so Claude Code finds them too:

- **`cinnabar-sprite`** paints one asset through a **pixel-grid SVG** (integer `<rect>`s in palette hexes),
  previews it at 1:1, and emits a scripted sitting so the log, replay, gate and `publish` are the real
  ones.
- **`claude-painter`** hands the drawing to Claude Code's Opus with `claude -p`, capturing the session
  id so a revision is `--resume` and a variant is `--fork-session`.

The SVG printer both skills use is [`tools/sprite_from_svg.py`](tools/sprite_from_svg.py) (standard
library only): `validate`, `preview` (zoom and true-size frame PNGs) and `script` (an Cinnabar sitting).
`cinnabar-sprite` also carries [`references/pixel-craft.md`](.agents/skills/cinnabar-sprite/references/pixel-craft.md),
the craft rules (one top-left light, flat cel shading, selective outlines, hue-shifted ramps, clusters
not speckle, a written critique checklist) distilled from the public pixel-art Agent Skills.
It refuses fractional coordinates, other elements and off-palette colours rather than snapping or
cleaning. The sitting it emits is a scripted one; run by hand its manifest records `"model": "scripted"`
(K45). **`cinnabar author`** runs the same route itself — `claude -p` for the drawing passes, the printer for the
preview and the script, then Cinnabar's real sitting — and records the resolved model, session id, revision rounds
and list-price cost in the manifest and log (K51). It needs `claude` logged in to her subscription and runs on the
MacBook, never the potato (K50).

## The documents

| File | What it is |
|---|---|
| [`AGENTS.md`](AGENTS.md) | Read this first. The rules, the boundaries, and where to start |
| [`.agents/skills/`](.agents/skills/) | Harness-facing skills: `cinnabar-sprite` and `claude-painter` |
| [`tools/sprite_from_svg.py`](tools/sprite_from_svg.py) | Pixel-grid SVG → pixels, preview PNGs, or a scripted sitting |
| [`RULES.md`](RULES.md) | The standing rules, inherited from Rig |
| [`docs/SPEC.md`](docs/SPEC.md) | The harness: the loop, the log, undo, the steering queue, the gate |
| [`docs/ROOMS.md`](docs/ROOMS.md) | The two rooms, their tools, and the placement bridge |
| [`docs/BRIEF.md`](docs/BRIEF.md) | What Autumn hands over before a sitting |
| [`docs/DECISIONS.md`](docs/DECISIONS.md) | What has been settled, and by whom |
| [`docs/ANIMATION.md`](docs/ANIMATION.md) | Not solved: the first walk-cycle attempt and what is still open |
| [`experiments/seth-walk/`](experiments/seth-walk/) | Seth's first down-facing walk frames (experiment, not a published asset) |
| [`docs/PLAN.md`](docs/PLAN.md) | The order to build it in, and the filled homelab intake sheet |
| [`docs/DEPLOY.md`](docs/DEPLOY.md) | Running it on the homelab |
| [`STACK.md`](STACK.md) | Every crate, why it is there, and the ones deliberately not chosen |
| [`docs/RUST-NOTES.md`](docs/RUST-NOTES.md) | The teaching notes: Rust from a Python/TS/Go starting point, crate by crate |
| [`SECURITY.md`](SECURITY.md) | How to report a problem privately, and what counts |
| [`personas/`](personas/) | The two artist prefixes |
