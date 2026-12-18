# Animation — not solved

**Status, 2026-12-16: not solved. One attempt has been made.** O3 in
[`DECISIONS.md`](DECISIONS.md) stays open.

Animation is the first gap between the still assets Cinnabar can make and what Rig will need: Amanda,
Seth and the cart will move and change facing, and none of that exists yet in either repo.

## What was tried

A **4-frame down-facing walk for Seth**, anchored on the published `seth-02` still:

- [experiments/seth-walk/](../experiments/seth-walk/) holds `idle.svg` (the anchor, unchanged),
  `walk-1.svg` … `walk-4.svg` and a contact sheet. Read its README for the frame table.
- Painted by **Haiku 5.5** reading the pixel-craft rules
  (`.agents/skills/cinnabar-sprite/references/pixel-craft.md`), in four resumed calls after the first
  frame, each a separate edit of the anchor's rect list — no rotation, scaling or tweening.
- Cycle: contact left → passing → contact right → passing. Legs/feet alternate by 1 px (one foot
  lifted 1 px), body bobs 1 px on the passing frames, arms swing 1 px; everything else stays the
  anchor's.
- Each frame was run through a scratch scripted sitting and passed the still gate: C1, C2 = 4,
  C3 .026–.050, C4 vs `amanda-03` .739–.745, C5 .1255, C9. Replays were exact.
- Whole experiment cost about **$0.043** at Haiku list prices.

## Autumn's verdict

> it looks kinda janky, bvut for our first go at it? its not terrible!@

## Working assumptions (tried here, not yet decisions)

- **Facing is directions, not rotation.** Free rotation causes uneven pixels and moves the painted
  top-left light onto the wrong side; a top-down body also changes silhouette as it turns. The
  usual 2D answer is drawn facings: 4-way (down, up, right, left mirrored from right) is the likely
  start; 8-way doubles the drawing for little gain at 16–24 px.
- **Frames are edits of an approved still**, not redraws: same palette sub-ramp, light, outline,
  coordinates and foot/ground baseline. Walk = 4 frames per direction + 1 idle at this size,
  drawn one by one.
- **Props like the cart** follow the same idea (4 facings, optional 2-frame wheel), not rotation.

## What is still open

1. **Cinnabar has no animation asset type.** An asset is one PNG plus manifest; there is no sheet,
   frame table, direction list, fps, loop flag, or per-frame gate. The frame SVGs here are scratch
   and the experiment is not published or loadable.
2. **Rig has no sprite or animation loader.** S4 still fakes facing by offsetting a greybox `head`
   node (`walker.gd`); there is no `AnimatedSprite2D`/AtlasTexture wiring, facing→direction map, or
   left-flip rule yet.
3. **Only one direction exists.** Up, right and left (flip) are undrawn and untested. Left as a
   horizontal flip mirrors the light; whether that is acceptable at 32×40 is untried.
4. **Motion is untuned.** Cadence/weight feel janky to her; frame count (4 vs 6–8), fps, the 1 px
   body bob and the small 1 px hip gap the bob exposes are all unjudged.
5. **How animation is gated and packaged** is undecided: per-frame C1/C3/C5 plus consistency
   checks (foot baseline, bob limit, no outlier frame), a sheet PNG + frame JSON, and whether that
   changes a manifest, adds a `kind`, or becomes its own milestone (O3).
6. **Other actors' motion** — Amanda's walk, the cart's facings and wheels, Seth working at the
   hatch — has not been tried.

## Reproduce

```sh
python3 tools/sprite_from_svg.py script experiments/seth-walk/walk-1.svg --size 32x40 \
  --sitting s-seth-walk-f1 --kind actor --ground ground --counterpart amanda-03 \
  --brief-id seth-walk --brief "Seth's down-facing walk cycle, frame 1." \
  --out /tmp/seth-walk-1.json
./target/debug/cinnabar run --script /tmp/seth-walk-1.json --palette palettes/dusk-salvage.json \
  --log /tmp/seth-walk-1.jsonl --out /tmp/out --assets /tmp/assets
```
