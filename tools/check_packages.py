"""Verify the contents and public API of the five local Cargo archives."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import tomllib

from check_features import SIBLINGS

ROOT = Path(__file__).resolve().parent.parent


def check_inputs(name, source, packed):
    # A failed package build can leave stale archives with the same version.
    patterns = (
        "README.md", "CHANGELOG.md", "src/**/*.rs", "tests/**/*.rs", "tests/fixtures/**/*",
        "examples/**/*.rs", "docs/**/*.md",
    )

    def files(base):
        return {
            file.relative_to(base): file.read_bytes()
            for pattern in patterns
            for file in base.glob(pattern)
            if file.is_file()
        }

    expected, actual = files(source), files(packed)
    manifest = Path("Cargo.toml")
    expected[manifest] = (source / manifest).read_bytes()
    original = packed / "Cargo.toml.orig"
    if original.is_file():
        actual[manifest] = original.read_bytes()
    for path in sorted(expected | actual):
        if expected.get(path) != actual.get(path):
            raise SystemExit(
                f"Outdated or incomplete archive for {name}: {path}. Rebuild the packages."
            )


def check_siblings(name, packed, checksums):
    # Compare Cargo's registry checksums before replacing them with local paths.
    with (packed / "Cargo.lock").open("rb") as lock:
        entries = tomllib.load(lock)["package"]
    locked = {entry["name"]: entry.get("checksum") for entry in entries}
    mismatches = sorted(dep for dep in SIBLINGS[name] if locked.get(dep) != checksums[dep])
    if mismatches:
        raise SystemExit(f"Inconsistent archives in {name}/Cargo.lock: {mismatches}. "
                         "Rebuild the packages together.")


def check_contents(packages):
    for name, path in packages.items():
        source = ROOT if name == "helixdraw" else ROOT / "crates" / name
        check_inputs(name, source, path)
        if (path / "LICENSE").read_bytes() != (ROOT / "LICENSE").read_bytes():
            raise SystemExit(f"Incorrect license in {name}")
        if (path / "ref").exists():
            raise SystemExit(f"Unexpected reference files in {name}")
        if name != "helixdraw-ir" and list(path.rglob("*.ttf")):
            raise SystemExit(f"Unexpected fonts in {name}")

    for name in ("helixdraw-render", "helixdraw-typeset", "helixdraw-ir"):
        for file in ("LICENSE-KaTeX", "LICENSE-RaTeX", "NOTICE"):
            if (packages[name] / file).read_bytes() != (ROOT / "crates" / name / file).read_bytes():
                raise SystemExit(f"Incorrect {file} in {name}")

    fonts = Path("assets/fonts")
    source = ROOT / "crates/helixdraw-ir" / fonts
    packed = packages["helixdraw-ir"] / fonts
    if len(list(packed.glob("*.ttf"))) != 12 or len(list((packed / "math").glob("*.ttf"))) != 20:
        raise SystemExit("Expected 12 text fonts and 20 math fonts")
    for file in source.rglob("*"):
        if file.is_file() and file.read_bytes() != (packed / file.relative_to(source)).read_bytes():
            raise SystemExit(f"Incorrect font or notice in {file}")


def main():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT,
    ))
    target = Path(metadata["target_directory"])
    with tempfile.TemporaryDirectory(prefix="helixdraw-packages-") as tmp:
        packages = {}
        checksums = {}
        for package in metadata["packages"]:
            stem = f"{package['name']}-{package['version']}"
            path = target / "package" / f"{stem}.crate"
            if not path.is_file():
                raise SystemExit(f"Missing {path}. Run cargo package --locked --workspace.")
            checksums[package["name"]] = hashlib.sha256(path.read_bytes()).hexdigest()
            with tarfile.open(path) as archive:
                archive.extractall(tmp, filter="data")
            packages[package["name"]] = Path(tmp) / stem
        check_contents(packages)
        for name, directory in packages.items():
            check_siblings(name, directory, checksums)

        # Cargo replaces path dependencies with registry versions in archives.
        # Only resolve sibling packages from this extraction, retaining the lock.
        root = packages.pop("helixdraw")
        with (root / "Cargo.toml").open("a", encoding="utf-8", newline="\n") as manifest:
            manifest.write('\n[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n')
            manifest.write('\n[patch.crates-io]\n')
            (root / "crates").mkdir()
            for name, directory in packages.items():
                directory.rename(root / "crates" / name)
                manifest.write(f'{name} = {{ path = "crates/{name}" }}\n')
        shutil.copyfile(ROOT / "Cargo.lock", root / "Cargo.lock")
        subprocess.run(
            ["cargo", "test", "--workspace", "--locked", "--offline", "--all-features",
             "--target-dir", str(Path(tmp) / "target")],
            cwd=root, check=True,
        )


if __name__ == "__main__":
    main()
