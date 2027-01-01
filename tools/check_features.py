"""Check that the drawing components remain independent of language frontends."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent.parent


IR = "helixdraw-ir"
GEOMETRY = "helixdraw-geometry"
TYPESET = "helixdraw-typeset"
RENDER = "helixdraw-render"
SIBLINGS = {
    IR: set(),
    GEOMETRY: {IR},
    TYPESET: {IR},
    RENDER: {IR, GEOMETRY},
    "helixdraw": {IR, GEOMETRY, TYPESET, RENDER},
}


def workspace():
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--no-deps", "--format-version", "1",
    ], cwd=ROOT))
    return {package["name"]: package for package in metadata["packages"]}


def check_workspace(members):
    if members.keys() != SIBLINGS.keys():
        raise SystemExit(f"Unexpected workspace members: {sorted(members)}")
    version = members["helixdraw"]["version"]
    for name, package in members.items():
        if package["version"] != version:
            raise SystemExit(f"{name} is out of sync with helixdraw {version}")
        direct = set()
        for dep in package["dependencies"]:
            target = dep["name"]
            if target not in members:
                if target.startswith(("helix", "ratex-")):
                    raise SystemExit(f"Unexpected dependency for {name}: {target}")
                continue
            path = Path(members[target]["manifest_path"]).parent
            if dep.get("path") != str(path) or dep["req"] != f"={version}":
                raise SystemExit(f"{name} must use local {target} at exactly {version}")
            if dep["kind"] is None:
                direct.add(target)
        if direct != SIBLINGS[name]:
            diff = sorted(direct ^ SIBLINGS[name])
            raise SystemExit(f"Incorrect direct dependencies for {name}: {diff}")


def packages(name, *options):
    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "--edges", "normal", "--prefix", "none",
        "--format", "{p}", "--target", "all", "-p", name, *options,
    ], cwd=ROOT, text=True)
    return {line.split()[0] for line in tree.splitlines() if line.strip()}


def main():
    check_workspace(workspace())
    ir = {IR, "ttf-parser"}
    for name in (IR, GEOMETRY, TYPESET):
        actual = packages(name)
        if actual != ir | {name}:
            raise SystemExit(f"Unexpected dependencies for {name}: {sorted(actual)}")

    raster = {"tiny-skia", "png", "flate2", "unicode-width"}
    for name in (RENDER, "helixdraw"):
        expected = SIBLINGS[name] | {name}
        for options in ([], ["--features", "png"]):
            actual = packages(name, *options)
            siblings = {p for p in actual if p.startswith(("helix", "ratex-"))}
            if siblings != expected:
                raise SystemExit(f"Unexpected drawing or frontend packages for {name}: {sorted(siblings)}")
            if actual & raster != (raster if options else set()):
                raise SystemExit(f"Unexpected raster dependencies for {name} {options}: {sorted(actual & raster)}")


if __name__ == "__main__":
    main()
