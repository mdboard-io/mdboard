#!/usr/bin/env python3
"""Generate a synthetic mdBoard board for the scale benchmark.

usage: generate.py <fixture> <destination> <cards>

Creates `<destination>` from the fixture and adds `cards` proposal cards plus
two valid non-transition events per card.
"""

import os
import shutil
import subprocess
import sys

CARD = """---
id: "#{card}"
kind: proposal
state: draft
title: "Synthetic card {card}"
creator: owner
initiator: owner
created_at: 2026-01-01T00:00:00Z
updated_at: 2026-01-01T00:00:00Z
---

## Intent

Synthetic card for the board-scale benchmark.
"""

EVENT = """---
id: E-bench-{card}-{seq}
at: 2026-01-01T00:00:00Z
action: estimate
card: '#{card}'
from: null
to: null
actor: agent
executor: agent
authorised_by: null
authorization: null
reason: null
commit: null
metadata: {{}}
---
"""


def main() -> int:
    if len(sys.argv) != 4:
        print("usage: generate.py <fixture> <destination> <cards>", file=sys.stderr)
        return 2
    fixture, destination, count = sys.argv[1], sys.argv[2], int(sys.argv[3])
    if os.path.exists(destination):
        shutil.rmtree(destination)
    shutil.copytree(fixture, destination)
    # Write commands require an open upstream iteration held by the agent.
    with open(
        os.path.join(destination, ".mdboard", "upstream.md"), "w", encoding="utf-8"
    ) as handle:
        handle.write(
            "---\n"
            "iteration: 1\n"
            "status: open\n"
            "base: HEAD\n"
            "writer: agent\n"
            "lease_expires: 2099-01-01T00:00:00Z\n"
            "started_at: 2026-01-01T00:00:00Z\n"
            "---\n"
        )
    cards = os.path.join(destination, ".mdboard", "cards")
    events = os.path.join(destination, ".mdboard", "events")
    os.makedirs(events, exist_ok=True)
    for index in range(count):
        card = 1000 + index
        with open(os.path.join(cards, f"{card}.md"), "w", encoding="utf-8") as handle:
            handle.write(CARD.format(card=card))
        for seq in range(2):
            with open(
                os.path.join(events, f"E-bench-{card}-{seq}.md"),
                "w",
                encoding="utf-8",
            ) as handle:
                handle.write(EVENT.format(card=card, seq=seq))
    print(f"{destination}: {count} cards, {count * 2} events")
    # Write commands run the branch guard, so give the fixture a clean upstream
    # commit on the configured upstream branch (`main` in the minimal fixture).
    for command in (
        ["git", "-C", destination, "init", "-q", "-b", "main"],
        ["git", "-C", destination, "config", "user.name", "Bench"],
        ["git", "-C", destination, "config", "user.email", "bench@example.com"],
        ["git", "-C", destination, "add", "-A"],
        ["git", "-C", destination, "commit", "-qm", "benchmark fixture"],
    ):
        subprocess.run(command, check=True, capture_output=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
