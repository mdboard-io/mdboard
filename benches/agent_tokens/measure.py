#!/usr/bin/env python3
"""Measure the agent-facing byte cost of mdBoard output and assert the caps.

Run against a board shaped like the live one (about twenty active batches and
pending handover meetings), because the caps are only meaningful when those
lists are present:

    python3 benches/agent_tokens/measure.py --root . --assert

The byte counts are a token proxy (about four bytes per token); the caps are
the acceptance limits from card #1325.
"""
import argparse
import subprocess
import sys
from pathlib import Path

CAPS = {
    "context --compact": 600,
    "brief --compact": 600,
    "runbook --section batch-execution": 1024,
    "compact loop": 3584,
}


def run(binary, root, *args):
    result = subprocess.run(
        [binary, "--root", str(root), *args],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        print(f"error: mdboard {' '.join(args)}: {result.stderr}", file=sys.stderr)
        sys.exit(1)
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, help="board root to measure")
    parser.add_argument(
        "--bin",
        default="target/release/mdboard",
        help="mdboard binary (default: target/release/mdboard)",
    )
    parser.add_argument(
        "--card",
        help="card id for the actions/history part of the loop",
    )
    parser.add_argument(
        "--assert",
        action="store_true",
        dest="assert_caps",
        help="exit non-zero when a cap is exceeded",
    )
    args = parser.parse_args()
    root = Path(args.root).resolve()
    binary = str(Path(args.bin).resolve())

    measurements = {}
    for label, argv in [
        ("runbook", ("runbook",)),
        ("runbook --section authority", ("runbook", "--section", "authority")),
        (
            "runbook --section batch-execution",
            ("runbook", "--section", "batch-execution"),
        ),
        ("context", ("context",)),
        ("context --compact", ("context", "--compact")),
        ("brief", ("brief",)),
        ("brief --compact", ("brief", "--compact")),
    ]:
        measurements[label] = len(run(binary, root, *argv).encode())

    loop = (
        measurements["runbook --section authority"]
        + measurements["runbook --section batch-execution"]
        + measurements["context --compact"]
        + measurements["brief --compact"]
    )
    if args.card:
        measurements["actions"] = len(run(binary, root, "actions", args.card).encode())
        measurements["history -n 5"] = len(
            run(binary, root, "history", args.card, "-n", "5").encode()
        )
        loop += measurements["actions"] + measurements["history -n 5"]
    measurements["compact loop"] = loop

    print(f"{'surface':<40}{'bytes':>8}{'cap':>8}")
    for name, value in measurements.items():
        cap = CAPS.get(name)
        print(f"{name:<40}{value:>8}{(cap if cap else '-'):>8}")

    if args.assert_caps:
        failures = [
            f"{name}: {measurements[name]} > {cap}"
            for name, cap in CAPS.items()
            if measurements[name] > cap
        ]
        if failures:
            print("agent token caps exceeded:", file=sys.stderr)
            for failure in failures:
                print(f"  {failure}", file=sys.stderr)
            sys.exit(1)
        print("agent token caps met")


if __name__ == "__main__":
    main()
