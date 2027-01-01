"""Check archive diagnostics before invoking an out-of-tree build."""
from pathlib import Path
import tempfile
import unittest

import check_packages


class ArchiveTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.source = Path(tmp.name) / "source"
        self.packed = Path(tmp.name) / "packed"
        self.source.mkdir()
        self.packed.mkdir()
        (self.source / "Cargo.toml").write_text("[package]\n", encoding="utf-8")
        (self.packed / "Cargo.toml.orig").write_text("[package]\n", encoding="utf-8")

    def test_original_manifest_must_match_even_if_the_version_has_not_changed(self):
        (self.source / "Cargo.toml").write_text("[package]\n[features]\n", encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "Cargo.toml"):
            check_packages.check_inputs("helixdraw", self.source, self.packed)

    def test_missing_and_obsolete_inputs_both_fail(self):
        for directory, filename in [(self.source, "docs/example.md"),
                                    (self.packed, "tests/fixtures/stale.otf")]:
            with self.subTest(filename=filename):
                path = directory / filename
                path.parent.mkdir(parents=True)
                path.write_bytes(b"stale")
                with self.assertRaisesRegex(SystemExit, path.name):
                    check_packages.check_inputs("helixdraw", self.source, self.packed)
                path.unlink()

    def test_examples_are_passed_to_cargo_without_rustdoc_rewriting(self):
        document = self.packed / "README.md"
        document.write_text(
            "```sh\ncargo run\n```\n"
            "```rust\nfn main() {}\n```\n"
            "```rust\n# use hidden::Item;\nfn main() {}\n```\n",
            encoding="utf-8",
        )
        self.assertEqual(check_packages.examples(document), [
            "fn main() {}\n", "# use hidden::Item;\nfn main() {}\n",
        ])

    def test_losing_the_entire_guide_is_an_error(self):
        document = self.packed / "RASTER.md"
        document.write_text("```rust\nfn main() {}\n", encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "RASTER.md"):
            check_packages.examples(document)

    def test_a_sibling_rebuilt_at_the_same_version_is_detected(self):
        (self.packed / "Cargo.lock").write_text(
            '[[package]]\nname = "helixdraw-ir"\nchecksum = "old"\n', encoding="utf-8",
        )
        with self.assertRaisesRegex(SystemExit, "helixdraw-ir"):
            check_packages.check_siblings("helixdraw-geometry", self.packed, {"helixdraw-ir": "new"})

    def test_root_lock_cannot_omit_a_component(self):
        (self.packed / "Cargo.lock").write_text(
            '[[package]]\nname = "helixdraw"\n', encoding="utf-8",
        )
        with self.assertRaisesRegex(SystemExit, "helixdraw-ir"):
            check_packages.check_siblings("helixdraw", self.packed, {
                name: "new" for name in check_packages.SIBLINGS["helixdraw"]
            })
