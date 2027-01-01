"""Verify the contents and public API of the five local Cargo archives."""
import hashlib
import json
from pathlib import Path
import re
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


def examples(document):
    content = document.read_text(encoding="utf-8")
    blocks = re.findall(r"^```rust\n(.*?)^```$", content, re.MULTILINE | re.DOTALL)
    if not blocks or len(blocks) != content.count("```rust\n"):
        raise SystemExit(f"Missing or incomplete Rust examples in {document}")
    return blocks


def check_consumers(root, target):
    # Each client can import only the packages that its guide tells users to add.
    paths = {name: f"../{root.name}/crates/{name}" for name in SIBLINGS["helixdraw"]}
    patches = "".join(f'{name} = {{ path = "{path}" }}\n' for name, path in paths.items())
    paths["helixdraw"] = f"../{root.name}"
    for name, path in sorted(paths.items()):
        client = root.parent / f"using-{name}"
        (client / "src/bin").mkdir(parents=True)
        dependencies = [name]
        if name == "helixdraw-typeset":
            dependencies.append("helixdraw-ir")
        manifest = (
            f'[package]\nname = "using-{name}"\nedition = "2024"\n'
            '[workspace]\n[dependencies]\n'
            + "".join(f'{dep} = {{ path = "{paths[dep]}" }}\n' for dep in dependencies)
            + '[patch.crates-io]\n' + patches
        )
        (client / "Cargo.toml").write_text(manifest, encoding="utf-8")
        shutil.copyfile(ROOT / "Cargo.lock", client / "Cargo.lock")
        documents = [client / path / "README.md"]
        if name == "helixdraw":
            documents.extend(root / "docs" / f"{guide}.md"
                             for guide in ("DRAWING", "TYPESETTING", "OUTPUT", "RASTER"))
        for document in documents:
            for index, code in enumerate(examples(document), 1):
                binary = f"{document.stem.lower()}_{index}"
                print(f"Running {name}/{document.name} example {index}", flush=True)
                (client / f"src/bin/{binary}.rs").write_text(code, encoding="utf-8")
                cargo = ["cargo", "run", "--offline", "--quiet", "--target-dir", str(target),
                         "--bin", binary]
                if document.name == "RASTER.md":
                    cargo.extend(["--features", "helixdraw/png"])
                subprocess.run(cargo, cwd=client, check=True, stdout=subprocess.DEVNULL)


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
        check_consumers(root, Path(tmp) / "target")


if __name__ == "__main__":
    main()
