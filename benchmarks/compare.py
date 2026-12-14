"""Compare verified line results and warm-cache wall time on synthetic text."""

import argparse
import json
import os
import platform
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


LINE_WIDTH = 128
LINES_PER_BLOCK = 4096
BLOCKS = 256
FILL = b"INFO synthetic service request completed successfully "


def fixture(root):
    tree = root / "tree"
    tree.mkdir()
    line = FILL.ljust(LINE_WIDTH - 1) + b"\n"
    baseline = line * LINES_PER_BLOCK
    with (root / "single.log").open("wb") as single:
        for block in range(BLOCKS):
            shard = tree / f"shard-{block // 8:02}"
            shard.mkdir(exist_ok=True)
            needle = f"ERROR synthetic marker request_id=Q{block:06} timeout".encode()
            marked_line = needle.ljust(LINE_WIDTH - 1) + b"\n"
            ordinal = block * 3 % LINES_PER_BLOCK * LINE_WIDTH
            data = baseline[:ordinal] + marked_line + baseline[ordinal + LINE_WIDTH:]
            single.write(data)
            (shard / f"service-{block:03}.log").write_bytes(data)


def commands(executables, pattern, target, literal, recursive):
    return {
        "grepwiz": [executables["grepwiz"], *(["-F"] if literal else []), "--", pattern, target],
        "rg": [executables["rg"], "--no-config", "--color", "never", "--no-heading",
               "--with-filename", "--line-number", "--crlf", *(["-F"] if literal else []),
               "--", pattern, target],
        "grep": [executables["grep"], "-Hn", "-F" if literal else "-E",
                 *(["-r"] if recursive else []), "--", pattern, target],
    }


def benchmark(root, runs, executables):
    cases = (
        ("single-literal", "synthetic marker", "single.log", True, False),
        ("single-regex", r"request_id=Q[0-9]{6} timeout *$", "single.log", False, False),
        ("tree-literal", "synthetic marker", "tree", True, True),
        ("tree-regex", r"request_id=Q[0-9]{6} timeout *$", "tree", False, True),
    )
    env = dict(os.environ, LC_ALL="C")
    results = []
    for name, pattern, target, literal, recursive in cases:
        apps = commands(executables, pattern, target, literal, recursive)
        verified = {}
        for tool, command in apps.items():
            output = subprocess.check_output(command, cwd=root, env=env)
            verified[tool] = sorted(output.replace(b"\\", b"/").splitlines())
        expected = verified["grepwiz"]
        if len(expected) != BLOCKS or any(lines != expected for lines in verified.values()):
            raise RuntimeError(f"{name} output mismatch: {[(k, len(v)) for k, v in verified.items()]}")

        samples = {tool: [] for tool in apps}
        order = list(apps.items())
        for repetition in range(runs):
            offset = repetition % len(order)
            for tool, command in order[offset:] + order[:offset]:
                start = time.perf_counter()
                subprocess.run(command, cwd=root, env=env, stdout=subprocess.DEVNULL, check=True)
                samples[tool].append(round((time.perf_counter() - start) * 1000, 3))
        results.append({
            "case": name,
            "bytes_searched": LINE_WIDTH * LINES_PER_BLOCK * BLOCKS,
            "matching_lines_verified_equal": len(expected),
            "command_arguments": {tool: command[1:] for tool, command in apps.items()},
            "median_ms": {tool: statistics.median(values) for tool, values in samples.items()},
            "samples_ms": samples,
        })
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--grepwiz", required=True, type=Path)
    parser.add_argument("--rg", default="rg")
    parser.add_argument("--grep", default="grep")
    parser.add_argument("--runs", type=int, default=9)
    parser.add_argument("--machine", help="Optional public CPU and storage description for the receipt")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    executables = {"grepwiz": str(args.grepwiz.resolve()), "rg": args.rg, "grep": args.grep}
    versions = {
        name: subprocess.check_output([exe, "--version"], encoding="utf-8").splitlines()[0]
        for name, exe in executables.items()
    }
    with tempfile.TemporaryDirectory(prefix="grepwiz-bench-") as temp:
        root = Path(temp)
        fixture(root)
        results = benchmark(root, args.runs, executables)
    print(json.dumps({
        "platform": platform.platform(),
        "machine": args.machine or platform.processor(),
        "logical_cpus": os.cpu_count(),
        "versions": versions,
        "runs_per_tool_per_case": args.runs,
        "metric": "Warm-cache subprocess wall time, stdout redirected to null",
        "results": results,
    }, indent=2))


if __name__ == "__main__":
    main()
