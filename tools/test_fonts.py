"""Exercise font maintenance without regenerating the bundled files."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import make_font_subset as fonts


class FontSubsets(unittest.TestCase):
    def test_inventory_matches_the_package_without_fonttools(self):
        listing = subprocess.check_output(
            [sys.executable, "-S", fonts.__file__, "--list"], text=True,
        )
        names = [line.split()[0] for line in listing.splitlines()]
        self.assertCountEqual(names, [path.name for path in fonts.FONT_DIR.glob("*.ttf")])

    def test_a_failed_cut_preserves_the_whole_selected_batch(self):
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp)
            faces = [("one.ttf", Path("a"), None), ("two.ttf", Path("b"), None)]
            for name, _, _ in faces:
                (target / name).write_bytes(b"original")

            def write_cut(output, source, weight):
                output.write_bytes(b"rebuilt")
                return int(source == Path("b"))

            with (patch.object(fonts, "FONT_DIR", target),
                  patch.object(fonts, "FACES", faces),
                  patch.object(fonts, "cut", write_cut),
                  patch("builtins.print"),
                  patch.object(sys, "argv", ["make_font_subset.py"])):
                self.assertNotEqual(fonts.main(), 0)
                self.assertEqual([p.read_bytes() for p in target.iterdir()], [b"original"] * 2)
                sys.argv.append("one")
                self.assertEqual(fonts.main(), 0)
                self.assertEqual((target / "one.ttf").read_bytes(), b"rebuilt")
                self.assertEqual((target / "two.ttf").read_bytes(), b"original")
