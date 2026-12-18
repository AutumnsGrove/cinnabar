# Seth down-facing walk — first animation experiment

**Status: an experiment, not an asset.** Nothing here is published through Cinnabar, has a manifest, or
is loaded by Rig. Animation is still open (O3); see [`docs/ANIMATION.md`](../../docs/ANIMATION.md).

Five 32×40 pixel-grid SVGs, painted by Haiku 5.5 reading the pixel-craft rules
(`.agents/skills/cinnabar-sprite/references/pixel-craft.md`):

| file | frame | what moves | px changed vs idle |
|---|---|---|---:|
| `idle.svg` | idle | identical to the published `seth-02` still (the anchor) | 0 |
| `walk-1.svg` | contact left | left leg/foot planted 1 px left; right leg/foot lifted 1 px | 88 |
| `walk-2.svg` | passing | feet on the ground line; upper body up 1 px (bob); arms out 1 px | 326 |
| `walk-3.svg` | contact right | right leg/foot planted 1 px right; left leg/foot lifted 1 px | 77 |
| `walk-4.svg` | passing | bob; only the left arm steps out 1 px | 287 |

`sheet.png` is the contact sheet (idle + 4 walk frames at 6× on ground).

Each frame passed Cinnabar's still gate in a scratch run (C1, C2 = 4, C3 .026–.050, C4 vs `amanda-03`
.739–.745, C5 .1255, C9) and was replayed from its script. That does not judge motion.

## Autumn's verdict

> it looks kinda janky, bvut for our first go at it? its not terrible!@

## What is not solved

- Cinnabar has no animation asset model: no sheet, frame table, directions, fps, or per-frame gate.
- Rig has no sprite/animation loader — S4 still offsets a greybox `head` to fake facing.
- Only the **down** direction exists. Left/right/up are undrawn; left has not been tried as a flip.
- Cadence, weight, frame count, and the small 1 px hip gap the bob exposes are untuned.
- The decision of whether animation gets its own Cinnabar milestone and what its file format is has
  not been made.

## Look at it

```sh
python3 tools/sprite_from_svg.py preview experiments/seth-walk/walk-1.svg --size 32x40 --out /tmp/seth-walk
```

Or open `sheet.png`.
