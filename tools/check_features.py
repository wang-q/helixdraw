"""Check that the drawing components remain independent of language frontends."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent.parent


def packages(name, *options):
    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "--edges", "normal", "--prefix", "none",
        "--format", "{p}", "-p", name, *options,
    ], cwd=ROOT, text=True)
    return {line.split()[0] for line in tree.splitlines() if line.strip()}


def main():
    ir = {"helixdraw-ir", "ttf-parser"}
    for name in ("helixdraw-ir", "helixdraw-geometry", "helixdraw-typeset"):
        actual = packages(name)
        if actual != ir | {name}:
            raise SystemExit(f"Unexpected dependencies for {name}: {sorted(actual)}")

    render = {"helixdraw-ir", "helixdraw-geometry", "helixdraw-render"}
    raster = {"tiny-skia", "png", "flate2", "unicode-width"}
    for name, expected in (
        ("helixdraw-render", render),
        ("helixdraw", render | {"helixdraw", "helixdraw-typeset"}),
    ):
        for options in ([], ["--features", "png"]):
            actual = packages(name, *options)
            siblings = {p for p in actual if p.startswith("helix")}
            if siblings != expected:
                raise SystemExit(f"Unexpected Helix packages for {name}: {sorted(siblings)}")
            if actual & raster != (raster if options else set()):
                raise SystemExit(f"Unexpected raster dependencies for {name} {options}: {sorted(actual & raster)}")


if __name__ == "__main__":
    main()
