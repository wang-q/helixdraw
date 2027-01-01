"""Exercise the links and drawing used by the published manual."""
from pathlib import Path
import tempfile
import unittest

import pages


class GuideLinks(unittest.TestCase):
    def test_guides_and_crate_readmes_stay_local(self):
        self.assertEqual(pages.guide_link("docs/README.md", "TYPESETTING.md#三种坐标"),
                         "typesetting.html#三种坐标")
        self.assertEqual(pages.guide_link("docs/DRAWING.md", "../README.md#draw-a-disk"),
                         "readme.html#draw-a-disk")
        self.assertEqual(pages.guide_link("README.md", "crates/helixdraw-ir/README.md"),
                         "api/helixdraw_ir/index.html")

    def test_source_links_are_checked_before_rewriting(self):
        url = pages.guide_link("docs/README.md", "../examples/area.rs")
        self.assertTrue(url.startswith("https://github.com/wang-q/helixdraw/blob/"))
        self.assertTrue(url.endswith("/examples/area.rs"))
        with self.assertRaisesRegex(ValueError, "missing.rs"):
            pages.guide_link("docs/README.md", "../examples/missing.rs")
        with self.assertRaises(ValueError):
            pages.guide_link("docs/README.md", "../../helixlang/README.md")

    def test_links_in_the_generated_site(self):
        with tempfile.TemporaryDirectory() as tmp:
            site = Path(tmp)
            index = site / "index.html"
            index.write_text('<a href="guide.html#%E5%9B%BE">Plot</a>', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "guide.html"):
                pages.check_links(site)
            guide = site / "guide.html"
            guide.write_text('<h2 id="图">Plot</h2>', encoding="utf-8")
            pages.check_links(site)
            guide.write_text('<h2 id="表">Table</h2>', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "guide.html#图"):
                pages.check_links(site)

    def test_a_link_cannot_depend_on_a_file_outside_the_site(self):
        with tempfile.TemporaryDirectory() as tmp:
            site = Path(tmp) / "site"
            site.mkdir()
            (site.parent / "leftover.svg").touch()
            (site / "index.html").write_text('<img src="../leftover.svg">', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "leftover.svg"):
                pages.check_links(site)

    def test_assets_must_exist(self):
        with tempfile.TemporaryDirectory() as tmp:
            site = Path(tmp)
            (site / "index.html").write_text('<img src="area.svg">', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "area.svg"):
                pages.check_links(site)

    def test_an_empty_svg_is_not_a_worked_example(self):
        with self.assertRaisesRegex(ValueError, "area"):
            pages.check_area(b'<svg xmlns="http://www.w3.org/2000/svg"/>')

    def test_api_help_can_return_to_the_five_package_index(self):
        with tempfile.TemporaryDirectory() as tmp:
            site = Path(tmp)
            api = site / "api"
            api.mkdir()
            (site / "index.html").touch()
            (site / "guide.css").touch()
            (api / "help.html").write_text('<a href="./index.html">API</a>', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "index.html"):
                pages.check_links(site)
            for name in ("helixdraw", "helixdraw_ir", "helixdraw_geometry",
                         "helixdraw_render", "helixdraw_typeset"):
                (api / name).mkdir()
                (api / name / "index.html").touch()
            pages.render_api_index(site)
            pages.check_links(site)
            (api / "helixdraw_typeset/index.html").unlink()
            with self.assertRaisesRegex(ValueError, "helixdraw_typeset"):
                pages.check_links(site)

    def test_rustdoc_aliases_and_encoded_anchors_point_to_real_items(self):
        with tempfile.TemporaryDirectory() as tmp:
            api = Path(tmp) / "api"
            api.mkdir()
            (api / "alias.html").write_text(
                '<meta http-equiv="refresh" content="0;URL=item.html">', encoding="utf-8")
            (api / "item.html").write_text('<h3 id="impl%3CT%3E">Impl</h3>', encoding="utf-8")
            (api / "index.html").write_text(
                '<a href="alias.html#impl%3CT%3E">Impl</a>', encoding="utf-8")
            pages.check_links(Path(tmp))
            (api / "item.html").write_text('<h3>Impl</h3>', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "impl"):
                pages.check_links(Path(tmp))

    def test_unresolved_rust_paths_are_not_external_urls(self):
        with tempfile.TemporaryDirectory() as tmp:
            site = Path(tmp)
            page = site / "index.html"
            page.write_text('<a href="https://example.org/Item::Path">External</a>',
                            encoding="utf-8")
            pages.check_links(site)
            for link in ("crate::Item::Path", "self::Font", "super::types::Item"):
                with self.subTest(link=link):
                    page.write_text(f'<a href="{link}">Item</a>', encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, f"index.html.*{link}"):
                        pages.check_links(site)

    def test_both_ends_of_a_source_range_must_exist(self):
        with tempfile.TemporaryDirectory() as tmp:
            site = Path(tmp)
            src = site / "api/src"
            src.mkdir(parents=True)
            (site / "index.html").write_text('<a href="api/src/lib.rs.html#2-8">Code</a>',
                                              encoding="utf-8")
            code = src / "lib.rs.html"
            code.write_text('<a id=2>2</a><a id=8>8</a>', encoding="utf-8")
            pages.check_links(site)
            code.write_text('<a id=2>2</a>', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "lib.rs.html#2-8"):
                pages.check_links(site)
