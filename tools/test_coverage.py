"""Check the scope and arithmetic of the coverage job summary."""
import unittest

from check_features import ROOT, SIBLINGS
from coverage_summary import table


def source(path, covered=1, count=1):
    return {
        "filename": str(ROOT / path),
        "summary": {"lines": {"covered": covered, "count": count}},
    }


class CoverageTests(unittest.TestCase):
    def setUp(self):
        self.files = [source("src/lib.rs")] + [
            source(f"crates/{name}/src/lib.rs")
            for name in SIBLINGS if name != "helixdraw"
        ]

    def test_sums_source_lines_before_rounding(self):
        self.files += [
            source("crates/helixdraw-render/src/pdf/font.rs", 2, 5),
            source("crates/helixdraw-render/tests/pdf.rs", 80, 80),
            source("examples/area.rs", 60, 60),
            source("tests/scene.rs", 99, 99),
        ]
        output = table(self.files)
        self.assertIn("| helixdraw-render | 3 | 3 | 50.00% |", output)
        self.assertIn("| Workspace | 7 | 3 | 70.00% |", output)

    def test_root_only_report_fails(self):
        with self.assertRaisesRegex(ValueError, "No measured source lines for helixdraw-"):
            table(self.files[:1])

    def test_zero_executable_lines_fail(self):
        self.files[0] = source("src/lib.rs", 0, 0)
        with self.assertRaisesRegex(ValueError, "helixdraw"):
            table(self.files)
