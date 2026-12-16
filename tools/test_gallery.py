import importlib.util
import json
import pathlib
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("gallery", HERE / "gallery.py")
gallery = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gallery)


class GalleryTests(unittest.TestCase):
    def test_ground_colour_takes_the_middle_luminance_of_the_ramp(self):
        palette = {
            "colours": [
                {"name": "dark", "hex": "#000000"},
                {"name": "mid", "hex": "#808080"},
                {"name": "light", "hex": "#FFFFFF"},
            ],
            "ramps": {"ground": ["light", "dark", "mid"]},
        }
        self.assertEqual(gallery.ground_colour(palette, ["ground"]), "#808080")
        self.assertEqual(gallery.ground_colour(palette, ["light"]), "#FFFFFF")
        self.assertEqual(gallery.ground_colour(palette, ["nope"]), "#322A24")

    def test_render_shows_assets_checks_failing_checks_and_provenance(self):
        assets = [
            {
                "id": "a-01",
                "kind": "prop",
                "w": 8,
                "h": 8,
                "palette": "t",
                "palette_version": 1,
                "ground": ["ground"],
                "scale": 4,
                "sitting": "s-a",
                "persona": "p",
                "brief": "b",
                "brief_hash": "0123456789abcdef",
                "model": "deepseek-v4.1-flash",
                "date": "2026-12-16",
                "checks": [
                    {"id": "C1", "name": "palette conformance", "passed": True, "measured": 0},
                    {"id": "C5", "name": "contrast against ground", "passed": False, "measured": 0.05, "detail": "too close"},
                ],
                "_data_url": "data:image/png;base64,AAAA",
                "_ground_hex": "#322A24",
            }
        ]
        html = gallery.render(assets, {"name": "t", "version": 1})
        self.assertIn("a-01", html)
        self.assertIn("deepseek-v4.1-flash", html)
        self.assertIn("s-a", html)
        self.assertIn('class="chip fail"', html)
        self.assertIn("too close", html)
        self.assertIn("1 published", html)
        self.assertNotIn("None", html)


if __name__ == "__main__":
    unittest.main()
