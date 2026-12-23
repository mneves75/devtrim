# Progress — 0.25.0

**In production since 2026-12-22**: `v0.25.0` on `a23e94a`, from PRs #161 and
#162; Homebrew and the site are updated. The scope and what was left out are in
`plans/026-0.25-hillclimb.md`; the numbers are in `docs/performance.md`; the
status of each check is in `tests.json`.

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
