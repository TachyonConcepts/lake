"""Turns criterion's results in target/criterion into Markdown tables.

Usage: bench_summary.py "<machine description>"
"""

import json
import sys
from pathlib import Path

GROUPS = {
    "u8": "1000 × u8",
    "u64": "1000 × u64",
    "struct": "1000 × 24-byte struct",
    "str": "1000 short strings",
    "slice": "1000 slices of 1 to 16 × u32",
    "vector": "a vector of 1000 × u32, pushed one at a time",
    "list": "a linked list of 1000 nodes, built and walked",
    "response": "one HTTP response",
}
# Not arenas: the heap, for scale. They go last whatever their time.
SCALE = {"Box", "String", "Vec, reused"}


def results():
    for bench in Path("target/criterion").glob("**/new/benchmark.json"):
        info = json.loads(bench.read_text())
        estimates = json.loads((bench.parent / "estimates.json").read_text())
        yield info["group_id"], info["function_id"], estimates["median"]["point_estimate"]


def main():
    machine = sys.argv[1] if len(sys.argv) > 1 else "this machine"
    by_group = {}
    for group, name, ns in results():
        by_group.setdefault(group, []).append((ns, name))

    print(f"## Benchmarks on {machine}\n")
    print("Median nanoseconds per round, fastest first. If lake is not on top")
    print("somewhere, that is the proof otherwise. Please open an issue.\n")
    for group, title in GROUPS.items():
        rows = sorted(by_group.get(group, []))
        if not rows:
            continue
        rows = [r for r in rows if r[1] not in SCALE] + [r for r in rows if r[1] in SCALE]
        fastest = rows[0][0]
        print(f"### {title}\n")
        print("| | ns | vs fastest |")
        print("|---|---:|---:|")
        for ns, name in rows:
            if group == "response" and name == "String":
                label = "String, reused (for scale)"
            elif name == "Vec, reused":
                label = "Vec, reused (for scale)"
            elif name in SCALE:
                label = f"{name} (the heap, for scale)"
            elif name == "sea":
                label = "sea, grown to fit"
            else:
                label = name
            ratio = f"{ns / fastest:.2f}x"
            if name.startswith(("lake", "SmallLake", "sea")):
                print(f"| **{label}** | **{ns:.1f}** | {ratio} |")
            else:
                print(f"| {label} | {ns:.1f} | {ratio} |")
        print()


main()
