#!/usr/bin/env python3
"""Board-scale benchmark: wall time and open(2) counts for mdBoard commands.

Generates 1k and 5k card boards (two events per card) and measures a read
command (`brief`) and a write command (`new`) after a warm-up run. On macOS the
open counter is a DYLD interposer; on Linux it is an LD_PRELOAD shim.

    python3 benches/board_scale/bench.py --assert-target

The large-fixture write target is <= 65,000 opens and < 1.5 s warm.
"""

import argparse
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
FIXTURE = os.path.join(ROOT, "tests", "fixtures", "minimal")
DEFAULT_BIN = os.path.join(ROOT, "target", "release", "mdboard")
TARGET_OPENS = 65_000
TARGET_WALL = 1.5


def compile_shim(work: str) -> str:
    source = os.path.join(HERE, "open_count.c")
    if platform.system() == "Darwin":
        output = os.path.join(work, "libopencount.dylib")
        command = [
            "cc",
            "-dynamiclib",
            "-O2",
            "-Wno-deprecated-declarations",
            "-o",
            output,
            source,
        ]
    else:
        output = os.path.join(work, "libopencount.so")
        command = ["cc", "-shared", "-fPIC", "-O2", "-o", output, source]
    subprocess.run(command, check=True)
    return output


def generate(work: str, cards: int) -> str:
    destination = os.path.join(work, f"board-{cards}")
    subprocess.run(
        [
            sys.executable,
            os.path.join(HERE, "generate.py"),
            FIXTURE,
            destination,
            str(cards),
        ],
        check=True,
    )
    return destination


def run_once(board, binary, work, label, args, shim=None):
    count_path = os.path.join(work, f"count-{label}.txt")
    if os.path.exists(count_path):
        os.unlink(count_path)
    env = dict(os.environ)
    env["MDBOARD_OFFLINE"] = "1"
    # Keep the cache in the benchmark work dir: the platform cache dir may be
    # read-only in sandboxes, and the work dir is removed afterwards.
    env["MDBOARD_CACHE_DIR"] = os.path.join(work, "cache")
    if shim is not None:
        env["MDBOARD_OPEN_COUNT"] = count_path
        if platform.system() == "Darwin":
            env["DYLD_INSERT_LIBRARIES"] = shim
        else:
            env["LD_PRELOAD"] = shim
    started = time.perf_counter()
    result = subprocess.run(
        [binary, *args], cwd=board, env=env, capture_output=True, text=True
    )
    elapsed = time.perf_counter() - started
    if result.returncode != 0:
        sys.exit(f"{label} failed ({result.returncode}):\n{result.stderr}")
    counts = {"open": 0, "openat": 0}
    if shim is not None and os.path.exists(count_path):
        with open(count_path, encoding="utf-8") as handle:
            for line in handle:
                key, _, value = line.strip().partition("=")
                if key in counts:
                    counts[key] = int(value)
    return elapsed, counts, result.stdout


def measure(board, binary, shim, work, label, args):
    # Wall time is measured without the syscall shim; the open count needs it.
    run_once(board, binary, work, f"{label}-warmup", args)
    wall, _, text = run_once(board, binary, work, f"{label}-wall", args)
    _, counts, _ = run_once(board, binary, work, f"{label}-count", args, shim)
    return wall, counts, text


def cold_output(board, binary, work, label, args, shim):
    """Run with a fresh cache directory to capture the full-scan output and opens."""
    count_path = os.path.join(work, f"count-cold-{label}.txt")
    if os.path.exists(count_path):
        os.unlink(count_path)
    env = dict(os.environ)
    env["MDBOARD_OFFLINE"] = "1"
    env["MDBOARD_CACHE_DIR"] = os.path.join(work, f"cold-{label}")
    env["MDBOARD_OPEN_COUNT"] = count_path
    if platform.system() == "Darwin":
        env["DYLD_INSERT_LIBRARIES"] = shim
    else:
        env["LD_PRELOAD"] = shim
    result = subprocess.run(
        [binary, *args], cwd=board, env=env, capture_output=True, text=True
    )
    if result.returncode != 0:
        sys.exit(f"{label} cold run failed:\n{result.stderr}")
    counts = {"open": 0, "openat": 0}
    if os.path.exists(count_path):
        with open(count_path, encoding="utf-8") as handle:
            for line in handle:
                key, _, value = line.strip().partition("=")
                if key in counts:
                    counts[key] = int(value)
    return result.stdout, counts["open"] + counts["openat"]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=os.environ.get("MDBOARD_BIN", DEFAULT_BIN))
    parser.add_argument(
        "--cards", default="1000,5000", help="comma separated card counts"
    )
    parser.add_argument(
        "--assert-target",
        action="store_true",
        help="fail when the large board misses the P0 target",
    )
    parser.add_argument("--keep", action="store_true", help="keep the generated boards")
    options = parser.parse_args()
    binary = os.path.abspath(options.binary)
    if not os.path.exists(binary):
        sys.exit(
            f"mdboard binary not found: {binary} "
            "(build with `cargo build --release -p mdboard-cli`)"
        )
    sizes = [int(value) for value in options.cards.split(",") if value]
    work = tempfile.mkdtemp(prefix="mdboard-bench-")
    shim = compile_shim(work)
    print(f"binary: {binary}")
    print(f"work:   {work}")
    print(
        f"{'cards':>6}  {'read wall':>10}  {'read opens':>11}  "
        f"{'write wall':>11}  {'write opens':>12}"
    )
    results = {}
    try:
        for cards in sizes:
            board = generate(work, cards)
            read_wall, read_counts, warm_text = measure(
                board, binary, shim, work, f"read-{cards}", ["brief"]
            )
            cold_text, cold_opens = cold_output(
                board, binary, work, f"read-{cards}", ["brief"], shim
            )
            identical = warm_text == cold_text
            write_wall, write_counts, _ = measure(
                board,
                binary,
                shim,
                work,
                f"write-{cards}",
                [
                    "--actor",
                    "agent",
                    "new",
                    "--kind",
                    "proposal",
                    f"Bench {cards}",
                    "--body",
                    "bench",
                ],
            )
            read_opens = read_counts["open"] + read_counts["openat"]
            write_opens = write_counts["open"] + write_counts["openat"]
            results[cards] = (read_wall, read_opens, write_wall, write_opens, identical)
            print(
                f"{cards:>6}  {read_wall:>10.3f}s  {read_opens:>11}  "
                f"{write_wall:>11.3f}s  {write_opens:>12}"
            )
        largest = max(sizes)
        _, _, write_wall, write_opens, _ = results[largest]
        print()
        print(
            f"target ({largest}-card write): <= {TARGET_OPENS} opens and "
            f"< {TARGET_WALL}s warm"
        )
        print(
            f"actual ({largest}-card write): {write_opens} opens, {write_wall:.3f}s"
        )
        if options.assert_target:
            failures = []
            if write_opens > TARGET_OPENS:
                failures.append(f"write opens {write_opens} > {TARGET_OPENS}")
            if write_wall >= TARGET_WALL:
                failures.append(f"write wall {write_wall:.3f}s >= {TARGET_WALL}s")
            read_opens = results[largest][1]
            if write_opens > cold_opens + 2000:
                failures.append(
                    f"write opened {write_opens} files vs a cold read's {cold_opens}: "
                    "more than one board load"
                )
            if read_wall >= 0.050:
                failures.append(f"warm brief {read_wall:.3f}s >= 0.050s")
            if not results[largest][4]:
                failures.append("warm brief output differs from a full-scan brief")
            if failures:
                sys.exit("benchmark target missed: " + "; ".join(failures))
            print("target met")
    finally:
        if options.keep:
            print(f"kept boards in {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
