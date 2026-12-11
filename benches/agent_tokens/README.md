# Agent token budget

`measure.py` prints the byte cost of the agent-facing mdBoard surfaces and,
with `--assert`, enforces the caps from card #1325. Bytes are a token proxy
(about four bytes per token).

Run it against a board shaped like the live one (about twenty active batches
and pending handover meetings), because the compact list caps only matter when
those lists are present:

```sh
python3 benches/agent_tokens/measure.py --root . --card '#1325' --assert
```

| Surface | Cap |
| --- | ---: |
| `context --compact` | 600 B |
| `brief --compact` | 600 B |
| `runbook --section batch-execution` | 1 KB |
| compact loop (authority + batch-execution + compact context/brief + actions + `history -n 5`) | 3.5 KB |

The default outputs (`runbook`, `context`, `brief`, `history`, `BOARD.md`,
`ROADMAP.md`) are unchanged and remain byte-identical to the long form; the
compact forms are opt-in. `--compact` with `--json` is rejected in phase 1.

Run it with `--bin target/debug/mdboard` while developing; the default is the
release binary.
