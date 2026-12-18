#!/usr/bin/env python3
"""Check, preview, or turn a pixel-grid SVG into an Cinnabar scripted sitting. Standard library only.

    python3 tools/sprite_from_svg.py validate titan.svg --size 32x40
    python3 tools/sprite_from_svg.py preview  titan.svg --size 32x40 --out sittings/titan-01
    python3 tools/sprite_from_svg.py script   titan.svg --size 32x40 --sitting s-titan-01 \
        --kind actor --ground ground --publish titan-01 --out scripts/titan-01.json

Why this exists
---------------
Milestone 2's model provider is not built yet, but an LLM harness (pi, Claude Code, ...) can paint a
sprite itself in a medium it is good at: an SVG constrained to the pixel grid. This tool is the
medium's printer, not an artist. It translates integer `<rect>`s in palette hexes into pixels and
into the `rect` calls of a scripted sitting, so the result goes through Cinnabar's log, gate and
publish like anything else.

It refuses instead of tidying: a fractional coordinate, a stroke, a path, a gradient or a colour
that is not in the palette is an error and nothing is written. Snapping a stray colour to the
nearest palette entry would be a tool computing the result (RULES.md rule 4); off-palette is a
mistake in the drawing and the painter fixes it.

The SVG subset
--------------
- root `<svg viewBox="0 0 W H" width="W" height="H">`, matching `--size WxH`
- children are `<rect x y width height fill="#RRGGBB"/>` with integer coordinates, in paint order
- `fill` is an exact hex of a colour in the palette; transparent means no rect
- no other elements or attributes: no path, ellipse, group, transform, opacity, stroke, gradient,
  text or embedded image. Use more rects.
"""

import argparse
import json
import struct
import sys
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_PALETTE = ROOT / "palettes" / "dusk-salvage.json"
KINDS = ["micro", "prop", "actor", "structure", "room", "map"]
FRAME_WIDTH, FRAME_HEIGHT = 320, 180
EMPTY = 255


# --- palette -------------------------------------------------------------------------------------


def hex_to_rgb(value):
    value = value.lstrip("#")
    return tuple(int(value[i : i + 2], 16) for i in (0, 2, 4))


def luminance(hex_value):
    """Same integer formula as src/palette.rs, so a preview's ground matches Cinnabar's frame."""
    r, g, b = hex_to_rgb(hex_value)
    return (2126 * r + 7152 * g + 722 * b + 5000) // 10000


class Palette:
    def __init__(self, path):
        data = json.loads(Path(path).read_text())
        self.name = data["name"]
        self.version = data["version"]
        self.colours = data["colours"]
        self.ramps = data.get("ramps", {})
        self.hexes = [c["hex"].upper() for c in self.colours]
        self.names = [c["name"] for c in self.colours]
        self.by_hex = {h: i for i, h in enumerate(self.hexes)}
        self.by_name = {n: i for i, n in enumerate(self.names)}

    def rgb(self, index):
        return hex_to_rgb(self.hexes[index])

    def ground_colour(self, names):
        """The first ground name's middle colour, or the middle of the `ground` ramp, as in
        render::ground_colour; neutral grey if the palette has no ground ramp."""
        if names:
            name = names[0]
            if name in self.ramps:
                return self._ramp_middle(name)
            if name in self.by_name:
                return self.rgb(self.by_name[name])
            raise ValueError(f"ground `{name}` is neither a ramp nor a colour in the {self.name} palette")
        if "ground" in self.ramps:
            return self._ramp_middle("ground")
        return (128, 128, 128)

    def _ramp_middle(self, ramp):
        indices = sorted((self.by_name[n] for n in self.ramps[ramp]), key=lambda i: luminance(self.hexes[i]))
        return self.rgb(indices[len(indices) // 2])


# --- the pixel-grid SVG reader -------------------------------------------------------------------


def _local(tag):
    return tag.rsplit("}", 1)[-1]


def _number(text, what, errors):
    text = (text or "").strip()
    if not text:
        errors.append(f"{what} is missing")
        return None
    try:
        value = float(text)
    except ValueError:
        errors.append(f"{what} `{text}` is not a number")
        return None
    if value != int(value):
        errors.append(f"{what} `{text}` is not an integer; this medium is the pixel grid")
        return None
    return int(value)


def read_svg(path, width, height, palette):
    """Return (rects, pixels, errors). rects are (x, y, w, h, colour_name) in paint order;
    pixels is a row-major list of palette indices, EMPTY for transparent."""
    errors = []
    try:
        root = ET.parse(path).getroot()
    except (ET.ParseError, OSError) as exc:
        return [], [], [f"cannot read {path}: {exc}"]

    if _local(root.tag) != "svg":
        return [], [], [f"root element is <{_local(root.tag)}>, not <svg>"]

    viewbox = root.get("viewBox") or root.get("viewbox")
    if viewbox is None:
        errors.append("the <svg> needs viewBox=\"0 0 W H\"")
    else:
        parts = viewbox.replace(",", " ").split()
        if len(parts) != 4 or parts[0] != "0" or parts[1] != "0":
            errors.append(f"viewBox `{viewbox}` must be `0 0 {width} {height}`")
        else:
            try:
                if (float(parts[2]), float(parts[3])) != (width, height):
                    errors.append(f"viewBox is {parts[2]}x{parts[3]} but the size asked for is {width}x{height}")
            except ValueError:
                errors.append(f"viewBox `{viewbox}` is not four numbers")

    for attr in ("width", "height"):
        value = root.get(attr)
        if value is not None and value.strip() != str(width if attr == "width" else height):
            errors.append(f"<svg {attr}=\"{value}\"> disagrees with {width}x{height}")

    for key in root.attrib:
        if _local(key) in ("viewBox", "viewbox", "width", "height", "shape-rendering", "version"):
            continue
        if key.startswith("xmlns") or _local(key).startswith("xmlns"):
            continue
        errors.append(f"<svg> attribute `{_local(key)}` is not allowed in a pixel-grid SVG")

    pixels = [EMPTY] * (width * height)
    rects = []

    for child in root:
        tag = _local(child.tag)
        if tag != "rect":
            errors.append(f"<{tag}> is not allowed; only integer <rect> elements with a fill")
            continue
        if len(child):
            errors.append("a <rect> must be empty")
            continue
        attrs = {_local(k): v for k, v in child.attrib.items()}
        for key in attrs:
            if key not in ("x", "y", "width", "height", "fill", "id"):
                errors.append(
                    f"<rect> attribute `{key}` is not allowed (no transforms, strokes, opacity, rounding)"
                )
        x = _number(attrs.get("x", "0"), "rect x", errors)
        y = _number(attrs.get("y", "0"), "rect y", errors)
        w = _number(attrs.get("width"), "rect width", errors)
        h = _number(attrs.get("height"), "rect height", errors)
        fill = (attrs.get("fill") or "").strip()
        if not fill:
            errors.append("a <rect> needs a fill")
            continue
        if len(fill) != 7 or not fill.startswith("#"):
            errors.append(f"fill `{fill}` must be a 6-digit hex like #151A24")
            continue
        index = palette.by_hex.get(fill.upper())
        if index is None:
            errors.append(f"fill `{fill}` is not a colour in the {palette.name} palette")
            continue
        if None in (x, y, w, h):
            continue
        if w <= 0 or h <= 0:
            errors.append(f"rect {x},{y} {w}x{h} has no area")
            continue
        if x < 0 or y < 0 or x + w > width or y + h > height:
            errors.append(f"rect {x},{y} {w}x{h} falls outside the {width}x{height} canvas")
            continue
        rects.append((x, y, w, h, palette.names[index]))
        for py in range(y, y + h):
            row = py * width
            for px in range(x, x + w):
                pixels[row + px] = index

    if len(errors) > 25:
        extra = len(errors) - 25
        errors = errors[:25] + [f"... and {extra} more"]
    return rects, pixels, errors


# --- a tiny RGB PNG writer (stdlib only) ---------------------------------------------------------


class Image:
    def __init__(self, width, height, background):
        self.width = width
        self.height = height
        self.rows = [bytearray(bytes(background) * width) for _ in range(height)]

    def rect(self, x, y, w, h, rgb):
        ink = bytes(rgb)
        for row in range(max(0, y), min(self.height, y + h)):
            start = max(0, x) * 3
            end = min(self.width, x + w) * 3
            if end > start:
                self.rows[row][start:end] = ink * ((end - start) // 3)

    def png(self):
        raw = b"".join(b"\x00" + bytes(row) for row in self.rows)

        def chunk(tag, data):
            body = struct.pack(">I", len(data)) + tag + data
            return body + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

        header = struct.pack(">IIBBBBB", self.width, self.height, 8, 2, 0, 0, 0)
        return (
            b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(raw, 9))
            + chunk(b"IEND", b"")
        )

    def save(self, path):
        Path(path).write_bytes(self.png())


def zoom_image(pixels, width, height, palette, zoom):
    """The sprite magnified on a checkerboard so empty pixels are visible."""
    dark, light = (43, 48, 58), (53, 59, 70)
    image = Image(width * zoom, height * zoom, dark)
    for sy in range(height):
        for sx in range(width):
            x, y = sx * zoom, sy * zoom
            if pixels[sy * width + sx] == EMPTY:
                if (sx + sy) % 2:
                    image.rect(x, y, zoom, zoom, light)
            else:
                image.rect(x, y, zoom, zoom, palette.rgb(pixels[sy * width + sx]))
    return image


def frame_image(pixels, width, height, palette, ground, scale):
    """The sprite at true size on its ground inside the 320x180 screen, optionally magnified for
    viewing only. Mirrors render::frame: a canvas bigger than the screen grows the frame."""
    fw, fh = max(FRAME_WIDTH, width), max(FRAME_HEIGHT, height)
    ox, oy = (fw - width) // 2, (fh - height) // 2
    image = Image(fw, fh, ground)
    for sy in range(height):
        for sx in range(width):
            index = pixels[sy * width + sx]
            if index != EMPTY:
                image.rect(ox + sx, oy + sy, 1, 1, palette.rgb(index))
    if scale == 1:
        return image
    big = Image(fw * scale, fh * scale, ground)
    for y in range(fh):
        for x in range(fw):
            rect = image.rows[y][x * 3 : x * 3 + 3]
            big.rect(x * scale, y * scale, scale, scale, tuple(rect))
    return big


# --- commands ------------------------------------------------------------------------------------


def report(pixels, palette, width, height, stream=sys.stdout):
    used = {}
    off = [i for i, p in enumerate(pixels) if p != EMPTY and p not in range(len(palette.colours))]
    painted = sum(1 for p in pixels if p != EMPTY)
    for p in pixels:
        if p != EMPTY and p not in off:
            used[palette.names[p]] = used.get(palette.names[p], 0) + 1
    print(f"canvas: {width}x{height}, painted {painted} of {width * height}, empty {width * height - painted}", file=stream)
    print(f"colours: {len(used)}" + (", " + ", ".join(f"{k} x{v}" for k, v in sorted(used.items(), key=lambda kv: -kv[1])) if used else ""), file=stream)
    if off:
        print(f"off-palette pixels: {len(off)}", file=stream)
    return len(used)


def parse_size(text):
    try:
        w, h = text.lower().split("x")
        w, h = int(w), int(h)
    except ValueError:
        raise SystemExit(f"--size must look like 32x40, got `{text}`")
    if w <= 0 or h <= 0:
        raise SystemExit(f"--size must be positive, got `{text}`")
    return w, h


def cmd_validate(args, palette, width, height):
    _, pixels, errors = read_svg(args.svg, width, height, palette)
    if errors:
        print(f"{args.svg}: NOT a valid pixel-grid SVG for {palette.name} v{palette.version}")
        for e in errors:
            print(f"  - {e}")
        return 1
    print(f"{args.svg}: valid pixel-grid SVG for {palette.name} v{palette.version}")
    report(pixels, palette, width, height)
    return 0


def cmd_preview(args, palette, width, height):
    rects, pixels, errors = read_svg(args.svg, width, height, palette)
    if errors:
        print(f"{args.svg}: NOT a valid pixel-grid SVG for {palette.name} v{palette.version}")
        for e in errors:
            print(f"  - {e}")
        return 1
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    name = args.name or Path(args.svg).stem
    ground = palette.ground_colour(args.ground)
    print(f"{args.svg}: valid, {len(rects)} rects, ground {ground}")
    report(pixels, palette, width, height)
    zoom_image(pixels, width, height, palette, args.zoom).save(out / f"{name}-zoom.png")
    frame_image(pixels, width, height, palette, ground, 1).save(out / f"{name}-frame.png")
    frame_image(pixels, width, height, palette, ground, args.frame_scale).save(out / f"{name}-frame-{args.frame_scale}x.png")
    print(f"wrote {out / (name + '-zoom.png')} ({width * args.zoom}x{height * args.zoom})")
    print(f"wrote {out / (name + '-frame.png')} ({FRAME_WIDTH}x{FRAME_HEIGHT}, true size)")
    print(f"wrote {out / (name + '-frame-' + str(args.frame_scale) + 'x.png')} (viewing only)")
    return 0


def cmd_script(args, palette, width, height):
    rects, pixels, errors = read_svg(args.svg, width, height, palette)
    if errors:
        print(f"{args.svg}: NOT a valid pixel-grid SVG for {palette.name} v{palette.version}")
        for e in errors:
            print(f"  - {e}")
        return 1
    if args.kind not in KINDS:
        print(f"kind `{args.kind}` is not one of {', '.join(KINDS)}")
        return 2
    if args.publish and not args.kind:
        print("--publish needs --kind")
        return 2
    if args.ground:
        palette.ground_colour(args.ground)  # fail now if a ground name is unknown

    calls = [
        {"tool": "read", "args": {"what": "brief"}},
        {"tool": "palette", "args": {}},
    ]
    for x, y, w, h, colour in rects:
        calls.append({"tool": "rect", "args": {"x": x, "y": y, "w": w, "h": h, "c": colour}})
    if args.note:
        calls.append({"tool": "note", "args": {"text": args.note}})
    calls += [{"tool": "look", "args": {}}, {"tool": "check", "args": {}}]

    steps = [{"calls": calls}]
    if args.publish:
        steps.append(
            {
                "calls": [
                    {"tool": "publish", "args": {"name": args.publish, "ground": args.ground}},
                    {"tool": "done", "args": {}},
                ]
            }
        )
    else:
        steps.append({"calls": [{"tool": "done", "args": {}}]})

    script = {
        "sitting": args.sitting,
        "persona": args.persona,
        "brief": args.brief or "",
        "brief_id": args.brief_id or args.sitting,
        "canvas": {"width": width, "height": height},
        "kind": args.kind,
        "ground": args.ground,
        "steps": steps,
    }
    if args.counterpart:
        script["counterpart"] = args.counterpart
    text = json.dumps(script, indent=2) + "\n"
    if args.out:
        Path(args.out).parent.mkdir(parents=True, exist_ok=True)
        Path(args.out).write_text(text)
        print(f"wrote {args.out}: {len(rects)} rects, kind {args.kind}, publish {args.publish or '(no)'}")
        report(pixels, palette, width, height)
    else:
        sys.stdout.write(text)
        report(pixels, palette, width, height, stream=sys.stderr)
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--palette", default=str(DEFAULT_PALETTE), help="palette JSON (default: %(default)s)")
    sub = parser.add_subparsers(dest="command", required=True)

    def common(p):
        p.add_argument("svg", help="the pixel-grid SVG to read")
        p.add_argument("--size", required=True, help="WxH, e.g. 32x40")

    p = sub.add_parser("validate", help="check the SVG against the medium and palette; writes nothing")
    common(p)

    p = sub.add_parser("preview", help="validate, then write zoom and frame PNGs to look at")
    common(p)
    p.add_argument("--out", required=True, help="folder for the preview PNGs")
    p.add_argument("--name", help="file-name stem (default: the SVG's stem)")
    p.add_argument("--ground", nargs="+", default=["ground"], help="ground ramp or colour names (default: ground)")
    p.add_argument("--zoom", type=int, default=8, help="zoom magnification (default: 8)")
    p.add_argument("--frame-scale", type=int, default=3, help="magnification of the viewing frame (default: 3)")

    p = sub.add_parser("script", help="emit an Cinnabar scripted sitting JSON for this SVG")
    common(p)
    p.add_argument("--sitting", required=True, help="sitting id (letters, digits, - _ .)")
    p.add_argument("--kind", required=True, choices=KINDS)
    p.add_argument("--ground", nargs="+", default=["ground"], help="ground ramp or colour names (default: ground)")
    p.add_argument("--brief-id", help="brief id for the manifest (default: the sitting id)")
    p.add_argument("--brief", default="", help="the brief, one line, as the manifest records it")
    p.add_argument("--persona", default="sprite-painter")
    p.add_argument("--publish", metavar="ASSET", help="publish under this asset name at the end of the sitting")
    p.add_argument("--counterpart", metavar="ASSET", help="for an actor: the published asset it must read differently from (C4)")
    p.add_argument("--note", help="a journal note to include after the last rect")
    p.add_argument("--out", help="write the script here (default: stdout)")

    args = parser.parse_args()
    palette = Palette(args.palette)
    width, height = parse_size(args.size)

    if args.command == "validate":
        return cmd_validate(args, palette, width, height)
    if args.command == "preview":
        return cmd_preview(args, palette, width, height)
    return cmd_script(args, palette, width, height)


if __name__ == "__main__":
    sys.exit(main())
