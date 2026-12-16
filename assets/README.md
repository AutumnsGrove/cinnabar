# Assets

Finished assets live here, one folder each, small enough to commit.

```
assets/
  cart-01/
    cart-01.png          # the asset
    manifest.json        # provenance, and the numbers the gate measured
    log.jsonl            # optional: the sitting's log, if small and worth keeping
```

Putting them here is how a sprite from the sprite room becomes available to the map room: `compose` and her drag both
look in this folder, and a missing manifest is a gate failure (C9).

## The manifest

Written by `publish`, checked by the gate, and never hand-edited. This is `assets/crate-01/manifest.json`, with the
checks list shortened; the real one has every check that applies. `scale` is the largest whole-number magnification at
which the asset still fits one 320×180 screen. `persona_hash` is the SHA-256 of the persona file's text
([`DECISIONS.md`](../docs/DECISIONS.md) K47); manifests published before milestone 2 do not have it, and the field is
accepted as absent when they are read.

```json
{
  "id": "crate-01",
  "kind": "prop",
  "w": 16,
  "h": 16,
  "palette": "dusk-salvage",
  "palette_version": 2,
  "palette_hash": "a0bcef208b46b3b703f9f881ec8211cc9836efcd0bb475490f35553af50b4eae",
  "ground": [
    "ground"
  ],
  "scale": 11,
  "sitting": "m1-crate-01",
  "persona": "sprite-painter",
  "persona_hash": "<sha256 of personas/sprite-painter.md at publishing time>",
  "brief": "m1-crate",
  "brief_hash": "3ba3dd8229a06916e6797d460797f5202cfd751d896fee9c01f50f212c158fb0",
  "model": "scripted",
  "date": "2026-12-08",
  "checks": [
    {
      "id": "C1",
      "name": "palette conformance",
      "passed": true,
      "measured": 0.0
    },
    {
      "id": "C3",
      "name": "thumbnail readability",
      "passed": true,
      "measured": 0.0
    }
  ]
}
```

An asset with a failing check may be committed — abandoned work is evidence, and `RULES.md` rule 6 says a gate that
passes is not proof. It may not be **used**, and the manifest is how anyone finds out why.
