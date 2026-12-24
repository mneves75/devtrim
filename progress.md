# Progress — 0.25.3

**In production since 2026-12-24.** PRs [#164](https://github.com/mneves75/devtrim/pull/164) and
[#167](https://github.com/mneves75/devtrim/pull/167) shipped as
[v0.25.3](https://github.com/mneves75/devtrim/releases/tag/v0.25.3) at `2b74b4b`.
Homebrew installs the verified release. See [release checks](tests.json),
[what the audit found](plans/027-0.25.2-audit.md) and [production history](MEMORY.md).

- `explain` answers again for a path below a folder it cannot list (D-28).
- The last check before a removal looks for the owning repository again, so a checkout
  created meanwhile is respected (D-30).
- `plan_digest` covers each item's project, and a refused digest no longer prints the
  new one (D-31).
- `growth --record` keeps the old history when it could not read the new one (D-29).
- 0.25.2 was tagged but never published: its production run stopped at the incident
  ledger. `scripts/release.sh` now refuses to tag in that state.

## Previous release (0.25.1)

Released on 2026-12-23. [PR #157](https://github.com/mneves75/devtrim/pull/157)
shipped as [v0.25.1](https://github.com/mneves75/devtrim/releases/tag/v0.25.1)
at `92193d7`.

- A `DISK_SPACE_KEEP` entry at the checkout root protects that checkout’s
  `node_modules` and build artifacts. CLI and MCP explanations show its path.
- Actionable, error-free JSON previews of `clean`, `purge` and `free` return
  `plan_digest`. Use `--expect-digest` to stop if the reviewed plan changes.

## Previous release (0.25.0)

Released on 2026-12-22 as `v0.25.0` on `a23e94a`, from PRs #161 and
#162. See [scope](plans/026-0.25-hillclimb.md) and [measurements](docs/performance.md).

- **Dependencies:** everything at least seven days old is updated. Newer versions
  wait for their week.
- **CI:** pull requests, `main` and releases run one shared set of gates.
- **Scan:** costs what it did in 0.24.0. A single Git query per repository was
  cheaper but could write to a sparse repository, so it was taken out.
- **Settings:** a busy home folder no longer makes devtrim refuse to start (D-25).
- **Site and dashboard:** nothing moves on a slow connection, only translated
  parts say they are Portuguese, and the videos are 54% smaller.
- **Desktop window:** late replies, missing data and refused applies are shown for
  what they are. No hosted job builds this crate; its checks run locally.
- **TUI and growth:** the Portuguese footer fits 64 columns (D-26); a failed
  `growth --record` leaves nothing behind (D-27).
- **Test harness:** killing a TUI session that still had unread output hung
  forever on macOS. The terminal now closes first.
