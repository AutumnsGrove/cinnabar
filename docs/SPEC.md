# Spec

The harness. This is the thing being built; everything else in the repo describes or constrains it.

Read [`ROOMS.md`](ROOMS.md) for the tool surfaces, [`BRIEF.md`](BRIEF.md) for the inputs, and [`PLAN.md`](PLAN.md) for
the order.

## The shape

```
        brief/                    persona/                 palette
   (her sketch, the list,    (the artist prefix)      (the named ramp)
    a few lines of world)
            │                        │                      │
            └────────────┬───────────┴──────────┬───────────┘
                         ▼                      ▼
                    ┌─────────────────────────────────┐
   steering queue ─▶│            THE LOOP             │
   (her notes)      │  prompt → model → tool calls →  │
                    │  mutate canvas → log → gate     │
                    └──────────────┬──────────────────┘
                                   │
                    ┌──────────────┴───────────────┐
                    ▼                              ▼
              canvas + log                    the gate
        (the picture, the evidence)      (numbers, not opinions)
                    │
                    ▼
              an asset, forked from an iteration if it needs it
```

## The nouns

| Noun | What it is |
|---|---|
| **Sitting** | One run of the loop producing one asset. Has an id, a brief, a persona, a config and a log |
| **Canvas** | The thing being painted. Fixed dimensions, fixed palette, integer colours only |
| **Palette** | A named ramp. The only colours that may exist on a canvas |
| **Brief** | The immutable inputs: her layout sketch, the asset list, a few lines about the world, reference images |
| **Persona** | The system-prompt prefix for a room. Two of them, one per room |
| **Step** | One model turn. Produces zero or more tool calls |
| **Op** | A mutation. One tool call that changed the canvas |
| **Read** | A tool call that changed nothing — `look`, `probe`, `read`, `check`, `search` |
| **Log** | The append-only record of every event in a sitting. **The artefact** |
| **Journal** | Notes the painter writes to itself, for later steps or later sittings |
| **Queue** | Autumn's steering notes, waiting to be consumed by the next prompt |
| **Gate** | The checks. Arithmetic. Runs on demand and at the end |
| **Fork** | A new sitting that begins from an earlier point in another sitting's log |

## Formats and density

Two different things get called "scale", and only one of them is free.

- **Canvas size** — how much world fits in the frame. Unlimited. A bigger canvas is just a bigger room, and nothing
  breaks.
- **Pixel density** — how many pixels make a metre. **One number for the whole game.** If a small-format asset and a
  medium-format asset are drawn at different densities, they can never sit beside each other: a crate is knee-high in
  one room and waist-high in the next, and no amount of paint fixes it.

So: **many canvas formats, one density.** The studio never rescales an asset to fit a format — it picks the format and
paints at the project's pixel size.

| Format | Size | For |
|---|---|---|
| `micro` | 8×8 | a bolt, a tile mark, an icon |
| `prop` | 16×16 · 24×16 · 32×32 | crates, carts, tools, small machines |
| `actor` | 16×24 · 32×40 | Amanda, Seth, NPCs |
| `structure` | 64×64 · 128×96 · 192×144 | a shopfront, a shed, a wreck |
| `room` | free, multiples of the grid | a street, a yard, an interior |
| `map` | free, larger, layered | the valley |

Everything snaps to the density grid. **A map is not higher resolution than a sprite** — it is the same pixel size over
far more pixels, dense with deliberate things. This is the precise reason a generated image brought down to the game's
resolution reads as a crushed photograph: its detail was authored at the wrong pixel size and then destroyed.

Both reference games work this way. Stardew Valley has exactly one 16-pixel grid and maps of wildly different sizes;
Celeste has one 320×180 screen. Neither ever rescales an object to fit a room.

**The project canvas is 320×180 pixels** (K26, decided 2026-12-07). Everything above is sized against it.

What that means concretely:

- It scales to **1920×1080 exactly at 6×**, which is the reason the number was chosen. Integer scaling only, all the way
  up the monitor ladder.
- The camera shows 320×180 at a time. A room larger than that scrolls; a room that size is one screen, which is what
  Celeste does and what makes a screen a checkpoint.
- A `prop` cart at 24×16 is **7.5% of the screen width**. An `actor` at 16×24 is **5% wide and 13% tall**. A `structure`
  at 128×96 is **40% wide and 53% tall** — a building that fills the frame, which is right.
- **The grid cell is still open.** 8 gives 40 cells across, 16 gives 20, and neither divides 180 evenly, which is
  normal. The format sizes above are all multiples of 8, so an 8-pixel cell is the consistent answer — but it is settled
  by the first real sprite, not by this paragraph.

## The loop

Precise, in the order the steps matter:

```
start(sitting):
  log(sitting.start, brief_hash, persona_id, config)
  state <- blank canvas at the asset's declared size

  while not done and step < max_steps:
      notes <- queue.drain(cap)
      for each note: log(steer, note.id, note.text)
      if notes: log marks each note consumed_at this step

      messages <- [
          system: persona
          system: brief digest (world lines, asset list, this asset's spec)
          system: palette
          system: gate rules and current failures
          history: last N steps, as tool calls and observation summaries
          user:   drained notes, if any, then the current observation
      ]

      reply <- model(messages)
      calls <- reply.tool_calls

      if calls is empty:            # a model that says nothing useful
          log(empty_step, reply.text)
          continue

      for each call in calls:
          outcome <- tool(call)
          if outcome mutates: log(op, call.name, call.args, outcome.digest)
          else:               log(read, call.name, call.args, outcome.digest)
          if call is `done`: done <- true; break

      if step % check_every == 0:
          results <- gate(canvas)
          log(check, results)

  results <- gate(canvas)
  log(sitting.end, results, canvas_hash)
  write manifest (model, date, persona, brief, sitting id, provenance)
```

Notes on each part, because they are each a place this goes wrong:

**`cap` on the queue.** A burst of notes must not arrive as one wall that drowns the brief. Three per step is a
sensible default.

**`max_steps`.** A sitting that loops forever is a runaway bill. Bound it, and log the bound.

**Empty steps are logged.** A model that produces prose instead of a tool call is evidence about the prompt, not
noise.

**The gate runs during the sitting, not only at the end.** The model needs to see its failures while it can still fix
them. A check that only runs at the end is a post-mortem.

**`done` is a tool call.** It is how the painter says the asset is finished, and it is logged like anything else. The
gate still runs after it, and a sitting that ends with failing checks is a sitting that failed.

## The log

Append-only JSON Lines. One event per line. Written before the effect is acknowledged, never rewritten.

```jsonc
{"seq": 0,  "t": 1796688000, "type": "sitting.start", "sitting": "...", "brief": "<sha>", "persona": "sprite-painter", "config": {...}}
{"seq": 1,  "t": 1796688000, "type": "op",   "tool": "px", "args": {"x":3,"y":4,"c":"iron_mid"}, "digest": "..."}
{"seq": 2,  "t": 1796688000, "type": "read", "tool": "look", "args": {"zoom":1}, "digest": "..."}
{"seq": 3,  "t": 1796688000, "type": "steer","note": 7, "text": "the handle wants to be on the other side"}
{"seq": 4,  "t": 1796688000, "type": "undo", "target": 1}
{"seq": 5,  "t": 1796688000, "type": "refused", "tool": "undo", "reason": "undo_disabled"}
{"seq": 6,  "t": 1796688000, "type": "check","failures": ["C1","C4"], "results": {...}}
{"seq": 7,  "t": 1796688000, "type": "note", "text": "the cart reads better with one wheel visible"}
{"seq": 8,  "t": 1796688000, "type": "fork", "from_sitting": "...", "from_seq": 3}
{"seq": 13, "t": 1796688000, "type": "op",   "tool": "stamp", "args": {"src": "crate-01", ...}, "digest": "...", "source": "<sha of crate-01>"}
{"seq": 14, "t": 1796688000, "type": "read", "tool": "look", "args": null, "digest": "...", "images": ["look-14-zoom.png", "look-14-frame.png"]}
{"seq": 15, "t": 1796688000, "type": "publish", "asset": "cart-01", "kind": "prop", "canvas_hash": "...", "failures": []}
{"seq": 9,  "t": 1796688000, "type": "step",  "step": 4, "prompt_hash": "...", "notes": [7]}
{"seq": 10, "t": 1796688000, "type": "empty_step", "step": 4, "text": "thinking about the lid"}
{"seq": 11, "t": 1796688000, "type": "done", "step": 5}
{"seq": 12, "t": 1796688000, "type": "sitting.end", "canvas_hash": "...", "passed": false, "reason": "done", "steps": 5, "failures": ["C1"]}
```

`t` is integer unix seconds (K34). A `stamp` op carries `source`, the hash of the published asset it copied from, and
replay re-reads that asset and refuses a mismatch (K42). A `look` lists the pictures it wrote, named for its own `seq`.
A `usage` event records one model response's token counts and cost (K48), and `sitting.end` carries the sitting's `cost` totals when the painter reported any. A `publish` records which checks the asset failed when it was written (K39). `sitting.start` carries `persona_hash`, the SHA-256 of the persona file's text, and the manifest repeats it (K47). A `step` event opens every step and records what the painter was shown by hash
(`prompt_hash`) and which notes it was given. `sitting.end.reason` is `done`, `max_steps` or `painter_exhausted`. Each
`op` carries `digest`, the canvas hash right after it, and replay checks it (K36).

### Replay

```
state <- blank canvas
undone <- set of op seqs referenced by any `undo` event
for each event in seq order:
    if type == op and seq not in undone: apply(state, event)
```

That is exact, and it is the reason undo is specified as *single-step and most-recent-only*: a general history scrub
would make `apply` order-dependent in ways that are hard to prove. Because an undo only ever targets the most recent
unapplied op, "skip the undone op" is sufficient and total.

Optional `snapshot` events may cache a canvas hash and pixel data so a long replay can start mid-way. A full replay
without snapshots must still match. If a snapshot disagrees with a full replay, the snapshot is wrong.

### What replay does not reproduce

**The model.** The canvas, the ops, the decisions, the queue and the gate results are reproducible. The model's next
token is not, and pretending otherwise would be a lie in the log. So the log stores `prompt_hash`, the drained note
ids, and the exact tool calls and arguments — enough to reconstruct what the painter was shown and what it did, not
enough to regenerate its thoughts.

### Forking

A fork is a new sitting that begins with the ops of another sitting up to a chosen seq, then diverges. It is how "that
was good until step forty, go again from there" works, and it is why every iteration is kept.

## Undo

Settled by Autumn, 2026-12-07 (Rig D105). Her words: **"just one small undo. nothing major, not multiple stages at
once, just once and one at a time"**, behind a toggle — **"choices are important"**.

The rules:

1. `undo` reverts the **most recent un-undone op**.
2. **After an undo, the painter must take a new step before it may undo again.** A second consecutive `undo` is
   `refused` with `reason: "undo_needs_new_op"`.
3. With the toggle **off**, `undo` is still a tool and it still answers: `refused`, `reason: "undo_disabled"`. It is
   never absent. stillwet's painters were *told* there was no undo, and a tool that silently is not there is a
   different prompt from a tool that says no.
4. Every undo is a logged event targeting an op seq. Replay skips the target. The abandoned work stays visible in the
   log, marked undone.

Rule 2 is the nuance. Without it, a painter that dislikes its step calls `undo` repeatedly and has a multi-stage scrub
through the back door — which is exactly what was excluded.

## The steering queue

Settled by Autumn, 2026-12-07 (Rig D106): **"its a queue that gets auto added to the next prompt input. this whole thing
will be a harness of sorts, a loop, so it needs to have a way to have the next message get added."**

- She appends a note at any time, from the web surface or a file.
- Notes are **drained**, not peeked. A note is consumed by exactly one step and marked `consumed_at`.
- Consumption is **logged**, so she can see the moment her note landed rather than inferring it.
- Order is **FIFO**, capped per step.
- A note may be **rejected as too late** — if the sitting has ended — and it is then held for the next sitting rather
  than lost.

This is deliberately not a pause-and-ask. She is loosely in the loop, not in the critical path: *"i do want to loosely
be in teh loop, but not the point where it slows down the art proces."*

## The gate

Arithmetic, per `RULES.md` rule 6. Each check has an id, returns numbers, and passes or fails.

### Every asset

| id | Check | Measure |
|---|---|---|
| C1 | **Palette conformance** | Count of pixels not in the ramp. Must be 0 |
| C2 | **Dimensions and scale** | Exact declared size from its format; the integer scale factor available to the game must be ≥ 1 |
| C3 | **Thumbnail readability** | Downscale 4×, recompute silhouette hash, compare to the 1:1 hash. Reported as a distance |
| C4 | **Two-body distinctness** | Amanda and Seth silhouettes, downscaled to game size, must be separable. This is Rig D62, and it is the thesis test |
| C5 | **Contrast against ground** | Minimum luminance delta between the asset's dominant colours and the ground colours it is declared to sit on |
| C9 | **Provenance** | A manifest exists with model, date, persona, brief and sitting id |
| C11 | **Density conformance** | Composited into a lineup beside two known-good assets, the asset's feature scale (median edge-to-edge distance) must fall within tolerance of theirs. Catches the slow drift that makes a library stop looking like one place |

### Maps only

| id | Check | Measure |
|---|---|---|
| C6 | **Mask agreement** | Every door painted in the canvas has walkable cells in the mask behind it. Every wall in the mask is painted as an obstacle. Reported as a count of disagreements. Until `layout.png` ingestion, doors are declared rectangles over a text mask (K37), and only the door half is built |
| C7 | **Reachability** | Every walkable cell is reachable from the declared entry points. Flood fill |
| C8 | **Coverage** | Fraction of the canvas that is non-background, against a floor, so a map cannot pass by being empty |
| C10 | **Orphan detail** | Heuristic: regions that *look* like doors or stairs but are not in the layout. **Reported, not failed** — it exists to make the plausible-but-wrong failure visible to Autumn, not to be trusted |

C6, C7 and C10 exist because of the single biggest risk in the map room: a generated map is plausible and wrong, with
doors that lead nowhere. They are why her layout sketch is a required input rather than a suggestion.

### As built, milestone 1

The checks above are the spec; these are what the code measures, because a spec line like "downscale 4×, compare the
silhouette" has to become a number before it can pass or fail. Each is a proposal until it has met more assets than a
crate and a cart ([`DECISIONS.md`](DECISIONS.md) K40, O13, O14).

| id | As built | Limit |
|---|---|---|
| C1 | pixels that are neither empty nor a palette colour | 0 |
| C2 | the size is one the format allows, and fits the 320×180 screen at least once (rooms and maps scroll). The number is the scale factor | allowed size |
| C3 | the share of the shape's own pixels that vanish when it is shrunk 4×, best of the 16 positions the block grid can fall in | ≤ 0.20 |
| C4 | Jaccard distance between two actors' 4×-shrunk silhouettes, standing on a common floor. Only for an actor with a declared counterpart | ≥ 0.25 |
| C5 | the colours covering half the painted pixels, each measured by luminance distance from the ground's *range*; the smallest gap over 255 | ≥ 0.06 |
| C6 | doors with nothing walkable under them, from a declared layout (K37). The wall half is not built | 0 |
| C9 | model, date, persona, brief and sitting present in the manifest | all five |

Every failing check says why, in a sentence, next to its number, so a painter can fix the failure rather than the number.

### How the gate is allowed to change

A failing check is fixed one of two ways: the asset is changed, or the check is changed **deliberately and with the
change recorded in `DECISIONS.md`**. It is never quietly loosened. Rig's texture work is the cautionary tale: three
"passing" gates that were measuring the wrong thing, and a perfect seam score on a mirrored tile that looked like a
hippie carpet.

## What lives where

| Path | Contents | Committed? |
|---|---|---|
| `docs/`, `personas/`, `briefs/` | the spec and her inputs | **yes** |
| `assets/` | finished, small, provenance-stamped assets | **yes** |
| `/data/` | sitting logs, SQLite, journals | **no** — backed up nightly, see [`DEPLOY.md`](DEPLOY.md) |
| `/out/` | rendered images and previews | **no** |
| `/sittings/` | scratch canvases during a run | **no** |
| `/models/`, `/big/` | checkpoints, source images, anything large | **no** — off-repo |

A finished asset's log is small enough to commit when Autumn wants it committed; the default is that logs live in
`/data` and are backed up.

## Non-goals

- **Animation.** Frames are a later problem and a different shape (consistency across frames is the hard part). The
  sprite room makes stills; nothing here assumes a sprite sheet.
- **Tiling.** Rig D93 settled that maps are one image, sliced in code. There is no tile generator, and the seam checks
  from Rig's texture work are not needed here except for genuinely repeating props.
- **The game.** No Godot, no import pipeline, no runtime. Assets leave this repo and arrive in Rig by hand.
- **Being clever about the model.** No prompt-caching scaffolding, no fine-tuning, no multi-model routing. One model per
  sitting, chosen by her.
