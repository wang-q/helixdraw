#!/usr/bin/env python3
"""Rebuild the twelve printable ASCII subsets used by HelixDraw.

The regular and bold sans-serif and serif cuts come from the installed
Noto Sans SC and Noto Serif SC variable fonts. The italic cuts come from
Arimo and Tinos and are cached under out/fonts on first use. Liberation
Mono 2.1.5 supplies outlines for the fixed-width grid. Its derivatives
retain the established Hxs Mono family name for embedded documents.
"""

from __future__ import annotations

import argparse
import tempfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FONT_DIR = ROOT / "crates/helixdraw-ir/assets/fonts"
CACHE_DIR = ROOT / "out" / "fonts"
WINDOWS_FONTS = Path(r"C:\Windows\Fonts")

ASCII = "".join(chr(code) for code in range(0x20, 0x7F))

GOOGLE_FONTS = "https://api.github.com/repos/google/fonts/contents/ofl"
ARIMO_ITALIC = f"{GOOGLE_FONTS}/arimo/Arimo-Italic%5Bwght%5D.ttf"

# output name, source (a path, or a URL fetched into the cache), weight to pin
# Liberation Mono 2.1.5 supplies SVG outlines on the Courier grid.
MONO_DIR = Path("/usr/share/fonts/truetype/liberation")
FACES = (
    ("HxsMono-ascii.ttf", MONO_DIR / "LiberationMono-Regular.ttf", None),
    ("HxsMono-ascii-bold.ttf", MONO_DIR / "LiberationMono-Bold.ttf", None),
    ("HxsMono-ascii-italic.ttf", MONO_DIR / "LiberationMono-Italic.ttf", None),
    ("HxsMono-ascii-bold-italic.ttf", MONO_DIR / "LiberationMono-BoldItalic.ttf", None),
    ("NotoSansSC-ascii.ttf", WINDOWS_FONTS / "NotoSansSC-VF.ttf", None),
    ("NotoSansSC-ascii-bold.ttf", WINDOWS_FONTS / "NotoSansSC-VF.ttf", 700),
    ("NotoSerifSC-ascii.ttf", WINDOWS_FONTS / "NotoSerifSC-VF.ttf", None),
    ("NotoSerifSC-ascii-bold.ttf", WINDOWS_FONTS / "NotoSerifSC-VF.ttf", 700),
    ("Arimo-ascii-italic.ttf", ARIMO_ITALIC, 400),
    ("Arimo-ascii-bold-italic.ttf", ARIMO_ITALIC, 700),
    ("Tinos-ascii-italic.ttf", f"{GOOGLE_FONTS}/tinos/Tinos-Italic.ttf", None),
    (
        "Tinos-ascii-bold-italic.ttf",
        f"{GOOGLE_FONTS}/tinos/Tinos-BoldItalic.ttf",
        None,
    ),
)


def fetch(url: str) -> Path:
    """Download `url` into the cache once, and give back the local path.

    These are raw file bytes behind GitHub's contents API, which wants the
    `Accept` header below. The `raw.githubusercontent.com` address would be the
    shorter way to ask, and it is the one that a proxy is most likely to cut.
    """
    stem = url.rsplit("/", 1)[-1].split("%5B")[0]
    cached = CACHE_DIR / f"{Path(stem).stem}.ttf"
    if cached.exists():
        return cached
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    request = urllib.request.Request(
        url,
        headers={
            "Accept": "application/vnd.github.raw",
            "User-Agent": "helixdraw-make-font-subset",
        },
    )
    with urllib.request.urlopen(request) as response:
        cached.write_bytes(response.read())
    print(f"fetched {cached.relative_to(ROOT)}")
    return cached


def cut(output: Path, source: Path | str, weight: int | None) -> int:
    try:
        from fontTools import subset
        from fontTools.varLib.instancer import instantiateVariableFont
    except ModuleNotFoundError as error:
        if error.name != "fontTools":
            raise
        print("Rebuilding subsets requires fontTools. Use --list to inspect the sources.")
        return 1

    name = output.name
    path = source if isinstance(source, Path) else fetch(source)
    if not path.exists():
        print(f"missing source font for {name}: {path}")
        return 1

    options = subset.Options()
    options.layout_features = ["*"]
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.recalc_bounds = True
    options.drop_tables += ["DSIG"]

    font = subset.load_font(str(path), options)
    if weight is not None:
        instantiateVariableFont(font, {"wght": weight}, inplace=True)
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(text=ASCII)
    if name.startswith("HxsMono-"):
        options.drop_tables.append("FFTM")
    subsetter.subset(font)
    if name.startswith("HxsMono-"):
        # Rename derivatives while retaining the original legal notices.
        for record in font["name"].names:
            if record.nameID in (1, 3, 4, 6, 16, 18, 21):
                renamed = record.toUnicode().replace("Liberation", "Hxs")
                record.string = renamed.encode(record.getEncoding())

    cmap = font.getBestCmap() or {}
    hmtx = font["hmtx"]
    missing = [
        ch
        for ch in ASCII
        if cmap.get(ord(ch)) is None or cmap[ord(ch)] not in hmtx.metrics
    ]
    if missing:
        print(f"{name}: {len(missing)} characters have no glyph in the source font: {missing!r}")
        return 1
    subset.save_font(font, str(output), options)
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "names",
        nargs="*",
        help="cuts to rebuild (default: all twelve)",
    )
    parser.add_argument("--list", action="store_true", help="print the names and stop")
    args = parser.parse_args()

    if args.list:
        for name, source, weight in FACES:
            print(f"{name:<30} {weight if weight is not None else '-':<4} {source}")
        return 0

    wanted = set(args.names)
    stems = {Path(name).stem for name, _, _ in FACES}
    unknown = wanted - stems
    if unknown:
        print(f"no such cut: {', '.join(sorted(unknown))}")
        return 1

    # Validate every selected cut before replacing any bundled font.
    selected = [face for face in FACES if not wanted or Path(face[0]).stem in wanted]
    FONT_DIR.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=FONT_DIR) as temporary:
        for name, source, weight in selected:
            code = cut(Path(temporary) / name, source, weight)
            if code:
                return code
        for name, _, _ in selected:
            output = FONT_DIR / name
            (Path(temporary) / name).replace(output)
            print(f"{output} ({output.stat().st_size:,} bytes, {len(ASCII)} characters)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
