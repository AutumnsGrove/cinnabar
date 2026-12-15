#!/usr/bin/env python3
"""Tests for tools/sprite_from_svg.py. Standard library only, no cargo needed.

    python3 tools/test_sprite_from_svg.py
"""

import json
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOL = HERE / "sprite_from_svg.py"
sys.path.insert(0, str(HERE))
import sprite_from_svg as s  # noqa: E402

PALETTE = s.Palette(s.DEFAULT_PALETTE)
# Two real palette hexes: wood_6 (light) and night (dark).
LIGHT = PALETTE.hexes[PALETTE.by_name["wood_6"]]
DARK = PALETTE.hexes[PALETTE.by_name["night"]]


def svg(body, w=4, h=4, extra_root=""):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}"{extra_root}>\n'
        f"{body}\n</svg>\n"
    )


class Reader(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def write(self, text, name="t.svg"):
        path = Path(self.dir.name) / name
        path.write_text(text)
        return path

    def read(self, text, w=4, h=4):
        return s.read_svg(self.write(text), w, h, PALETTE)

    def test_integer_rects_in_palette_are_read_in_paint_order(self):
        rects, pixels, errors = self.read(
            svg(
                f'<rect x="0" y="0" width="4" height="4" fill="{DARK}"/>'
                f'<rect x="1" y="1" width="2" height="2" fill="{LIGHT}"/>'
            )
        )
        self.assertEqual(errors, [])
        self.assertEqual([(r[0], r[1], r[2], r[3], r[4]) for r in rects],
                         [(0, 0, 4, 4, "night"), (1, 1, 2, 2, "wood_6")])
        # The later rect wins where they overlap; the rest is the first rect's colour.
        self.assertEqual(pixels[0], PALETTE.by_name["night"])
        self.assertEqual(pixels[1 * 4 + 1], PALETTE.by_name["wood_6"])
        self.assertEqual(pixels[2 * 4 + 2], PALETTE.by_name["wood_6"])

    def test_unpainted_pixels_are_empty(self):
        _, pixels, errors = self.read(svg(f'<rect x="0" y="0" width="1" height="1" fill="{LIGHT}"/>'))
        self.assertEqual(errors, [])
        self.assertEqual(pixels[0], PALETTE.by_name["wood_6"])
        self.assertEqual(pixels.count(s.EMPTY), 15)

    def test_an_off_palette_fill_is_refused_not_snapped(self):
        _, pixels, errors = self.read(svg('<rect x="0" y="0" width="4" height="4" fill="#123456"/>'))
        self.assertTrue(any("#123456" in e and "not a colour" in e for e in errors))
        self.assertTrue(all(p == s.EMPTY for p in pixels))

    def test_fractional_coordinates_are_refused(self):
        _, _, errors = self.read(svg(f'<rect x="1.5" y="0" width="1" height="4" fill="{LIGHT}"/>'))
        self.assertTrue(any("not an integer" in e for e in errors))

    def test_other_elements_and_effects_are_refused(self):
        body = (
            f'<path d="M0 0 L4 4 Z" fill="{LIGHT}"/>'
            f'<rect x="0" y="0" width="1" height="1" fill="{LIGHT}" stroke="{DARK}"/>'
            f'<g><rect x="0" y="0" width="1" height="1" fill="{LIGHT}"/></g>'
        )
        _, _, errors = self.read(svg(body))
        self.assertTrue(any("<path> is not allowed" in e for e in errors))
        self.assertTrue(any("`stroke` is not allowed" in e for e in errors))
        self.assertTrue(any("<g> is not allowed" in e for e in errors))

    def test_a_rect_outside_the_canvas_is_refused(self):
        _, _, errors = self.read(svg(f'<rect x="3" y="0" width="2" height="1" fill="{LIGHT}"/>'))
        self.assertTrue(any("falls outside" in e for e in errors))

    def test_viewbox_must_match_the_size(self):
        _, _, errors = self.read(svg(f'<rect x="0" y="0" width="4" height="4" fill="{LIGHT}"/>'), w=8, h=8)
        self.assertTrue(any("viewBox is 4x4" in e for e in errors))

    def test_ground_is_the_middle_of_the_ground_ramp(self):
        # render::ground_colour's rule: middle by luminance of `ground` is ground_4 (#322A24).
        self.assertEqual(PALETTE.ground_colour([]), (0x32, 0x2A, 0x24))
        self.assertEqual(PALETTE.ground_colour(["ground"]), (0x32, 0x2A, 0x24))
        self.assertEqual(PALETTE.ground_colour(["rust_4"]), s.hex_to_rgb(PALETTE.hexes[PALETTE.by_name["rust_4"]]))
        with self.assertRaises(ValueError):
            PALETTE.ground_colour(["lava"])


class Cli(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.root = Path(self.dir.name)

    def run_tool(self, *args):
        return subprocess.run([sys.executable, str(TOOL), *args], capture_output=True, text=True)

    def png_size(self, path):
        data = path.read_bytes()
        self.assertEqual(data[:8], b"\x89PNG\r\n\x1a\n")
        return struct.unpack(">II", data[16:24])

    def test_preview_writes_three_pictures_at_the_right_sizes(self):
        svg_path = self.root / "t.svg"
        svg_path.write_text(svg(f'<rect x="0" y="0" width="4" height="4" fill="{LIGHT}"/>'))
        out = self.root / "preview"
        result = self.run_tool("preview", str(svg_path), "--size", "4x4", "--out", str(out), "--zoom", "4")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.png_size(out / "t-zoom.png"), (16, 16))
        self.assertEqual(self.png_size(out / "t-frame.png"), (320, 180))
        self.assertEqual(self.png_size(out / "t-frame-3x.png"), (960, 540))

    def test_preview_writes_nothing_when_the_svg_is_refused(self):
        svg_path = self.root / "bad.svg"
        svg_path.write_text(svg('<rect x="0" y="0" width="4" height="4" fill="#123456"/>'))
        out = self.root / "preview"
        result = self.run_tool("preview", str(svg_path), "--size", "4x4", "--out", str(out))
        self.assertEqual(result.returncode, 1)
        self.assertIn("not a colour", result.stdout)
        self.assertFalse(out.exists())

    def test_script_emits_a_sitting_with_rect_calls_and_publish(self):
        svg_path = self.root / "t.svg"
        svg_path.write_text(svg(f'<rect x="0" y="0" width="4" height="4" fill="{DARK}"/>'
                                f'<rect x="1" y="1" width="2" height="2" fill="{LIGHT}"/>'))
        out = self.root / "scripts" / "t.json"
        result = self.run_tool(
            "script", str(svg_path), "--size", "4x4",
            "--sitting", "s-t-01", "--kind", "prop", "--ground", "ground",
            "--brief-id", "b-01", "--brief", "a test prop", "--publish", "t-01",
            "--counterpart", "other-01", "--out", str(out),
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        script = json.loads(out.read_text())
        self.assertEqual(script["sitting"], "s-t-01")
        self.assertEqual(script["canvas"], {"width": 4, "height": 4})
        self.assertEqual(script["kind"], "prop")
        self.assertEqual(script["ground"], ["ground"])
        self.assertEqual(script["brief_id"], "b-01")
        self.assertEqual(script["counterpart"], "other-01")
        step1 = [c for c in script["steps"][0]["calls"] if c["tool"] == "rect"]
        self.assertEqual(len(step1), 2)
        self.assertEqual(step1[1]["args"], {"x": 1, "y": 1, "w": 2, "h": 2, "c": "wood_6"})
        step2 = [c["tool"] for c in script["steps"][1]["calls"]]
        self.assertEqual(step2, ["publish", "done"])

    def test_script_without_publish_ends_without_writing_an_asset(self):
        svg_path = self.root / "t.svg"
        svg_path.write_text(svg(f'<rect x="0" y="0" width="4" height="4" fill="{LIGHT}"/>'))
        result = self.run_tool("script", str(svg_path), "--size", "4x4", "--sitting", "s-t-02", "--kind", "prop")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        script = json.loads(result.stdout)
        self.assertEqual([c["tool"] for c in script["steps"][1]["calls"]], ["done"])
        self.assertNotIn("counterpart", script)


if __name__ == "__main__":
    unittest.main()
