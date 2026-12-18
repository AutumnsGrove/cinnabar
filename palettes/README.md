# Palettes

**Approved in review on 2026-12-07 — "this looks excellent!" — and `final` since 2026-12-08, version 3** (K33). The first
crate painted against this sheet (`assets/crate-01`) passed every check that applies to a prop, which is what K33 said
would flip the status. Not one colour changed: version 2 to 3 and `PROPOSAL` to `final` are the only edits. Rig owns the
canonical palette (`rig/palettes/dusk-salvage.json`) and this is a vendored copy, so Rig's copy needs the same two
lines; Cinnabar does not edit Rig.

Cinnabar may run a sitting against a palette whose `status` is not `"final"`. The manifest records the palette name,
version and hash, so an asset painted against a proposal is identifiable as one: `assets/crate-01` and `assets/cart-01`
say version 2, which was the proposal. That is the only place painting against a stand-in is acceptable, and it is
acceptable only because it is recorded.

## The shape

Eleven ramps of six steps, dark to light, 58 distinct colours because eight anchors are shared between ramps:

| Ramp | For |
|---|---|
| `stone` | concrete, rock, the hull: structure, cool |
| `metal` | panel, pipe, the suit: cooler and higher contrast than stone |
| `plaster` | painted walls, paper, anything that must read as light |
| `wood` | planks, crates, a cart |
| `rust` | corroded metal, brick: warmer and redder than wood |
| `clay` | earth pigment, canvas, dry ground: the yellow-orange between wood and light |
| `ground` | dirt, road, mud — what an asset is measured against (C5) |
| `foliage` | moss, weeds, growth |
| `verdigris` | oxidised copper, wet stone, the teal side of green |
| `skin` | the human body; the suit uses `metal` and `rust` |
| `light` | lamplight and fire, the thing dusk exists to lift |

**Ramps are the structure, not a bag of colours.** Sixteen colours could not carry stone *and* plaster *and* rust at
once — Rig's S3 experiment found that from the other side, where one set shared by every material could not hold
photographic structure. The answer is not "fewer materials", it is "each material gets its own rungs, and the anchors
are shared so the families cannot drift apart". It also does something a flat set cannot: a crate painted in stone
colours becomes a check rather than a matter of taste (see O10 in [`DECISIONS.md`](../docs/DECISIONS.md)).

## The file

```jsonc
{
  "name": "dusk-salvage",
  "version": 2,
  "status": "final",                // PROPOSAL until a crate proves it (K33), then final
  "colours": [ { "name": "deep", "hex": "#151A24" } ],
  "ramps":   { "stone": ["deep", "shadow", "cool", "steel", "steel-lit", "pale"] },
  "roles":   { "structure": ["stone", "metal", "plaster"], "light": ["light"] }
}
```

Three rules hold the file together:

1. **Hex only.** CIE L\* is computed from the hex by whatever reads it, never stored. One number per colour, or two
   sources of truth that will disagree.
2. **A colour shared by two ramps appears once** in `colours`, and both ramps name it. `shadow` is in `stone`, `plaster`
   and `ground`; it is one colour, and it is named once.
3. **Ordered by luminance within a ramp**, so C5 is arithmetic rather than judgement.

## Looking at it

```bash
python3 palettes/render.py palettes/dusk-salvage.json
```

Writes `palettes/dusk-salvage.png`: every ramp as swatches with names and hexes, then each ramp as a gradient twice —
snapped to its six rungs, and dithered between them with a 4×4 Bayer matrix. The dithered strip is the honest test of a
ramp: if six steps plus dither cannot hold a surface, the ramp is too short and you can see it before painting.

The renderer is standard-library Python on purpose. It is data tooling, not the studio, and it must run on the laptop
with nothing installed.

## Using it elsewhere

The point of vendoring is that Cinnabar is not only for Rig. The file is plain JSON, and the exporters to write when
something needs them are a hex list, JASC `.pal`, GIMP `.gpl` and a raw index table. Nothing in the format assumes
Rig's engine, and nothing here should.

**A change goes Rig → Cinnabar, never the other way.** Edit the canonical file, copy it here, bump the version, and the
manifest hash records which copy painted the asset.
