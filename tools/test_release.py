"""Exercise the release checks without uploading or fetching crates."""
from contextlib import redirect_stderr, redirect_stdout
from hashlib import sha256
from io import BytesIO, StringIO
import json
import subprocess
import tarfile
import tomllib
import unittest
from unittest.mock import patch

import release
from check_features import ROOT, SIBLINGS


VERSION = "1.2.3"
COMMIT = "a" * 40
CHANGELOG = """# Change Log

## Unreleased - ReleaseDate

## 1.2.3 - 2026-12-03

- One change.
- Another change.

## 1.2.2 - 2026-11-30

- Earlier release.
"""


def archive(name, *, commit=COMMIT, dirty=False, path=None, version=VERSION):
    if path is None:
        path = "" if name == "helixdraw" else f"crates/{name}"
    vcs = {"git": {"sha1": commit}, "path_in_vcs": path}
    if dirty:
        vcs["git"]["dirty"] = True
    files = {
        ".cargo_vcs_info.json": json.dumps(vcs),
        "Cargo.toml": f'[package]\nname = "{name}"\nversion = "{version}"\n',
    }
    data = BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz") as package:
        for filename, text in files.items():
            entry = tarfile.TarInfo(f"{name}-{VERSION}/{filename}")
            entry.size = len(text.encode())
            package.addfile(entry, BytesIO(text.encode()))
    return data.getvalue()


class ReleaseTests(unittest.TestCase):
    def test_notes_only_include_the_tagged_section(self):
        self.assertEqual(release.release_notes("v1.2.3", VERSION, CHANGELOG),
                         "- One change.\n- Another change.")

    def test_tag_and_latest_release_must_match_the_workspace(self):
        for tag in ("main", "1.2.3", "v1.2.3-rc.1", "v1.2.2"):
            with self.subTest(tag=tag), self.assertRaisesRegex(SystemExit, "tag"):
                release.release_notes(tag, VERSION, CHANGELOG)
        for change in (CHANGELOG.replace("1.2.3", "1.2.4"),
                       CHANGELOG.replace("- One change.\n- Another change.", ""),
                       "## Unreleased - ReleaseDate\n"):
            with self.subTest(change=change), self.assertRaisesRegex(SystemExit, "CHANGELOG"):
                release.release_notes("v1.2.3", VERSION, change)

    def test_every_archive_must_identify_the_same_clean_commit_and_package(self):
        name = "helixdraw-render"
        for change in ({"commit": "b" * 40}, {"dirty": True}, {"path": "crates/helixdraw-ir"}):
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, "clean commit"):
                release.check_archive(name, VERSION, COMMIT, archive(name, **change))
        with self.assertRaisesRegex(ValueError, "Cargo.toml"):
            release.check_archive(name, VERSION, COMMIT, archive(name, version="1.2.2"))

    def test_index_checksum_and_yank_status_are_checked_before_opening_the_archive(self):
        for fields, message in (({"yanked": True}, "yanked"), ({"cksum": "0" * 64}, "checksum"),
                                ({"vers": "1.2.2"}, "index")):
            files = self.registry("helixdraw", **fields)
            with self.subTest(fields=fields), patch.object(release, "download", files.__getitem__):
                with self.assertRaisesRegex(ValueError, message):
                    release.check_package("helixdraw", VERSION, COMMIT)

    @staticmethod
    def registry(name, **changes):
        data = archive(name)
        row = {"name": name, "vers": VERSION, "cksum": sha256(data).hexdigest(),
               "yanked": False, **changes}
        return {
            f"https://index.crates.io/he/li/{name}": json.dumps(row).encode(),
            f"https://static.crates.io/crates/{name}/{name}-{VERSION}.crate": data,
        }

    def test_registry_checks_all_five_and_reports_all_missing_packages(self):
        files = {}
        for name in SIBLINGS:
            files.update(self.registry(name))
        with (patch.object(release, "download", side_effect=files.__getitem__) as download,
              redirect_stderr(StringIO()) as log):
            release.check_registry(VERSION, COMMIT)
            self.assertEqual(log.getvalue().count("Verified "), 5)
            self.assertEqual({call.args[0] for call in download.call_args_list}, set(files))
            for name in ("helixdraw-render", "helixdraw-typeset"):
                files[f"https://index.crates.io/he/li/{name}"] = b""
            with self.assertRaises(SystemExit) as failure:
                release.check_registry(VERSION, COMMIT)
            for name in ("helixdraw-render", "helixdraw-typeset"):
                self.assertIn(name, str(failure.exception))

    def test_a_failed_download_identifies_the_affected_package(self):
        failure = subprocess.CalledProcessError(28, ["curl"])
        with patch.object(release, "download", side_effect=failure):
            with self.assertRaisesRegex(SystemExit, "helixdraw-ir 1.2.3: .*curl"):
                release.check_registry(VERSION, COMMIT)

    def test_a_different_or_dirty_checkout_cannot_supply_notes_for_the_tag(self):
        for output in ([COMMIT, "b" * 40], [COMMIT, COMMIT, "M CHANGELOG.md"]):
            with self.subTest(output=output), patch.object(release, "git", side_effect=output):
                with self.assertRaisesRegex(SystemExit, "HEAD"):
                    release.release_commit("v1.2.3")

    def test_a_moved_remote_tag_blocks_a_rerun(self):
        ref = "refs/tags/v1.2.3"
        annotated = f"{'b' * 40}\t{ref}\n{COMMIT}\t{ref}^{{}}"
        for refs in [f"{COMMIT}\t{ref}", annotated]:
            with patch.object(release, "git", side_effect=[COMMIT, COMMIT, "", refs]):
                self.assertEqual(release.release_commit("v1.2.3"), COMMIT)
        with patch.object(release, "git", side_effect=[COMMIT, COMMIT, "", f"{'c' * 40}\t{ref}"]):
            with self.assertRaisesRegex(SystemExit, "remote tag"):
                release.release_commit("v1.2.3")

    def test_only_cargo_release_disables_local_uploads(self):
        self.assertIs(tomllib.loads((ROOT / "release.toml").read_text())["publish"], False)
        for package in release.workspace().values():
            self.assertIn(package["publish"], [None, ["crates-io"]])

    def test_probe_selects_only_missing_crates_after_an_interruption(self):
        for missing in (list(SIBLINGS), ["helixdraw-render", "helixdraw"], ["helixdraw"], []):
            files = {}
            for name in SIBLINGS:
                files.update(self.registry(name, vers="1.2.2" if name in missing else VERSION))
            with (self.subTest(missing=missing),
                  patch.object(release, "download", side_effect=files.__getitem__),
                  redirect_stderr(StringIO())):
                self.assertEqual(release.check_registry(VERSION, COMMIT, probe=True), missing)

    def test_probe_output_cannot_fall_back_to_the_entire_workspace(self):
        for missing, expected in [
            ([], "publish=false\n"),
            (["helixdraw-render", "helixdraw"], "publish=true\npackages=helixdraw-render helixdraw\n"),
        ]:
            with (patch.object(release, "release_notes", return_value="Notes"),
                  patch.object(release, "release_commit", return_value=COMMIT),
                  patch.object(release, "check_registry", return_value=missing) as check,
                  redirect_stdout(StringIO()) as out):
                release.main("v1.2.3", probe=True)
                self.assertTrue(check.call_args.kwargs["probe"])
                self.assertEqual(out.getvalue(), expected)

    def test_probe_refuses_unknown_or_inconsistent_registry_state(self):
        files = {}
        for name in SIBLINGS:
            files.update(self.registry(name, vers="1.2.2"))
        url = "https://index.crates.io/he/li/helixdraw"
        old = files[url]
        for data in (b"", b"{", b"{}", old + b"\n" + old, old.replace(b"helixdraw", b"other"),
                     self.registry("helixdraw", yanked=True)[url],
                     self.registry("helixdraw", cksum="0" * 64)[url],
                     self.registry("helixdraw", vers="1.2.2", cksum="bad")[url]):
            files[url] = data
            with (self.subTest(data=data), patch.object(release, "download", files.__getitem__),
                  self.assertRaisesRegex(SystemExit, "helixdraw 1.2.3")):
                release.check_registry(VERSION, COMMIT, probe=True)

    def test_release_waits_for_the_last_archive_and_never_reuploads(self):
        pending = self.registry("helixdraw", vers="1.2.2")["https://index.crates.io/he/li/helixdraw"]
        files = {}
        for name in SIBLINGS:
            files.update(self.registry(name))
        url = "https://index.crates.io/he/li/helixdraw"
        with (patch.object(release.time, "sleep") as sleep, redirect_stderr(StringIO()),
              patch.object(release, "download", side_effect=files.__getitem__) as download):
            final = files[url]
            files[url] = pending
            sleep.side_effect = lambda _: files.update({url: final})
            self.assertEqual(release.check_registry(VERSION, COMMIT), [])
            self.assertEqual(download.call_count, 11)
            files[url] = pending
            sleep.side_effect = None
            with self.assertRaisesRegex(SystemExit, "helixdraw 1.2.3"):
                release.check_registry(VERSION, COMMIT)
