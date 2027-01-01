"""Summarize cargo-llvm-cov JSON by library source directory."""
import json
from pathlib import Path
import sys

from check_features import ROOT, SIBLINGS


def table(files):
    rows = [
        "## Library line coverage",
        "",
        "| Package | Covered | Missed | Coverage |",
        "| --- | ---: | ---: | ---: |",
    ]
    total = covered = 0
    for name in sorted(SIBLINGS):
        package = ROOT if name == "helixdraw" else ROOT / "crates" / name
        lines = [
            entry["summary"]["lines"] for entry in files
            if (ROOT / entry["filename"]).is_relative_to(package / "src")
        ]
        count = sum(item["count"] for item in lines)
        if not count:
            raise ValueError(f"No measured source lines for {name}")
        hits = sum(item["covered"] for item in lines)
        rows.append(f"| {name} | {hits} | {count - hits} | {hits / count:.2%} |")
        total += count
        covered += hits
    rows.append(f"| Workspace | {covered} | {total - covered} | {covered / total:.2%} |")
    return "\n".join(rows)


if __name__ == "__main__":
    report = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    print(table(report["data"][0]["files"]))
