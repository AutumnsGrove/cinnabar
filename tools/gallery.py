#!/usr/bin/env python3
"""Build a single-file HTML gallery of every asset in the library.

Reads assets/<id>/manifest.json and the PNG beside it, embeds the PNGs as data URLs so the page
opens anywhere without a server, and writes out/gallery.html (or --out). Facts come from the
manifests only: no caption or verdict is invented here.

    python3 tools/gallery.py --assets assets --palette palettes/dusk-salvage.json --out out/gallery.html
"""
import argparse
import base64
import html
import json
import pathlib
import sys

KIND_ORDER = ["actor", "prop", "structure", "micro", "map"]


def luminance(hex_colour):
    h = hex_colour.lstrip("#")
    r, g, b = (int(h[i : i + 2], 16) for i in (0, 2, 4))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ground_colour(palette, names):
    """The middle-luminance colour of the first named ramp (or the named colour), like render.rs."""
    colours = {c["name"]: c["hex"] for c in palette.get("colours", [])}
    for name in names or []:
        ramp = palette.get("ramps", {}).get(name)
        if ramp:
            steps = sorted((c for c in ramp if c in colours), key=lambda c: luminance(colours[c]))
            if steps:
                return colours[steps[len(steps) // 2]]
        if name in colours:
            return colours[name]
    return "#322A24"


def load_assets(assets_dir, palette):
    assets = []
    for manifest_path in sorted(pathlib.Path(assets_dir).glob("*/manifest.json")):
        manifest = json.loads(manifest_path.read_text())
        png_path = manifest_path.parent / f"{manifest['id']}.png"
        if not png_path.exists():
            print(f"warning: {manifest['id']} has a manifest but no PNG; skipped", file=sys.stderr)
            continue
        data = base64.b64encode(png_path.read_bytes()).decode("ascii")
        manifest["_data_url"] = f"data:image/png;base64,{data}"
        manifest["_ground_hex"] = ground_colour(palette, manifest.get("ground", []))
        assets.append(manifest)
    return assets


def esc(value):
    return html.escape(str(value), quote=True)


def render(assets, palette):
    palette_name = palette.get("name", "palette")
    palette_version = palette.get("version", "?")
    date = max((a.get("date", "") for a in assets), default="")
    count = len(assets)
    passed = sum(1 for a in assets if all(c.get("passed") for c in a.get("checks", [])))
    models = sorted({a.get("model", "?") for a in assets})

    def chip(c):
        state = "pass" if c.get("passed") else "fail"
        measured = c.get("measured", 0)
        measured_text = f"{measured:g}"
        detail = f' title="{esc(c.get("detail", ""))}"' if c.get("detail") else ""
        return (
            f'<span class="chip {state}"{detail}><b>{esc(c["id"])}</b> '
            f'{esc(c.get("name", ""))} · {esc(measured_text)}</span>'
        )

    def card(a):
        w, h = a["w"], a["h"]
        scale = max(1, min(8, 240 // max(w, h))) if max(w, h) else 1
        checks = "".join(chip(c) for c in a.get("checks", []))
        return f"""
      <article class="card">
        <div class="stage" style="background:{esc(a['_ground_hex'])}">
          <img class="big" src="{a['_data_url']}" width="{w * scale}" height="{h * scale}" alt="{esc(a['id'])} at {scale}×">
        </div>
        <div class="meta">
          <div class="titlerow">
            <h3>{esc(a['id'])}</h3>
            <span class="kind">{esc(a.get('kind', ''))} · {w}×{h}</span>
          </div>
          <div class="onetrue">
            <img class="tiny" src="{a['_data_url']}" width="{w}" height="{h}" alt="{esc(a['id'])} at 1:1">
            <span>1:1 on its ground</span>
          </div>
          <div class="chips">{checks}</div>
          <p class="prov">
            sitting {esc(a.get('sitting', '?'))} · model {esc(a.get('model', '?'))} · persona {esc(a.get('persona', '?'))}<br>
            brief {esc(a.get('brief', '?'))} ({esc(a.get('brief_hash', '')[:12])}…) · ground {esc(', '.join(a.get('ground', []) or ['—']))} · scale {esc(a.get('scale', '?'))}<br>
            palette {esc(a.get('palette', '?'))} v{esc(a.get('palette_version', '?'))} · {esc(a.get('date', '?'))}
          </p>
        </div>
      </article>"""

    lineup = "".join(
        f'<div class="litem"><div class="lart" style="height:{a["h"] * 4}px">'
        f'<img src="{a["_data_url"]}" width="{a["w"] * 4}" height="{a["h"] * 4}" alt="{esc(a["id"])}"></div>'
        f'<span>{esc(a["id"])}</span></div>'
        for a in sorted(assets, key=lambda a: (a.get("kind", ""), a.get("id", "")))
    )

    sections = []
    kinds = [k for k in KIND_ORDER if any(a.get("kind") == k for a in assets)]
    kinds += sorted({a.get("kind", "other") for a in assets} - set(kinds))
    for kind in kinds:
        group = sorted([a for a in assets if a.get("kind") == kind], key=lambda a: a["id"])
        if not group:
            continue
        title = {"actor": "Actors", "prop": "Props", "structure": "Structures", "micro": "Micro"}.get(
            kind, kind.capitalize()
        )
        sections.append(
            f'<section><h2>{esc(title)} <span class="count">{len(group)}</span></h2>'
            f'<div class="grid">{"".join(card(a) for a in group)}</div></section>'
        )

    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Cinnabar — assets</title>
<style>
  :root {{
    --night: #0B0E14; --deep: #151A24; --shadow: #232A38; --cool: #333D4E;
    --steel: #4A5568; --pale: #8C97A6; --bone: #C3CAD3; --warm: #E8E2D6;
    --amber: #D9A35E; --oxide: #7A4A3A; --rust: #9A5C42;
  }}
  * {{ box-sizing: border-box; }}
  html {{ background: var(--night); }}
  body {{ margin: 0; color: var(--warm); font-family: ui-sans-serif, system-ui, -apple-system, "Helvetica Neue", sans-serif; background: var(--night); }}
  .wrap {{ max-width: 1280px; margin: 0 auto; padding: 48px 28px 80px; }}
  header.top {{ display: flex; align-items: baseline; justify-content: space-between; gap: 24px; flex-wrap: wrap; border-bottom: 1px solid var(--cool); padding-bottom: 22px; margin-bottom: 34px; }}
  h1 {{ font-family: Georgia, "Times New Roman", serif; font-weight: 400; font-size: 42px; margin: 0; letter-spacing: -0.01em; }}
  .sub {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--pale); line-height: 1.7; text-align: right; }}
  .sub b {{ color: var(--amber); font-weight: 500; }}
  h2 {{ font-family: Georgia, "Times New Roman", serif; font-weight: 400; font-size: 25px; margin: 44px 0 16px; color: var(--warm); }}
  h2 .count {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--pale); vertical-align: middle; }}
  .lineup {{ background: #322A24; border: 1px solid var(--cool); padding: 26px 22px 16px; }}
  .lineup h2 {{ margin: 0 0 14px; font-size: 20px; color: var(--bone); }}
  .lineup .row {{ display: flex; flex-wrap: wrap; align-items: flex-end; gap: 22px; }}
  .litem {{ display: flex; flex-direction: column; align-items: center; gap: 8px; }}
  .lart {{ display: flex; align-items: flex-end; }}
  .litem span {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10px; color: var(--bone); opacity: .75; }}
  img {{ image-rendering: pixelated; display: block; }}
  .grid {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(360px, 1fr)); gap: 18px; }}
  .card {{ background: var(--deep); border: 1px solid var(--shadow); display: flex; flex-direction: column; }}
  .stage {{ display: flex; align-items: center; justify-content: center; min-height: 250px; padding: 16px; border-bottom: 1px solid var(--shadow); overflow: hidden; }}
  .meta {{ padding: 14px 16px 16px; display: flex; flex-direction: column; gap: 10px; }}
  .titlerow {{ display: flex; align-items: baseline; justify-content: space-between; gap: 10px; }}
  h3 {{ margin: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-weight: 600; font-size: 15px; color: var(--warm); }}
  .kind {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10.5px; color: var(--pale); text-transform: uppercase; letter-spacing: .06em; }}
  .onetrue {{ display: flex; align-items: center; gap: 8px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10px; color: var(--pale); }}
  .onetrue .tiny {{ background: #322A24; outline: 1px dashed var(--cool); }}
  .chips {{ display: flex; flex-wrap: wrap; gap: 5px; }}
  .chip {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10px; padding: 3px 6px; border: 1px solid var(--cool); color: var(--bone); }}
  .chip b {{ font-weight: 600; color: var(--warm); }}
  .chip.pass {{ border-color: var(--steel); }}
  .chip.fail {{ border-color: var(--rust); color: #f0c0a8; }}
  .prov {{ margin: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 9.5px; line-height: 1.55; color: var(--pale); opacity: .85; }}
  footer {{ margin-top: 54px; border-top: 1px solid var(--cool); padding-top: 16px; font-size: 12px; line-height: 1.7; color: var(--pale); }}
  footer code {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--bone); }}
</style>
</head>
<body>
<div class="wrap">
  <header class="top">
    <h1>Cinnabar assets</h1>
    <div class="sub"><b>{esc(palette_name)}</b> v{esc(palette_version)}<br>
    {count} published · {passed} passing the gate · {esc(date)}<br>
    models: {esc(", ".join(models))}</div>
  </header>

  <section class="lineup">
    <h2>All together, 4× on the ground</h2>
    <div class="row">{lineup}</div>
  </section>

  {"".join(sections)}

  <footer>
    Generated by <code>tools/gallery.py</code> from <code>assets/*/manifest.json</code>. Each card's checks are the
    numbers the gate measured at publish time; a failing check is shown, never hidden.
  </footer>
</div>
</body>
</html>
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", default="assets", help="the asset library (default: assets)")
    parser.add_argument("--palette", default="palettes/dusk-salvage.json", help="palette JSON")
    parser.add_argument("--out", default="out/gallery.html", help="where to write the page")
    args = parser.parse_args()

    palette = json.loads(pathlib.Path(args.palette).read_text())
    assets = load_assets(args.assets, palette)
    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(render(assets, palette))
    print(f"{len(assets)} assets -> {out}")


if __name__ == "__main__":
    main()
