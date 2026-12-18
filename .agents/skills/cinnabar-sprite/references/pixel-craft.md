# Pixel craft

The rules a painter works to before the gate sees anything. Cinnabar's gate checks arithmetic
(palette, size, shrink loss, contrast); these rules are about the drawing itself. They are
distilled from the public pixel-art Agent Skills and Mopan's write-up listed at the bottom.

Read this before drawing, and paste the checklist into every self-critique.

## The brief, in numbers

Before drawing, settle these in words (they become the prompt):

- **Canvas / grid**: the asset size, one SVG unit = one pixel, straight top-down.
- **Sizes**: how big the thing is inside its canvas — e.g. for a 16×24 person, head ≈ 7×7, shoulders
  ≈ 12 px wide, body ≈ 10 px wide, legs ≈ 5 px each. Not "a person".
- **Palette**: the named colours you will use, 4–6 per material, darkest to lightest from the
  palette's own ramps. Rig's ramps are already hue-shifted; stay in a ramp rather than
  straight-darkening one colour.
- **Light**: one source, **top-left** unless the brief says otherwise. Top/left faces lightest,
  bottom/right darkest. Same direction on every asset.
- **Outline rule**: selective outline (selout) — 1 px, taking colours from the sprite's **own**
  ramp: lighter on the lit (top/left) edge, darker on the shade (bottom/right) edge. Never trace a
  uniform black ring; a rim is a lit edge, not a stroke.
- **Avoid**: pillow shading, banding, gradients, blur, dithering on tiny sprites, lone noise pixels,
  mixed pixel densities.

## Shading

- **Flat cel shading by default**: base + one shadow band + one highlight band, hard edges. Do not
  airbrush inside a 16–64 px sprite; no gradients, no soft falloff, no anti-aliasing.
- **No pillow shading**: do not darken every edge equally (a balloon). The shadow sits on the side
  away from the light; the lit edge stays light.
- **No banding**: bands must not be parallel 1 px staircases hugging the outline. Vary width; make
  shadow blocks follow the form.
- **One light**: every part agrees — a shoulder catching light on the top-left casts its shadow
  band on the bottom-right of the same form.
- **Small-sprite implied detail**: at 16–24 px, cut any feature needing more than ~3 colours.
  Suggest with structure: a 2 px dark pair is a belt, one light px under the eye is a cheek,
  2 px vertical is a mouth. If it doesn't read at 8× and at 1:1, simplify it.
- **No dithering below ~24 px**. Dither belongs on large surfaces (sky, big metal), and only in a
  thin strip where two bands meet — never on faces or tiny sprites.
- **Clusters, not speckle**: marks and clusters are 2 px or more; no isolated stray pixels unless
  they are a deliberate glint. Interior shapes are clusters of 3+ px, not noise.
- **Keep value separation**: mentally check the sprite in grayscale against its ground; the body
  must stand clear of the background by lightness alone.

## Shape and anatomy

- **Silhouette first.** Build the dark/mid mass of the whole form, then stack lighter shapes
  shifted toward the light, clipped inside the silhouette. Add highlights and detail last.
- **Curves step smoothly**: a pixel curve steps 1, 2, 3 — monotonic runs, no 1-3-1 jumps, no doubled
  corners. A 1 px diagonal steps corner to corner; no extra pixel in the elbow.
- **Paired anatomy is accounted for**: both eyes (if any), arms, hands, legs, feet are readable, or
  a hidden part is deliberately hidden by the pose. Empty gaps belong to the design (e.g. separate
  arms from the torso by a 1 px transparent gap) — no accidental missing limbs.
- **It is the thing, not a stand-in**: the brief asks for a specific person/object; the silhouette
  must say that at a glance at 1:1, not a generic person or generic box.
- **Small feature placement**: paired features (eyes, buttons, bungs) on the same row read as a
  face. Offset or omit them if the subject has no face.

## Critique checklist (write the answers, honestly, every pass)

Read the 8× zoom and the true-size frame (1:1). Then answer each line:

- [ ] Does the silhouette read as the subject at a glance at 1:1?
- [ ] Is the subject still identifiable at arm's length (the true-size frame)?
- [ ] Do value/lightness separate it from the ground, even in grayscale?
- [ ] Are interior shapes clusters (3+ px), not noise — no stray lone pixels?
- [ ] Is paired anatomy accounted for: both arms/hands/legs/feet (and eyes if any) readable?
- [ ] ONE light source, top-left, consistent on every part?
- [ ] No pillow shading, no banding, no gradients, no dithering?
- [ ] Hue/ramp: shade toward cool/dark, light toward warm/light, from the palette's ramps (4–6 per
      material), not straight-darkened?
- [ ] Outlines: one style, 1 px, selective, from the sprite's own ramp; lit edge lighter?
- [ ] Curves step smoothly (no jagged 1-3-1 jumps or doubled corners)?
- [ ] Does it sit with the published assets (same palette family, same lighting, same scale)?
- [ ] Verdict: **SHIP** or **FIX** (list the exact fixes for the next revision).

## Process

1. **Blockout, then look.** The first render is a blockout, not the deliverable. Render it, look
   at it, critique it — minimum two passes before showing anything to Autumn.
2. **One thing at a time.** Change the silhouette before shading; shading before detail. Fix the
   first line of the checklist that fails.
3. **Look at 1:1.** The zoom is for placing pixels; the true-size frame on ground is the verdict.
4. **Fresh eyes.** If stuck, reread the brief and the checklist, or hand the renders to a fresh
   reviewer with no history, and fix what it finds.
5. **Report the verdict, not just the gate.** The gate checks arithmetic; her eyes decide the art.

## Sources

Read 2026-12-16; rules only, no code copied:

- Mopan, *How to Make Real Pixel Art Games with AI* (Dec 2026) — https://mopan.ai/blog/how-to-make-real-pixel-art-games-with-ai
- `pixelcore` (MIT) — https://github.com/xikhar/pixelcore
- `codixel` (MIT) — https://github.com/mankidev/codixel
- `pixel-art-studio` (MIT) — https://github.com/Gamezxz/pixel-art-studio
