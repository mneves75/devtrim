# devtrim 0.19.0 shipped — leftovers

## Goal
The owner's /goal (production deploy authorized) asked for several things:
- performance hillclimb;
- TLA+ state machines;
- bug-history property tests;
- implicit invariants;
- a security audit with fixes.

Then: bump the version and update every doc, commit, push and merge to main, tag, and ship to production. Finally clean up branches, worktrees and unused `.scratch` entries, and run `cargo clean`. Owner quote: "implement everything, I will not be in my computer, figure it out, decide what it is best ... finish work but me certain it is verified and working".

## Status
**Done:** v0.19.0 is in production and verified.

| Item | State |
|---|---|
| Tag `v0.19.0` | points at `7186f00e42011095ae008e9973bf3d972c2dc6e9` |
| Release | immutable, not a prerelease |
| Hosted release run | 46335422616, success |
| Homebrew | `devtrim 0.19.0` at `/opt/homebrew/bin/devtrim` |
| Site closeout PR #132 | squash-merged as `4893bac` |
| CI and pages-build-deployment on `4893bac` | success |

Cleanup already done:
- branch `chore/0.19.0-closeout` deleted, local and remote;
- `cargo clean` freed 50.6 GiB in `target` and 1.3 GiB in `fuzz/target`;
- the three handoffs parked in `.scratch/handoffs-hold` were restored to `docs/handoffs/`; they are still untracked and must never be committed.

Notifications already sent:
- Feynman report published privately: https://app.htmlgate.com/s/HeKQP1O3G1cf (`public: false` confirmed).
- MausBot notified (send-id `devtrim-0-19-0-shipped-20261129`, thread e872b611).
- The coordinator session berlin-os-ng-83 was answered "FEITO".

**Not done:**
- `devtrim purge --apply`. Its preview refused twice with `error: cannot verify build-process liveness: build processes kept changing while their working directories were read (5 lookups)`, because other sessions are building concurrently. Never applied.
- The owner decisions listed below.

## Decisions
- **Prod `release.sh` exited "hosted release workflow failed"** because `gh run watch` hit `connection reset by peer`. The run itself succeeded, so its post-watch steps were replayed by hand with `scratchpad/prod-post-watch.sh`: state check, `gh release verify`, checksum, attestation, `scripts/update-homebrew.sh 0.19.0`.
- **PR #132's `planted violations 4/4` failed once**, with `ERROR simulators/protect-apply: mutant test timed out`. That mutant reaches the runner's real `xcrun simctl`: 27 s at `7186f00`, over 120 s on this run. Only the failed job was rerun, and it passed. The hermetic fix (stub simctl in `ops::simulators::tests::configured_protect_skips_preview_and_refuses_apply_for_simulator_device`) is out of scope and not done.
- **`feat/0.19-formal` (5c3edae) and `feat/0.19-properties` (99be9bb)** refuse `git branch -d`. They are kept; `-D` is the owner's call.
- **`.scratch/npm-cache`** (2026-11-28) has unproven authorship, so it was kept and reported.
- **`tests.json` still says `target_version 0.18.0`.** It is plan 022's historical check record, not a stale label, so it was left alone.
- **Hands off other sessions' work:**
  - branches `perf/hillclimb`, `chore/rust-1.100` (worktree `/Users/mneves/dev/PROJETOS/devtrim-rust-1.100`), `ci/release-gate-timeout`, `fix/lsof-test-child-lifetime`, `test/prune-tests`;
  - the dependabot PRs.

## Dead ends
- **dcg blocks `mv`/`git branch -d` with shell variables** (`core.filesystem:mv-dynamic-path`). Use literal paths and literal branch names.
- **`cargo clean` failed with `Permission denied (os error 13)`** on fixtures under `target/` that are unreadable on purpose. Fix: `chmod -R u+rwX /Users/mneves/dev/PROJETOS/devtrim/target`, then `cargo clean`.

## Files
- `.scratch/security-gate/<sha>/`: gate records, kept permanently, never deleted. They now exist for `7186f00…`, `6ab78693…` and `4893bacd…`.
- `docs/incidents.md`: incidents D-12 to D-14 now carry commit `7186f00`.
- `tests/release_budget.rs` and `scripts/tests/planted-violations.py` (`TOTAL_DEADLINE_SECONDS = 7800`): the planted-violation budget.
- Session scratchpad, which may be gone after a reboot: `/private/tmp/claude-501/-Users-mneves-dev-PROJETOS-devtrim/6a6a19d2-1dd3-457a-9277-1fe4fe4b3dfd/scratchpad/`. It holds `gate-132.py`, `prod-post-watch.sh`, `feynman-0.19/` and `prod-verify/`.

## Verification
- `scripts/verify-live.sh 0.19.0` → `verify-live: all checks passed` (2026-11-30).
- `devtrim --version` → `devtrim 0.19.0`.
- `gh run list --commit 4893bacd270e30354930762fe4c561b1d434bd16` → CI success, pages-build-deployment success.

## Next steps
1. With the machine idle (no other session building), run `/opt/homebrew/bin/devtrim purge`. If the preview succeeds, run `/opt/homebrew/bin/devtrim purge --apply -y` and report the size moved and the exit status.
2. If the owner approves, run `git branch -D feat/0.19-formal feat/0.19-properties`.
3. If the owner approves, run `rm -rf /Users/mneves/dev/PROJETOS/devtrim/.scratch/npm-cache`.
4. Optionally, in a new branch and PR, make the `simulators/protect-apply` test hermetic: stub `xcrun simctl` so the mutant never reaches the real tool.

## Open questions
- Branch deletion: `-D` on the two feat branches.
- Removal of `.scratch/npm-cache`.
- Questions carried over from the release:
  - whether the CI planted shards should be required checks;
  - the Git 2.47 floor;
  - `process.rs:398`;
  - the stale `.gitleaksignore` waiver;
  - the `media/brag` lockfiles;
  - the `GIT_SHALLOW_FILE`-class variables;
  - the two Low findings from the audit.

## Standing instructions
- Replies in pt-BR, starting "Marcus,", with continuous narration.
- Never `htmlgate public`.
- No agent `Co-Authored-By` in commits.
- Conventional Commits, never amend.
- Never commit `docs/handoffs/*`.
- Gate record per exact commit before any merge, tag or deploy.
- Never merge to main while a release tag run is in flight.
- Use relembra, not memory files.
- Remove only what you created; `git branch -d` only.
