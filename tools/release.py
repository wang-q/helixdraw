"""Find missing workspace crates or verify the complete release before printing notes."""
import argparse
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import re
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import time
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
    ref = f"refs/tags/{tag}"
    commit = git("rev-parse", "--verify", f"{ref}^{{commit}}")
    if git("rev-parse", "HEAD") != commit or git("status", "--porcelain", "-uno"):
        raise SystemExit(f"Expected a clean HEAD at {tag}")
    remote = git("ls-remote", "--exit-code", "origin", ref, ref + "^{}")
    refs = {name: sha for sha, name in (line.split() for line in remote.splitlines())}
    if refs.get(ref + "^{}", refs.get(ref)) != commit:
        raise SystemExit("Checkout does not match the current remote tag")
    return commit


def download(url):
    # Retrying into a pipe would keep the partial bytes from a previous attempt.
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "download"
        subprocess.run([
            "curl", "-q", "-fsSL", "--retry", "3", "--retry-all-errors", "--max-time", "30",
            "--output", path, url,
        ], check=True)
        return path.read_bytes()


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


class MissingVersion(ValueError):
    """A valid, nonempty index does not yet list this version."""


def check_package(name, version, commit):
    index = download(f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}")
    entries = {}
    for row in map(json.loads, index.splitlines()):
        if (not isinstance(row, dict) or row.get("name") != name
                or not isinstance(row.get("vers"), str) or not row["vers"] or row["vers"] in entries
                or not isinstance(row.get("yanked"), bool)
                or not isinstance(row.get("cksum"), str) or not re.fullmatch("[0-9a-f]{64}", row["cksum"])):
            raise ValueError("Invalid crates.io index")
        entries[row["vers"]] = row
    if not entries:
        raise ValueError("Empty crates.io index")
    if version not in entries:
        raise MissingVersion("Version not in the crates.io index yet")
    entry = entries[version]
    if entry["yanked"]:
        raise ValueError("Version has been yanked")
    data = download(f"https://static.crates.io/crates/{name}/{name}-{version}.crate")
    if sha256(data).hexdigest() != entry["cksum"]:
        raise ValueError("Archive checksum mismatch")
    check_archive(name, version, commit, data)


def check_registry(version, commit, *, probe=False):
    # After publishing, wait only for the indexes that haven't caught up yet.
    pending = list(SIBLINGS)
    for delay in ((0,) if probe else (0, 2, 4, 8, 16, 30)):
        if delay:
            time.sleep(delay)
        missing, failures = [], []
        for name in pending:
            try:
                check_package(name, version, commit)
            except MissingVersion:
                missing.append(name)
            except (ValueError, KeyError, tarfile.TarError, subprocess.CalledProcessError) as error:
                failures.append(f"{name} {version}: {error}")
            else:
                print(f"Verified {name} {version} at {commit}", file=sys.stderr)
        if failures:
            raise SystemExit("\n".join(failures))
        if probe or not missing:
            return missing
        pending = missing
    raise SystemExit("\n".join(f"{name} {version}: not visible in the index" for name in pending))


def main(tag, *, probe=False):
    members = workspace()
    check_workspace(members)
    version = members["helixdraw"]["version"]
    notes = release_notes(tag, version, (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"))
    missing = check_registry(version, release_commit(tag), probe=probe)
    if probe:
        if missing:
            print("publish=true")
            print("packages=" + " ".join(missing))
        else:
            print("publish=false")
    else:
        print(notes)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag")
    parser.add_argument("--probe", action="store_true", help="List the crates that still need uploading")
    args = parser.parse_args()
    main(args.tag, probe=args.probe)
