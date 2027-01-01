"""Verify a HelixDraw tag against crates.io and print its GitHub release notes."""
from hashlib import sha256
from io import BytesIO
import json
import re
import subprocess
import sys
import tarfile
import tomllib

from check_features import ROOT, SIBLINGS, check_workspace, workspace


def release_notes(tag, version, changelog):
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag) or tag != f"v{version}":
        raise SystemExit(f"Expected release tag v{version}, got {tag}")
    sections = re.split(r"^## ", changelog, flags=re.MULTILINE)[1:]
    if len(sections) < 2 or sections[0].strip() != "Unreleased - ReleaseDate":
        raise SystemExit("Expected an empty Unreleased section before the release in CHANGELOG.md")
    heading, _, notes = sections[1].partition("\n")
    expected = re.escape(version) + r" - \d{4}-\d{2}-\d{2}"
    if not re.fullmatch(expected, heading) or not notes.strip():
        raise SystemExit(f"Missing or incorrect latest release in CHANGELOG.md for {tag}")
    return notes.strip()


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def release_commit(tag):
    commit = git("rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}")
    if git("rev-parse", "HEAD") != commit or git("status", "--porcelain", "-uno"):
        raise SystemExit(f"Expected a clean HEAD at {tag}")
    return commit


def download(url):
    return subprocess.check_output([
        "curl", "-q", "-fsSL", "--retry", "3", "--retry-all-errors", "--max-time", "30", url,
    ])


def check_archive(name, version, commit, data):
    stem = f"{name}-{version}"
    with tarfile.open(fileobj=BytesIO(data), mode="r:gz") as archive:
        package = tomllib.load(archive.extractfile(f"{stem}/Cargo.toml"))["package"]
        vcs = json.load(archive.extractfile(f"{stem}/.cargo_vcs_info.json"))
    if package["name"] != name or package["version"] != version:
        raise ValueError("Wrong package name or version in Cargo.toml")
    path = "" if name == "helixdraw" else f"crates/{name}"
    if vcs["path_in_vcs"] != path or vcs["git"]["sha1"] != commit or vcs["git"].get("dirty"):
        raise ValueError(f"Expected sources from {path or '.'} at clean commit {commit}")


def check_package(name, version, commit):
    index = download(f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}")
    entries = map(json.loads, index.splitlines())
    entry = next((row for row in entries if row["name"] == name and row["vers"] == version), None)
    if entry is None:
        raise ValueError("Version not in the crates.io index yet")
    if entry["yanked"]:
        raise ValueError("Version has been yanked")
    data = download(f"https://static.crates.io/crates/{name}/{name}-{version}.crate")
    if sha256(data).hexdigest() != entry["cksum"]:
        raise ValueError("Archive checksum mismatch")
    check_archive(name, version, commit, data)


def check_registry(version, commit):
    # Report all failures together so an interrupted upload can be resumed by package.
    failures = []
    for name in SIBLINGS:
        try:
            check_package(name, version, commit)
        except (ValueError, KeyError, tarfile.TarError, subprocess.CalledProcessError) as error:
            failures.append(f"{name} {version}: {error}")
        else:
            print(f"Verified {name} {version} at {commit}", file=sys.stderr)
    if failures:
        raise SystemExit("\n".join(failures))


def main(tag):
    members = workspace()
    check_workspace(members)
    version = members["helixdraw"]["version"]
    notes = release_notes(tag, version, (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"))
    check_registry(version, release_commit(tag))
    print(notes)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python3 tools/release.py vX.Y.Z")
    main(sys.argv[1])
