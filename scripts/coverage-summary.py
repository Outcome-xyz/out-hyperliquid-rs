"""Summarize LLVM line counts for the three SDK libraries as Markdown."""

import json
from pathlib import Path
import sys

root = Path(__file__).resolve().parents[1]
totals = {name: [0, 0] for name in ("hip", "hip3", "hip4")}
for unit in json.load(sys.stdin)["data"]:
    for source in unit["files"]:
        path = Path(source["filename"]).resolve()
        for name, counts in totals.items():
            if path.is_relative_to(root / "crates" / name / "src"):
                lines = source["summary"]["lines"]
                counts[0] += lines["covered"]
                counts[1] += lines["count"]
                break

print("| SDK crate | Covered lines | Line coverage |")
print("| --- | ---: | ---: |")
for name, (covered, count) in totals.items():
    if not count:
        sys.exit(f"No measured source lines for outcome-{name}")
    print(f"| outcome-{name} | {covered}/{count} | {covered / count:.1%} |")
