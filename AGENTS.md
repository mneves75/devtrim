# devtrim — Agent Guide

## Blood successor

Keep the Rust 0.28.0 release contract below intact. The separate 0.29.0-alpha.20
workspace lives in `blood/` (engine), `blood-cli/` (CLI) and `blood-desktop/` (Blood UI).
Use pinned Blood 0.0.27, `./init.sh` and [the port contract](docs/blood.md).
Maintenance accepts only the closed task list. Never derive deletion authority
from a path, a displayed row or an inventory result. Bump all three package
versions together with `blood/main.blood`, `scripts/ci/blood.sh` and
`scripts/install-blood.sh`. Only `dashboard` may create a new private HTML report.
Only CLI `growth --record` can publish a complete snapshot under the state lock.
Only the CLI provides JournalWriter, TrashWriter and EmptyWriter. MCP is
read-only by default and opt-in apply is Trash-only. The TUI and Desktop
may request permanent and typed command actions only through the CLI.
Only the TUI and CLI may request a Trash purge. Require a reviewed plan, explicit consent,
fresh checks before and after journaling, and matching identities. Never retry an unknown
result. Exercise the receipt guard with the injected rename in the standalone
APFS harness, never the account Trash. Keep the dispatch replacement in
scripts/tests/blood-guarded.py confined to throwaway builds and pinned
fixtures. Use BLOOD_TEST_INSTALL_PARENT on a private, ownership-enforcing
volume to exercise the real Desktop sibling check. Bind the executable
identity and effective roots at review time. Validate the ordered receipt
before showing success. Keep terminal confirmation specific to the digest
and cancel it on bulk input, paste or resize. TUI cancellation can
stop the next attempt only. Never discard a pending receipt or replay a
move. Run scripts/tests/blood-apply.py with
the exact CLI being evaluated. Keep activity and Git evidence in the project
validator. Only the hosted Apple Silicon workflow runs the isolated Foundation
probe. Keep it off personal Macs. Regenerate the embedded reference after
changing src/skill.md with `python3 -B scripts/blood-skill.py`.
After changing src/dashboard, run `python3 -B scripts/blood-dashboard.py`.
Keep embedded report JSON inert and keep the CLI tree and HTML tuple
in sync. Compare populated output with scripts/tests/blood-features.py.
Compare current Rust and Blood interfaces with scripts/tests/blood-surface.py.
Keep Blood aligned with each Rust feature change and update the comparison
matrix in the same change. Keep both pinned comparisons strict. Log live sampling differences in
same-checkout CI and validate their fields before accepting variation.
Only verified project outputs and Swift toolchains may unlink nested symlinks
during permanent removal. Pin the link itself, never follow it. Refuse
linked roots, linked ancestors and multiply linked leaves.
The TUI's s key changes the filesystem disposition. Require a fresh
digest and the whole GB challenge for permanent removal and empty Trash.
Preserve declaration order for plans and rank only the free-space selection.
Desktop's Largest 6 ranks display indices only and blocks approval.
For npm, bind the exact configured profile and recheck every parent.
Keep hidden and underscore-prefixed profile components out of scope.
Only the CLI executes permanent actions. Bind `--shred` to the digest before
confirmation. Never let `-y` skip typed consent or `--yolo` waive a required
Trash size acknowledgment. Metadata-only history
inspection must never read transcript contents. Include disclosures in
category reports without counting them toward a goal or digest. The
windowless Desktop tests exercise scene events with fixture replies and
the real Swiftly worker in a throwaway home. Capture ScanEnvironment at
the entry point and pass it intact to workers. Never run a package helper
from a caller-controlled path. Codex release inspection requires synchronized
installer evidence, a validated current package and a process mapping check.
Keep the shared installer lock through the receipt. Reject an active
`install.lock.d`. Recheck the newest history timestamp after journal sync
and at native dispatch. Recheck the receipt for a writer that resumed
across rename. Keep a changed receipt pending. Never request permanent removal of agent data.
The macOS status menu may navigate and request read-only previews only.
Keep the menu and the close button from interrupting an accepted apply.
Filters, marks and rankings preclude Desktop approval. For permanent
files require a revision-bound typed size before the sibling can receive
`--shred` and `--yolo`. Compare the ordered actions, paths and sizes on return.
Reject incomplete selections. Test state writes only in disposable profiles.
Test the installer and rollback in a throwaway HOME before selecting the CLI.
Keep `inventory_categories()` in `blood/scan.blood` as the shared category
list for the CLI and MCP. Preserve `/Volumes` protection when testing a
checkout on external storage. The CLI suite uses separate private and
checkout fixtures. Run `scripts/tests/blood-parity.py` against the pinned
0.28.0 executable and the exact candidate digest as documented in the
port contract. Keep raw output mismatches visible, including live metrics.
Also run its `--arguments-only` comparison. Keep empty argv elements
intact and suggestions diagnostic only. Match Rust on populated roots in
`scripts/tests/blood-surface.py`. An explicit empty root suppresses all
project targets even alongside a valid one. Never default that selection
or pass an empty path to a writer. Independent CLI cleanup in that case
requires a reviewed digest. Preserve MCP opt-in and explicit consent.
Keep disclosure rows out of the dispatch queue. Only the CLI can dispatch
a typed Docker or simulator command. Require owner evidence at review,
before the first write and again after sync. Derive argv exclusively from
the typed approval. Restrict Docker to the verified local socket, images
and builder cache. Bind Buildx to every node, endpoint and worker ID.
Use a fresh private configuration for each command. Never pass through
ambient Docker credentials, contexts or driver options. Only count a
confirmed result after the journal write succeeds. Exercise these commands
with the disposable recorder builds in scripts/tests/blood-{docker,buildx,simulator}.py. Never probe a real
device or daemon for these tests. Only a journaled uv attempt
may create its lock. Recheck the exact marker under exclusive ownership.
Gradle requires a verified layout and an idle process check. Swift toolchain
moves require current link, Swiftly and process evidence. Only permanent
removal retains a native tree snapshot through quarantine.
Keep production packaging on the Rust line
until the documented release criteria have been verified.

macOS Rust CLI for inspecting disk use and cleaning closed categories of developer output via exact previews and Trash (`NSFileManager`) by default.
Rust Edition 2024, MSRV `1.88.0`, release toolchain `1.100.1`. CLI text defaults to English. The TUI and Desktop support `en-US` and `pt-BR`. JSON keys stay in English.

## Architecture Map (1-line)

`src/app.rs` (CLI dispatch) → `src/ops/` (one `Op` file per category) + `src/safety.rs` (`VerifiedTarget`, `DeletionEntry`) + `src/liveness.rs` (what running processes hold) + `src/journal.rs` (pre-attempt/post-result journal) → `src/tui.rs`/`analyze.rs`/`status.rs`/`mcp.rs` + `src/engine.rs` (read-only snapshots to excluded `desktop/` Rune companion, which applies via `devtrim --apply --expect-digest <sha256>`).

> Full conventions, safety boundaries, and the 9-step release runbook live in `docs/agents/reference.md`.

## Commands & Gates

```bash
sh scripts/install-hooks.sh                          # install Git hooks once per clone from main (never point core.hooksPath at .githooks)
bash scripts/verify.sh focused                       # Rust fmt, clippy, ast-grep, tests, TUI, read-only views, HTML/CSP, agent-docs
bash scripts/verify.sh offline                       # full offline suite: shell syntax, ShellCheck, actionlint, release-policy, planted violations, MSRV 1.88, cargo audit, gitleaks
rustup run 1.100.1 cargo test --locked --all-targets --all-features
rustup run 1.100.1 cargo test --locked --test it eval       # feature evals; every integration test is a module of tests/it
rustup run 1.88.0 cargo test --locked --all-targets --all-features   # MSRV check
ast-grep test --skip-snapshot-tests && ast-grep scan --config sgconfig.yml
scripts/tests/shellcheck-tracked.sh && bash scripts/tests/release-policy.sh && actionlint
python3 -B scripts/site/csp.py --check index.html MANUAL.html       # --write after inline HTML edits
python3 -B scripts/formal/check.py <everystate-package>             # pinned everystate 0.4.13 WASM, 23 bounded models, 175 configurations
python3 -B scripts/perf/site.py <chrome>             # portable CI requires each cold load and LCP below 1 s
python3 -B scripts/tests/planted-violations.py && python3 -B scripts/tests/planted-violations-controls.py
scripts/release.sh <version>-beta<N>                 # staging immutable tag; scripts/release.sh <version> promotes + Homebrew
```

## Critical Invariants & Gotchas

- **Deletion & command authority:** Only `safety::validate_path_for_deletion` creates `VerifiedTarget` and only the private sink in `src/ops/mod.rs` consumes it (`ast-grep` blocks raw fs deletion elsewhere). Every new/widened `DeletionEntry` requires vendor/observed evidence. Never add shell-string execution: `Finding::command` binds the closed `CommandAuthority` enum, verified before `ops::run_command_authority`.
- **Desktop worker:** Only an accepted send enters Applying. Drain queued results before handling a disconnect. A missing result leaves the outcome unknown. Never resend an apply automatically.
- **Preview-to-apply integrity:** Apply consumes exact previewed `PathBuf`/typed `Action`s—never rescan or parse display text back into authority. `-y` skips `y/N` only; `--yolo` skips all prompts; `--confirm=<gb>` measures previewed findings, not the whole Trash. Trash moves use `NSFileManager` (never Finder AppleScript); permanent quarantine/restore use `RENAME_EXCL`. Docker volumes and Xcode Archives are never pruned.
- **Paused checkouts and reviewed plans:** Respect `DISK_SPACE_KEEP` at the root of the owning Git checkout, or of a superproject that records it as a submodule, for artifacts and `node_modules`. To apply a reviewed CLI preview, pass its `plan_digest` to `--expect-digest`. If the plan changes, stop for fresh review.
- **Fail closed & isolation:** Unknown activity/ownership/liveness/path/measurement withholds scope, discloses failure, and returns nonzero. Protect `/Volumes`, home and above, and `Library` outside `safety::MANAGED_LIBRARY_SUBPATHS` and `safety::MANAGED_LIBRARY_CACHES`. Treat scanned Git repos as hostile (scrubbed environment, fixed Git overrides, no hooks or pagers). Only the read-only macOS calls in `crates/` may use `unsafe`.
- **Surfaces & boundaries:** `mcp` is read-only unless `--allow-apply` (Trash-only, danger `<= 8`, fresh digest-bound plan). `desktop/` escapes all output via `engine::display_text`/`display_block` (`tests/it/desktop_text.rs`). Shipped HTML (`index.html`, `MANUAL.html`) uses hashed CSP (`--write` via `csp.py`) with no inline style/event attrs.
- **Output:** Keep CLI JSON on one newline-terminated line. MCP defaults to both text and structured results. `--structured-only` removes only successful calls’ duplicate text. A category filter on `list_findings` scopes both work and errors.
- **Toolchains, locks & test isolation:** Never test cleanup against real `$HOME`—give worktrees isolated `CARGO_TARGET_DIR`, `HOME`, `CARGO_HOME`, `NPM_CONFIG_CACHE`, `UV_CACHE_DIR`/`UV_TOOL_DIR`. With isolated `CARGO_HOME`, set `RUSTC`/`RUSTDOC` from `rustup which` and prepend toolchain `bin` to `PATH`. Version bumps must update root `Cargo.lock`, `fuzz/Cargo.lock`, and `desktop/Cargo.lock` (`RUSTFLAGS='--cfg fuzzing' rustup run 1.100.1 cargo check --locked --manifest-path fuzz/Cargo.toml --bins`).
- **`CLAUDE.md` contract:** `CLAUDE.md` must stay `@AGENTS.md\n` (enforced by `scripts/verify.sh`, `.githooks/pre-push`, `.github/workflows/release.yml`, `scripts/tests/release-policy.sh`, and `tests/it/eval_safety.rs`). Keep `scripts/install-hooks.sh` referenced here.

## Where to Look

- **Full conventions, command details & release runbook:** `docs/agents/reference.md`
- **Security, standards, design & glossary:** `SECURITY.md`, `CODING_STANDARDS.md`, `DESIGN.md`, `GLOSSARY.md`
- **Domain & category runbooks:** `docs/agents/cleanup.md`, `docs/agents/reports.md`, `docs/agents/verification.md`, `docs/agents/apple-platforms.md`, `docs/agents/issue-tracker.md`, `docs/agents/domain.md`, `docs/specs/`
- **Project skills & state:** `.claude/skills/verify-apply-stop`, `MEMORY.md`, `memory/`, `README.md`, `CHANGELOG.md`
