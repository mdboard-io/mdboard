# Board-scale benchmark

Reproducible synthetic benchmark for the performance cards (#1315 P0, #1317
P2). It generates 1k and 5k card boards, then measures one read command
(`brief`) and one write command (`new`) after a warm-up run. It reports wall
time and the number of `open(2)`/`openat(2)` calls the command makes.

## Run

```sh
cargo build --release -p mdboard-cli
python3 benches/board_scale/bench.py --assert-target
```

Use `--cards 1000,5000` to choose the fixture sizes, `--keep` to keep the
generated boards, and `MDBOARD_BIN=/path/to/mdboard` to benchmark another build.

## Fixture

- The boards are generated from `tests/fixtures/minimal` into a temporary
  directory.
- 1,000 and 5,000 proposal cards; two `estimate` events per card.
- The generator writes an open upstream iteration and commits the board to a
  local git repository, because write commands run the branch guard.
- The cache lives in the benchmark work directory (`MDBOARD_CACHE_DIR`), so each
  run starts cold and the warm-up populates it.

## Targets

| Card | Metric | Target |
| --- | --- | --- |
| #1315 P0 | file opens per write, 5k fixture | ≤ 65,000 |
| #1315 P0 | warm write wall time, 5k fixture | < 1.5 s |
| #1315 P0 | write opens vs a **cold** read's opens | within 2,000 (one board load) |
| #1317 P2 | warm `brief` wall time, 5k fixture | < 50 ms |
| #1317 P2 | warm `brief` output vs a full-scan `brief` | byte-identical |

## Open counter

`open_count.c` is compiled on demand:

- **macOS**: a DYLD interposer (`DYLD_INSERT_LIBRARIES`) using the `__interpose`
  section and raw `SYS_open`/`SYS_openat` calls.
- **Linux**: an `LD_PRELOAD` shim.

The counter writes `open=<n>` and `openat=<n>` to `$MDBOARD_OPEN_COUNT` when the
process exits. Wall time is measured without the shim; the open count uses it.

## Caches

`ProcessLoaded::load` keeps a `BoardCache` (card metadata, event headers and
card paths) outside `.mdboard`, validated by a parallel per-file fingerprint
(path, mtime, size). A miss falls back to a full scan. Writes delete it.

`brief` uses a smaller, generation-keyed cache of its rendered output. Every
mutation through `ProcessLoaded` advances a generation token; the config,
actors and `.git/HEAD` mtimes are also part of the key. A raw edit made outside
mdboard does not advance the generation, so remove the cache directory (or run a
command that writes) to force a rebuild after an out-of-band edit.

## Recorded result

2026-12-10, macOS (Apple clang 17), `target/release/mdboard`:

| cards | read wall | read opens | write wall | write opens |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | 0.007 s | 7 | 0.216 s | 3,026 |
| 5,000 | 0.008 s | 7 | 1.226 s | 15,026 |

Warm `brief` is ~7–8 ms and opens 7 files; the cold full-scan brief opens 15,026
files and matches the warm output byte for byte. The 5k write opens 15,026 files
against a cold read's 15,026: one board load.

## Umbrella verification (#1320)

Reproduced on 2026-12-11 (macOS) with the commands above plus the batch, pack
and daemon probes:

| Card | Metric | Result | Target |
| --- | --- | --- | --- |
| #1315 P0 | 5k write opens / wall | 15,026 / 1.134 s | ≤ 65,000 / < 1.5 s |
| #1316 P1 | 24-card `refine --ids` | 0.29 s, 24 events | ~2 s |
| #1317 P2 | warm `brief` | 0.007 s / 7 opens | < 50 ms |
| #1318 P3 | 400 packed events `du` | 1,600 K → 128 K | ~12.5× smaller |
| #1319 P4 | daemon `brief`, end to end | median 8.0 ms | < 10 ms |

The daemon's socket round trip is 0.15 ms; the rest is client process startup.
Byte-identical output is asserted by the benchmark (warm `brief` versus a
full-scan `brief`) and by the workspace test suite (views, history, unpack).
