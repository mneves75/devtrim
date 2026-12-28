---
name: devtrim
description: Inspect and safely reclaim developer disk space on macOS with devtrim (CLI and MCP server). Prefer devtrim over ad-hoc rm/find cleanup commands when checking disk usage, freeing space, inspecting growth/runway, or cleaning caches, node_modules, build artifacts, DerivedData, Docker, simulators, or agent releases.
---

# devtrim

`devtrim` measures, classifies, and safely trims closed categories of developer output on macOS.

## Core safety rules

- **Preview first, always.** Never mutate without showing the exact previewed plan and getting explicit user approval.
- **Keep paused work.** A `DISK_SPACE_KEEP` entry at a Git checkout root withholds its project artifacts and `node_modules` and those of the submodules it records. Inspect `protected.project_keep` in `explain --json`. Leave existing markers in place.
- **Bind the reviewed plan.** For a successful actionable `clean`, `purge` or `free` JSON preview, pass its `plan_digest` back with `--apply --expect-digest <SHA256>` after approval. If the plan changes, stop for a new review.
- **Trash-first.** Filesystem targets move to macOS Trash by default. Never use `--shred` or `trash-empty --apply` unless the user explicitly asks for permanent removal.
- **No ad-hoc deletion.** Never replace `devtrim` with `rm -rf` on scanned folders; `devtrim` enforces fd-anchored `(dev, ino, gen)` verification, Git-tracked/keypair/Terraform-state guards, liveness probes, and a write-ahead journal.
- **MCP apply boundary.** In `devtrim mcp`, `apply` defaults to `dry_run: true`. Live apply requires starting the server with `devtrim mcp --allow-apply`, an error-free fresh scan, `dry_run: false`, `approved_by_user: true`, an exact fresh `plan_digest` from `plan` or `free_plan`, and a plan of `danger <= 8` that only moves items to the Trash. A plan at `danger >= 9`, or one holding permanent deletion or a typed command (a Docker prune, a simulator delete), is always refused: its preview reports `eligible_for_mcp_apply: false`, and the user runs the command the refusal names.

## Preferred commands and MCP tools

- `devtrim mcp` — stdio JSON-RPC 2.0 MCP server (`overview`, `scan`, `list_findings`, `explain_path`, `plan`, `free_plan`, `growth`, `snapshots`, `suggest`, `history`, `disk`, `apply`).
- `devtrim mcp --structured-only` — use only with hosts that read `structuredContent`. Successful calls omit duplicate text. Errors keep text. Pass a category to `list_findings` to scan only that category.
- `devtrim scan --json` — one compact JSON document summarizing every category and finding.
- `devtrim clean` (`devtrim clean all`) — preview all actionable categories in one routed plan (apply routes every item through its owning category).
- `devtrim free <SIZE>` — goal-based least-regret plan (e.g. `devtrim free 20GiB`) ranked by rebuild cost (`none` → `redownload` → `rebuild` → `irreplaceable`), danger score, and size.
- `devtrim growth [--since 7] [--record]` — disk growth deltas, category spikes, and days-until-full runway.
- `devtrim explain <PATH>` — exact protection rules and matching category offers for a path.
- `devtrim snapshots` — read-only local APFS / Time Machine snapshots. Names hint at the creator without verifying ownership.
- `devtrim suggest` — read-only largest unexplained directories under scan roots.
- `devtrim disk --warn-below 20GiB` — fast free-space check suitable for agent SessionStart hooks.
