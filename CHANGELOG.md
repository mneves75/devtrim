# Changelog

All notable changes to devtrim. Format follows Keep a Changelog; versioning is semver.

## [Unreleased]

### Added

- Blood 0.29.0-alpha.20 measures the disk when Desktop opens. Overview
  shows free space, usage, estimated days until full, the reclaimable
  total and a size on each measured category. The menu bar keeps that
  figure while you browse. The launch reply cannot replace a page you
  opened meanwhile or authorize a cleanup. An approved plan clears it, and
  leaving the receipt measures the disk again. A category filter keeps its
  text and results when the language changes. A process that starts, exits
  or runs `ps` or `sudo` during a review no longer makes the CLI refuse
  Gradle, Xcode, Codex and toolchain plans.
- Blood 0.29.0-alpha.19 matches Rust's project selection when an empty
  root accompanies a valid one. A fresh digest can authorize a separate
  cache move. CLI and MCP explanations share the reviewed action, risk
  and rebuild guidance. CI compares both programs on populated roots.
  MCP reports plan eligibility before enforcing the journal checks at
  execution. With no health signals, macOS preserves Rust's JSON score
  and missing inputs, displays an unknown verdict and exits 1.
- Blood 0.29.0-alpha.18 matches Rust's command suggestions, short flag
  groups, integer limits and error ordering in the new CLI comparison.
  An explicitly empty scan root no longer selects the current directory
  or default projects.
- Blood 0.29.0-alpha.17 can permanently remove verified project output
  and Swift toolchain bundles containing symlinks. It checks and removes
  the link itself. Hard-linked files still block permanent removal.
  The packaged CLI now has a separate macOS 15 check in CI.
- Blood 0.29.0-alpha.16 adds permanent file review and typed Docker and
  simulator actions to Desktop and the terminal through the guarded CLI.
  The terminal also reviews selected Trash entries. Each permanent file
  operation requires typed confirmation. Agent data remains Trash-only.
  During execution the terminal shows the current item, elapsed time,
  item count and estimated bytes processed.
- Desktop now reports disk usage, estimated days until full and the seven
  largest categories. A global size sort previously split some category totals.
- Apple Silicon CI now compares the Rust and Blood command lists, help,
  completions, history, four MCP modes, populated previews, both terminal
  languages and the dashboard on shared fixtures.
- A short-lived process could prevent a Codex or Swift review. Blood
  now rechecks a changing process before withholding the plan. A file
  still mapped by a running process continues to block cleanup.
- Blood 0.29.0-alpha.15 restores the nested offline disk map, coverage
  counts and category previews. Dashboard JSON now follows Rust 0.28.0
  and replaces the earlier alpha's flat inventory. Use `inventory.bytes`
  and `volume.capacity_bytes`. The `opened` field is gone.
- Populated scans show actionable bytes, grouped project findings and
  a Trash-first review suggestion. The terminal's `s` key switches
  eligible files between Trash and permanent deletion.
- Preview commands accept prompt flags without applying anything.
  The CLI preserves literal paths for explain and uninstall, reports
  missing operands consistently and shows the Trash size acknowledgment
  needed for a separate purge.
- Desktop Growth compares baseline and current free space and explains
  how to record a sample. Settings includes the read-only MCP setup.
- The uninstall report matches exact bundle identifiers and discloses
  the scope of inspection in both text and JSON. Unreadable folders
  have separate category totals. A partial preview cannot authorize cleanup.
- Scan suggestions preserve unusual root names, including newlines, and
  keep agent data Trash-only even in a permanent preview. The
  [comparison with Rust](docs/blood-compatibility.md) lists differences.

- Blood 0.29.0-alpha.14 previews local Buildx container builders and
  rechecks their workers before a CLI prune. Aliases for the same workers
  count once. A failed journal append leaves the result unknown. A separate
  temporary file cleanup error preserves an already confirmed result.
- Explicit npm cache profiles under `~/.npm` and `~/.cache/npm` can now
  supply a reviewed `_cacache`. The native writer checks every parent.
  Changing the profile invalidates approval even at the same size.
- Desktop can open a fresh category preview from the inspector. Growth
  shows local snapshots and folders outside measured categories. The
  completion view shows how much moved to Trash and how to restore it.
  **Largest 6** ranks the visible items without changing the plan.
  In the TUI, refreshing a category keeps the other measurements and
  avoids duplicating skipped projects. After a voluntary stop with
  confirmed receipts, press `r` for a new scan.

- Blood 0.29.0-alpha.13 can move eligible old Claude Code shell snapshots,
  Codex history and older standalone packages to Trash. A resumed session
  or a changed installer selection cancels the move. Unsupported history
  layouts stay out of the plan. Desktop adds a bilingual macOS status menu,
  System, Light and Dark appearance, rebuild-cost filters and a read-only
  permanent deletion preview. Closing the window cannot cancel an accepted
  move.

- Blood 0.29.0-alpha.12 previews pinned npm, Homebrew and Go caches.
  A split Homebrew cache leaves its Git checkouts in place. The terminal
  keeps measured totals visible when an owner could not be verified.
  Desktop can open a fresh preview of the largest eligible category.
  Explorer opens the parent folder with ⌘↑ and restores the previous
  view with Escape. Dry runs distinguish actionable and excluded bytes.
  The CLI checks unavailable simulator devices and selected local Docker
  actions again after journaling. It blocks retries after an unknown result.

- Blood 0.29.0-alpha.11 checks the uv lock and Gradle activity before
  removing their caches. A tagged uv wheel cache can go to Trash with its
  shared lock files and relative archive links intact. Desktop requires a
  visible Swiftly configuration before it offers toolchain cleanup.
  A protected Swiftly installation stays visible
  in the inventory without blocking a separate, unreferenced toolchain.
  Interactive macOS dashboards open after the private file is saved.
  Use `--no-open` to keep the report on disk without launching a browser.
- Native preflight now validates directory entries without retaining
  a full tree in memory. A 32,768-file APFS fixture used 63% less median
  peak memory for that check. Permanent removal still retains the exact
  snapshot it needs to recheck every entry in quarantine.

- Blood 0.29.0-alpha.10 binds terminal consent to eight digits of the
  reviewed digest. Paste, bulk input and resizing interrupt confirmation.
  Desktop pins the companion executable, forwards the reviewed roots and
  checks the returned paths and byte total. A lost reply disables further
  apply requests for that session.
- A build tool in a deleted, unrelated directory no longer blocks every
  checkout on the Mac. Ambiguous names and replaced directories still
  block approval. Strict cache previews count allocated bytes during
  validation. Apply retains its separate measurement.

- Blood 0.29.0-alpha.9 lets terminal users stop a reviewed batch between
  attempts with `x`. The Desktop integration now exercises the actual CLI
  resolver, stale digests and unknown outcomes in a disposable profile.
  Read-only inventory can recognize explicitly configured conventional
  npm and Homebrew caches without executing package manager scripts.

- Blood 0.29.0-alpha.8 adds Trash moves for eligible old installers, local
  agent caches and selected Xcode output. The installer must still be a
  single-link regular file under Downloads or Desktop at dispatch. The app
  bundle now includes its matching CLI. Isolated controls exercise successful
  moves and a lost receipt without using the user's Trash.

- Blood 0.29.0-alpha.7 shares reviewed Trash plans across the CLI, opt-in
  MCP server, terminal selection and Desktop. The CLI verifies project and
  pnpm evidence, supports permanent removal with a separate acknowledgment,
  and journals fixed maintenance commands. A full journal rotates only when
  a retained slot is available. Unknown results block further execution.
- The native help and shell generators share option metadata. The bundled
  agent reference is generated from the project's Markdown. The Apple
  Silicon workflow checks Foundation on an isolated disk image.

- Blood 0.29.0-alpha.6 previews installers, Gradle caches, old agent history,
  Xcode output and Swift toolchains. It excludes archives, SwiftPM checkouts,
  runtime disk images and managed versions. The CLI can preview permanent
  deletion with the corresponding risk and digest. Execution stays disabled.
- Growth includes reviewed projects and computes the forecast from the
  locked sample history. A refused write still shows readable history.
  Worktree reports verify reciprocal Git metadata and identify unmeasured
  registrations. Git temporary objects appear for manual review.
- Desktop can compare marked findings across pages, inspect protections and
  preview a free-space goal. Terminal search preserves selections. Offline
  reports support local search, sorting and switching languages.
- Blood Desktop displays effective settings and passes Swiftly ownership
  to the worker. Stale replies cannot replace a refreshed view. Codex
  packages, ignored repository scratch folders and pinned Go module caches
  have additional read-only ownership checks.
- Blood shows live category progress in the terminal. Desktop has keyboard
  access to each category and validates free-space goals before scanning.
  Aggregate CLI scans can inspect local storage while querying simulators.

- Blood 0.29.0-alpha.5 pairs a reviewed cache plan with an explicit digest,
  the identity of each directory and a write-ahead journal. A missing result
  blocks replay. The macOS CLI limits Trash requests to fixed cache roots.
  The interactive interfaces and MCP remain read-only. Project previews
  check manifests and dependency lockfiles. The terminal explorer now
  measures in the background and supports navigation to the largest child.
- Blood now previews selected caches with directory identities, ranks
  eligible items for a space goal and reports incomplete plans. MCP exposes
  12 tools including read-only previews. The terminal menu supports English
  and Brazilian Portuguese.
- [0.29.0-alpha.4 Blood workspace](docs/blood.md) with an inspection CLI, terminal explorer,
  MCP tools and a native Desktop inspector. The 0.28.0 Rust line remains the
  cleanup and release reference.
- The Blood CLI supports live and single-sample macOS status, compact or expanded scan
  results, application storage inspection and read-only journal history.
- Added `suggest` and `explain` with TOML protection checks, plus read-only
  `history`, `snapshots`, `scan` and `list_findings` MCP tools. The Apple Silicon job packages the
  experimental executables separately for testing.
- Blood inventories now include host VM image allocations, selected agent caches
  and installations, local models and possible scratch directories. The CLI
  and MCP share the ten category names. These reports authorize no cleanup.
- The Blood CLI can inspect potential worktrees, look up application data by
  bundle identifier and preview the exact macOS maintenance programs and arguments.
- Blood `growth --since DAYS` compares home volume free space with existing
  snapshots. `growth --record` saves complete measurements under a file lock
  and keeps up to 720 samples. `trash-empty` lists per-item allocation estimates.
  Cleanup and maintenance execution remain disabled.
- Blood 0.0.27 now builds the preview. It adds Linux system metrics, private
  offline HTML snapshots and a `free` inventory that reports the full
  shortfall until cleanup eligibility can be verified. The per-user installer
  verifies the executable and supports reversing the default selection.
- The Blood Desktop inspector now includes category navigation, journal history,
  growth and system status. The read-only MCP server advertises nine tools.
- Added a macOS comparison against the pinned Rust CLI. It checks raw output,
  exit status and fixture changes, including populated directories and MCP calls.
- Blood reads configured project roots, installer retention and additional
  Codex profiles. It recognizes tagged caches and can restrict a Trash
  inventory to moves identified by the existing journal.

### Fixed

- Blood checks linked dotfile targets and keeps both spellings of protected
  paths. CLI, Desktop and MCP share the same scan settings.
- The Blood disk explorer counts hard links independently across siblings
  while folding duplicate entries inside each directory.
- On macOS, Blood refuses to store a private dashboard on a volume that
  ignores ownership. You can still inspect that disk and save the HTML
  under your home folder.
- Blood dashboard exports on macOS now check the size and close result
  without forcing a device-wide flush on external disks. A power loss may
  require regenerating the HTML report.
- Improved narrow-screen wrapping, touch target sizes and keyboard behavior in the
  website, manual and local dashboard. The manual applies search input immediately.

### Documentation

- The homepage and manual link to the immutable 0.28.0 release. The terminal walkthrough shows the published arm64 binary.

## [0.28.0] - 2026-12-29

### Changed

- A complete scan suggests one read-only category preview. Desktop opens its existing review dialog, keeps confirmation separate and defers detailed Growth probes until the page opens.
- Long scan summaries keep the top five findings while streaming through the category. The disk explorer avoids allocating a row index for each cursor lookup. TUI and Desktop borrow unchanged previews.
- CI downloads independent tools in parallel. It still verifies every checksum and version before publishing any tool path. Updated the Rust, Remotion and Python dependency locks.

### Fixed

- The demo film source finishes covering the preview rows before the confirmation box appears. The approval cue and scene length are unchanged.
- `suggest` applies the result limit after excluding protected and already-covered directories. Previously a hundred larger excluded directories could hide the first eligible result.
- Desktop distinguishes a rejected request from an unknown outcome. It preserves queued results and never retries a cleanup on its own.
- Switching languages keeps Copy, the language button and the dashboard legend in place. Searching from halfway down the manual brings the first matching heading into view.

### Verification

- Added a bounded model for Desktop worker delivery, controls for missing and overlapping video scenes and a fixed-seed property comparing scan highlights with a full stable sort.
- Local Linux tools included Rust 1.100.1 and 1.88.0, Python 3.14.10, Node 26.15.1, cccc 1.11.1, actionlint 1.7.12, ShellCheck 0.12.0 and ast-grep 0.51.4. See [the verification record](tests.json) for the precise scope of each result.

### Documentation

- The homepage and manual link to the immutable 0.27.2 release. The terminal walkthrough uses the published arm64 binary.

## [0.27.2] - 2026-12-29

### Fixed

- `scan` and `clean toolchains` now accept the empty Toolchains folder that Swiftly creates when only Xcode is installed. A broken `swift-latest` link still reports an error.

### Documentation

- The homepage and manual now link to the immutable 0.27.1 release. The terminal walkthrough was captured from the published arm64 binary.

### Verification

- Local tools include Rust 1.100.1 and 1.88.0, Python 3.15.3, Node 26.15.0, npm 11.21.3, actionlint 1.7.12, ShellCheck 0.12.0, ast-grep 0.51.4, Gitleaks 8.30.1, TruffleHog 3.101.0, cargo-audit 0.22.2, and cccc 1.8.0. Hosted checks use the pins in `scripts/ci/install-tools.sh` and `rust-toolchain.toml`.

## [0.27.1] - 2026-12-29

### Added

- **Journal write-ahead fault injection & live `JournalWAL` conformance (`src/journal.rs`, `src/ops/mod.rs`):** Added a `#[cfg(test)]` RAII fault-injection seam (`WriteFault::PartialWriteEnospc`, `WriteFault::SyncDataIoError`) inside `append_at`, a live `wal_conformance` suite verifying `J1`–`J3`, `J6`, and `J7` against the shipping Rust code (including a blocking-reader check, crash control, and `JournalWAL_MutantEarlyUnlock` negative control), and end-to-end shred-mode deletion tests proving ENOSPC and `sync_data` failures refuse before mutation and recover cleanly across torn tails.
- **Live `PlanApplyBinding` conformance tests (`src/mcp.rs`, `desktop/src/model.rs`):** Added a full `allow_apply × approved_by_user × drifted_digest` matrix test against `tool_apply` (using an un-protected `TestFixture` home with a directory blocking the journal) and a stale-epoch/truncated-digest check on `ConfirmPhase::can_confirm` and `show_free_plan`.
- **Three new planted-violation proofs (`scripts/tests/planted-violations.py`):** `journal/sync-before-mutate`, `journal/enospc-write-ahead` (mutating `apply_verified_finding` to delete before `journal::begin`), and `journal/torn-tail-newline` (total 349 cases).
- **[ADR-0001](docs/adr/0001-stay-on-rust-do-not-port-to-blood.md):** Recorded the counciled decision to keep `devtrim` in Rust rather than porting to Blood (`v0.0.25`), along with six falsifiable re-evaluation gates.

### Changed

- Updated `docs/invariants.md` (`J1`–`J3`, `J6`, `A1`–`A3`) to reflect the new mutation proofs (`J6` promoted from `unit-tested` to `mutation-proven`; counts 24 mutation-proven, 9 unit-tested, 79 total) and linked ADR-0001 from `plans/README.md`.

### Documentation

- Published the verified v0.27.0 download links and terminal walkthrough on the site; the packaged manual linked to v0.27.0 while 0.27.1 was in staging.

### Verification

- Local tools: Rust 1.100.1 and 1.88.0, Python 3.15.3, Node 26.15.0, npm 11.21.3, actionlint 1.7.12, ShellCheck 0.11.0, ast-grep 0.51.3, Gitleaks 8.30.1, TruffleHog 3.101.0, cargo-audit 0.23.0, and cccc 1.8.0. Hosted checks use the pins in `scripts/ci/install-tools.sh` and `rust-toolchain.toml`.

## [0.27.0] - 2026-12-28

### Fixed

- The browser probe now waits for Chrome to finish writing its port and browser ID. A partial file could abort a measurement with an invalid URL. CI reproduces three incomplete writes before measuring the delayed paint.
- **`started_jar` stops at JVM launch boundaries.** Previously it searched all arguments for `-jar`, so a benign Java application passing `-jar` after its main class, `--`, `-m`/`--module`, or as a value of `-cp`/`-classpath` failed the Gradle cache check (incident D-48). Known value-taking JVM flags (including `--enable-native-access`) consume their value, `--disable-@files` is recognized as boolean, unlisted `--long-option` flags without `=` conservatively skip one non-flag token so newly added JDK options do not hide a renamed Wrapper jar, and when an unexpanded `@argfile` appears before `--disable-@files`, visible `-jar` flags after it are still scanned conservatively.
- **`parse_command_line` refuses truncated NUL-less strings.** `crates/processes` now rejects a `KERN_PROCARGS2` block whose path or final counted argument lacks its terminating NUL byte.
- **Extended ACL fallback hardened.** `crates/apfs-size::path_has_acl_allow` opens with `O_NONBLOCK | O_NOCTTY` (so FIFOs never block and terminals are never acquired), handles `EOPNOTSUPP` (Unix sockets) and `EACCES` (mode-000 entries), and verifies sign-extended `(dev, ino)` identity before and after `acl_get_link_np` fallback.
- **Parallel `isolated_git_dir` initialization serialized.** Added a mutex around probe-directory creation/reuse so concurrent `worktrees` workers cannot observe half-written `HEAD`/`config` files.

### Changed

- CI measures every site page in Chrome with the cache disabled. Both load and largest contentful paint must stay below one second for each sample. The landing page embeds the shared CSS, and the manual sends less text.
- Five broken pages exercise the same slow connection and server as the site. CI checks the specific failure for each page and detects removal of any browser check from the workflow.
- The incident audit now requires distinct negative controls for at least 90% of recorded incidents. It checks the historical fix inventory against Git and rejects missing rows, inactive checks and repeated use of a single control to inflate coverage.
- Updated the CLI, safety, configuration, video and release guides. Project fixtures for terminal checks now stay inside the checkout when Cargo writes binaries to a volume that ignores ownership.

- **Performance & memory (`plans/029-0.27-overhaul.md`):**
  - `crates/processes` now reuses a single once-zero-initialized `ARG_MAX` `ArgBuffer` and zero-allocation `CommandLineRef<'a>` across all processes in `liveness::gather`, and `mapped_files()` skips `KERN_PROCARGS2` whenever `DEVTRIM_TEST_TOOLS` is unset (release builds and debug runs without the test harness env var).
  - `crates/apfs-size::path_has_acl_allow` and `refuse_fd_acl_grants` inspect macOS extended ACLs in-process via `acl_get_fd_np(3)` / `acl_get_link_np(3)`, replacing `/bin/ls -lde` subprocesses and closing pathname TOCTOU at open-FD sites in `src/ops/docker.rs`.
  - `ScanObservations::keep_marker` caches `DISK_SPACE_KEEP` checks during preview scans only (`refuse_kept` still re-checks live disk state).
  - `worktree_dirty_count` calls `git diff-index --cached HEAD^{commit}` directly (preserving Git's stderr reason on failure) and falls back to `unborn_branch` only on failure (-12 `git` spawns on the local 6-repo / 12-worktree `hotpaths` fixture).
  - `worktrees::report` groups linked checkouts by common Git directory identity and retries siblings omitted by the first listing. It uses `map_indexed_parallel` and keeps first-seen order. The earlier benchmark at `2b6f387` against `e352d21` measured `2.04 s -> 0.27 s` wall, `-33.3%` CPU and `-15.1%` instructions with byte-identical JSON.
- **Formal verification & properties:**
  - Upgraded pinned `everystate` from `0.4.12` to `0.4.13` and added `formal/ProcessLiveness.tla`, `formal/SuperprojectKeep.tla`, and `formal/McpFraming.tla` (88 passing configurations across 16 bounded models, including `SuperprojectKeep_LimitIndexChangeRace` and `McpFraming`'s explicit `reading`/`accepted`/`rejected` frame state).
  - Consolidated 6 module globals in `src/dashboard/app.js` into an explicit `viewState` object (DOM query/sort/"Show more" stay in the DOM).
  - Added 4 fixed-seed `proptest` suites in `src/properties.rs` (`38/38` properties pass; `liveness::is_version` now rejects a trailing empty `-` suffix) and classified `D-42`–`D-48` in `docs/bug-properties.md`.
- **Dependencies (>= 7-day cooldown, cutoff `2026-12-20`):** updated `libc` to `0.2.192` across root, `fuzz/`, and `desktop/`, `ordered-stream` to `0.2.1` and `tokio` to `1.55.0` in `desktop/`, `trufflehog` to `v3.100.2` in `scripts/ci/install-tools.sh`, and `minimatch 11.0.19`, `ws 8.23.4`, `typescript-native 7.1.2`, `typescript-eslint ^8.76.0` in `video/`.
- **Web & standards:** `scripts/perf/pageload.mjs` uses `toSorted()` and the legacy scan found no issues. When the clipboard is blocked, the homepage checks whether it selected the install command before telling the reader how to copy it. The earlier 12 Chrome checks predated this change.
- **Maintainability & test harness:** refactored `resolve_trusted_path` (`81 -> <30` cognitive) and `list_repository` (`49 -> <30`), reducing repo max cognitive complexity from `81` to `64` (`-21%`), and tightened child-exit poll sleeps in `scripts/tests/tui.py` and `scripts/tests/read-only-views.py`.

### Verification

- Local tools included Rust 1.100.1 and 1.88.0, Python 3.15.3, Node 26.15.0, npm 11.21.3, actionlint 1.7.12, ShellCheck 0.12.0, ast-grep 0.51.4, Gitleaks 8.30.1, TruffleHog 3.101.0 and cargo-audit 0.22.2. Hosted checks use the pins in `scripts/ci/install-tools.sh` (including TruffleHog 3.100.2 and cargo-audit 0.23.0) and Node 26.15.0 with its bundled npm.

### Documentation

- The packaged manual linked to v0.26.2 while 0.27.0 was in staging.

## [0.26.2] - 2026-12-26

### Fixed

- **`DISK_SPACE_KEEP` at the top of a checkout also pauses the submodules it records,** at any depth. Their `node_modules` and build artifacts were still offered, because each submodule was judged by its own root alone (incident D-44). If Git cannot say what the paused checkout records, what lies below it is kept and the failure is reported. `explain` names the marker that pauses a path. Worktrees, and repositories the checkout does not record, still have their own roots.
- **`scan` and `clean agents` work with current Claude Code installs.** Claude Code now keeps each version in an app bundle behind a link, which devtrim refused as a version outside its folder. Every scan on such a Mac ended in an error, and `clean agents --json` gave no `plan_digest` to apply (incident D-45). Superseded versions are listed again, with the size of their bundle.
- **Simulators of another home are left alone.** macOS keeps the devices of the account that asks, whatever `HOME` says. With `HOME` set to another folder, devtrim offered the account's unavailable devices as if they were in that folder, and could delete them (incident D-46).
- **Gradle's caches are kept while a Wrapper whose jar has another name runs** (incident D-47). devtrim looks for the Wrapper's class in the jar `java` was started with. When it cannot read that jar, it keeps the caches and reports it.

### Changed

- **Release:** `scripts/release.sh` asks the incident ledger's own checker whether every row names a commit. The script read the table by itself, so a row with a stray or missing pipe could pass without one.

### Documentation

- The homepage and the manual link to v0.26.1, and the homepage's terminal screens are captured from its published program.

## [0.26.1] - 2026-12-25

### Fixed

- **A build is not missed when a process turns into its next step.** A script that ends in `exec node` keeps its process id, and devtrim had already put that id down as a shell. If the step before it ended at the same instant, the project could be offered (incident D-42). devtrim now reads the running programs again until a reading finds nothing new: a median of 3 readings and 56 ms on a Mac at a load average above 800.
- **Gradle's caches are kept while its Wrapper runs without its script,** as in `java -jar gradle/wrapper/gradle-wrapper.jar build` (incident D-43).

### Changed

- **`scripts/release.sh` needs the status file of a finished code review,** not only its acknowledgment: 0.26.0 was tagged before the review had run. The review then found the two defects above and six checks that proved less than they said, now corrected.
- **Local builds have a second release profile.** `cargo build --profile fast-release` leaves out link-time optimization across crates and compiles again only what changed. Published programs are still built with `--release`.
- Lookups by path in `largest`, the project commands and `worktrees` use hash tables. What they find, and its order, are the same.

### Documentation

- The homepage and the manual link to v0.26.0, and the homepage's terminal screens are captured from its published program.
- The example for `codex_homes` in the README and the manual names a neutral folder.

## [0.26.0] - 2026-12-24

### Changed

- **devtrim asks macOS which programs run, instead of starting `pgrep` and `lsof`.** Every check for a running build, Xcode, Gradle or Codex release now reads the kernel's own answer. On a Mac with about 2,000 processes and a load average above 500, looking for running builds took 15.6 s and gave up 7 times in 8; the same question now takes a fraction of a second and gets an answer (incident D-33). `PATH` no longer decides who answers.
- **Links, letter case and the `/System/Volumes/Data` spelling cannot hide a folder in use,** because what a process holds and the folder being judged get their names from the same kernel call.
- **CI:** the MSRV tests and the arm64 release build run beside the tests instead of after them, the planted violations share one build, and the integration tests are one program. A workflow file that no policy rule covers is refused.

### Fixed

- **Gradle's caches are kept while a Wrapper of Gradle 8.14 or later runs.** It is started as a jar and no longer names the class devtrim looked for, so its caches were offered (incident D-32).
- **Xcode is asked again before each DerivedData folder is removed.** It was asked once for the whole apply, so a project opened meanwhile could lose its folder (incident D-41).
- **A suggested command keeps your `--root`.** The next step that `scan` prints, the commands in `analyze` and the one an MCP refusal gives now look in the folders you named. Without them they looked in the default ones, where the digest could not match (incident D-35).
- **`clean leftovers` names a repository it cannot read.** It passed over one in silence (incident D-34).
- **The MCP `scan` tool reports what it could not read when asked for one category,** with the same fields as a full scan. In a plan, a category that fails to scan is listed in `errors` and blocks the apply; it used to fail the whole call (incident D-36).
- **`analyze` says when the walk of a folder ended early** instead of showing a short list as a whole one (incident D-37). A size that is only a lower bound has a `+` beside it, where a long name cannot push the mark off the screen (incident D-38), and asking for verdicts again keeps the cursor on its entry (incident D-39).
- **The home menu of the TUI shows a category's new size after you scan it again.** Its row kept saying "rescan" or "failed" (incident D-40).
- **Desktop app:** the inspector says when a path's project is paused by `DISK_SPACE_KEEP`; it answered "Protected: No". When the project cannot be read it says so, instead of "No". The review of a Free plan says when there is less to clean than you asked for and what could not be scanned. A second click no longer starts a second scan, and the overview, inspector, growth and suggestions answer from one scan instead of four.
- **Dashboard:** switching language keeps the file you picked, and entry counts follow the language on screen. A name that holds a text-direction control is shown with the control written out, as in the terminal, so a program cannot pose as a picture. On a touch screen every control is at least 44 pixels high. In the dashboard, homepage and manual, the language button's name for screen readers and voice control now starts with the text it shows.
- **The README no longer says the whole interface is in Portuguese.** Menus, headings and keys are; findings, reasons and refusals are in English.

### Documentation

- The homepage and the manual linked to v0.25.3 once it was published.

## [0.25.3] - 2026-12-24

This is 0.25.2 under a new number: everything listed under 0.25.2 below reaches a stable release here, and the program itself is unchanged. 0.25.2 was never published as stable. Its beta passed, but its production candidate stopped at a release check, because four rows of the incident ledger did not name their commit yet.

### Changed

- **Release:** `scripts/release.sh` refuses to tag a beta or a stable version while a row in `docs/incidents.md` names no commit, so the same gap stops before anything is tagged.
- The manual's `explain` entry lists the `project_keep` field, which the JSON answer has had since 0.25.1.

## [0.25.2] - 2026-12-24

### Fixed

- **`explain` answers for every path again:** in 0.25.1, a path below a folder you cannot list, or below a plain file, returned only an error, in the CLI and in the MCP `explain_path` tool. The answer now comes back in full; when a folder that cannot be read may hide a `DISK_SPACE_KEEP` entry, an error says so and the exit code stays nonzero (incident D-28). The marker of an outer project no longer answers for a nested checkout that cannot be inspected.
- **A repository created around a folder while it is being checked is respected:** the last check before a removal asks Git several questions about the repository it found at the start. It now looks for the owning repository again after them, and refuses the folder if that changed, so a `DISK_SPACE_KEEP` entry in the new checkout counts (incident D-30, `project/owner-recheck`).
- **`plan_digest` covers the project of each item:** a target that moved to another repository between the preview and the apply, with everything else equal, kept its digest. A digest from an earlier version does not match this one, so preview again after the update (incident D-31).
- **The refusal for a paused project names the folder it refused,** not only the marker.
- **A refused `--expect-digest` no longer prints the digest of the new plan,** which nobody has reviewed. Preview again to get it, as the MCP server already required.
- **"Nothing actionable" with a check mark appears only after a complete scan.** When part of the scan failed, `clean` and `free` show the errors alone; the exit code was already nonzero.
- **`growth --record` never keeps a history it cannot read back:** it opens the new file for reading before it writes to it, so an access rule that denies its owner the read, on that file or handed down by the folder, stops the record and keeps the history. The error names the file; recording works again once the rule and that file are gone (incident D-29, `growth/read-back`).

### Changed

- **CI:** the policy check lists every command of each gate step, in order, and the whole fuzz job, so a step that only prints a gate's name no longer counts as running it. The check that the short film's facts match the pages now runs on every pull request, not only in the local gate. The release policy also checks that every attestation check, in all four scripts, uses the arguments it lists. No gate restores a package cache.
- **Tests:** the refusals 0.25.1 added each have a planted violation, and the check that an incomplete preview offers no `plan_digest` now uses a preview that would otherwise have one.
- The homepage and manual now link to v0.25.1. The homepage shows terminal screens captured from the released executable.
- The README explains how to require a matching preview when applying a cleanup plan.

## [0.25.1] - 2026-12-23

### Added

- Pause project cleanup with a `DISK_SPACE_KEEP` entry at the Git checkout or linked worktree root. Both project categories recheck the marker before removal. CLI and MCP explanations identify it.
- Successful actionable `clean`, `purge` and `free` JSON previews expose the existing `plan_digest` for use with `--expect-digest`.

### Changed

- The homepage and the manual link to v0.25.0, and the homepage's screens come from the released program.

## [0.25.0] - 2026-12-22

### Fixed

- **A busy home folder no longer makes devtrim refuse to start:** loading the settings reads the permissions of every parent folder of `~/.config/devtrim` together with its access list, and refused when the folder changed between the two reads. Any program that adds or removes a file in that folder is such a change: with 0.24.0, 6 of 150 previews failed in a home folder another process was writing to. The check now starts over, at most 100 times, and still refuses a folder that never holds still or whose permissions let another account write to it (incident D-25, `safety/config-one-state`).
- **The manual's search follows the language on screen:** after switching between English and Portuguese it still searched the first language's text.
- **The desktop app says why an apply was refused:** the result dialog showed the first 480 characters of the CLI's JSON, which is the plan, and cut off the reason that follows it. It now lists the reasons and every item that did not finish, in a list that scrolls.
- **The desktop app no longer reads missing data as good news:** without an earlier growth sample it showed a green "Runway stable", even on a full disk, and drew a midpoint nobody measured. It now says the runway is not measured, and on the growth page whether there is no earlier sample or only one too recent to give a rate. A failed snapshot, suggestion or history probe is shown instead of "none reported".
- **The desktop window keeps up with the disk:** the reply to an older scan no longer ends a newer one, a scan that failed leaves no earlier list to review and no earlier size in the menu bar, a list changes nothing selected in the previous one, an explanation appears only beside the finding it was asked for, every way of closing an apply result has already rescanned, and a status message can be dismissed and goes away once it is over. Long folders say how many entries are left out, and History shows every record it counts.
- **Pages and the dashboard are marked in the language they are written in:** for Portuguese readers the whole page claimed to be Portuguese while most of it is English, so a screen reader read it with the wrong voice. Only the translated parts say so now. The landing page also keeps its `code` markup, which the language script removed for everyone, and the dashboard's language button is labelled in the language on screen.
- **The TUI footer fits 64 columns in Portuguese** (incident D-26), and **a failed `growth --record` no longer leaves a file behind each time** (incident D-27); a leftover that other users can open, or that you cannot read, is refused rather than published.
- **Nothing on the site moves on a slow connection:** the copy buttons no longer grow in Portuguese, and the header keeps its height and one row down to 320 px, where its links used to wrap onto a second one below 626 px. The dashboard appears once, complete and in the reader's language, where the header, banner and headings used to move as their buttons arrived.

### Performance

- **Site videos are 54% smaller:** 7,599,807 to 3,482,032 bytes, at a mean VMAF of 94.7 or more against the previous files.

### Removed

- Nine unreferenced images (10.5 MB): mock-ups from 0.1.0 and screenshots from 0.12.3. They stay in the Git history.

### Changed

- **Dependencies:** Remotion 4.0.550, Prettier 3.10.3, `@types/react` 19.3.4 and everystate 0.4.12, plus `semver` 7.8.6 in the short film's source for `GHSA-rfgr-cjwv-66j6`. No version younger than seven days is taken.
- **CI:** pull requests and `main` run the same `gates.yml`, and the portable checks moved to Linux, where they finish in about a minute.
- **Tests:** the end-to-end suites no longer queue for one shared lock, which worked around the settings refusal fixed above, and finish three to seven times sooner. Three tests that a stronger property contains are gone. Two that could not fail now can: the protected folders are spelled out in their test, and the settings-owner property draws owners that must be accepted. A killed terminal session no longer hangs the harness.

### Build and verification

- Rust 1.100.1, MSRV 1.88.0, Python 3.15.3, Node v26.15.0. Every gate runs on GitHub's runners through `gates.yml`; the desktop window is built and tested only on the maintainer's Mac.

## [0.24.0] - 2026-12-19

### Security

- **Committed folders stay protected when the Git index is missing, emptied, or partial:** `git ls-files` exits 0 with no output when the index is missing or empty, and lists only newly staged paths after an index is lost or after `git rm --cached`; `clean artifacts`, `clean node-modules`, `purge` and the other routes into them read that as "nothing is tracked", offering committed `node_modules` or `Pods` for removal. `TrackedIndex` now checks both the index (`git ls-files -z`) and the last commit's tree (`git ls-tree -r -z --name-only --full-tree HEAD`), at preview and again at apply, and refuses an unreadable last commit unless `unborn_branch` confirms no commits and no references (`for-each-ref` without `--count=1`, requiring empty output). Linked worktrees beside a bare `.git` (and a bare `.git` whose `HEAD` resolves) keep their findings. Catchers: planted cases `project/empty-index`, `project/partial-index`, `project/unreadable-last-commit`, and `project/unborn-every-ref` (incident D-24).
- **Descriptor-anchored temporary pack inspection in `clean leftovers`:** `git_temporary_findings` and `temporary_pack_findings` now open `.git/objects` and `pack` via held `O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC` descriptors, check directory identity with `fstat`, and inspect entries via `statat(..., AT_SYMLINK_NOFOLLOW)`, eliminating the pathname reopen race while keeping fail-closed `ENOTDIR` on a regular-file `pack` and clean skipping on symlinked or missing `pack` (`leftovers/temporary-packs`).
- **Reject malformed empty porcelain branch headers (`## \0`):** `parse_porcelain_status` now requires a non-empty branch description after `## ` and is wired into `fuzz/fuzz_targets/probe_parsers.rs` (`git/status-header`).

### Added

- **Bilingual `en-US` / `pt-BR` interactive surfaces with automatic OS and browser detection (`src/i18n.rs`):** CLI/TUI surfaces detect `DEVTRIM_LANG` > `LC_ALL` > `LC_MESSAGES` > `LANG` (falling back to `en-US`, keeping `C`/`POSIX` and `env_clear()` sandboxes in English), the Desktop companion adds `defaults read -g AppleLanguages` fallback plus `EN`/`PT` toggles in the top bar and Settings, and the offline dashboard, landing page, and manual detect `navigator.languages` (persisted in `localStorage("devtrim-lang")`) with `#lang-toggle` buttons and locale-aware number formatting. Machine-readable `--json` schemas stay English and locale-invariant.
- **Explicit state machines, 12th TLA+ model, and 4 new fixed-seed properties:** refactored `TrackedIndex::list` (`HeadTreeState`) and growth snapshot staging (`StagingPhase` / `StagedSnapshot`), added `formal/TrackedIndexGate.tla` (5 configs: 12 models / 69 configs / 7,529 base distinct states passing under pinned `everystate@0.4.11`; see `docs/state-machines.md` and `docs/invariants.md`), and added 4 fixed-seed property tests in `src/properties.rs` (36 total) covering porcelain status headers, checked `stat` byte allocation, zero-alloc `TrackedIndex` ancestor union, and locale precedence.
- **`clean leftovers` lists temporary pack files:** an interrupted fetch or repack leaves `tmp_*` files in `.git/objects/pack`, each up to the size of the whole pack (18.6 GiB in two files on the development machine). Each file is a report-only row with its size and last write. devtrim never modifies `.git`.
- **`worktrees` counts commits on no branch, tag, or remote-tracking branch:** a detached HEAD whose commits are unreachable from any branch, tag, or remote-tracking branch reads `N commits on no branch or tag`, because `git worktree remove` drops its `HEAD` and reflog without a warning (leaving them unreferenced unless another worktree or custom ref holds them).

### Performance

- **Concurrent `TrackedIndex` and leaner offline assets:** `TrackedIndex::list` runs `git ls-files -z` and `git ls-tree -r -z --name-only --full-tree HEAD` concurrently via `std::thread::scope` with zero-allocation byte-prefix ancestor deduplication (`tracked_ancestors_at_depth`). `Finding::new` skips `symlink_metadata` for non-actionable `Info`/`None` rows. The offline dashboard switched to positional tuple JSON (`CompactNode`), video posters were re-encoded (`desktop-poster.webp` −20.8%, `demo-poster.webp` −4.9%), `[profile.dev.package."*"] debug = false` trims dev dependency debuginfo, and `planted-violations.py` uses heaviest-first (LPT) scheduling on worker 0. See [docs/performance.md](docs/performance.md).
- **Zero-CLS bilingual web layouts & native APG accessibility:** fixed interactive `en-US` ↔ `pt-BR` and slow-network layout shifts across `index.html`, `MANUAL.html`, and `dashboard.html` (verified at `1280×800` and `390×844` with cache disabled and zero CSP violations), added `aria-controls` on walkthrough tabs and a polite `aria-live` copy-status `<output>` on `MANUAL.html`, and cleared `video-card` padding warnings.

### Changed

- **Dependency updates:** refreshed patch/minor dependencies across root `Cargo.lock` (6 bumps), `fuzz/Cargo.lock` (6 bumps), and `desktop/Cargo.lock` (28 bumps, keeping zero `windows-sys` downgrades), alongside `video/` `semver` override (`7.8.6` for `GHSA-rfgr-cjwv-66j6`).
- `worktrees` calls a worktree `clean` only when the `git status` answer starts with its branch header and (for a detached HEAD) its commit count succeeded, so an empty status answer is a failed probe and uncounted commits are never shown as `clean` (`worktrees/uncounted-commits`).
- Unborn-branch ref tests capture `git hash-object -w` output per repository instead of hardcoding a SHA-1 OID, so they pass under `GIT_DEFAULT_HASH=sha256`.
- Link the homepage and manual to v0.23.0 and refresh the terminal examples from the released source.

### Build and verification

- Local release checks used Rust 1.100.0, MSRV 1.88.0, nightly 1.102.0-nightly (`2026-11-25`) with `cargo-fuzz` 0.13.2, `ast-grep` 0.51.4, Python 3.15.3, `actionlint` 1.7.12, ShellCheck 0.12.0, Gitleaks 8.30.1, TruffleHog 3.100.2, `cargo-audit` 0.22.2, and Node v26.15.0 with npm 11.21.3. Hosted release gates remain pending until tagged.

## [0.23.0] - 2026-12-13

### Performance

- Index journal results once by the exact path or command arguments. Keep the preview order and first failure for each item. Drop nested scan roots in one pass after sorting.
- Write compact, newline-terminated CLI JSON. MCP keeps text and structured results by default. Hosts that read `structuredContent` can opt into `devtrim mcp --structured-only` to omit duplicate success text. Errors still include text.
- Scope MCP `list_findings` work and errors to the selected category. An unknown category now returns an error. Only serialize rows within the requested limit.
- Defer Desktop Explorer until it opens. Coalesce navigation while busy and clear stale results when the path changes.
- Load homepage posters near the viewport. Keep the manual controls in place during search and feedback. Render dashboard notices before the inventory loads and append rows in batches while preserving focus.

### Build and verification

- Refresh the CLI, fuzz, Desktop, video and audio dependencies. Keep Rust 1.88 support. Use line tables for development builds by default (`CARGO_PROFILE_DEV_DEBUG=2` restores full debugging information).
- Run independent terminal and model checks on up to four workers. Reuse the incident index and keep the companion Git query out of a simulated hang.
- Add Explorer and growth snapshot TLA+ models, generated regression cases, and a slow-network Chrome interaction check. See [measurements and limits](docs/performance.md).
- Local checks used Rust 1.100.0 and 1.88.0, ast-grep 0.51.4, Python 3.15.3, actionlint 1.7.12, ShellCheck 0.12.0, Node 24.19.0 with npm 11.17.0 and Node 26.15.0 with npm 11.21.3. Hosted release gates remain pending.

## [0.22.0] - 2026-12-08

### Added
- **Unified `devtrim clean` (`devtrim clean` / `devtrim clean all`):** previews and applies every actionable category in one command (excluding report-only `leftovers`), sharing `ops::apply_routed` and `app::run_routed_plan` with `devtrim free <SIZE>` so every finding is routed back to its owning category's `Op::apply` for full reassertion, liveness probing, locking, write-ahead journaling, and `VerifiedTarget` verification. Also exposed in `devtrim mcp` (`operation: "clean"`) under the same Trash-only, `danger <= 8`, digest-bound rule.
- **Additional primary-source verified caches:**
  - `~/Library/Caches/mise` (mise download cache) and `~/Library/Caches/Yarn` (Yarn Classic tarball cache) in `MANAGED_LIBRARY_CACHES`.
  - `~/Library/Caches/pypoetry/cache/repositories` and `~/Library/Caches/pypoetry/artifacts` (Poetry 2.2.1 `config.py:274-280`) carved out in `MANAGED_LIBRARY_SUBPATHS` while keeping `~/Library/Caches/pypoetry` and `~/Library/Caches/pypoetry/virtualenvs` protected.
- **Formal model & property tests:** added the 9th TLA+ model `formal/CompositeClean.tla` (52/52 passing configurations across 9 models under pinned `everystate@0.4.1`) and 3 new fixed-seed `proptest` suites in `src/properties.rs` (28 properties total, covering byte-exact confirm renderers, MCP unattended Trash-only eligibility, and config owner trust).

### Security
- **Config ancestor and symlink-chain validation (`A-1`):** `load_config` now walks and verifies every ancestor directory and intermediate symlink hop from `/` down to `~/.config/devtrim.toml` through verified `O_NOFOLLOW | O_DIRECTORY` handles (opening the final regular file with `O_NOFOLLOW` from its verified parent and refusing disappearance once a config entry is observed) for trusted ownership (`euid` or root), ownership-enforcing volume, non-group/world-writable mode (sticky permitted only above the immediate parent), absence of macOS ACL `allow` grants, and unchanged permission metadata across the check. Guarded by planted case `safety/config-ancestor`.
- **Byte-exact Desktop confirm target details:** `devtrim::engine` now provides injective printable-ASCII renderers (`byte_exact_bytes`, `byte_exact_path`, `byte_exact_argv`) and `byte_exact_label` so every Desktop confirm row renders its target detail as a double-quoted path or explicit `argv: ["program", "arg1", ...]` array with non-ASCII/RTL/homoglyphs escaped as `\u{...}` and non-UTF-8 bytes escaped as `\xNN`, allowing Hebrew/Arabic and non-UTF-8 paths to be reviewed safely in the window.

### Changed
- **Performance (Track F):**
  - Replaced per-subprocess two-thread `mpsc` pipe draining in `src/process.rs` with single-thread non-blocking `rustix::event::poll`, eliminating ~130 thread spawns per full scan.
  - Added fast-path unlinked-worktree detection in `src/worktrees.rs` (skipping `git worktree list` when `.git` is a regular directory with `HEAD` and neither `commondir` nor `worktrees` exists) and `ScanObservations` caching + direct `.git` `symlink_metadata` check in `src/ops/project.rs`.
- **Offline HTML dashboard & static site (Tracks D & E):**
  - Rebuilt the offline `devtrim dashboard` payload into a compact indexed schema with zero-CLS CSS layout, reducing wire bytes by ~88% and eliminating mobile load CLS (`0.138 -> 0.000000`).
  - Eliminated desktop and mobile interactive CLS (`0.027598 -> 0.000000`) on `index.html`, refreshed terminal captures to `v0.22.0`, and preserved strict hashed CSP.
- **Desktop companion UI:** fixed light-mode contrast on the "Shred preview" toggle by pairing a standard `Switch` with an explicit `text_base` / `text_strong` label.
- **CI & mutation harness speed (Track A):** eliminated 34 redundant `cargo test --list` calls in `audit-incidents-controls.py`, batched baseline `--no-run` builds per shard in `planted-violations.py`, and enabled `CARGO_INCREMENTAL=1` for multi-case `lib` mutant shards while preserving every `release-policy.sh` invariant.

### Fixed
- **Journal lock release across concurrent forks:** introduced a shared `FlockGuard` (`src/safety.rs`) that explicitly calls `flock(Unlock)` in `Drop` across `src/journal.rs`, `src/growth.rs`, and `UvCacheLock`, eliminating the intermittent macOS `fork`+`exec` open-file-description lock-retention flake in `attempt_guard_keeps_a_pair_in_one_rotation_generation`.

### Changed (from 0.21.1 post-release site update)
- **Landing page:** links v0.22.0 and shows a second, silent film of the Desktop companion with a written transcript.

## [0.21.1] - 2026-12-07

### Security
- **Config write access:** `~/.config/devtrim.toml` is refused when its group or others can write it, or when an extended ACL allows access, whoever owns it. Before, only a root-owned config was checked and no ACL was read, so a user-owned config that another local account could write (`staff` is every local account's group) still named the extra Codex homes, the activity windows and the protected paths. The refusal names the mode or the ACL. Catcher: `eval_a_config_other_accounts_can_write_is_refused` (incident D-20). The mode and the ACL must describe one permission state (the file's change time is compared around the two reads), a config on a volume mounted to ignore ownership is refused, and the refusal names `chmod go-w` or `chmod -a# <index>` (which removes the granting entry and keeps any deny entry) after telling the reader to check the contents. The check covers the file itself; the folders above it are not checked yet.
- **An MCP apply only moves items to the Trash:** `devtrim mcp --allow-apply` now refuses a plan that holds anything it cannot undo. The rule was "danger 8 or less and no `--shred`", which let through typed commands: a simulator delete (danger 4) or a Docker prune (danger 6) ran on the calling agent's `approved_by_user: true` alone, while the refusal text and the formal model said permanent deletion was refused. The rule is now an allow-list, every actionable finding a Trash move, and `plan`, `free_plan` and `apply` share it; `free_plan` used to call a plan with permanent items eligible. The refusal names the CLI command to run at a terminal, and a refusal for a missing or stale digest no longer hands back the fresh one. `SECURITY.md` gains an MCP section that says `approved_by_user` is the caller's word. Catchers: `eval_mcp_apply_refuses_a_plan_holding_a_permanent_command` and planted case `mcp/trash-only` (incident D-21). `plan`, `free_plan` and a dry-run `apply` now report one `eligible_for_mcp_apply` value, false on a read-only server and when the scan reported errors, since a live apply refuses both.
- **Desktop companion escapes names before drawing them:** every scanned name, journal record, config value and line of CLI output now passes through the escape the CLI applies at its terminal. The toolkit reorders text after a bidirectional override and breaks at a newline, so a name drawn raw could show a row in the confirm dialog other than the target it stood for; the plan digest still bound the real targets. A review no longer opens over an apply in flight, an arriving free plan opens only when no dialog is open, the result of a plan with typed commands no longer says everything went to the Trash, and a category with no permanent mode says so under Shred preview instead of waiting for a preview that never comes. `SECURITY.md` gains a Desktop section. Catchers: `desktop_views_draw_text_only_through_the_escape` in the root crate, which planted cases `desktop/escape-shown` and `desktop/escape-text` prove can fail, and `no_screen_draws_a_hostile_name_raw` in the Desktop crate (incident D-22). Review before release found the Vitals screen's unavailable-metric reasons still drawn raw; they pass the escape too, and the confirm dialog wraps each target's whole path instead of shortening it. A plan is not offered for review in the window when a target's name is not valid UTF-8, or when a row it would draw (a path, a label or a typed command line) holds right-to-left letters, because the row could read as something other than the bytes the digest binds; the CLI reviews it. Most printable characters are still drawn literally (a backslash is drawn doubled), so a trailing space, an invisible letter or a look-alike can make a row read as another name; `SECURITY.md` states the limit, and for a name that is valid UTF-8 the quoted string in `--json` output holds its exact characters. Under a home folder or scan root named in Hebrew or Arabic, every review whose rows hold a path below it is refused in the window.
- **Trash moves check the filesystem of every folder above the target:** Foundation resolves the path again in a decomposed spelling, which is the same name only where lookup ignores normalization. The sink checked the target's own folder for APFS or HFS+; it now checks each folder from `/` down, so an Apple volume mounted below a foreign filesystem is refused too. `SECURITY.md` states what the type-name check stands for and how it was observed. Catcher: `a_trash_ancestor_on_a_foreign_filesystem_is_refused` (incident D-23).
- **`serde_json` 1.0.157:** the three lockfiles move from 1.0.154 (1.0.151 in `fuzz/`) to 1.0.157 for [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650) (parsing a `Value` from untrusted input can overflow the stack) and [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649). The hosted audit on the release pull request reported both; the local audit had run against an older advisory database.

### Changed
- **Desktop companion screens:** every screen is rebuilt around one plain panel with aligned columns and tabular figures. The overview leads with free space and a usage bar that changes colour at 85% and 95%; the confirm dialog sizes to its content and lists each target with its action, path and size in a bounded scrolling list; the inspector stacks under the findings list in a narrow window; the page title is a heading for assistive technology. The data-loss notice, the typed-size gate and the confirm condition are unchanged.
- **Desktop companion icon:** a layered Icon Composer document (`desktop/assets/AppIcon.icon`) replaces the missing app icon; `desktop/scripts/build-icon.sh` compiles it and `bundle-app.sh` packages the result. The bundle script's copy loop now writes until every byte is written.

### Fixed
- The CI and release workflows no longer pipe a tool's `--version` into `grep -q` (fourteen lines, ShellCheck 0.12 SC2337): under `pipefail` the early-exiting `grep` could fail the step by timing. Each captures the output first; `release-policy.sh` asserts the new lines.

### Verification
- The planted-violation table holds 302 cases (305 test runs); its runner copies `desktop/src` so the root crate's Desktop guard can be mutated.
- Local gates ran with TruffleHog 3.100.1, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0 and 0.12.0, and Node 26.13.1 with npm 12.2.3. The hosted workflows run the pinned versions (TruffleHog 3.97.1, ShellCheck 0.11.0, Node 24.19.0 with npm 11.17.0), and theirs is the authoritative run.

### Documentation
- `docs/agents/verification.md` discloses that the tracked agent Stop hook runs `scripts/verify.sh` from whatever branch is checked out, so an unreviewed branch is read with `git show`, not checked out, in a session that has the hook.
- Landing page (`index.html`) lists the 0.21.0 commands it omitted: `suggest`, `growth`, `snapshots` and `free <SIZE>` join the commands table, a "For coding agents" group covers `mcp` and `skill`, and the install section gains a build-from-source card for the Desktop companion. The page, the manual's `free` card and `llms.txt` now say that a `free` plan can hold Docker and simulator findings, which are removed for good rather than moved to the Trash. No binary change.

## [0.21.0] - 2026-12-06

### Added
- **Goal-based least-regret planner (`devtrim free <SIZE>`):** ranks actionable findings across categories by `(RebuildCost, danger, -size_bytes)` — choosing zero-cost superseded items (`None`), then auto-redownload caches (`Redownload`), then local rebuilds (`Rebuild`), and last irreplaceable history (`Irreplaceable`) — and routes `--apply` back to each owning category's `Op::apply` for full revalidation (`src/free.rs`, `src/report.rs`).
- **Disk growth & burn-rate runway (`devtrim growth [--since <days>] [--record]`):** stores bounded `~/.local/state/devtrim/snapshots.jsonl` samples (handle-anchored `O_NOFOLLOW` ancestor walk, exclusive `flock`, unique `0600` `O_EXCL` temp file + atomic `renameat`, max 720 records; withholds recording on volume or scan errors), computes category deltas and spike anomalies, and projects `days_until_full` when free space is shrinking (`src/growth.rs`).
- **Read-only local APFS snapshot naming hints (`devtrim snapshots`) & unexplained large directories (`devtrim suggest [--top N]`):** parses `/usr/bin/tmutil listlocalsnapshots /` with backup/system naming-convention hints (leaving ownership unverified) and surfaces large uncategorized directories under scan roots as `Action::Info` (`src/snapshots.rs`, `src/suggest.rs`).
- **Native stdio JSON-RPC 2.0 MCP server (`devtrim mcp [--allow-apply]`) & agent skill (`devtrim skill`):** exposes 12 tools (`overview`, `scan`, `list_findings`, `explain_path`, `plan`, `free_plan`, `growth`, `snapshots`, `suggest`, `history`, `disk`, `apply`) with zero extra crate dependencies, bounded incremental framing, strict JSON-RPC 2.0 validation, and per-request config reload. Runs strictly read-only by default; executing `apply` requires launching `devtrim mcp --allow-apply` plus `dry_run: false`, `approved_by_user: true`, an exact fresh SHA-256 `plan_digest`, and `danger <= 8` (`--shred` and `danger >= 9` are always refused unattended) (`src/mcp.rs`, `src/skill.md`).
- **Cryptographic plan-digest binding (`--expect-digest <SHA256>`):** `report::plan_digest` hashes raw target bytes, `(dev, ino, gen)` preview identities, actions, complete `CommandAuthority` (including Docker/Buildx backing node endpoints and container IDs), danger, and sizes; CLI `--apply --expect-digest` and MCP `apply` fail closed on any drift, even when the fresh plan becomes empty (`src/report.rs`, `src/app.rs`, `src/mcp.rs`).
- **Read-only Claude Code native version reporting & expanded agent worktree roots (`src/ops/agents.rs`, `src/safety.rs`):** `clean agents` reports superseded executables under `~/.local/share/claude/versions/` (older than both the active `~/.local/bin/claude` symlink and the newest rollback copy) as read-only `Action::Info` without deletion authority (since Anthropic's updater ships no lockfile or signed manifest); default project scan roots now include `~/.local/share/opencode/worktree`, `~/.windsurf/worktrees`, and `~/.cursor/worktrees` (14 roots total).
- **Native GPU-rendered macOS Desktop & Menu Bar companion (`desktop/`):** standalone excluded Cargo workspace (`devtrim-desktop`) built on `anomalyco/rune` + `rune-kit` + `rune-mac`, linking the strictly read-only `devtrim::engine` in-process for instant browsing, adding a macOS Menu Bar `Tray`, and routing every mutation exclusively through the verified paired sibling `devtrim --apply --expect-digest <sha256>` binary (900 s timeout, 2 MiB output cap, scrollable exact target list and permanent-command labeling in the Confirm modal, `ConfirmPhase` + `selection_epoch` invalidation + typed-GB gate for `danger >= 9`), plus 9 deterministic headless `--scene` presets and safe exclusive `desktop/scripts/bundle-app.sh` producing `Devtrim.app`.

### Formal Verification, Safety & Site Quality
- **8th TLA+ model (`formal/PlanApplyBinding.tla`):** models cryptographic `plan_digest` binding (including Buildx node identity and Trash/Shred mode), host-level `--allow-apply` opt-in vs caller self-approval, unattended `danger >= 9` refusal, and Desktop `selection_epoch` invalidation (`NoDriftedApply`, `NoHighDangerUnattended`, `NoStaleSelectionApply`); all 46 configurations across all 8 models pass `scripts/formal/check.py` under pinned `everystate@0.4.1` (`docs/state-machines.md`, `docs/invariants.md`).
- **3 new planted-violation mutants & 3 new fixed-seed `proptest` suites:** added `mcp/digest-drift`, `mcp/read-only-default`, and `cli/expect-digest-drift` (299 planted cases total) plus `plan_digest`, `free::select_least_regret`, and `growth::compute` property suites (25 properties total, `docs/bug-properties.md`).
- **Zero-CLS static site fixes (`styles.css`):** fixed three Chrome-verified post-interaction layout shifts (desktop tab button expansion, mobile `.copy` label growth, and `.walk-tabs::after` `inset` transition) to achieve `0.000000` load and post-interaction CLS on `index.html` and `MANUAL.html` under throttled Slow-3G with cache disabled at both desktop (1440×900) and mobile (390×844) widths.

### Security
- Update the video build's `minimatch` override to `11.0.10` for [GHSA-3924-r96c-gp9w](https://github.com/advisories/GHSA-3924-r96c-gp9w), and eliminate `SC2337` (`pipefail` + `grep -q`) in `scripts/update-homebrew.sh`.

### Documentation
- Shrink the always-loaded agent instructions (`AGENTS.md`, identical `CLAUDE.md`) from 115,357 to 31,294 bytes (−72.9%) by moving procedures behind trigger-named pointers to `docs/agents/{apple-platforms,cleanup,reports,verification}.md`. Every rule keeps a home; agents load less context on every session and subagent.

## [0.20.1] - 2026-12-01

### Security
- Update the video build's `ws` to 8.23.0 and `terser` to 5.51.3 for [GHSA-37g9-w4hg-h9qr](https://github.com/advisories/GHSA-37g9-w4hg-h9qr) and [GHSA-6jpm-p5cq-9q44](https://github.com/advisories/GHSA-6jpm-p5cq-9q44). This supersedes the 0.20.0 production candidate, whose hosted audit rejected both advisories before publication.
- Apply those two patches and the [cross-spawn patch](https://github.com/advisories/GHSA-ghv9-86vm-4v8m) to the separate toolchain used to rebuild the historical demo.

## [0.20.0] - 2026-12-01

### Performance
- **Skip empty accessible directories during discovery walks via `ATTR_DIR_ENTRYCOUNT` (`crates/apfs-size`, `src/largest.rs`, `src/ops/node_modules.rs`, `src/ops/project.rs`):** `getattrlistbulk(2)` layouts now request `ATTR_DIR_ENTRYCOUNT`, `ATTR_CMN_USERACCESS`, and `ATTR_CMN_FLAGS`, setting `can_skip_empty` only when a directory has zero entries, `R_OK | X_OK` user access, is not a mount point, and carries neither `SF_FIRMLINK` nor `SF_DATALESS`. Fail-closed deletion vetoes (`artifacts::authored_entry_under_bulk`) and target measurements (`safety::walk_tree_bulk`) still enumerate every child with `O_NOFOLLOW`.
- **Skip redundant Git reflog spawns and reuse project root scans (`src/ops/project.rs`, `src/ops/leftovers.rs`, `src/ops/node_modules.rs`):** `ScanObservations::activity_if_stale` avoids spawning `git log -g` when HEAD's UTC commit date already proves the repository active past the cutoff (while apply keeps full fresh checks); `Leftovers` reuses the shared `ProjectRootScan` and canonicalizes each repository once while keeping `follow_root_links(false)` on supplemental child walks and preserving unread-folder reporting for direct `.git` directories. Over the benchmark corpus (`scripts/perf/counters.py --runs 7`, byte-identical stdout): `scan --json` 5.07B → 712M instructions (−86.0%, 14 → 9 spawns), `purge --json` 5.13B → 279M (−94.6%, 11 → 6 spawns), `largest --json` 6.22B → 325M (−94.8%), `worktrees --json` 5.71B → 322M (−94.4%); over the zero-noise file-heavy corpus: `scan --json` 204M → 185M (−9.6%), `purge --json` 72M → 63M (−12.8%), `largest --json` 135M → 129M (−4.4%).
- **Offline dashboard & manual responsiveness (`src/dashboard/style.css`, `src/dashboard/app.js`, `MANUAL.html`):** deduplicated dark-mode CSS tokens (−2,762 B in `style.css`, −1,843 B in generated HTML, pixel-identical across desktop/mobile dark/light), added `Intl.Collator` sorting, `WeakMap` click delegation, `rAF`-coalesced `ResizeObserver`, and `scheduler.yield()` search chunking with synchronous sequence invalidation; deferred `MANUAL.html` search text indexing until first filter.
- **CI & mutation-harness acceleration (`scripts/tests/planted-violations.py`, `scripts/tests/planted-violations-controls.py`, `scripts/tests/release-policy.sh`, `src/process.rs`, `tests/cli.rs`):** binary-only `--bin devtrim` rebuilds on CLI-only integration mutants (with deterministic cloned-worker `CARGO_BIN_EXE_devtrim` isolation control), `CARGO_PROFILE_DEV_CODEGEN_UNITS=16` and `CARGO_INCREMENTAL=0` on mutant lib rebuilds, balanced slow `process/*` cases across CI shards, tightened orphan-reap waits to 15 s, and single-process Ruby workflow-policy planting (`release-policy.sh` 102.9 s → 21.7 s, `planted-violations-controls.py` 160.9 s → 43.5 s, `process/` mutants 419 s build → 99.7 s total wall).

### Security
- **APFS full Unicode casefold for configured `protect` entries (`src/safety.rs`, `src/properties.rs`):** `protect_component_matches` previously ran NFC before ASCII-only case comparison, letting `CafÉ` / `CafE\u{301}` and APFS full-casefold equivalents (`ſ`, `K`, `ß`, ligatures, Greek `ς`) bypass a configured `protect` entry. It now normalizes NFD → full Unicode/APFS casefold → NFC (incident D-19, planted `protect/unicode-casefold`).
- **Remediate `video/` `cross-spawn` advisory (`video/package.json`, `video/package-lock.json`):** pinned `cross-spawn` `7.1.2` via `overrides` to resolve `GHSA-ghv9-86vm-4v8m` (0 advisories).
- **Forbid `actions/cache` across both CI and release workflows (`scripts/tests/release-policy.sh`):** prevents un-rehashed `.crate` archive reuse in hosted runners.

### Formal Verification & Tests
- **Explicit state machines & two new TLA+ models (`src/process.rs`, `src/ops/mod.rs`, `src/tui.rs`, `formal/BuildxPin.tla`, `formal/UvLockStop.tla`, `docs/state-machines.md`, `docs/invariants.md`):** refactored `Registry`, `QuarantineCleanup`, and `BackgroundWork` into explicit Rust enums making invalid phase combinations unrepresentable; added `BuildxPin` (including documented `_LimitSameSelectorReplacement` counterexample) and `UvLockStop` (`NoLockWithoutAdmissionAfterStop` + `JournalBeginFail`), bringing `scripts/formal/check.py` to 39/39 passing configs across 7 models and 59 documented invariants.
- **Bug-history property suites (`src/properties.rs`, `docs/bug-properties.md`):** expanded from 12 to 22 fixed-seed `proptest` suites (256 cases each, verified red against pre-fix mutations on both Rust 1.100.0 and MSRV 1.88.0), including `effective_actions` non-widening (upgrading invariant F7 from review-only to property-tested), Unicode/APFS `protect` invariance, `SourcePackages` folding, non-normal path refusal, and Git env confinement.

### Refactoring
- **Codebase simplification (`src/app.rs`, `src/ops/`, `src/analyze.rs`, `src/app_storage.rs`, `src/dashboard.rs`, `src/status.rs`, `src/uninstall.rs`, `src/safety.rs`):** deduplicated private config I/O, path containment checks, inventory walks, and process formatting (−126 net production LOC) and made `safety::tests::the_home_folder_is_recognized_under_any_spelling` independent of ambient `TMPDIR` symlinks.

## [0.19.1] - 2026-11-30

### Security
- **Clear every Git repository-local environment variable and disable replacement objects (`src/ops/project.rs`):** `hardened_git` now removes the full set reported by `git rev-parse --local-env-vars` (`GIT_IMPLICIT_WORK_TREE`, `GIT_GRAFT_FILE`, `GIT_NO_REPLACE_OBJECTS`, `GIT_REPLACE_REF_BASE`, `GIT_PREFIX`, and `GIT_SHALLOW_FILE`, alongside the nine variables it already cleared) plus `GIT_ATTR_SOURCE`, and passes `--no-replace-objects` explicitly so clearing `GIT_NO_REPLACE_OBJECTS` cannot let `refs/replace/*` alter HEAD's commit date (planted `git/local-env-vars`).
- **Neutralize empty or relative `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_SYSTEM` to `/dev/null` (`src/ops/project.rs`):** `confine_git_config` previously removed non-absolute values, which let Git fall back to the caller's default global or system configuration when a caller had disabled config with an empty value or passed a relative path. Both variables now point at `/dev/null` instead of being unset (planted `git/config-no-fallback`, and `git/relative-config` mutant updated to compile without warnings).
- **Refuse trailing-slash symlink `gitdir:` and symlinked `commondir` targets in `worktrees` (`src/worktrees.rs`):** `leads_back` now rejects a trailing `/`, `/.` or `/..` on `gitdir:` (closing POSIX `open(..., O_NOFOLLOW)` trailing-slash symlink traversal, and a final `..` that opened the entry's parent while the path still read as `worktrees/<name>`) and a trailing `/` or `/.` on `commondir`; a linked checkout's relative `commondir` such as `../..` stays valid, because the identity check already requires it to resolve to the registry's parent and verifies real-directory identity via `symlink_metadata` on `commondir` and the parent `.git` folder while keeping linked checkouts measurable when `--root` points directly at the linked checkout (incident D-16, planted `worktrees/gitdir-trailing-slash`, `worktrees/commondir-symlink`). Found by the 0.19.1 security audit of unread surfaces.
- **Kill already-registered command groups on a second CLI stop signal (`src/process.rs`, `formal/ProcessRegistry.tla`, `docs/state-machines.md`):** `exit_on_interrupt` now calls non-blocking `try_kill_registered` (`LIVE.try_lock()`) before `std::process::exit(128 + signal)`, so a second Ctrl-C arriving while the first signal is waiting out `SPAWN_GRACE` kills every already-registered process group while holding the lock, without ever blocking if another thread holds it (planted `process/second-signal-kill`; all 29 TLA+ formal configurations re-verified, including the contended `WouldBlock` branch).
- **Reject non-normal `..` targets in `Xcode::apply` and `Artifacts::apply`, and close APFS Unicode casefold for `SourcePackages` (`src/ops/mod.rs`, `src/ops/xcode.rs`, `src/ops/artifacts.rs`, `src/ops/node_modules.rs`, `src/tui.rs`):** shared `reject_non_normal_raw_path` now guards `authorize_xcode_target` (stopping `DerivedData/<pkg>/..` from resolving to `DerivedData`) and `Artifacts::apply` (stopping `<stale>/sub/../../<active>/target` from desynchronizing repo ownership/activity/tracked-file checks from the sink's cleaned target, paired with canonical owner-prefix containment); `is_source_packages` now uses `fold_apfs_ascii` so `ſourcePackages` (`U+017F`) stays protected; `tui::run_apply` gates on `operation.read_only()` uniformly (incidents D-17, D-18; planted `xcode/non-normal-target`, `xcode/apfs-source-packages-fold`, `artifacts/non-normal-target`). Found by the full-repo 0.19.1 security audit.

### Fixed
- **Hermetic `simulators/protect-apply` mutation test (`src/ops/simulators.rs`):** `configured_protect_skips_preview_and_refuses_apply_for_simulator_device` now caps subprocess timeouts to 1 s via `process::LimitCap`, so the `simulators/protect-apply` mutant fails in ~1 s instead of hanging 120+ s on the host's `xcrun simctl` service (incident D-15).
- **Tooling hygiene (`scripts/video-audit.py`, `scripts/verify.sh`):** `video-audit.py` now refuses `"url": null` cleanly via `Refused` instead of raising `TypeError` (covered in `scripts/tests/video-audit-controls.py`, 29 cases); `verify.sh` unsets ambient `RUSTC` and `RUSTDOC` before selecting the pinned and MSRV toolchains.

## [0.19.0] - 2026-11-29

### Performance
- **Size walks read the private-size lower bound at half the kernel's cost (`crates/apfs-size`, `src/safety.rs`):** asking `getattrlistbulk(2)` for `ATTR_CMNEXT_PRIVATESIZE` was about 60% of the instructions a preview retires. A walk now asks for APFS's sharing flag instead: a file that shares no block has its data fork's allocation as its private size, and only files that may share blocks (clones) send their folder through the full request, with the rest of that walk. Over the benchmark corpus (`scripts/perf/counters.py`, outputs byte-identical): `scan --json` 7.69G → 3.05G instructions, `purge --json` 7.00G → 2.74G, `clean node-modules --json` 3.46G → 1.37G; over the same corpus cloned and reshaped like a pnpm install, every file a clone, within −11% to +3%; the worst shape, every clone in a few large flat folders, costs +44%.

### Tests
- **Bug-history properties (`src/properties.rs`, `docs/bug-properties.md`):** twelve `proptest` properties, on a fixed seed with 256 cases each, state over generated inputs the invariant fourteen pure-function fixes restored (grapheme-safe wrapping, keypair name folding, thermal and `netstat` parsing, Codex version spelling, `lsof` name decoding, journal result joining, Docker sizes, the simulator disclosure total and the stopped-apply wording); each was run red against its fix's pre-fix logic. The document classifies all 66 fix commits by the test, eval or planted case that catches each. Run them with `cargo test --locked --lib properties`.

### Fixed
- **Security: a program a scanned repository holds no longer runs through a relative `PATH` entry on Git 2.44–2.45 (`src/ops/project.rs`):** before an alias, those versions run a command they lack as a builtin (`refs`, which the new-repository check asks for) as `git-refs` found on `PATH`, after `-C` has moved into the repository, so an entry such as `node_modules/.bin`, or an empty one, named a file inside it during a preview. Git now receives only the absolute entries of `PATH`, and no `PATH` at all when none is absolute, since Git turns an empty one into `<exec-path>:`, whose last entry is the repository again. In every Git version the caller's `GIT_EXEC_PATH`, which Git resolves inside the repository when relative, is removed, and so is a relative `HOME`, `XDG_CONFIG_HOME`, `GIT_CONFIG_GLOBAL` or `GIT_CONFIG_SYSTEM`, which would name a configuration file there (planted `git/no-absolute-path`, `git/exec-path`, `git/relative-config`). Found by the 0.19.0 security audit; caught by `eval_a_repository_program_never_runs_through_a_relative_path_entry` (planted `git/absolute-path`).
- **A running `swift build` now protects the repository it builds (`src/safety.rs`):** the build-process probe matches exact process names, and SwiftPM's build runs as `swift-package`, not `swift`, so `artifacts` and `node_modules` judged such a repository by its age alone. `swift-package`, `swift-build` and `swift-frontend` are now build processes (planted `liveness/swift-package`). Found by the 0.19.0 security audit and confirmed with a real `swift build` under Swift 6.4.2.
- **The Xcode open-file probe resets at each file set (`src/safety.rs`):** a file set `lsof` left without a name could lend its device to the next, which was then set aside as another volume's instead of judged against DerivedData. Each descriptor line now clears the earlier set, as the other `lsof` parsers already did (planted `liveness/lsof-file-set-reset`).
- **The Xcode open-file probe refuses a file listed without its name (`src/safety.rs`):** a file set that ended without an `n` line was dropped, so DerivedData could be judged without a file Xcode held open whose path was unknown. Such a set now refuses that folder's judgement, like a file `lsof` could not name; 43,504 file sets from a real `lsof -F tDn` on the development machine all carried a name (planted `liveness/lsof-unnamed-file`).
- **Security: a scanned repository's `alias.refs` no longer runs on Git 2.44–2.45 (`src/ops/project.rs`):** those versions honor `--no-lazy-fetch` but have no `refs` builtin, so the new-repository check's `git refs verify` expanded the repository's own `alias.refs`, and a `!` alias ran a shell command during a preview (and could make a damaged repository read as new). Every hardened Git query now passes `-c alias.refs=`: command-line config is read last and wins, and an empty alias makes Git exit instead (git v2.45.0 `alias.c`, `git.c` `handle_alias`); where `refs` is a builtin no alias applies. `eval_a_repository_alias_never_runs_where_git_lacks_refs` reproduces Git 2.45's alias lookup in a stub, with a positive control (incident D-13, planted case `git/alias-refs-override`).
- **Release gate: a busy disk-image helper no longer fails the device-boundary test (`scripts/tests/app-storage-devices.py`):** hosted runners answered `hdiutil create` with `Resource busy` right after the previous scenario's detach, failing v0.17.2-beta1 (run 45761956154) and the first v0.18.0 production gate (run 46229126299). That exact answer is now retried up to five times with a growing pause; any other failure still fails the test. `a_busy_disk_image_create_is_retried` drives it through a stub that answers busy once (incident D-12).
- **Release gate: the whole planted-violation table fits the release job again (`scripts/tests/planted-violations.py`, `.github/workflows/release.yml`):** the release job runs all 287 cases on one `macos-15-intel` runner, and v0.19.0-beta1 ran out of the harness's fixed 3600-second budget with 200 of 290 test runs done (v0.18.0-beta2 had used 3314 s for 276, v0.18.0 2493 s). The budget is now 7800 seconds and the gate job's limit 150 minutes; `tests/release_budget.rs` fails when the table outgrows the budget at 25 seconds a case or the budget outgrows the job.

## [0.18.0] - 2026-11-27

### Performance
- **Streaming `getattrlistbulk(2)` & parallel discovery (`crates/apfs-size`, `src/ops/`, `src/analyze.rs`, `src/largest.rs`, `src/dashboard.rs`, `src/safety.rs`):** added streaming `BulkBuffer` / `BulkMode::{Full, SizeOnly, StatsNoPrivate}` / `visit_dir_names` visitors, unified single-pass parallel project discovery with shared `TrackedIndex` observations, fused artifact inspection and sizing (`dir_measure_while`), coalesced `diskutil` snapshot probes, and parallelized `caches`, `status`, `analyze`, `largest`, and `dashboard` walks (verified with byte-identical JSON output across all 9 deterministic CLI commands in the interleaved LTO A/B harness, wall- and CPU-time reductions on `scan`, `purge`, `dashboard`, `artifacts`, `node-modules`, and `analyze`, and wall-time reductions on `caches`, `status`, and `xcode`).
- **Subprocess EOF condvar wakeup & active TUI responsiveness (`src/process.rs`, `src/tui.rs`, `src/analyze.rs`, `src/status.rs`):** replaced fixed-backoff subprocess wait polling with pipe-EOF `Condvar` wakeups and tuned active background-worker TUI polling to 16 ms (idle 80–100 ms), with release profile `codegen-units = 1`.
- **Site & offline dashboard (`index.html`, `MANUAL.html`, `styles.css`, `src/dashboard/`):** minified static assets and poster WebP (landing-page files: `index.html` `45,233 -> 42,443 B` `-6.2%`, `styles.css` `22,307 -> 17,825 B` `-20.1%`, `media/demo-poster.webp` `26,808 -> 9,434 B` `-64.8%`, combined landing assets `94,348 -> 69,702 B` `-26.1%`; single-file `MANUAL.html` with inline CSS `97,568 -> 90,073 B` `-7.7%`), added adaptive `prefers-color-scheme` dark mode, CSS `content-visibility` containment, `loading="lazy"` below-fold video, single-pass `escape_script_json`, and O(1) `findingByPath` + `DocumentFragment` + `rAF`-debounced dashboard rendering.

### Release
- **Hosted release gate budget (`.github/workflows/release.yml`):** the read-only deterministic release gates job now allows 120 minutes instead of 60. On the hosted `macos-15-intel` runner the v0.17.2 job already took 59 min 17 s, and with the nine new planted-violation cases `v0.18.0-beta1` was cancelled at the limit twice while the planted-violation stage was still running; no gate changed.

### Security
- **Trash move refuses a shared folder above its target (`crates/apfs-size`, `src/ops/mod.rs`, `SECURITY.md`):** macOS offers no descriptor-anchored Trash API, so `NSFileManager` resolves the target's path again after the sink's parent-anchored identity check; an account able to rename or replace a folder above the target in that window could have a different object moved. The Trash branch now walks top-down from `/` to the target's parent via `openat(..., O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)` and refuses unless every opened directory descriptor belongs to the current user or root, carries no non-`deny` extended ACL (`acl_get_fd_np`, checked before modes on the same descriptor), lies on an ownership-enforcing volume (`fstatfs`), and is writable by others only when sticky and above the parent (a `delete` grant on the target outranks a sticky parent), re-verifying each child's binding in its validated parent via `statat(..., SYMLINK_NOFOLLOW)` and confirming the terminal descriptor matches the open parent holding the leaf — leaving the window only to the same user's processes (planted `trash/ancestor-mode`, `trash/ancestor-acl`, `trash/parent-sticky`, `trash/parent-identity`). Present since the Trash sink was written; found by the 0.18.0 release security gate.
- **Same-device `getattrlistbulk(2)` mount-point guard (`crates/apfs-size`, `src/safety.rs`, `src/analyze.rs`, `src/largest.rs`, `src/dashboard.rs`):** request `ATTR_DIR_MOUNTSTATUS` (`DIR_MNTSTATUS_MNTPOINT | DIR_MNTSTATUS_TRIGGER`) in every bulk layout, reject `'/'` in kernel-returned entry names, require `ATTR_CMN_FLAGS` in `BulkLayout::Full`, and treat mount-point directories as foreign filesystem boundaries without descending (planted `apfs/bulk-mountpoint`).
- **Interactive Bash 3.2 preview quoting (`src/dashboard.rs`, `tests/dashboard.rs`):** encode `'` as `\047` and `!` as `\041` inside `$'...'` control-character quoting so copied dashboard preview commands cannot trigger interactive macOS `/bin/bash` or `/bin/sh` history expansion and command execution (planted `dashboard/bash32-histexpand`).
- **Hostile Git `core.worktree` & APFS submodule identity (`src/ops/project.rs`):** pin `--git-dir <canonical>/.git --work-tree <canonical>` (verified regular file or directory) on repo-backed `hardened_git` queries so `.git/config` `core.worktree` cannot empty `TrackedIndex::list` or `records_submodule`, and match recorded `160000` submodules by `(dev, ino)` volume identity on APFS (planted `git/core-worktree-pin`).
- **APFS Unicode full-casefold guards (`src/ops/artifacts.rs`, `src/ops/mod.rs`):** expand all 11 pure-ASCII full-casefold Unicode codepoints (`U+00DF`, `U+017F`, `U+1E9E`, `U+212A`, `U+FB00`..`U+FB06`) in `is_terraform_state_name`, `EXCLUDED_NAMES`, and `is_node_modules_name` at both scan and apply (planted `artifacts/apfs-tfstate-fold`).
- **Docker builder isolation & config validation (`src/ops/docker.rs`, `src/ops/mod.rs`, `tests/eval_system.rs`):** isolate `DockerImagePrune`, `DockerBuilderPrune`, and `DockerBuildxPrune` with per-attempt `0700`/`0600` `DOCKER_CONFIG` + `BUILDX_CONFIG` trees (cleaned up on drop via the verified deletion sink) and strip `DOCKER_CONTEXT`/`BUILDX_BUILDER`; isolate read-only `docker` scan probes against a validated private `0700` snapshot so Docker never rereads ambient `DOCKER_CONFIG/config.json`; pin `.current_dir(&ctx.home)` on all `docker` commands; validate `DOCKER_CONFIG` (including default `~/.docker`), its ancestors, `config.json` (`O_NOFOLLOW | O_NONBLOCK | O_NOCTTY | O_CLOEXEC`, owner, non-group/world-writable, regular-file, 1 MiB cap), and every `cliPluginsExtraDirs` / `cli-plugins` path and ancestor before `journal::begin` (planted `docker/builder-prune-isolation`).
- **Docker trust paths accept root-equivalent group write and dangling plugin links (`src/ops/docker.rs`):** the plugin, config and state-dir checks refused any group-writable folder, so on a standard Homebrew Mac (`/opt/homebrew/lib` is `0775 <user>:admin`, `/Applications` is `0775 root:admin`) `clean docker` failed outright. Group write is now trusted only when the group is `wheel` (0) or `admin` (80), whose members can already act as root; world write without the sticky bit, and group write by any other group, still refuse. A plugin symlink left dangling by an uninstalled OrbStack or Docker Desktop counts as no plugin when every existing folder on its way passes the same owner, ACL and writer checks; one into a world-writable folder, or into a missing `/Volumes/<name>` where any local user can mount a disk, still refuses.
- **Docker scan snapshot survives its own `buildx` state (`src/ops/docker.rs`):** the private scan directory is reused between runs, and where `DOCKER_CONFIG` holds no `buildx/` folder, `docker buildx ls` created one inside it on the first scan, so every later scan refused it as an unexpected entry and the category failed. A real `buildx` or `contexts` directory owned by the current user and writable by nobody else, by mode or ACL, is now accepted; a link, a file or a looser directory still refuses.
- **Fail-closed `lsof` mount-fallback & per-item liveness (`src/safety.rs`, `src/ops/agents.rs`, `src/ops/project.rs`, `src/ops/node_modules.rs`, `src/ops/artifacts.rs`, `src/ops/purge.rs`):** upgrade `executable_mappings` and `lsof_cwds_of` to `-F fDn`, fail closed on same-volume Apple `lsof` `<mount> (<mntfromname>)` fallbacks, match Codex release executables by `(dev, ino)` identity across firmlink/symlink/case spellings (planted `agents/lsof-mount-fallback`), re-probe live build processes before each removal in project apply loops, and filter non-actionable findings before partitioning in `Purge::apply_with_process_cwds`.
- **Go & Gradle cache boundaries (`src/ops/caches.rs`):** reject `GOMODCACHE` at or inside an owning Git repository at scan and apply (planted `caches/go-owning-repo`), replace mutually exclusive `CacheKind` dispatch with additive `CacheGuards` enforcing Gradle liveness and repository containment on overlapping targets (planted `caches/go-gradle-overlap`), propagate `gradle_user_home` and `paths_overlap` errors fail-closed, and scope Gradle `pgrep` with `-U <uid>`.
- **Swiftly config & `uninstall` / `leftovers` / Homebrew hardening (`src/ops/toolchains.rs`, `src/uninstall.rs`, `src/ops/leftovers.rs`, `scripts/update-homebrew.sh`, `MANUAL.html`):** read Swiftly `config.json` non-blocking with regular-file/1 MiB checks and fail closed on dangling `~/.swiftly` / `config.json` symlinks or explicit missing `SWIFTLY_HOME_DIR` (planted `toolchains/swiftly-dangling-symlink`); enforce raw `OsStr` equality and non-symlink checks on `~/Applications`, `.app`, and `Contents` in `uninstall`; reject symlinks on `.supergoal/{evidence,perf}` and trailing `/` or `/.` on `gitdir` in `leftovers`; resolve exact tag refs in `scripts/update-homebrew.sh`; guard malformed URL hash fragments in `MANUAL.html`.

## [0.17.2] - 2026-11-26

### Security
- **Local Git hooks installation (`scripts/install-hooks.sh`):** stop pointing
  `core.hooksPath` directly at the tracked `.githooks/` directory, where
  checking out an untrusted branch could supply and execute hooks (such as
  `post-checkout`) before review. `scripts/install-hooks.sh` copies the
  reviewed `pre-commit` and `pre-push` hooks into `<git-common-dir>/hooks` and
  replaces local `core.hooksPath` with that out-of-tree path. It reads the
  hooks from local `main`'s commit, so running it on another branch still
  installs the reviewed ones; `release-policy.sh`
  and `eval_local_hooks_installer_keeps_hooks_outside_working_tree` enforce it.
- **Confine Git discovery to the marker folder:** `hardened_git` now
  canonicalizes each repository root and sets `GIT_CEILING_DIRECTORIES` to its
  canonical parent (refusing a missing parent, and a parent whose path holds
  `:`, which the colon-separated setting cannot name, with an error that says
  so), so an empty
  `.git` directory or dangling `.git` symlink can no longer let an ancestor
  repository (including a stale dotfiles repository at `$HOME`) decide
  staleness or tracked files for `node-modules`, `artifacts`, or `purge`
  (planted `git/discovery-ceiling`).
- **Configured `protect` covers `clean simulators`:** unavailable simulator
  devices whose device folder (`~/Library/Developer/CoreSimulator/Devices/<UDID>`)
  matches a configured `protect` entry are skipped during preview and refused
  fail-closed at apply via `validate_config_protect_for_command` (revalidating
  protect symlink aliases before invoking `xcrun simctl delete`, planted
  `simulators/protect-scan`, `simulators/protect-apply`, `safety/cmd-protect`).
- **Trash path encoding and filesystem guard:** `remove_path`'s Trash branch
  now refuses non-UTF-8 paths and non-APFS/HFS filesystems before calling
  `NSFileManager` (pointing operators to fd-anchored `--shred`), closing the
  percent-encoding and normalization mismatch on byte-transparent mounts
  (planted `trash/non-utf8-refused` covers the non-UTF-8 refusal; the
  filesystem check has unit tests only).
- **Execution-context principal guard:** `dirs_home` now refuses execution when
  `euid != ruid`, when `egid != rgid`, or when canonical `$HOME` is owned by a
  different UID than `euid` (such as `sudo` preserving `$HOME`; planted
  `safety/exec-context` covers the `$HOME` owner check, unit tests the ID
  checks). `load_config` requires a regular file of at most 1 MiB owned by the
  user, or by root and writable by no group or other account (a Nix
  home-manager link into `/nix/store` keeps working); journal parent creation verifies owner before
  `fchmod(0o700)`; both rules have unit tests and no planted case.
  `removable_now` checks `AtFlags::EACCESS`, which with real and effective IDs
  now required equal behaves as the default does, so no test can tell them
  apart.

### Changed
- Build and release with Rust 1.100.0, the current stable release, in place
  of 1.98.1: `rust-toolchain.toml`, both hosted workflows, the pre-push hook,
  the planted-violation harness and the release policy move together. MSRV
  stays 1.88.0. No source change.
- The release fuzz job installs the current nightly instead of the dated
  `nightly-2026-08-25`, so each release fuzzes on a fresh compiler. Only
  fuzzing uses nightly; the shipped binary is still built by the pinned
  stable compiler.

### Added
- An incident ledger, `docs/incidents.md`: each defect met after commit, with
  the check that now catches it. `scripts/tests/audit-incidents.py` runs in
  `verify.sh` and CI and fails when a row's version or commit no longer
  exists, or its catcher is no planted case and no test `cargo test` runs. Building it found that 0.11.0 had deleted the two tests
  0.7.0 added for two of its fixes, unnoticed; the rows name the tests that
  guard those fixes now.
- A bounded model of the apply stop protocol (`journal::tests::stop_model`):
  every plan of one to three attempts, with the stop before each step, through
  the real `admit`, `begin` and `finish`. 0.15.0's bug, a stop between the
  stop check and uv's lock leaving the lock unjournaled, is replayed as its
  negative control, and planted mutants prove the model fails on it.

### Fixed
- `clean caches` no longer offers npm's whole cache folder. It offers
  `_cacache`, what `npm cache clean --force` removes, and leaves `_npx`, whose
  installs a running npx tool (an editor's language server, an MCP server)
  loads from there. pnpm's cache is offered as its metadata folders, the ones
  `pnpm cache delete` removes, never its `dlx` installs. Apply refuses the
  whole folder, `_npx` and `dlx` whatever a finding claims, and asks npm for
  its cache root again, refusing a `_cacache` anywhere but directly in it.
  No cache under any authority (built-in, npm's store, pnpm's metadata,
  Homebrew's, Gradle's or Go's) is offered or removed while it holds npm's
  or pnpm's cache folder or lies inside one: at their default folders, where
  `npm config get cache` reports, at `$XDG_CACHE_HOME/pnpm`, and through a
  link (Mole I-11). pnpm's `cache-dir` setting is not asked.

## [0.17.1] - 2026-11-23

### Security
- `trash-empty --only-devtrim` reads each Trash item once. That one
  observation is matched against the journal and becomes the identity the
  sink enforces, so an unrelated item put at a matched item's name before the
  purge is refused instead of removed. The sink also journals a move's
  identity only when it is the object the finding approved, so an item swapped
  in before a move is never recorded as one devtrim moved (CORE-TRASH-1,
  Medium, found by the 0.17.0 gate).
- `trash-empty --only-devtrim` also requires the entry to be the one devtrim's
  move left: the sink journals the entry's status-change time, read through a
  descriptor held across the move, and any later rename changes it. An item
  restored and trashed again by someone else, and a file with another name
  (a hard link), are no longer offered, and the sink checks that time again
  just before removal, so an entry moved again between preview and apply is
  refused and left in the Trash. Items moved by an earlier devtrim carry
  no such time and are no longer offered either; empty the Trash by other
  means or move them again with 0.17.1 (CORE-TRASH-PROVENANCE-1, Medium, found
  by the 0.17.1 gate).
- **Behavior change:** `trash-empty --only-devtrim` is now preview-only and
  refuses `--apply`. The entry time is read just after the Trash move returns,
  so a rename inside that interval cannot be told from devtrim's own, and a
  permanent purge must not rest on evidence that cannot prove the move
  (CORE-TRASH-PROVENANCE-2). It still lists what devtrim moved; purge the whole
  Trash with `trash-empty --apply`. The journal keeps recording identity and
  entry time for a release that can prove the move.
- A reused `worktrees` Git probe folder has its own ACL read before anything
  is created or read inside it, not only after (CORE-GIT-ACL-3, Medium).
- CI and the release workflow discard TruffleHog's stdout, where its printer
  writes each match's raw value, so a candidate credential never reaches an
  Actions log; `--fail` still fails the step. `secret-scan-controls.py` proves
  with the pinned binary that a synthetic match is detected, keeps the failing
  exit and leaves no raw byte in the log (DIST-LOG-1, Medium).
- The `worktrees` dirty count's Git probe folder is refused on a volume
  mounted with ownership ignored, where every file reads as the current
  user's and its ownership and mode checks prove nothing (AR-OWN-1, High,
  found by the 0.17.0 release review). Its ACL check now reads the folder
  chain before the probe creates anything (CORE-GIT-ACL-1) and refuses a
  folder whose name holds a newline, which could forge a line of the `ls`
  listing it parses (CORE-GIT-ACL-2). The count is unavailable in each case;
  every other column is still reported.

### Fixed
- Each output stream of a command devtrim runs holds at most 256 MiB. Past
  it the pipe is closed, which ends the writer, and the call fails naming the
  program and stream instead of growing memory until its timeout
  (CORE-BOUND-1, Low). The largest output measured is a system-wide
  `lsof -d txt` of 1.8 MB.
- `scripts/tests/tui.py` no longer races the TUI or its probes: it accepts a
  probe already reaped when it kills one, waits for the TUI to take keys after
  a plan appears by resending only `?`, and bounds each session at 60 s
  instead of spending 15 s on a loaded machine's scan. It failed most CI runs
  since 0.17.0's security fix; devtrim itself was unchanged.

## [0.17.0] - 2026-11-22

### Changed
- The TUI home is one column. Its first line holds the home volume's free
  space, how full it is and the local snapshot count. Each operation sits on
  one row with its key, its last scan and one word for what it does:
  `to Trash`, `PERMANENT` or `read-only`. These replace the uppercase badges
  and the Selected pane, and the status line describes the highlighted
  operation. The free-space bar is gone.
- Scan everything now ends on the home instead of a flat list of findings. A
  headline names the total, the largest category that moves to the Trash and
  how many categories failed. The highlight lands on that category, so `Enter`
  previews it; a PERMANENT or read-only operation is never picked, however
  large. `v` opens the full read-only report, every finding, note and failure
  included, until an apply changes a category it measured. A failed category
  says `failed` on its row and in the status line, and the run still exits
  nonzero.
- Results rows read size, name, then path. The danger and what applying does
  close the row as fixed columns, so a long name or path gives way and they
  never do. The row number is gone.
- The confirmation leads with what the plan does, then whether it can be
  undone. One permanent item makes the whole plan `PERMANENT: this cannot be
  undone.`; a Trash-only plan is recoverable from the Trash until it is
  emptied. The data-loss notice stays for every plan, and the keys and typed
  answers are unchanged.
- `devtrim --help` lists the commands in the order a cleanup runs (preview
  and clean, the reports, then maintenance and utilities) and ends with
  examples. No command, flag, exit status or JSON document changed.
- Updated `index.html` release links and version headings to verified immutable `v0.16.0` and regenerated `video/film/facts.json`.

### Security
- `worktrees` no longer reads a repository's configuration in the `git status`
  behind its dirty count. A filter driver and an `info/attributes` line added
  while devtrim read the repository could run as the invoking user, because
  the probe neutralized only the filter keys it had listed a moment earlier
  (CORE-GIT-1, pre-existing, found by the 0.17.0 security gate). Status now runs
  through a Git directory devtrim owns, reading the repository's index and
  `info/exclude` as data, and the staged side comes from `diff-index --cached`,
  which converts no content. A planted violation and a feature eval with a
  stubbed `git` that plants the driver mid-probe prove it.
- The Git directory behind that count is refused unless it holds exactly what
  devtrim wrote and no other account can change the folders above it, by mode
  bits or by an ACL `allow` entry (CORE-GIT-2, found by the same gate and the
  release autoreview), and a HEAD naming a missing commit now leaves the
  count unavailable instead of counting every tracked file as staged.

### Added
- Added `llms.txt` (served at `https://mneves75.github.io/devtrim/llms.txt`) and a `For AI agents` section in `README.md` with exact `--json` envelope contracts, exit codes, and safe Trash-first workflows.
- `tests/lockfiles.rs` fails when `Cargo.lock` or `fuzz/Cargo.lock` pins a
  `devtrim` other than `Cargo.toml`'s, naming the update command. A stale
  fuzz lock reached the hosted release gate in 0.12.6-beta1.
- A PTY flow proves Scan everything lands on the home with a failing category
  (a stubbed `docker`) and that `v` opens its report.

### Removed
- The `tui/row-number-width` planted violation and its PTY flow went with the
  row numbers they guarded. `tui/row-keeps-effect` now proves a results row
  keeps its danger and effect whole at its right end.

## [0.16.0] - 2026-11-21

### Added
- Batched APFS directory measurement on macOS via `getattrlistbulk(2)` in `crates/apfs-size` (with automatic fallback to `walkdir` on `ENOTSUP`/`EINVAL`/`ENOSYS` and fail-closed handling on I/O or per-entry kernel errors), while removing the unused `CloneFamily` fields tracked since `0.14.0`.
- Default project root discovery now includes `~/.t3/worktrees` alongside `~/.codex/worktrees` and conventional project directories.
- `clean docker` now discovers local `docker-container` BuildKit builders via `docker buildx ls` and `docker context ls`, deduplicates aliases sharing the same BuildKit node, skips remote/non-running builders, and prunes verified local builders with `CommandAuthority::DockerBuildxPrune` (re-verified at apply).
- `worktrees` enriches each linked worktree note with live `in-use`, `dirty (N changes)`, or `clean` status (via hardened `git status --porcelain=v1 -z` and a single read-only active-process CWD probe; probe failures never claim `clean`) plus `last active YYYY-MM-DD UTC`, while remaining strictly report-only (`Action::Info`).
- `clean leftovers` now reports abandoned `.git/objects/tmp_objdir-*` directories and local AI model stores (`~/.ollama/models`, `~/.lmstudio/models`) strictly as `Action::Info`.
- Mole-inspired TUI upgrades: menu overview summary card (`Selected` pane, yielding cleanly at 64×18), 6-cell proportional inline share bars on results rows at widths `>= 96`, live progress bar on the Working screen for scans and applies, `o` direct jump from `Scan everything` results to an actionable category preview, and an actionable post-apply `trash-empty --only-devtrim` next-step hint when bytes were moved to Trash.

### Changed
- Redesigned `index.html`, `MANUAL.html`, `styles.css`, and `DESIGN.md` (v6) using 2026+ web standards: single-row scrollable walkthrough tabs with scroll-driven fade masks and progressive CSS Anchor Positioning underline, `hidden="until-found"` with `beforematch`, container-queried `.table-wrapper`, CSS `subgrid` architectural pillars, `color-scheme: only dark` on terminal frames, and fixed `tui:overview` (54 cols) and `tui:progress` (live mid-apply capture) frames with regenerated `video/film/facts.json`.
- Retired the `GHSA-g3hv-75wg-m249` npm audit waiver (`video/audit-waivers.json` is now `[]`) by upgrading `eslint` to `10.15.0` and pinning `minimatch` `11.0.8` in `video/package.json`.
- This release's local gates ran TruffleHog 3.100.0, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0, Node 26.13.1 and npm 12.2.2; the hosted run on the pinned versions is the authoritative one.

### Fixed
- `scripts/site/frames.py` now captures `tui:overview` at 54 columns (so category sizes and footer controls are not truncated) and waits for `"1 of 4"` before capturing `tui:progress` mid-apply.

## [0.15.0] - 2026-11-17

### Added
- The TUI menu shows the home volume's free space with a bar and how many local
  APFS snapshots the volume keeps, since a snapshot holds space no scan can
  see. After a scan each operation names what its last scan offered, from the
  same totals `scan` prints; where APFS clones share blocks the size is a range
  from what it frees at least to what it holds (`1.9–21.8 GB`), and a category
  an apply changed asks for a rescan instead of showing a stale size.
- Scan everything lists the ten categories as each finishes — its size and
  finding count, or why it failed — beside the clock.
- An apply shows the item it is on and how many items and bytes are done. `x`
  stops it after the current item or command: the stop is checked in
  `journal::begin` before anything is opened or written, so nothing later is
  attempted, journaled or touched, and the outcome counts what was not
  attempted (`stopped by you: K not attempted`, nonzero exit). The uv cache,
  whose lock file is created before its journal record, decides the stop once
  before taking the lock, so a stop arriving in between still journals the
  attempt rather than leaving the lock behind. `q`, Ctrl-C and the signals
  keep their apply behaviour.
- Findings name what brings a target back when the category has evidence for
  it: `comes back with: cargo build`, the lockfile's install command, or the
  command a cache needs (`REBUILT_BY_COMMAND`). Display only.
- `analyze` names the chain below each folder that holds most of its space
  (`mostly in app/node_modules/ · 77%`, each step at least half of the one
  above, stopping at a Git repository, an install or a bundle); `m` goes to its
  end. `v` marks each entry `OFFERED`, `HOLDS n`, `IN OFFER`, `PROTECTED` or
  `NOT OFFERED` from one fresh read-only scan matched as `devtrim explain`
  matches, and `f` hides what no offer reaches. Neither grants deletion.

### Changed
- The landing page and manual describe these screens with frames rendered from
  the built binary (scan board, menu after a scan, an apply stopped with `x`,
  analyze with verdicts), and a step rail through the preview flow. The film
  facts are regenerated from the pages.
- `scripts/tests/tui.py` waits for the menu to render before reading it, so a
  binary that never draws fails with the reason `release-policy.sh` requires.
- This release's local gates ran TruffleHog 3.99.9, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0, Node 26.13.0 and npm 12.2.2; the hosted run on the pinned versions is the authoritative one.

## [0.14.0] - 2026-11-16

### Added
- Previews also show what a cloned tree frees at least: the sum of its files'
  APFS private sizes (`ATTR_CMNEXT_PRIVATESIZE`), which leave out blocks shared
  with a clone, as `frees at least …: APFS clones share the rest` and
  `frees_at_least_bytes` in JSON. pnpm installs `node_modules` as clones of its
  store: one measured install reads 1.37 GB allocated and frees at least 78 MB
  (a 3 GB clone, deleted, freed 1 MB of free space). Sizes, totals, danger
  scores and every confirmation, `trash-empty --confirm=<gb>` included, keep the
  allocated size: no attribute reveals the blocks a clone edited after `cp -c`
  still shares, so a smaller number could acknowledge less than a plan removes.
  The lower bound appears only on an APFS volume that `diskutil` shows holds no
  snapshot, which keeps blocks the private size leaves out. The one
  `getattrlist(2)` call lives in a separate `crates/apfs-size` crate; devtrim
  itself still forbids `unsafe`.
- Every apply that changes something reports the home volume's free space
  before and after (`summary.home_volume` in JSON), labelled as measured, not
  as freed by devtrim.
- `devtrim disk [--warn-below SIZE]`: free space on the home volume; with
  `--warn-below` a warning only below SIZE, exit 0 either way, for agent
  `SessionStart` hooks.
- `devtrim explain <PATH>`: why a path is or is not offered — built-in or
  configured protection, and every finding that is, holds or lies inside it,
  matched by identity too, so another case spelling of the same folder names
  the same finding.
- DerivedData findings name the workspace their `info.plist` records and say
  `workspace no longer exists` when it is gone; the preview totals those
  folders. A workspace on a `/Volumes` disk that is not mounted makes no claim.
  Information only: no check changed.

### Changed
- This release's local gates ran TruffleHog 3.99.9, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0, Node 26.13.0 and npm 12.2.2; the hosted run on the pinned versions is the authoritative one.
- The landing page links the verified immutable 0.13.1 release after production
  promotion, with regenerated film facts.

### Fixed
- `scripts/tests/read-only-views.py` waits for the blocking probe's PID rather
  than its file, which the stub creates before writing; under heavy load the
  test read the empty file and failed.

## [0.13.1] - 2026-11-14

### Fixed
- The apply journal rotates only when an apply starts, in the CLI and the TUI.
  Read-only commands no longer rename journal files (a `trash-empty
  --only-devtrim` preview could rotate away the oldest ownership evidence it
  was about to read), and a long TUI session now rotates.
- `clean leftovers`: an unreadable `.supergoal` is named as a folder the scan
  could not read; it no longer fails the whole category.
- `installers`: an unreadable `Downloads` or `Desktop`, or an archive that
  cannot be inspected, is one error for that folder; the other folder's
  findings are still listed, and an archive removed during the scan is skipped.
- `toolchains` read errors name the folder.
- `node_modules` notes name the lockfile the install came from (beside it, or
  a workspace's at the repository root); a lockfile that cannot be inspected
  reads `unknown` instead of withholding the repository.
- `scan`: a summarized category names each project once with its own count.
- `analyze`: every folder that was only partly readable during the session is
  reported when it exits, and the exit status counts all of them, not only the
  folder shown last; its help lists every key it accepts.
- `status --watch` shows the resize screen below 64×18.
- `trash-empty --confirm` messages say they measure the previewed items, not
  the whole Trash.
- `scripts/release.sh` retries a failed workflow-run lookup after the tag push
  instead of exiting without recovery guidance.

### Changed
- Code comments that restated code, repeated a nearby string or had gone
  stale were removed or corrected (`plans/017` lists them and the workarounds
  left for later); film, CSP and planted-violation controls now prove each
  plant fails for its own reason.
- The fuzz crate's lockfile moves `rustix` from 1.1.5 to 1.1.6, which the main
  lockfile already used, clearing RUSTSEC-2026-0486 (unsound extended-attribute
  buffers; devtrim makes no extended-attribute calls).
- This release's local gates ran TruffleHog 3.99.9, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0, Node 26.13.0 and npm 12.2.2; the hosted run on the pinned versions is the authoritative one.
- The planted-violations gate proves its mutants on isolated parallel workers instead of one at a time: each worker holds its own source copy and cargo target directory, cloned from the built baseline, and the verdicts print in table order whatever the worker count. It finishes every case before reporting, so one run names every failing case; a worker that raises or a case left without a result is a failure. It reports where its time went, removes its scratch tree when stopped by SIGTERM, SIGHUP or SIGINT, and a later run removes a tree whose recorded process is gone. `planted-violations-controls.py` proves each of those failures is reported. Workflows and `release-policy.sh` are unchanged.
- The landing page links the verified immutable 0.13.0 release after production
  promotion, with regenerated film facts.

## [0.13.0] - 2026-11-11

### Fixed
- `trash-empty` with nothing to purge says so and exits 0; it no longer asks
  for `--confirm=0` and then for `-y` to remove nothing. The Trash root and
  journal checks still run first.
- `installers`, `toolchains` and `simulators` apply continue past a refused
  finding and still exit nonzero. `installers` names an age-gate refusal as a
  file that changed since the preview, not as one outside its folders.
- `simulators` apply no longer walks every device folder before and after the
  plan, so one unreadable working simulator no longer refuses the whole apply.
- `worktrees`, `clean leftovers` and `uninstall` keep a row whose folder was
  only partly readable, mark its size as a lower bound, and exit 1.
- `icloud` names a file it cannot measure instead of failing the whole report;
  `largest` stays on one device.
- Read errors for the Trash, Xcode support folders and Codex releases name the
  path; `dashboard` errors name the command once.
- The Xcode liveness probe asks only for the current user's processes, as the
  build-process probe does; Codex release apply runs the system-wide `lsof`
  probe once per release instead of twice.
- `--apply`, `--yes`, `--yolo` and `purge` help text match what they do;
  `uninstall` no longer claims `~/Applications` bundles are protected.
- A Trash holding only items that cannot be measured says nothing was offered
  instead of "nothing to purge".

### Changed
- TUI: the results title leads with the mode it will apply (READ-ONLY,
  TRASH-FIRST or PERMANENT); the confirmation states its effect ("Moves 3 items
  (7.2 GB) to the Trash."), clears the screen behind it and shows only its keys
  (`y apply · n/Esc cancel`); the menu badge PREVIEW is now TRASH; the header is
  one row and taglines are gone; status lines carry neutral, refusal or failure
  colours; cut rows end in "…"; the path column names the project; startup
  diagnostics survive the first scan; a footer too wide for the terminal drops
  `Enter details`, `r rescan` and `s` first and never `q`, `b` or `?`.
- `analyze`: going up reselects the folder you came from; PgUp/PgDn, g/G and
  Home/End page; folders end in "/"; the status counts errors.
- `status --watch`: unavailable reasons come before processes, the health line
  takes its band's colour, and the footer says how old the sample is. The disk
  row's percentage is labelled as a share of used plus available space.
- Internals: one report tail and exit rule, one error-finding constructor, one
  `.git`-file parser, one category-name table tied to `ops::all()` by a test,
  narrower visibility and a test context constructor; 393 fewer lines with no
  behaviour change.
- The demo film shows the new confirmation.
- This release's local gates ran TruffleHog 3.99.8, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0, Node 26.13.0 and npm 12.2.2; the hosted run on the pinned versions is the authoritative one.
- Landing page and manual: the terminal frames show the TUI's real colours, the
  Homebrew install line is on the first screen, a three-step walkthrough shows
  preview, leave one out and confirm, and every command sits in one table
  grouped read-only, Trash and permanent, linking to its manual section.
- The landing page links the verified immutable 0.12.6 release after production
  promotion, with regenerated film facts and recorded delivery evidence.
- Agent instructions (`AGENTS.md`, `CLAUDE.md`): the Apple-platforms section
  names the owner's current rule file, the Xcode bundle paths without stale
  versions, and the current skills folder. A new `.claude/settings.json` asks
  before any `--apply` run and adds a Stop gate on `scripts/verify.sh offline`.

## [0.12.6] - 2026-11-02

### Added
- `app-storage`: metadata-only WhatsApp storage reporting, plus saved Screen
  Studio project discovery under explicit `--root` paths. Allocated bytes count
  each physical file once, including aliases of overlapping roots; partial reads
  return nonzero and bounded detail retains omitted measured bytes.
  Every finding is informational and mutation flags
  are refused; neither media nor projects gain cleanup authority.

### Fixed
- `app-storage` preserves existing apply journals and their rotations. Explicit
  child roots remain discoverable when a parent root cannot be enumerated;
  physical identity still prevents overlapping measurements from being counted twice.
- A foreign-device entry no longer hides same-device siblings from WhatsApp
  or Screen Studio inventory; the filesystem boundary still remains excluded.
- The fuzz lockfile records the local release crate version, so release fuzzing
  no longer rewrites that metadata and fails the clean-checkout gate.

### Changed
- The landing page links the stable 0.12.5 release.

## [0.12.5] - 2026-11-02

### Changed
- The landing page links the stable 0.12.4 release.

### Fixed
- Sizes are now the space files take on disk, as `du` counts it, not their length. Removal frees blocks, so the length promised too much for a sparse file and too little for many small ones: an Xcode `Index.noindex` showed 1.05 GiB and freed 0.86 GiB, and a set of caches showed 10.68 GiB and freed 11.18 GiB. Each file now counts its allocated blocks, and a hard-linked file counts once per target. This applies to every category, the danger gate's total, `trash-empty --confirm`, `largest`, `analyze`, `dashboard`, `worktrees`, `leftovers` and `uninstall`; `icloud` still reports the length beside the allocation. On this Mac the change matches `du -sk` for every cache and DerivedData folder offered. APFS clones still count in full, and a hard-linked file whose other link lies outside the target (a pnpm store) still counts though removing it frees nothing. A cache, agent cache or installer holding no allocated blocks at all (only holes, data compressed into its metadata, or an iCloud placeholder with nothing downloaded) frees nothing locally and is no longer offered; removing an evicted installer would only have deleted its cloud copy. `trash-empty` still offers every item.
- The apply JSON says what became of each item. It said `applied: true` with a summary, and which items went was only in the journal. It now carries `results`: one entry per actionable finding, with `ok` or `error` taken from the journaled result and `not_attempted` for an item refused before the journal, such as a uv cache in use. An apply that stops with an error keeps its `results`, since it may already have removed items. Each result is joined to its item by the exact path, so two names that differ only in bytes that are not UTF-8, and so read the same as text, never share a result.
- `devtrim history` says when it cut the list. It shows the newest 20 entries, so an apply of 21 items looked as if its first item never ran. The human list now ends with a line naming the limit and how to see more, and the JSON document gains `truncated`.
- `release-policy.sh` now counts the release job that runs it as a gate, so `publish` has to depend on it. Before, moving the policy step into a side job that `publish` never waits on passed the check.

### CI
- This release's local gates ran TruffleHog 3.99.7, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0, Node 26.12.1 and npm 12.2.1; the hosted run on the pinned versions is the authoritative one.

## [0.12.4] - 2026-11-01

### Changed
- The landing page links the stable 0.12.3 release.
- A new 24 s demo film replaces the 12 s one on the landing page: the purge preview of two stale demo projects, the evidence behind one finding, `j`, `j` and `Space` leaving one finding out, `a` and `y` approving the exact plan, the approved findings moving to the Trash, and the Homebrew command. It runs at 60 fps with synthesized music and a click per key press, and every line on screen is quoted from the site, which a check enforces. The pipeline (`video/film/`) builds and checks it in one command: facts, contrast, loudness at -14 LUFS, codecs and audio sync within one frame. The landing page's transcript and captions describe it, and the page gains the real TUI screen after `j`, `j` and `Space` (rendered by `scripts/site/frames.py`), stacked above the confirmation it leads to.

### Fixed
- The film's checks catch five slips they let through:
  - **Sync:** a beat expected over silence passed, because the quietest stretch still has a strongest moment. Below a fixed onset of 0.1 it now fails as "no attack". The real film still passes: 45 events, worst 7.0 ms.
  - **Contact sheets:** the tile stamped 0 s showed frame 5.
  - **Facts trace:** it missed `line('id')` and any line shown only from a `.ts` module.
  - **Page text:** text from the pages reached the terminal raw in `facts.py --check` diagnostics. DEL and C1 controls were also left raw in the extracted JSON.
  - **Lint:** `build.py` rendered without linting. It now runs `npm run lint` (ESLint's `react/jsx-no-literals` and the type check) before the music.
- `scripts/tests/film-controls.py` plants one violation per check and requires each to fail. Each of the cases above failed before these fixes. It runs in `verify.sh offline`.

### CI
- A run gets faster at no cost:
  - **Prebuilt tools:** CI and the release gate stop compiling ast-grep and cargo-audit from source, which took about 6 min per CI run and 12 min on the Intel release runner. They download the same releases as checksum-verified assets, and `release-policy.sh` pins each checksum and refuses `cargo install` of either.
  - **Linux job:** fmt, ast-grep, `cargo audit`, the site controls and the video gate move to a `portable checks` job on `ubuntu-24.04` that runs beside the macOS `verify` job. That leaves the account's few macOS runners less work, and `verify` was waiting up to 42 min for one.
- A pull request skips planted violations (about 14 min) and MSRV only when every path it changes, on both sides of a move, is documentation, site, media or lint rules; Git decides by pathspec, so no file name is parsed and any other path, a new one included, runs both. Every push to `main` and every release still runs both, and so does a pull request whose diff CI cannot compute. `release-policy.sh` finds the two gates by the command they run, pins the scope script and the shape of every gate step (no other shell, directory, defaults or environment, and only simple commands), both workflows' triggers, the step running the policy itself (first line, keys and shell), every checkout's inputs and keys, and the keys of every job running a gate, refuses `continue-on-error`, and refuses any condition on the release jobs that run the gates or that `publish` needs.
- A `pre-push` hook runs the fast checks locally on each commit being pushed, never on unrelated edits beside it, and removes its throwaway worktree even when interrupted: fmt, Clippy, ast-grep, ShellCheck, CSP and the AGENTS/CLAUDE comparison. `git config core.hooksPath .githooks` enables it along with the existing `pre-commit`, which nothing enabled before.
- This release's local gates ran TruffleHog 3.99.7, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0, Node 26.12.1 and npm 12.2.1; the hosted run on the pinned versions is the authoritative one.

## [0.12.3] - 2026-10-30

### Fixed
- `optimize --task launch-services` runs again. It called `lsregister -kill -r -domain local -domain user`, and macOS 27's `lsregister` has neither `-kill` nor `-domain`, so the task exited 64 and changed nothing (journaled as a failure). It now runs `lsregister -gc -r -f -apps local,user`, options the installed tool lists in its own help: it garbage-collects stale records, compacts the database and re-registers the apps of the local and user domains. It no longer resets the database first, as `-kill` did, and needs no reboot (`-delete` would); its danger drops from 4 to 3.

### Added
- A contract test reads the installed `lsregister -h` and fails when the task's argv uses an option or domain that tool does not list. The tool lives at an absolute path that the eval's stubs could not replace, which is how the dropped options went unseen.

### Changed
- The landing page links the stable 0.12.2 release.
- The demo video's dependency audit runs through `scripts/video-audit.py`. It still fails on every `npm audit` advisory at any severity, unless `video/audit-waivers.json` waives that advisory by GHSA ID with an unexpired UTC date and a reason. An expired, malformed, repeated or stale waiver fails too, and so does a report that could hide an advisory: one whose metadata counts entries it does not list, whose dependency paths reach no advisory, that files an advisory under another package or carries an unknown top-level key, or whose npm exit status contradicts it. `scripts/tests/video-audit-controls.py` proves each refusal. CI, the release workflow, `verify.sh` and `release-policy.sh` run or enforce it.
- The owner waived GHSA-g3hv-75wg-m249 (minimatch 10.2.6, moderate) until 2026-11-30. It reaches only the video's ESLint, which matches this repository's own globs. Its only fix, minimatch 11.0.1+, lies outside ESLint 10.14.0's `^10.2.6` range. The advisory appeared after this release's local gates had run and stopped `v0.12.3-beta1`, which published nothing.

## [0.12.2] - 2026-10-30

### Fixed
- `roots = ["~"]` and `--root ~` scan the home folder. A bare `~` read as a relative folder named `~`, so the run warned that the root did not exist and scanned nothing; `~/dev` always worked.
- An explicit root (`--root` or `roots`) that is the home folder or contains it is still scanned, and the run now says so in a warning: the walk enters every folder under it, which is slow and can trigger macOS privacy prompts. The default roots skip such a folder.
- An apply whose journal cannot be opened for writing (`trash-empty` included, and a plan with nothing to confirm) is refused before it starts, after any confirmation, and `--json` reports `"applied": false` with no summary. It used to report `"applied": true` with a zero summary beside the journal error. The JSON contract now says when `applied` is true.
- The manual's danger scale is drawn again (it had no styles and read "12345678910"), and its theme toggle switches the page between light and dark; before, it changed only the label.

### Added
- `scripts/verify-live.sh [<version>]`: the live proof after each deploy. It checks that the site serves the reviewed `index.html`, `MANUAL.html` and `styles.css` byte for byte over HTTPS with their CSP, and, given a version, that the release is immutable and its asset matches its checksum and provenance attestation. `scripts/tests/verify-live-controls.py` proves it fails on drift.
- `scripts/release.sh` requires the security-gate record for the exact commit and target (beta: staging, stable: production) before it tags, and writes the verdict into the annotated tag message (`security gate: PASS`, or `WAIVED` with the waived IDs). A waived record clears only while every waiver carries an ID and an unexpired `YYYY-MM-DDTHH:MM:SSZ` expiry, and a record file holding more than one JSON document, a repeated key, a waiver list that is not an array, an ID or expiry with a trailing newline, or an expiry that is not a real calendar date is refused.
- `scripts/site/csp.py --check|--write` keeps each page's policy to the exact hashes of its inline scripts and styles, reading each page with a small tokenizer of its own rather than the standard library's HTML parser, whose behavior changes between Python versions, and accepting only a narrow subset of the markup these pages are written in, chosen so that it and a browser read it alike, folding case and splitting tokens in ASCII only as a browser does: the doctype, comments with no `--` inside, plain end tags, start tags with double-quoted attribute values free of `&`, the elements these pages use, each closed in order, no `srcdoc` or event-handler attribute, script and style text with no `<!--` or `</` inside, each ending with exactly `</script>` or `</style>`, title text with no `<` or `&`, no NUL character, directive names written in lower case and no `script-src-elem`, `script-src-attr`, `style-src-elem` or `style-src-attr`, which a browser applies over the hashes kept in `script-src` and `style-src`, one `<meta charset="utf-8">` in the first 1024 bytes and no `http-equiv` Content-Type, since the hashes are of the UTF-8 text, and the policy meta preceded by nothing but the doctype, `<html>`, `<head>`, other metas and whitespace, so the browser cannot have left the head before it; `scripts/tests/csp-controls.py` proves `--check` fails on a stale hash, a style element or attribute in any spelling a browser accepts, an inline script carrying only `data-src`, a self-closing script or style, a repeated attribute, a script or style once an SVG or MathML element has opened, an element left unclosed, markup outside the subset (an unlisted element such as `iframe` or `template`, `srcdoc`, an event handler, a mis-nested end tag, anything else before the policy meta — a body element, text, an entity, a comment, `<body>` before `<head>` — the policy meta outside `<head>`, a comment holding `-- >`, a character reference in an attribute value, title text holding markup, an end tag or `rel` token matched only by non-ASCII case folding or whitespace, an encoding other than one `<meta charset="utf-8">` in the first 1024 bytes before the policy meta or an `http-equiv` Content-Type, a `-elem` directive overriding the hashes, an upper-case directive name), a second policy meta, and `'unsafe-inline'`, on every Python from 3.9 to 3.15. It is a lint for the pages this repository writes, not a proof that it reads every page as a browser does; a real browser load (`scripts/perf/pageload.mjs`, which fails on any CSP violation) stays the ground truth.

### Changed
- Both pages admit their inline styles by hash: `style-src` no longer carries `'unsafe-inline'`, and no page has a `style` attribute. The landing page hides its reveal-on-scroll content only under `@media (scripting: enabled)` instead of undoing that in a `<noscript>` style, so it has no inline style left and stays readable without JavaScript.
- The landing page shows its real purge preview on the first screen, keeps terminal frames legible on a phone (they shrank to 5 px; now at least 11 px, scrolling inside their box), and groups the commands by what happens: see before anything moves, move to the Trash first, remove by typed command.
- The manual shares the landing page's palette and wordmark, groups its commands as READ-ONLY, TRASH and PERMANENT in the TUI's own words, drops its decorative section numerals, grid lines and monospace labels, opens with its title on a phone, and gives copy buttons and the theme toggle 24 px targets.
- The repository's `.gitignore` ignores `/.scratch/`, where release-gate records and evidence live.
- AGENTS.md names the hosted tool pins (TruffleHog 3.97.1, npm 11.17.0 and the rest) as authoritative for release evidence, and `release-policy.sh` now also asserts the Node 24.19.0, npm 11.17.0 and actionlint 1.7.12 pins in the workflows. This release's local gates ran TruffleHog 3.99.7, Gitleaks 8.30.1, actionlint 1.7.12, ShellCheck 0.11.0, Node 26.12.1 and npm 12.2.1; the hosted run on the pinned versions is the authoritative one.
- The write-ahead journal check has a unit test of its own: the new journal preflight refuses an unwritable journal first, which left the planted-violation case for the attempt record without a test that could reach it.
- SECURITY.md says why there is no `security.txt`: RFC 9116 places it on the host root, which a GitHub project page under `/devtrim/` cannot publish to.
- The brag video's Remotion build (`media/brag/source/remotion`) pins `zod` 4.6.7 and `fast-uri` 3.1.9 through npm overrides, as `video/` does, clearing GHSA-mrhx-c7xc-m3w5 (high) and four `fast-uri` advisories Dependabot reported there.

## [0.12.1] - 2026-10-29

### Fixed
- `status --watch` names the signals its health score lacks, as `status` does, and with none readable says the health is unknown instead of `100/100 (healthy)`.
- TUI result rows past the 999th keep every column aligned.
- Closing the terminal window (SIGHUP) stops a run the way SIGINT does: every command devtrim started is killed and it exits 129. The hangup reached devtrim only, so its commands, each in a process group of its own, kept running. A run started under `nohup` now stops too, since devtrim cannot safely read that SIGHUP was ignored; run one that must outlive its terminal in `tmux`, `screen` or a launchd job.
- The TUI confirmation reports a mismatched answer inside itself; at the minimum 64×18 it covers the footer, where the message used to appear unseen. A typed answer stops at 32 characters.
- On the too-small-terminal screen only `q` and Ctrl-C quit; `Esc`, which means back everywhere else, no longer ends the session.
- `r` on the apply outcome scans again, as the help says it does.
- Terminal text keeps quotes literal: `John's app` no longer prints as `John\'s app`.
- `analyze` and `status --watch` restore the terminal when they receive SIGINT or SIGTERM, as the TUI does; they used to exit at once and leave the shell in raw mode on the alternate screen.
- The TUI ignores a key carrying Alt, Control or Super (Ctrl-C still quits) and turns on bracketed paste, so neither `ESC y` (how a terminal sends Alt+y) nor a pasted answer can approve a plan on the confirmation screen.
- `node-modules`, `artifacts` and `purge` no longer fail on a machine where another user runs a process named like a build tool (a root-owned `node` service): the build-process probe now asks for the current user's processes only. A build another user runs inside your repository is not seen; SECURITY.md records the limit.
- A repository with a build running is kept whatever spelling the scan root uses. A root typed through `/System/Volumes/Data` or in another case (`~/DEV` for `~/dev`) used to make the liveness check miss the build's working directory, which `lsof` names its own way, and offer the busy repository's `node_modules` and build output.
- A build running anywhere in a superproject, from its top or from a folder such as `tools`, keeps the submodules its index records (their `node_modules` and build output); before, only the repository holding the build's working directory was kept. A nested repository the superproject does not record, such as a worktree in an ignored `.scratch`, is judged on its own, and a build inside it keeps only that worktree. A Git failure while reading the superproject's index makes that repository an error, and the run exits nonzero, instead of reading as a running build; with no build process at all, no Git query is made.
- The preview drops a target the sink would refuse as built-in protected (anything under `/Volumes`, for instance, when a scan root sits on another disk), and a scan root inside a protected system folder is named in a warning. Before, such targets were previewed and then refused at apply. Every folder above the home folder (`/Users`) is now protected too, not only the home folder itself.
- `agents`, `toolchains`, `simulators`, `leftovers` and the Xcode Archives total contain a folder they cannot read or measure to that folder: it is named in one error finding and the run exits nonzero, while every other finding is still listed. Before, one unreadable folder emptied the whole category.
- A failing `npm` or `brew` (a stale version-manager shim, say) withholds only its own cache, as a failing `go` already did; every other cache is still offered. `npm` is asked with `npm_config_logs_max=0` and `npm_config_update_notifier=false`, so a preview no longer writes a debug log into `~/.npm/_logs` when npm fails.
- A `~/.gradle` linked to another folder is resolved like `GRADLE_USER_HOME`: inside the home folder its real caches are offered and removed; outside it nothing is offered and a warning says why. Before, the preview offered a target the apply refused.
- A permanent removal refused at its very first entry (an immutable file, say) is restored to its own name, with the permissions it added to read-only folders it owns put back. Before, nothing was removed yet the target was left under its hidden `.devtrim-quarantine-*` name.
- A failed command or removal whose message is longer than a journal record may hold (a command's whole stderr, say) is journaled with an 8 KiB excerpt of it. Before, the result record could not be written and `history` showed the finished operation as interrupted. A journal that cannot be written before a typed command now names the journal and the command.
- `installers` names a linked `~/Downloads` or `~/Desktop` in a warning instead of previewing archives the apply would refuse.

### Changed
- The landing page shows devtrim itself: its results, confirmation, refusal and `devtrim scan` screens are captured from the real binary in a sized terminal against a disposable demo home (`scripts/site/frames.py`), and the video gets a poster frame and fixed dimensions.
- The demo video's build pins `zod` 4.6.7 and `fast-uri` 3.1.9 through npm overrides, clearing GHSA-mrhx-c7xc-m3w5 (high) and four `fast-uri` advisories; Remotion 4.0.539, the latest, still pins `zod` 4.5.4.
- Cargo.lock refreshed to the latest patches compatible with Rust 1.88.

## [0.12.0] - 2026-10-18

### Added
- `devtrim dashboard [PATH]` generates and opens a private, self-contained HTML disk-usage snapshot with a responsive treemap, folder navigation/search, volume free-space metrics and existing-category cleanup previews. Copied project previews preserve explicit roots with inert shell quoting. `--output` saves to a chosen new file; `--no-open` generates without starting a browser. The view never deletes or turns an inventory path into cleanup authority.

### Changed
- Lock the maintained brag-video JavaScript and Python environments, document independent installs and disable npm install scripts in the rebuild procedure.
- Document local report/export retention, journal generations, safe owner-directed removal and the effect of removing Trash ownership evidence.
- Document the credential/release compromise response procedure previously deferred as SEC-21, including containment, artifact/tap/site review and recovery through a fresh reviewed beta.
- The demo video shows the 0.11.0 interface: the Project purge entry, the scan clock that `q` stops, one row per finding with its selection box and the details pane, the plan count in the confirmation, and an outcome that says the Trash still holds the space until `devtrim trash-empty`. The landing page transcript describes it
- Demo-video tooling: Remotion 4.0.532, React and react-dom 19.3.0 (Dependabot #33–#36). The video source check runs Microsoft's native TypeScript 7.0.2 (`typescript-native`, #51); classic 5.9.3 stays under `typescript` for `typescript-eslint` and Remotion's config loader, which cannot load the 7.0 API yet

### Fixed
- Refuse unexpected ownership or multiple hard links in local journal state before modifying it; keep existing files intact on refusal.
- Human previews containing only report-only/non-actionable findings no longer offer an unsupported or ineffective `--apply` hint. Actionable cleanup previews retain their apply guidance.

## [0.11.0] - 2026-10-16

A full review of the source against this Mac's real state. The read-only scan
offered 21.6 GiB while `node-modules` and `artifacts` failed outright on a
busy machine, and the toolchain the developer was using was offered for
removal. This release fixes what the review found, adds two read-only
reports, keeps the interface responsive, and cuts the test suite to the tests
that guard something (522 → under 300). It also ships the unpublished 0.10.10
fixes below.

### Added
- `devtrim worktrees` lists each repository's linked worktrees under the scan roots with their sizes: one `git worktree list --porcelain -z` per repository through the hardened Git invocation, the branch or detached HEAD, and the lock and prune reasons Git reports. A listed path is measured only when it is a real directory inside a scan root whose `.git` file leads back to that repository; anything else is listed unsized with the reason, and the main worktree is listed unsized. Sizes follow no link, stay on one device, never count a nested worktree twice and are lower bounds when entries cannot be read. The report never says safe, stale or removable, prints no total (cloned worktrees share blocks), adds no deletion authority, rejects every mutation flag and writes no journal
- `clean leftovers` also lists the folders inside a repository's top-level `.scratch` when Git ignores that folder (`git check-ignore`) and tracks nothing in it, labelling a linked worktree there as one. Repositories are found anywhere under the roots, not only one level down
- `clean caches` offers Gradle's `caches` and `wrapper/dists` under `GRADLE_USER_HOME` (default `~/.gradle`; never the folder itself, which holds `gradle.properties` and `init.d`), offered only when each folder holds what Gradle writes there (`caches/modules-2`, a `gradle-<version>-bin`/`-all` distribution) and the Gradle home is not inside a Git repository, so `GRADLE_USER_HOME` alone never makes a folder a cache, and refused at scan and at apply while a Gradle daemon, build or Wrapper runs; the Go module cache at the path `go env GOMODCACHE` reports (queried with `GOTOOLCHAIN=local`, inside the home folder and holding Go's `cache/download`, asked again at apply; a permanent removal is refused while Go has left a folder read-only, and `go clean -modcache` is named); and the CocoaPods download cache `~/Library/Caches/CocoaPods`, whose finding names `pod install` as what brings it back
- `clean xcode` also offers `watchOS DeviceSupport`, `tvOS DeviceSupport` and `visionOS DeviceSupport` beside `iOS DeviceSupport`, with the same rules
- `codex_homes` in `~/.config/devtrim.toml` names more Codex homes (for example `codex_homes = ["~/.codex-berlin"]`) that `agents` judges exactly as `~/.codex`, at scan and at apply. Nothing is inferred from folder names. An entry that is not an absolute folder inside the home folder, is reached through a link, overlaps `~/.codex` or another entry, or does not exist refuses every command with an error naming the entry
- The manual's "Keeping worktrees small" recipe: sparse checkouts, per-worktree installs from the package manager's store, APFS clones, and why cloned trees look larger than the space they hold

### Fixed
- `toolchains` offered the toolchain swiftly had in use: swiftly selects it through `~/.swiftly/config.json`, not through a symlink, so the 4.6 GiB in-use `swift-6.3.3-RELEASE.xctoolchain` on the development machine looked unreferenced. Every toolchain swiftly lists as installed is now kept, at scan and at apply, and shown as report-only with `swiftly uninstall <version>` as its removal path; a swiftly configuration that cannot be read, parsed or mapped to a toolchain name withholds the whole category (swiftly 1.1.4 `Config.swift`, `ToolchainVersion.swift`; `SWIFTLY_HOME_DIR` honoured)
- `simulators` made every `scan` exit nonzero on a Mac with the Command Line Tools but no Xcode. Exactly two `xcrun` answers now mean "nothing to manage", named in a diagnostic: `xcrun simctl` exiting 72 because there is no `simctl`, and `xcrun --version` exiting 1 with no developer directory. Any other failure is still an error
- `xcode` failed the whole category when one DeviceSupport or idle-Xcode DerivedData folder could not be read or measured. That folder now offers nothing and is named in one error entry; the rest is offered
- Every permanent removal (`--shred`, and `trash-empty`) of a tree holding a folder without write and search permission was refused part-way, after the files before that folder were gone, leaving the rest under a quarantine name; a Go module cache moved to the Trash and then purged is the ordinary case. The permanent preflight now checks every folder first and restores the target whole, naming the folder. In the Trash, where the operator confirmed the purge by its size, `trash-empty` instead gives a read-only folder the current user owns its owner's write permission just before emptying it, so the Go module cache `clean caches` moves there is purged; a folder owned by another user still refuses
- `caches`: the `.cache/node` entry is narrowed to Corepack's own cache, `.cache/node/corepack` (`COREPACK_HOME`'s default; `corepack cache clean`), and labelled as Corepack's. The npm finding says it is npm's whole cache folder (`_cacache`, `_npx`, `_logs`)
- `node-modules`, `artifacts` and `purge` no longer fail on a busy Mac with "build processes changed again while their working directories were read". A build process that started during the liveness probe had to be read completely on one more `lsof`; a short-lived one that exited first refused the whole probe (9 of 30 read-only previews on the development machine, about 200 matching processes at load average 60–135). Each later lookup is now judged by the first round's rule — a process `lsof` did not report passes only when a fresh `pgrep` no longer lists it — up to five `lsof` runs in all; a list still changing after that refuses. The same loop then passed 30 of 30
- The build-process probe trusted an `lsof` exit 0 even when it left a requested process out, so a build `lsof` did not report could lose its repository's dependencies; such a process is now judged like any unreported one (it passes only when a fresh `pgrep` no longer lists it). Pre-existing; found by the release's security review
- `trash-empty` no longer fails, preview and apply, when one Trash item cannot be measured. That item offers nothing and is named in one error entry; the other items are listed and purged, and the run exits nonzero
- A category whose scan failed no longer vanishes from the `scan` table, where it read as having nothing to offer. It keeps a row marked failed with the command that retries it
- `uninstall` no longer drops its whole report when one folder inside a container is unreadable; that size is a disclosed lower bound. `icloud` names an unreadable folder as an error and still lists the files it could read
- Names stored decomposed (NFD), such as `café` written as `cafe` plus a combining accent, print as written instead of `cafe\u{301}`. Leading marks, the invisible combining grapheme joiner U+034F, variation selectors, joiners, controls and bidirectional characters stay escaped
- The TUI no longer freezes while a scan or apply runs. Both run on a worker thread; the working screen counts elapsed seconds. During a scan, `q` and Ctrl+C stop it: the terminal is restored, every command the scan started is killed, and devtrim exits 130. During an apply, `q` and Ctrl+C are refused until it returns, so no target is left half moved, and the screen says so. SIGINT and SIGTERM sent to the TUI process now restore the terminal, kill every started command and exit 130 or 143 instead of leaving the terminal in raw mode on the alternate screen; a second signal exits at once. Keys typed while work runs are still dropped, so type-ahead cannot approve a plan
- In the TUI, a category whose scan failed is counted in the results title and named in the status with "r retries"; `r` also works on the Error screen. The title drops words before numbers so the mode, danger and failure count fit at 64 columns. `s` always turns permanent mode off (turning it on still needs a selected Trash item). A row without a path no longer reads "command action" unless it is a typed command. The Outcome and Error screens stop scrolling at their last line. The help overlay, README and manual say what `Esc`, `q`, `r` and signals do on each screen; `Esc` on the menu still quits
- The non-interactive refusal of a danger-9 plan named `-y`, which cannot answer a typed size; it now names `--yolo`
- Report-only commands (`largest`, `icloud`, `uninstall`) ended with "0 B actionable"; they now total what they report and say nothing is removed. Under `scan --shred` the table's hint names `--shred`. The CLI danger tag for 6–8 uses named ANSI red instead of a fixed RGB orange. The `largest` note claims a lower bound only when entries were skipped. `status` labels disk sizes as used and available instead of calling their sum the disk's size. A flag refusal's JSON envelope names the refusing operation (`devtrim --json` said `unknown`). `--help` says which commands honour the global mutation flags, and `completions --help` describes its argument
- Documentation: the manual's quick-start and `trash-empty` samples now show the real output, the release binary is 2.6 MB (not 1.5 MB), the README says which Python cache names need no corroborating file, the site no longer claims "bundler outputs", and the docs say what `--json` does with a prompt on a terminal (stdout stays one document; an apply without `-y` or `--yolo` still asks on stderr)
- Removed a stale doc comment that described a deleted `count-objects` helper

### Changed
- The test suite keeps only tests that fail when the code breaks in a way that matters to a user, to data or to security: 522 `#[test]` functions became 279 before this release's additions. Every test the mutation gate names was kept unchanged; 18 spot checks broke the production code a removed test covered and showed a kept test failing (one removal was overturned and kept)
- New planted mutation cases: `worktrees/common-dir`, `leftovers/scratch-ignored`, `trash/unmeasurable-item`, `tui/shred-off`, `toolchains/swiftly-{scan,apply,unparsable,unmapped}`, `simulators/no-simctl`, `xcode/unreadable-folder`, `caches/gradle-running-{scan,apply}`, `caches/gradle-repository`, `caches/gradle-layout`, `caches/go-namespace`, `sink/read-only-go-cache`, `sink/trash-permission-repair`, `liveness/lsof-silent-omission` and `agents/codex-homes-{scan,missing,identity}`. The gate now refuses a marker that is a prefix of another before building anything (`PV xcode/active-identity` was one; it is now `-spelling`); the build-process successor case now removes the lookup bound

### Fixed (unpublished 0.10.10)
- Interrupting a CLI run with Ctrl-C (SIGINT) or SIGTERM now stops every command it started. Each command runs in a process group of its own, which the terminal's Ctrl-C never reaches, so an interrupted run used to leave a `docker` prune or a stuck query running. Every live group is now registered in `src/process.rs`; on either signal they are all killed before devtrim exits with 130 (SIGINT) or 143 (SIGTERM), and an apply attempt in flight stays in the journal without a result, which `history` reports as interrupted. A group is never signalled after its leader was reaped. The handler writes no message and a second signal exits at once, so a full or unread stderr can never stall the exit. A run started with SIGINT ignored (a background job of a non-interactive shell) now stops on SIGINT too, since there is no safe way to read the earlier disposition. The TUI handles the same signals itself (see Fixed above): it restores the terminal first, then kills every command and exits. The handler uses `signal-hook`, a crate already in the lockfile through crossterm
- A running coding agent now protects the repository containing its working directory from `node_modules` and `artifacts` cleanup, as any build process does; a repository it edits by absolute path from elsewhere is not protected. The build-process names `pgrep -x` matches gain `codex`, `claude`, `rust-analyzer` and Claude Code's real process name, its version number (`2.1.294` for `~/.local/share/claude/versions/2.1.294`), matched only as a whole dotted triple of digits with an optional SemVer pre-release suffix such as `2.2.0-beta.1` (a process named like that qualifies, which can only protect or refuse more; `2.1`, `1.2.3.4` and `codex-code-mode` do not match)
- One cache that cannot be measured no longer fails the whole `caches` category. It is named in one error finding, as the project categories name folders their walk cannot read, so the run still exits nonzero and nothing in it is offered, while the other caches are listed as usual
- Moves to the Trash use `NSFileManager` instead of Finder's AppleScript, which needed Automation permission for the calling process (it failed with that error on 2026-10-02) and was slow on a loaded machine. Every check around the move is unchanged. Finder's "Put Back" may not remember where an item came from; drag it out of the Trash to restore it. The deletion ast-grep rules now also reject a `.delete(…)` or `.delete_all(…)` Trash call outside the sink
- External commands run under a wall-clock limit, so one stuck program no longer hangs a scan. Git, `simctl`, `docker`, `npm` and `brew` queries get two minutes, the `pgrep` and `lsof` liveness probes three (a system-wide `lsof` took 16 s at load average 300), and the typed Docker, simulator and maintenance commands an apply runs fifteen. Past its limit the command's whole process group is killed and the child reaped, so a helper such as `docker`'s buildx plugin does not keep working after the failure is reported, and the repository, category or safety check that asked fails with an error naming the command and the limit; a timed-out liveness probe refuses like any failed one and never reads as "nothing running". Other categories still complete. Each command runs in a process group of its own. The `rustix` dependency gains its `process` feature for the group kill (no new crate). The `no-unbounded-subprocess` ast-grep rule rejects an unbounded `output`, `status` or `spawn` in `src/`

## [0.10.9] - 2026-10-09

This release also includes the unpublished 0.10.8 feature evals and safeguards:
home-repository ownership, per-target activity rechecks, mount-point Trash
refusal and UUID-only simulator cleanup, alongside the fixes below.

### Fixed
- Build-process liveness refuses decoded `lsof` working-directory names that are not absolute, including Darwin error diagnostics, at preview and apply
- `trash-empty --only-devtrim` reads all retained journal generations independently of the history display limit; malformed, unreadable, oversized records or snapshots above the explicit 40.25 MiB resource ceiling refuse the entire narrowed purge
- Localized `scan_error` findings preserve the TUI's failure exit status through every results route and later successful scans
- `status` reports a failed or malformed Data-volume metric as unavailable; root-filesystem fallback requires a positively absent Data layout, and an unreadable or non-directory layout refuses
- Explicit and configured project scan roots at or below ASCII-case variants of `.git`, or below `node_modules`, cannot offer nested dependency installs or build artifacts; a root exactly at a top-level install remains eligible
- The opt-in page-load measurement waits for observed, settled paint after image/font readiness instead of sampling too early; failed Chrome starts return a measurement error and clean their disposable profiles. Timing budgets remain unchanged
- Delayed-paint controls require the intended observed LCP element ID, so a slow initial candidate cannot satisfy their timing checks; browser-free stale-report regressions run in local checks, CI and read-only release verification

### Added
- Real-binary regressions and positive controls for liveness drift, retained Trash ownership beyond 1,000 entries, malformed old records, journal resource limits, Data-volume failures and excluded root namespaces; PTY controls cover localized scan failures and successful exit
- Thirteen named `review013/` planted mutations cover the changed liveness, complete-history, TUI, disk-layout and root-namespace branches; each requires a compiling mutant and its tagged assertion to fail

## [0.10.8] - 2026-10-08

Not published separately; included in 0.10.9.

Feature evals run the real binary against planted fixtures. Named mutation
controls prove specific assertions can fail; they do not prove every assertion
or native integration. The evals and a fresh-context security audit found four
gaps addressed here.

### Added
- Report content evals cover ranked sizes and limits, exact app identifiers, iCloud allocation, rotated history, analyze partial results, status memory and unavailable metrics, scan summaries, completions, manpage and maintenance previews. Safety evals cover a real held uv lock, caches and agents continuing past a refusal, symlinked journals, build-process liveness, and explicit consent for unattended command apply
- Feature evals for every command (`tests/evals.rs`, `tests/eval_system.rs`, `tests/eval_reports.rs`, `tests/eval_safety.rs`). Each plants what the feature claims to act on beside one near miss per documented exclusion. A preview must leave the fixture byte for byte unchanged; an apply must remove exactly the previewed targets, journal each one write-ahead, and keep every near miss. Further evals cover a target that appears or is swapped between consent and apply (driven inside one terminal session), an unwritable journal, a hostile `.git/config`, Xcode running, the two retention windows, and the flags each command rejects. Named planted mutants prove the assertions they select can fail; `planted-violations.py` now rebuilds the binary and selects integration tests, and accepts a name prefix while a case is developed
- `scripts/tests/native-docker.sh` proves `clean docker` against a real, disposable Docker engine run by Apple's `container`: every unused image and all build cache go, and a volume and its data stay. A binary that skips the apply fails it
- `scripts/perf/pageload.mjs` measures cold loads of the website and the manual in headless Chrome and fails closed on a broken image, a CSP violation or a page that paints nothing; `scripts/tests/pageload-controls.py` proves it

### Fixed
- The demo build locks `source-map-js` to patched 1.2.2, addressing GHSA-68fv-2mgg-jv7q without changing the pinned Remotion dependencies
- Test subprocesses clear inherited configuration and Git authority; the native Docker check binds its disposable configuration, clears ambient endpoint/context selectors, and verifies that the selected context names its own socket
- Eval fixtures stay inside their compiled checkout, so timed-out mutation runs remove their fixtures with the disposable source copy
- Mutation checks refresh bindings for the apply rechecks and validate every binding before compiling. They allow 120 seconds per fixture, including unit fixtures that run real Git, within a one-hour total budget; a timeout or compile failure still fails the gate
- A home folder kept as a Git repository (dotfiles at `~`) no longer decides for the projects under it that have no repository of their own. Its last commit made a project edited that morning look stale, so `purge`, `clean node-modules` and `clean artifacts` offered its `node_modules`, `target` and `.venv`. Such a project is now not judged and the human preview names the skip
- `clean node-modules` and `clean artifacts` judge each finding again just before removing it, not only before the first removal, so a repository that becomes active while earlier findings are removed keeps its output
- Moving a directory to the Trash now refuses one on another device than its parent (a mount point), as permanent deletion already did
- A simulator is deleted only by a UUID; `simctl`'s set words (`all`, `unavailable`, `booted`) are refused
- The manual said installers wait for the project window; they follow `retain_days`

### Changed
- Native Docker checks use a unique container and socket per run, preserve the container owner's HOME, discover buildx before starting the VM, require a positive build-cache control, and remove their disposable HOME on exit
- The website's hero image is a 34 KB WebP instead of a 1.3 MB PNG; the landing page now transfers 55 KB

## [0.10.7] - 2026-10-04

Using the TUI showed two puzzles: `A` seemed to do nothing, and the menu put a
word such as `PREVIEW` beside each operation without saying what it meant.

### Changed
- The TUI menu explains the highlighted operation's badge: `READ-ONLY` reports and never changes anything, `PREVIEW` changes nothing until you select items, press `a` and approve, and `PERMANENT` deletes for good after a typed size acknowledgment
- The results footer names what the next `A` does: "A none" while nothing is left out, "A all" after, and each press says what it did. `A` still toggles every finding between selected and left out; everything starts selected, so its first press leaves everything out. Space is labelled "Space pick" so the footer fits whole at the minimum 64×18, and the opening status line drops its final period for the same reason. Three older status lines that the minimum width cut off are shorter now: permanent mode ("Permanent mode: every action is SHRED; danger is critical."), an apply with nothing selected, which no longer offers to add a row Space cannot add, and an apply that finished with errors

### Fixed
- In "Scan everything", which only reports, Space, `A` and `s` did nothing and said nothing, and `a` said "This result has no actionable findings" beside a total of actionable space. Each now names the category view that can act on the highlighted finding — "Read-only scan. To act on it: b, then 2 (caches)." — or says the item is a report with nothing to apply. In every other view, a key that cannot act on the highlighted row or on the plan (Space on a report row, `s` with no Trash item selected, any action key in iCloud or Agent leftovers) says why instead of doing nothing
- The `agents` tests for Codex releases no longer depend on every process the host runs. Ten tests read the system-wide `lsof -d txt` probe, and a busy host occasionally failed several of them at once (once in about 175 local runs). They now receive the probe's answer: no mapping, a mapping inside the release, or a failed probe, which is newly tested to refuse both preview and apply. The planted-violation gate runs only these deterministic tests. One test still runs a real program from a fixture release through the real probe and the production entry points; it retries only the probe's own refusal, at most three times in fresh fixtures, and fails with those reasons if every attempt refuses. Production behavior is unchanged

## [0.10.6] - 2026-10-03

The open items from 0.10.5, all approved by the owner, plus what using 0.10.5
on this Mac showed: the Homebrew cache was stranded whole by one Git clone, the
Trash could only be emptied whole although other sessions keep items there, and
an idle Xcode window blocked every DerivedData folder.

### Added
- `trash-empty --only-devtrim` purges only what devtrim itself moved to the Trash. Each move to the Trash now journals the item's device, inode and birth time, which survive the move while Finder renames the item, and only a Trash item matching a successful move is offered; everyone else's items stay and are counted in a note. The journal field is additive: older records parse unchanged and never match. A history that cannot be read whole refuses the purge and offers nothing
- `artifacts` (and so `purge`) recognizes three more build outputs Mole purges, each only beside its owner's file: Android's native build folder `.cxx` beside `build.gradle` or `build.gradle.kts` (the Android Gradle Plugin's default `buildStagingDirectory`), `.terragrunt-cache` beside `terragrunt.hcl` (Terragrunt: "you can safely delete this folder any time") unless it holds Terraform state, and Nuxt's `.output` beside a `nuxt.config.*` (re-created by every `nuxt build`)

- Any build-output tree holding Terraform state (`*.tfstate`, `*.tfstate.backup`, in any ASCII case) is never offered, and apply refuses it: Terraform's local backend writes `terraform.tfstate` into the working directory Terragrunt runs it in, inside `.terragrunt-cache`, and that file is the only record of the infrastructure it manages

### Changed
- While Xcode, `xcodebuild` or its build services run, DerivedData is judged folder by folder instead of skipped whole: a folder whose newest file changed within `active_days`, or that holds a file an Xcode process has open, stays, and every other folder is offered; apply judges each again. A folder holding no file yet is judged by its own modification time. Xcode's open files come from `lsof -F tDn`, which must exit 0 and give every file that is not a socket, pipe or queue a path and its device — Apple's `lsof` prints `no more information` for a file it could not resolve — or DerivedData is refused. Only files on the folder's own device are judged against it; among those, lsof's fallback for a file whose path the kernel could not give — the mount followed by that volume's mount source, such as `/System/Volumes/Data (/dev/disk3s5)` — leaves the folder unjudged. An open file is matched to its folder by spelling, by the folder's real path, and by device and inode, since the kernel may name it through a link or the `/System/Volumes/Data` firmlink. A failed probe now blocks DerivedData alone, with an error entry, instead of the whole `xcode` category; a folder whose age cannot be read blocks only itself
- Homebrew's standard cache (`~/Library/Caches/Homebrew`) holding a Git clone Homebrew keeps for a Git-sourced formula (`<name>--git`) is offered as its other direct children — `downloads`, `api`, `Cask` and the like — instead of whole, which the deletion sink always refused (1.1 GB stranded on this Mac); the clones stay, and apply reasserts that shape
- Human totals count error entries apart from findings: "17.9 GB actionable across 31 finding(s) and 2 error(s)", and per category "4 finding(s), 1 error(s)". JSON is unchanged
- Dependencies: `rustix` 1.1.5, `trash` 5.2.9 (macOS code unchanged), `clap` 4.6.7, `clap_complete` 4.6.11 and `toml` 1.1.6 in both lockfiles; the demo-video tooling moves to Remotion 4.0.529 for all its packages, React 19.2.8, `@types/react` 19.2.18 and Prettier 3.9.6, within the 7-day release-age cooldown

### Fixed
- A cache root that `brew --cache` or `npm config get cache` reported through a linked home folder was skipped as "outside a home cache location": devtrim resolves `$HOME` to its real path while the owner answers in the spelling it was given. The reported root is now resolved the same way before it is judged

## [0.10.5] - 2026-10-03

Found by running `devtrim scan` on the owner's Mac with 27 GiB free: `purge`
offered nothing at all. One root-owned `.fseventsd` that a mounted disk image
had left in a project's scratch folder emptied `node-modules` and `artifacts`.
Routed around it, a repository created with `git init` the day before emptied
them again, and the preview that finally appeared offered `node_modules`
folders inside archived iOS app bundles.

### Changed
- A failure now blocks only what it touches. A repository whose Git query, tracked-file check, tree search or size measurement fails offers nothing — not even a finding judged before the failure — and appears as an error finding naming it, so the run still exits nonzero; every other repository in `node-modules`, `artifacts` and `purge` is judged as usual. Until now one such repository emptied the whole category. A failed build-process liveness probe still blocks its whole category
- `node-modules` offers a `node_modules` only when a `package.json` that is a regular file sits beside it, the manifest it was installed from and the only thing that lets an install recreate it, and apply refuses one without it. React Native copies package images into `<App>.app/assets/node_modules`, so every archived (`.xcarchive`) or unpacked (`Payload/`) iOS build holds one, where removing it breaks the bundle's signature; corepack's pnpm ships its dependencies in `dist/node_modules`, which no install restores

### Fixed
- A folder the project walk cannot read — such as a root-owned `.fseventsd`, where even probing for `CACHEDIR.TAG` is refused — no longer fails `node-modules`, `artifacts` and `purge` whole. It is reported as an error naming the folder, so the run still exits nonzero, nothing in it is offered, and everything else is judged as usual; a scan root itself that cannot be read still fails
- A new repository (`git init` before the first commit) made the activity query fail and emptied the category. It is now left out and named in a skip note, like a worktree whose repository is gone. Only that state qualifies: no commit object anywhere in the repository (staged files are only blobs), listed by Git without a complaint, with HEAD naming a branch, `git refs verify` finding the reference storage sound, and every reference resolving. A HEAD naming a missing commit, damaged reference storage, a dangling symbolic branch, and an orphan checkout beside other branches keep their error

### Security
- The demo-video tooling's lockfile moves `fast-uri` from 3.1.6 to 3.1.8 (GHSA-58mr-gqgx-xq4g, GHSA-qw65-cvwx-89v3, GHSA-hrr3-gc8f-f4qj, all high) and `brace-expansion` from 5.0.9 to 5.0.12, so the `npm audit --audit-level=low` gate in CI and the release workflow passes again. Neither ships in the devtrim binary

## [0.10.4] - 2026-09-28

Asked after 0.10.3: "why 10 days? can be less?" Measured on the owner's `~/dev`,
10 or 7 days offered 1.2 GB, 3 days 4.5 GB and 1 day 36 GB, and answering the
question showed that one setting was deciding two different things.

### Added
- `retain_days` in `~/.config/devtrim.toml` decides when files nothing can regenerate — agent session history and installer archives — are offered. Until now `active_days` decided that too, so lowering it to free build output sooner also offered history and installers that much sooner. Unset, `retain_days` is `active_days` or 30, whichever is longer, so a short project window never shortens how long those are kept; a config that set only `active_days` below 30 now keeps history and installers longer than before, never shorter
- `~/.codex/worktrees`, where Codex creates its managed worktrees, is one of the default project folders, so the dependencies an agent installed in a worktree it left behind are found; the worktree itself is a repository devtrim never removes. `~/.claude/worktrees`, which Mole also lists, is not: Claude Code creates its worktrees inside the repository, under `.claude/worktrees/`, which the repository's own root already covers

### Changed
- The "repos active in the last N days" skip notes name where that window is set, `active_days` in `~/.config/devtrim.toml`, and the README and manual explain what a shorter window costs: a reinstall or rebuild when you return to a project, and it cannot see edits you have not committed

### Fixed
- A linked worktree whose repository was deleted made every Git query fail, and one such worktree emptied the whole `node-modules`, `artifacts` and `purge` preview. It is now left out and named in a skip note; nothing in it is offered, because its activity cannot be read

## [0.10.3] - 2026-09-27

Found by running `purge --apply` for real. It trashed 43 items, all under
`~/dev`, 40 of them one-byte fixtures devtrim's own tests had left behind, and
nothing said that `~/dev` was the only place it had looked.

### Changed
- Without `--root` or configured `roots`, the project commands (`purge`, `clean node-modules`, `clean artifacts`, `clean leftovers`, `largest`, and the project half of `scan`) now look in every conventional project folder that exists — `~/dev`, `~/Developer`, `~/Development`, `~/Projects`, `~/Code`, `~/GitHub`, `~/Repos`, `~/Workspace`, and `~/www` — instead of `~/dev` alone. These are Mole V1.56.0's `mo purge` defaults plus the folder Finder marks as `Developer`. They still never walk the whole disk or home folder: Desktop, Documents and Downloads sit behind macOS privacy prompts, cloud storage holds synced and dataless files, and outside a project folder there is no Git owner to judge staleness by. A root only says where to look, so no finding gains authority. `--root` and `roots` replace the defaults as before
- Human previews of those commands open with `info scan roots:`, naming the roots, whether they are the defaults, the config, or `--root`, and how to change them. When no default folder exists, it says so and lists the folders it looked for. JSON output is unchanged
- Skip notes say what holds findings back: "in repos active in the last 30 days" instead of "in active repos", and the repositories where a build process is running, three by name and a count of the rest

### Fixed
- A stale Next.js project built with `output: 'standalone'` was offered twice in one `purge` plan: its `.next` and the `node_modules` Next.js copies into `.next/standalone`, so the plan counted those bytes twice. A `node_modules` inside a repository's own build output is now part of that output, never a finding of its own, and apply refuses one. The `node_modules` walk no longer enters build output below a scan root, as the `artifacts` walk already did, which also keeps a stale repository left inside a Cargo `target` out of the plan and skips the largest trees on the disk
- A default project folder that cannot be read, or that links to the home folder or above it, is skipped with a warning — a link like `~/www -> ~`, or to the same folder through the data-volume path `/System/Volumes/Data/Users/<name>`, would otherwise have made the whole home a default root; the folder is recognized by the volume's identity, not only by spelling — and one that links into another default folder is scanned once through it
- `CACHEDIR.TAG` is read in one open that follows no link and never blocks, as uv's tag already was, rather than checked and then reopened; every directory the project walks visit is probed, so a FIFO swapped in between the two could stall a scan
- A devtrim test that failed left its fixture repository under `target/`, where a later `purge` of the checkout found it as a stale project from 2000. Fixtures are now removed while a failing test unwinds

## [0.10.2] - 2026-09-26

A second review of 0.10.0 and 0.10.1, checked again against Mole V1.56.0's
source (`239c90d`). Each fix below has a test that fails without it.

### Added
- `clean xcode` cleans a DerivedData folder holding a project's resolved Swift packages. Each package there is a Git clone, and the nested-repository refusal blocked the whole folder, so a project using any Swift package could never have its DerivedData cleaned. Such a folder is now offered directory by directory — `Build`, `Index.noindex` and the like — while `SourcePackages`, which holds the clones, stays; apply refuses `SourcePackages` in any ASCII case. A folder that is itself a Git repository is never split. devtrim still never deletes a Git repository
- `artifacts` and `node-modules` never offer a directory holding any file its repository tracks, and `artifacts` never offers a tree holding a Git repository anywhere below its root or an entry named `*-keypair.json`, ported from Mole V1.56.0 (`lib/clean/project.sh`). A SwiftPM `.build` keeps its dependencies as Git clones in `checkouts`; such a tree was offered, and its apply was refused. A tracked file makes the directory part of the repository — CocoaPods recommends committing `Pods` — and `cargo build-sbf`, which `anchor build` runs, writes a Solana program's keypair into `target/deploy` only when none exists (cargo-build-sbf v4.4.0 `src/post_processing.rs:167-171,188,201`), so a rebuild after removal mints a different program address. Tracked files are recognized by the directory the volume resolves each tracked path to, not by spelling, so a directory renamed only in case, in Unicode case, or to an alias the volume folds to (`STRASSE` for `Straße`) is still recognized. These checks run again at apply. Human output counts the skipped directories
- In the interactive view, `Enter` shows the highlighted finding in full in a view of its own that scrolls, for when the detail pane cannot hold it. Nothing typed there changes the plan, and `Esc` returns to the results unchanged. The pane's overflow line now says `Enter` shows the rest instead of asking for a larger terminal

### Changed
- A failed Git query now names Git's own reason, for example a repository owned by another user, instead of only saying the check failed

### Fixed
- The tolerance for uv's empty `.git` applied to any deletion root carrying a `CACHEDIR.TAG`, but only `clean caches` takes uv's lock. A uv cache kept inside a repository (a local `UV_CACHE_DIR`), reached through `artifacts`, could be removed under a running uv. The exception now needs uv's lock on that exact root, which only `clean caches` holds, or the cache must already be in the Trash, where `trash-empty` purges it and no uv uses it; everywhere else the marker still refuses
- `artifacts` and `node-modules` apply stopped at the first finding the deletion sink refused, leaving every later finding untouched. Each refusal now costs only its own finding and is still reported, as in `caches`, `agents`, `xcode` and `trash-empty`
- A permanent deletion refused after its quarantine rename named devtrim's internal `.devtrim-quarantine-…` entry. The error now names the finding's own path, as the journal does
- At the minimum 64×18 the key reference (`?`) cut off its last lines, the quit binding among them, with no sign anything was missing. It now fits whole at that size
- A results row that keeps the end of a long path could split a character the terminal draws as one — a flag, or an accent macOS stores as a separate mark — and show half of it after the ellipsis. Rows now keep whole characters

## [0.10.1] - 2026-09-26

Found by using 0.10.0 to free space on the machine it was released from.

### Fixed
- `xcode` apply continues past a refused finding, as `caches` and `agents` already did. A DerivedData folder holding SwiftPM checkouts carries nested Git markers that the deletion sink always refuses, and until now that one refusal stopped every build tree after it in the plan. Each refusal is still recorded, so the run reports nonzero
- The Playwright browser cache no longer claims it is "regenerated automatically on next use": its browsers come back only through `npx playwright install`, and the finding now names that command. Every other cache keeps the automatic note
- In the TUI detail pane, a space that would land in a row's last cell now opens the next row, where its indent shows. Before, it read as padding, so two names in a path looked joined
- After an apply that ends with errors but changed something, the TUI no longer says it "stopped after an error". `caches`, `agents`, `trash-empty` and now `xcode` continue past a refused item, so that was false. It now says the apply finished with errors, and the summary lists what changed and what failed

## [0.10.0] - 2026-09-26

Found by using devtrim to free space on a Mac at 97% full. Its scan listed 830
findings, the uv cache failed on every run, and a 25 GB apply reported space
"reclaimed" while free space did not move. The purge and selection work
follows a study of Mole V1.56.0 (`239c90d`): its ergonomics are ported, its
matching is not.

### Added
- `devtrim purge` puts stale `node_modules` and corroborated build artifacts in one plan, ordered by project with the largest first and a header per project. It adds no authority: every finding comes from the `node-modules` or `artifacts` scanner, with that category's staleness and build-liveness gates, and is applied by the same category, which reasserts its exact target shape, so a finding routed to the wrong one is refused. Ambiguous names such as `build`, `dist` or `coverage` stay unmatched; Mole V1.56.0's `mo purge` matches those names without requiring a manifest or Git (`lib/clean/purge_shared.sh`, `lib/clean/project.sh`) and deletes permanently, and that is the part deliberately not ported
- The interactive view can leave items out of a plan. Space leaves out the highlighted item or adds it back, `A` selects every item or none, and the confirmation is recomputed for the selected items, so leaving out a critical item can lower a typed-size confirmation to y/N. The confirmation states how many findings it covers and how many were left out, and the outcome repeats the count. Selection only narrows: the approved plan is always a subset of the displayed preview, and changing the selection invalidates an earlier approval. The interactive view also gains a Project purge entry (`p`)
- Findings from `node-modules` and `artifacts` carry the repository that owns them, as a `project` field in JSON and a header per project in human output

### Changed
- `scan` leads with one line per category giving its size and the command that acts on it, largest first, then lists the five largest findings of any category with more than eight. `scan --all` lists every finding; `--json` is unchanged and always complete. On the machine that prompted this, the report went from about 1,660 lines to 53
- The interactive results screen shows one line per finding, with its selection mark, danger, size and action, and a detail pane that grows to show the highlighted finding whole: label, action, whether it is left out, path, note and project. It is the one place a long path appears in full, so a terminal too short to hold it says how many lines it hides instead of cutting them
- An apply that moves items to Trash no longer calls those bytes reclaimed. The summary says how much moved to Trash and that it is freed once the Trash is emptied (`devtrim trash-empty`); JSON summaries gain `bytes_trashed_estimate`, the part of `bytes_freed_estimate` that is still on disk
- Activity dates are compared in UTC, the clock the cutoff already used, and shown as `repo last active <date> UTC`

### Fixed
- The uv cache could never be removed. uv writes an empty `.git` into its `sdists-v<N>` bucket every time it initialises a cache (uv 0.9.24 `crates/uv-cache/src/lib.rs:439-449`), so builds there never read Git metadata from an enclosing repository, and the nested-repository refusal blocked the whole cache on every run, in `clean caches` and again in `trash-empty`. Git rejects an empty gitfile as an invalid format, so that file marks no repository. The sink now tolerates it in exactly that shape: an empty regular file spelled `.git`, in a bucket named `sdists-v<digits>` directly under a deletion root carrying a valid `CACHEDIR.TAG`. A worktree pointer, a case variant, a directory, a symlink, an untagged root, a marker at another depth and one in another bucket all still refuse
- Removing the uv cache now honours uv's own lock. Every running uv holds a shared `flock` on `<cache>/.lock` and `uv cache clean` takes it exclusively; devtrim takes it the same way without waiting, so the cache is refused while any uv process uses it instead of being moved out from under a running `uv sync`. A cache reached through a symlink or symlinked ancestor is refused before the lock file is created
- `trash-empty` stopped at the first item it refused, so one trashed project that still held its repository kept every item after it. It now continues and records each refusal, reporting a nonzero status
- Git activity dates were read in each entry's recorded time zone while the cutoff counted UTC days, so west of Greenwich an evening's activity landed a day early, and three activity-probe tests failed every evening in UTC−3

## [0.9.8] - 2026-09-23

### Fixed
- Codex release cleanup skips a package when the `lsof` snapshot reports a process executing a file inside it. Apply probes again for each release, including after earlier findings have moved. An unavailable process probe or an executable mapping without an absolute name refuses release cleanup. This reduces interruption risk for an older agent, though the snapshot cannot see every other user's process or one started after the probe; `0.9.7` did not have this check
- The process probe explicitly requests both descriptor and name fields, as required by `lsof` versions after 4.93.2; without the descriptor field, its strict parser refused every release scan
- Vendor package checks now open files non-blocking and close-on-exec, while continuing to refuse symlinks. A FIFO at a required file name previously hung scanning; files that are not regular are refused
- Release version components reject leading zeros, so a name such as `0.0156.0` cannot pass as `0.156.0`
- The installer lock's file identity is rechecked after locking, refusing a lock file replaced during acquisition

### Changed
- The Codex release deletion authority now carries required owner evidence through `DeletionEntry`, including the limits of removing a package that might still be in use

## [0.9.7] - 2026-09-23

A review of 0.9.5 and 0.9.6 on two axes (Standards and Spec), plus a security
pass over the same diff. Each fix below has a test that fails without it.

### Added
- `clean agents` offers older Codex standalone packages after checking the installer lock, current package, required voice manifest, executables, audited resource names, and manifest SHA-256 digests. Current, newer, same-version, staged, and unknown packages remain; an unverifiable lock or current package produces a read-only refusal and nonzero CLI status while cache/history cleanup stays available; invalid older candidates are omitted and preserved. Apply rechecks eligibility. Trash remains the default and does not free physical bytes until purged

### Fixed
- The working-simulator disclosure summed simctl's sizes with saturating arithmetic, so a total that overflowed was shown capped at 18.4 EB instead of being refused. It now uses checked addition and drops only the disclosure with a diagnostic, as it already did for a missing size
- No test covered a simulator plan that mixed a device to delete with the report-only disclosure, and apply stops at its first error, so removing the skip that keeps the disclosure out of the command path passed every test. A new test gives the forgery its own refusal message and fails when the skip is removed

### Changed
- The test proving `pgrep -a` matches devtrim's own ancestors no longer runs a shell script; `/usr/bin/time` under a unique name is the ancestor. `CODING_STANDARDS.md` S12 lists it with the other test-only variable program
- The real `lsof` race test calls the production probe instead of rebuilding its arguments, so the two cannot drift apart
- `scripts/tests/planted-violations.py` proves the Xcode apply refusal of a non-directory target
- SECURITY.md states the limit of the `lsof` recheck: it compares PIDs, so a reported build whose PID a new build reuses within the probe keeps the first directory. That window is no wider than a build starting just after a clean probe

## [0.9.6] - 2026-09-15

### Fixed
- Build-process liveness refused whole `artifacts` and `node-modules` runs whenever a build tool exited between its two probes. `lsof -p` exits 1 when any listed process is gone, and devtrim treated every nonzero exit as an unverifiable probe; on a busy machine that was 2 of 5 consecutive probes, and a real `clean artifacts --apply` refused for exactly this reason before a retry succeeded. The probe now records which processes `lsof` reported and accepts exit 1 only when every process it did not report is also absent from a fresh `pgrep`. A process still running whose working directory `lsof` could not read — another user's, for instance — refuses as before, and so does PID reuse by a build process, a failed recheck, any other exit status, and output that names a directory before its process, a process without a directory, or a process twice. A build process that appears in the recheck — a build moving to its next step — has its directory looked up once, and any gap in that answer refuses
- Liveness `pgrep` left out devtrim's own ancestors, which it does by default, so a `make` or `npm run` that invoked devtrim inside a build never counted as that repository's build process. Both probes now pass `-a`

## [0.9.5] - 2026-09-15

Found by using devtrim on a Mac that had run down to 1.7 GB free, and comparing
what it offered with what actually held the space.

### Fixed
- `clean xcode` offered Finder's `iOS DeviceSupport/.DS_Store` as a symbol cache: every direct child was listed whatever it was, so a file or a symlink beside the symbol directories borrowed the category's authority. The scan now lists only real directories, and apply refuses any other target shape on its own
- The Docker build-cache estimate used `docker system df`'s RECLAIMABLE column while apply runs `builder prune -a`. The daemon leaves records shared with the image store out of RECLAIMABLE, and `-a` prunes them anyway: one OrbStack machine previewed 4.902 GB and the prune reported 17.37 GB. With no record in use the estimate is now SIZE, labelled "up to" because bytes an image still references stay on disk; with records in use it stays RECLAIMABLE, labelled "at least". Only the Build Cache row reads the new ACTIVE column, so an odd value on a row devtrim ignores cannot fail the category. The build-cache note also stopped describing image pruning
- Notes about the Docker VM disk image said pruning does not shrink it until the VM stops, and told you to restart OrbStack to trigger TRIM. OrbStack documents that its image shrinks automatically as data is deleted and Docker Desktop returns space within seconds, though neither is guaranteed (orbstack/orbstack#2030). The notes now say the file shrinks once the runtime returns the blocks, and to scan again to measure it
- The DeviceSupport note promised the symbols are "rebuilt on next device connect". Xcode copies them only from a connected device running that exact OS build, so a superseded build cannot come back and matters only for symbolicating its crash logs. The note now says so

### Added
- `clean simulators` discloses the data held by simulators that still work — on the machine above, 101 GB across 26 devices, while the category reported nothing because none was unavailable. It is one report-only finding sized from simctl's own `dataPathSize`, naming the three largest devices with their last use (last boot on Xcode versions that report only that) and `xcrun simctl delete <UDID>` as the manual step. Deleting a working simulator destroys its apps and data, so devtrim still deletes only devices whose runtime is gone; when a size is missing or its field changes shape the disclosure is omitted with a diagnostic, without touching unavailable-device cleanup, and applying a plan that holds only the disclosure measures nothing

## [0.9.4] - 2026-09-15

A whole-codebase review — two security audits, a Standards and a Spec axis, a
correctness hunt, and an independent Codex review of every tracked source file —
found two ways a *preview* or an unread screen could act, and a set of places
where the code was weaker than its own documents.

### Security
- Previewing a directory could run a program chosen by a repository inside it. The Git activity probe disabled hooks and fsmonitor but not the two other ways `git log` spawns a configured program: `log.showSignature` with `gpg.program` on a signed HEAD, and a lazy fetch through a promisor remote's `uploadpack`. Both were reproduced end to end from a dry-run `clean node-modules --json` against a repository copied in with its `.git/config`. The probe now passes `-c log.showSignature=false`, `--no-show-signature`, `--no-lazy-fetch` and `--no-pager`; a `git` too old for `--no-lazy-fetch` refuses the repository. Each path has a fixture that arms exactly it, a positive control proving the fixture fires without the hardening, and its own planted case
- The TUI delivered keys typed during a scan to the screen that appeared afterwards. Pressing `2sa0⏎` in one burst selected caches, switched to permanent mode, opened the critical confirmation and answered it — permanently deleting a cache whose results were never displayed. Input queued while a scan or apply blocks the loop is now discarded. `scripts/tests/tui.py` proves it in a real PTY, with the same keys typed after the results render as the positive control
- CLI `trash-empty --apply` never reached the shared confirmation gate, so a piped `--confirm=0 --apply` purged permanently without `-y`, `--yolo` or a prompt, and a terminal run asked nothing — contradicting "every interactive mutation confirms". It now shows the set it will purge and requires typed confirmation on a terminal or `--yolo` unattended; `-y` and `--yolo` are no longer silent no-ops there
- The size acknowledgment for a Trash purge measured the whole Trash while the plan excluded protected items, so in the TUI one large excluded item made the required `PURGE <gb>` unsatisfiable. Both the CLI and TUI now measure the exact findings being purged
- Permanent deletion restored a refused quarantine with a check-then-rename, and `Dir::rename` replaces its destination, so a file recreated at the original name in that gap would have been overwritten by something no preview showed. Quarantine and restore now rename with `RENAME_EXCL`
- `clap` quotes the offending argument in a parse error and strips ANSI sequences but not other controls; a bidirectional override in argv reached the terminal raw. Parse errors now go through a line-preserving terminal-safe renderer
- Build-process liveness compared `lsof`'s *display* spelling of each working directory with repository paths. `lsof` renders a newline as `\n`, a backslash as `\\`, and a non-ASCII byte as `\xHH`, so a build running in such a directory matched no repository and its dependencies stayed deletable. Unambiguous escapes are decoded; `^X`, which `lsof` also uses for a literal caret, refuses
- DerivedData liveness only looked for `xcodebuild`. Builds started from Xcode.app run through `SWBBuildService` (observed here with `Xcode` as its parent), so an IDE build or index could lose DerivedData underneath it. The probe now covers `Xcode`, `xcodebuild`, `SWBBuildService` and `XCBBuildService`
- The release publisher attested whatever artifact arrived under the expected *name*. A dependency running in another release job that obtained the runtime token could have substituted it after upload. `prepare` now publishes a digest of the exact inputs and the publisher verifies it before attesting, and never executes a downloaded input
- `release-policy.sh` passed with a workflow-level `write-all`, a job with no `permissions` block, extra write scopes on non-publisher jobs, any write scope in CI, a `- uses:` tag pin, or a publisher step running a downloaded script — each proven with a planted change. Permissions are now checked on the parsed workflow YAML, so `contents: "write"`, a trailing comment, and a flow mapping are the same grant they are to GitHub; every new rule was shown to fail on its violation, including those three spellings
- Every `gh attestation verify` in the release workflow, release script and Homebrew closeout now passes `--deny-self-hosted-runners`, and README and the landing page document attestation verification for users rather than only a checksum downloaded beside the archive
- Dependabot waits seven days before proposing a new release in every ecosystem; `actions/attest` moves to v4.2.2

### Fixed
- A repository was judged by HEAD's commit date alone, so an old project cloned today — whose `node_modules` had just been installed — was offered for cleanup immediately, as was a checkout of an old tag. Activity is now the newer of HEAD's commit date and HEAD's newest reflog entry, which clone, checkout and pull all write; with reflogs disabled it is the commit date, as before. HEAD is read on its own, not through the reflog walk, whose newest entry need not name HEAD
- `status` read its tools in the user's locale. Under `pt_BR`, `sysctl` prints a load average as `65,41` and `ps` a CPU share as `136,6`, so both metrics became unavailable and the health score *rose* because the missing load input could no longer lower it. Tools now run with `LC_ALL=C`
- `status` skipped a `netstat` link row of undocumented width, reporting a smaller network total with exit 0 even though the module's own comment says a sum refuses rather than skips. `vm_stat` sums saturated instead of refusing overflow
- `analyze` refused to *measure* a directory on another device but entered one when you pressed Enter on it, rooting the next walk on that device and traversing a network share. It now refuses, and a lower-bound entry is reported in `--json` `errors` with a nonzero exit, as quitting the explorer does
- A typed command that failed to start or exited nonzero reported neither its exit status nor its stderr. Docker, simulator and maintenance commands now share one runner that journals them and names both
- Errors raised after parsing reported `"operation": "unknown"` in JSON even for a known command such as `clean caches`
- A journal append after a short write (ENOSPC is likely on the disk this tool is cleaning) fused its record onto the unterminated fragment, and `history` discarded both. The tail is terminated first
- An explicit `--root` that does not exist scanned nothing and reported a clean machine; it is now warned about
- npm's and Homebrew's cache probes ran in whatever directory devtrim was started from, where a project `.npmrc` could redirect the reported cache root within the npm namespace. They run from `$HOME`, and report stderr when they fail

### Changed
- `trash` 5.2.8 (its only macOS change is a format string), `toml` 1.1.5 and `clap_mangen` 0.3.3; the generated man page is byte-identical. `toml` 1.1.6 was held back under the new seven-day cooldown
- `planted-violations.py` proves twelve boundaries instead of six: the two Git probe hardenings, reflog activity, HEAD's own commit date, the no-replace rename and `lsof` name decoding join the existing cases

### Documentation
- `uninstall`'s output, its module contract, and README described a "four-entry allowlist" under `~/Library`; MANUAL listed only four paths. The carve-out also includes every managed `Caches` entry, and the text no longer states a count that drifts
- README said the Docker VM disk image is shown even when the daemon is not running. It is shown when `docker` is not installed; with an installed but stopped daemon the category fails and its error names the image and size — the trade the code comment already recorded
- `status --json` is a vitals document, not the response envelope, and exits nonzero when any metric is unavailable; README and MANUAL now say so. The caches descriptions list Node/Corepack and the GitHub CLI cache, `active_days = 0` is documented as 1, and `installers` states that age is modification time, so a copy preserving it counts as old
- `CODING_STANDARDS.md S12` listed approved variable-program sites that no longer matched the tree; it names the four that exist. Stale comments about a removed resolver-flush task, a retired session-shape rule, and a misplaced `MANAGED_LIBRARY_CACHES` doc comment were corrected

## [0.9.3] - 2026-09-12

A retroactive review of the shipped 0.9.2 commit — run because the release
attestation had been given without it — found that the release which made
evidence mandatory shipped an entry with false evidence.

### Fixed
- `~/Library/Caches/gh` leaves the carve-out. Its evidence called it the GitHub CLI's API-response cache, but go-gh resolves that cache to `$XDG_CACHE_HOME/gh` and then `~/.cache/gh`, never to `~/Library/Caches` on macOS. Verified here: `XDG_CACHE_HOME` is unset, `~/.cache/gh` exists with content, and `~/Library/Caches/gh` does not exist at all. The entry was therefore authorized on the strength of its *name* — the exact thing 0.9.2's own convention calls insufficient — and it had been carrying that authority since 0.9.1
- gh's real cache is now covered: `~/.cache/gh` joins the built-in list with evidence that states the resolution order, the verification, and that cached private API response bodies can live there even though credentials cannot
- The three `carries_evidence` tests could not fail for the cases their documentation described. The const assertion rejects empty and ASCII-whitespace evidence *while compiling*, so such a crate never builds and no test runs; the 0.9.2 changelog's claim that "a test additionally names the offending path" was unobservable, and the commit's claim to have proven it was mistaken — that proof had shown the const assertion firing. Each test is now scoped to the one gap the const check cannot see — a non-ASCII blank such as U+00A0 that `str::trim` strips — and each is proven by its own planted case in `planted-violations.py`, which writes that blank into a real entry and requires that list's tagged assertion to fail. Four lists, four separate guards, four proofs — `REGENERABLE` and `HISTORY` sit in one test but are two loops, so they carry distinct markers and distinct plants. An in-test assertion about the helper would have proven nothing about any of them, and covering one list would not cover the rest
- A doc comment claiming "the case proven below" was applied to all three evidence tests when only one had gained assertions — and those assertions checked the const helper and `str::trim`, not the loop they sat in. The gate now carries the proof and the comments say where it lives; a leftover paragraph describing a carve-out acceptance check was also removed from the wrong test
- `planted-violations.py` removed its scratch tree only on success. Every `fail()` and an uncaught build timeout exited first, leaving a full source copy and an `--all-features` debug build — about 558 MB each — under `target/`. The likeliest failures are the early ones, in a gate developers run locally. Cleanup now runs in a `finally`, verified on both the success and failure paths

## [0.9.2] - 2026-09-12

Every closed-list entry in 0.9.1 was justified by a doc comment covering several
entries at once, and nothing failed if one arrived with no justification at all.
Six entries had already reached a release on the strength of a directory *name*.
This release makes that impossible to repeat quietly.

### Added
- Evidence is now a required field, not a comment. `safety::DeletionEntry` carries `label`, `relative` and `evidence`, and `HistoryRoot` gains the same field, so a new deletion-list entry without evidence **does not compile** (`E0063`) and one whose evidence is empty or whitespace fails a const assertion while compiling. Each of the four lists — the two agent tiers, the built-in caches, and the `~/Library/Caches` carve-out — now states per entry what the directory holds and the source that establishes it, including `.codex/cache` recorded honestly as inspection-only because no vendor documentation describes it
- `scripts/tests/planted-violations.py`: a gate that proves named safety assertions can still fail. It breaks each guarded branch on a throwaway copy of the source and requires the *tagged* assertion to fail, rejecting a mutant that does not compile, selects no test, or fails at a different check — devtrim had already shipped a symlink-refusal assertion that could not fail, and nothing noticed for several commits. Two fixed cases, not a mutation framework: `cargo-mutants` counts a mutant as caught when *any* test fails, which is exactly the confusion this removes. Runs in `verify.sh offline`, CI, and the read-only release job in about 14 seconds; `release-policy.sh` requires all three invocations and forbids a fourth in the credential-bearing script
- `CODING_STANDARDS.md S1` gains a citable **planted-violation proof** rule with a worked example, rather than a competing new rule

### Changed
- The regenerable agent tier no longer under-warns. Its finding note said "rebuilt on demand by the agent", which describes the content coming back but not the cost of removing it from under a running agent; it now reads "rebuilt on demand; cleanup may interrupt an active session, so close agents first". No vendor documents these directories as removable mid-session, and Trash-first is *recovery* rather than safety — `--shred` removes even that. A CLI test asserts the warning reaches both the JSON envelope and the human preview, since a warning only machines can see is not a warning

## [0.9.1] - 2026-09-11

Everything 0.9.0 claimed was checked against the vendors' own documentation
rather than against the directory names. Nothing was contradicted — no shipped
rule called a directory safe to delete when it is not — but two entries turned
out to rest on no source at all, and they are gone.

### Removed
- `~/.claude/downloads` is no longer a regenerable-cache entry. No Anthropic documentation acknowledges the directory, so its contents cannot be characterised; a deletion rule for a directory nobody documents is the weakest kind of entry, and in this category the closed list is the only thing guarding the path. Every remaining entry now cites a primary source for what it holds
- `~/Library/Caches/claude-cli-nodejs` leaves the `~/Library` carve-out. Despite its location it holds per-project `mcp-logs-<server>/` diagnostic logs, which nothing regenerates — removing them loses MCP debugging history rather than costing a re-fetch, so the "regenerated automatically on next use" note was wrong about it

### Fixed
- `devtrim clean agents --badflag --json` reported `"operation": "clean"` instead of `"agents"`, the only cleanup target missing from the error-envelope map. Every sibling target was already listed
- The `agents` symlink refusal had no test coverage. The existing test planted its symlink under `~/.claude/projects`, a root retired during 0.9.0 review, so the scan never reached the symlink check and the assertion could not fail. The fixture now sits in a live root with a real stale transcript beside it as the positive control, and both the leaf refusal and the traversal skip are exercised
- `SECURITY.md` still documented the session-shape corroboration rule that 0.9.0 removed along with the root it guarded, telling anyone auditing the boundary about a check that cannot fire
- A stale test fixture and comment referred to `~/.claude/jobs` and the removed `include_files` field as if both still existed
- The `SECURITY.md` boundary saying `~/.claude/projects` and `~/.claude/jobs` are never cleanup roots is now executable rather than prose. Both were roots during development and both were retired after review found live or unjudgeable data inside them, so a test asserts it structurally at the lists and behaviourally at the scan, with a `.codex` fixture as the control proving the scan could have returned something
- The error-envelope map is now checked as a table over clap's own variant list. `agents` shipped with the wrong operation name precisely because nothing enumerated the subcommands against that map, so an eleventh category cannot regress the same way
- The retired-root boundary is checked in both directions. A target *beneath* one of those trees deletes part of it, but a target that is an *ancestor* — a `.claude` entry, say — deletes the whole thing while never starting with the retired path, and the first version of the assertion would have passed that. Planting an ancestor entry now fails the test with the path it would have reached
- The symlink fixture pointed at a directory, where the wrong-file-type check would have refused it even with the symlink check deleted. It points at a regular file now, so symlink-ness is the only thing that can refuse it, and the apply assertion checks the refusal names the symlink rather than counting errors

### Changed
- `dir_stats` now reports an unreadable modification time as `None` rather than failing the whole measurement. 0.9.0 made every category fail-closed on a timestamp when only the `agents` age gate reads one, so a tree that measures perfectly well could stop being measurable; the staleness caller still treats a missing timestamp as a refusal
- `MANAGED_LIBRARY_CACHES` entries are asserted to be exactly one normal path component. The list is read by two places that treat it differently — the cache category joins it raw, the protection boundary sees only cleaned paths — so an entry containing `..` would be previewed under one spelling and matched under another. Nothing but this assertion prevented that
- Documented what the sources actually say: removing `com.microsoft.VSCode.ShipIt` mid-update interrupts that update, the Go build cache holds a fuzz corpus that only fuzzing regenerates, and Corepack's downloads live inside the `.cache/node` entry that already covers them
- The regenerable tier no longer claims a running agent will not notice. No vendor documents these directories as removable mid-session; Trash-first is what makes the tier safe, and the claim is now only that the content comes back
- `clean leftovers` is named in the README as where agent scratch worktrees are reported, closing a gap between what was asked for and what the docs said was delivered

### Added
- An Apple-platforms section in `AGENTS.md`/`CLAUDE.md`, recorded at the workspace owner's request. devtrim contains no Swift, so nothing here triggers it; it resolves the Xcode documentation path from `xcode-select -p` rather than hardcoding `Xcode-beta.app`, which does not exist on the machine this was written on — where the released `Xcode.app` is already 27.0

## [0.9.0] - 2026-09-10

### Added
- `devtrim clean agents`: a tenth cleanup category for coding-agent storage, in two tiers because it is not one kind of data. The *regenerable* tier is a closed list of exact `$HOME`-relative caches an agent rebuilds on demand — Claude Code downloads and metadata cache, the Codex catalog cache, the Pi web-search cache, the OpenCode cache — offered unconditionally at a low danger score. The *history* tier — Claude Code shell snapshots; Codex shell snapshots, session and archived-session trees — is **not regenerable**, so a child is offered only once the newest regular file anywhere in its subtree is older than the configured active window, its note says so, and its danger score reflects it. Codex nests sessions as `<year>/<month>/<day>`, so the day directory is the unit: waiting for a whole year to go stale would never offer the current one
- Authentication material (`auth.json`, `.credentials.json`), configuration, memories, skills, agent definitions, installed plugins, and `.claude.json` backup copies are on neither list and are never candidates. Apply reasserts tier membership, exact depth below the configured root, symlink refusal, and the age gate re-read from disk, so a session resumed between preview and apply falls out of the plan rather than being deleted
- `~/.claude/projects` is not a cleanup root at all. It holds Claude Code auto memory at `<project>/memory/`, keyed by *repository root* while transcripts beside it are keyed by *working directory* — so a project directory can hold memory and no live transcript. Narrowing the unit to session-shaped entries answered that, but not the second problem: since v2.1.248 Claude Code retains a transcript originating in Claude Desktop or Cowork at any age, and nothing in the filename distinguishes one. File age is therefore not evidence that anything under this root is finished with, and identifying the exception would mean reading transcript contents — the same "consult a liveness file" shape that disqualified `~/.claude/jobs`. The root returned 0.00 GB on the development machine, so the honest trade was to drop it
- A shell snapshot is treated as history, not cache. Claude Code writes one per session and sources that exact file on every later shell call, and nothing rewrites it when it disappears, so calling it regenerable and deleting it under a live session was wrong on both counts. Both agents' snapshot directories now sit in the age-gated tier, where an untouched file is evidence that no live session still needs it
- Only regular files vote on staleness. A directory's own mtime moves when the tree is created and whenever an entry is removed, so a store restored from backup would otherwise look permanently active; an addition is still caught, because the added file carries its own fresh timestamp
- `devtrim clean caches` now also covers the bun package cache and the cargo registry, both its download cache and its extracted sources
- `devtrim clean caches` reaches a closed list of exact `~/Library/Caches` subdirectories: Playwright browsers, the VS Code HTTP cache and its Squirrel update staging, SwiftPM, the Claude Code CLI cache, pip, the pnpm metadata cache, GitHub CLI, Go, and TypeScript. `~/Library/Caches/JetBrains` is deliberately absent: on macOS that is the IDE *system directory*, and each `<Product><Version>` subdirectory holds `LocalHistory`, the per-file change history the IDE keeps for files Git never saw — JetBrains stopped clearing it on "Invalidate Caches" for exactly that reason. Carving out only its `caches` and `index` subdirectories would need a per-product depth rule this exact-name list cannot express. `~/Library/Caches/deno` is absent for the same reason: on macOS it is `DENO_DIR`, and `location_data/<hash>/kv.sqlite3` is where every `Deno.openKv()` opened without an explicit path stores its database, with the sibling `local_storage` file backing `localStorage` — both documented as persistent across runs, and neither rebuilt by anything. The pnpm entry is deliberately the metadata cache and never the content-addressable store at `~/Library/pnpm/store`, which every installed `node_modules` tree hard-links into. Editor logs and application data stay out of scope: VS Code keeps its logs, `CachedData` and webview caches under `~/Library/Application Support/Code`, and JetBrains keeps logs under `~/Library/Logs` — both outside `~/Library/Caches`, both mixed in with real user state, and neither reachable without a second carve-out this release does not make
- A finding's note now says a cache is "regenerated" rather than "re-downloads": an editor index or a compiler cache is rebuilt locally, and the old wording misdescribed the cost of removing one
- `~/.claude/jobs` is deliberately not a history root. Despite the name it is the background-session supervisor's state — `state.json`, `timeline.jsonl`, `tmp` — rather than job output: a pinned session is kept alive while idle and a shed one is woken from that state, so an idle stretch past the active window would offer a directory a live process still owns. The `pins.json` beside it records exactly that, and a category that has to consult a liveness file to stay safe is one directory too far

### Fixed
- `devtrim clean agents --apply` no longer abandons the rest of the previewed plan when one finding is refused, and an age-gate refusal now says the history became active rather than claiming the target was outside its authorized namespace. The age gate is re-read at apply, so a session resumed between preview and apply is an ordinary, expected refusal — and the documented promise is that such a session falls out of the plan, not that it takes every later finding with it
- `devtrim clean caches --apply` no longer abandons the rest of the previewed plan when one cache is refused. Found by running it: a `uv` source distribution checked out with its own `.git` trips the repository-root refusal on every run, and because it sorts first it blocked all eight remaining caches — 4.56 GB that reported as zero. Every failure is still recorded, so the run continues to exit nonzero

### Changed
- `~/Library` remains protected wholesale. `safety::MANAGED_LIBRARY_CACHES` is the closed carve-out for its `Caches` subtree and is the single source of truth for both the protection boundary and the cache category, so a path can never be previewed but refused by the sink, or protected but silently unlisted. Matching is exact or `<entry>/`-prefixed, so a neighbour sharing a name prefix stays protected. A name qualifies only when one developer tool owns that directory and rebuilds it on demand; a shared or ambiguous name is not added
- `devtrim scan` and the terminal interface now cover ten categories; the new one is reachable in the TUI with `a`

## [0.8.2] - 2026-09-05

### Changed
- `devtrim scan` now runs its nine category scanners concurrently instead of one after another, so the independent external programs each category waits on (`npm`, `brew`, `xcrun`, `docker`, `pgrep`, `lsof`, `git`) overlap rather than queue. Results are joined in registry order, so the JSON document is byte-identical to the serial version: over a 25-repository corpus the parallel binary and the previous serial binary produce the same SHA-256, and twelve consecutive parallel runs produce that one digest. Cross-category diagnostic lines now appear in arrival order rather than registry order; findings, errors, and the single-document guarantee are unaffected
- `Op` now has exactly one scan entry point, taking the per-scan observations explicitly. The previous optional second method could be left unimplemented by a new category, which would silently reprobe instead of sharing the scan's observations

### Fixed
- Removed duplicated and vacuous test code: two `node_modules` apply tests whose shapes the authority table already covers, a Git fixture duplicated byte-for-byte across two modules, five forged-authority tests collapsed into two table-driven ones, a docker stub pasted three times, and four assertions that restated their own setup or re-derived the value under test. The unit suite runs in roughly half the wall time it did
- The `node_modules` authority table now asserts the refusal *reason* for non-normal path spellings rather than only that some refusal occurred

### Security
- Added an adversarial concurrency regression test: a mutator thread races the deletion sink, repeatedly swapping the target with a symbolic link to a bystander file while the sink runs. Across sixty loaded runs the sink never destroyed the bystander. The test carries a deterministic control deletion first, so an all-refusals outcome cannot be mistaken for success
- Restored explicit assertions that the home directory root and the Trash root are protected. Both share one branch of the protected-path check that no remaining test covered after the test cleanup; a deliberately broken branch now fails the suite
- Restored coverage for a forged actionable finding carrying no path at all, in both the Docker and simulator authority tables

## [0.8.1] - 2026-09-04

### Security
- Limit Hugging Face cleanup to `~/.cache/huggingface/hub`, preserving authentication tokens and other parent state; scanner and apply reject the parent as cleanup authority
- Pin Rust 1.98.1 to avoid the 1.98.0 vtable-generation miscompilation; MSRV remains 1.88.0

### Changed
- Share successful and failed build-process and Git observations across one scan, keeping fresh checks at apply; reuse installer eligibility metadata within a scan
- Redraw analyze and status dashboards only when visible state changes, and format only the visible analyze rows
- Consolidate subprocess parsing, category dispatch, removal notes, root normalization, and popup geometry; remove redundant forwarding code and unused video scaffolding/dependencies
- Add isolated PTY verification, an explicit local verification helper, and a controlled A/B benchmark harness that rejects failed or unequal scans and overloaded-host timing
- Refresh shared agent instructions, verification and worktree guidance, and compiler/shell/terminal checks in CI and release workflows

### Fixed
- Preserve the `installers` operation name in JSON command-line parsing errors
- Refresh the demo version, installer menu entry, Hugging Face target, and size-escalated danger scores

## [0.8.0] - 2026-09-04

### Security
- The demo-video dependency graph moves `fast-uri` from 3.1.5 to 3.1.6, clearing four high-severity advisories (host confusion via skipped IDN canonicalization and via percent-encoded scheme normalization, plus SSRF via malformed IPv6 normalization and via repeated hostname percent-decoding). It reaches the tree four levels down, through `@remotion/cli` to `webpack` to `schema-utils` to `ajv`, and does not enter the shipped binary — but the video graph is a release gate, so the advisory blocked the release until fixed

### Added
- `devtrim optimize` runs macOS maintenance tasks as typed commands with fixed argv and no caller-supplied data: QuickLook thumbnail cache, user font caches, and the Launch Services database. `--apply` requires an explicit `--task`, because `plan_danger` takes the maximum and one confirmation must not authorize unrelated work. A task that cannot do what its name says is not offered: root-requiring or hours-long ones, and DNS, because `dscacheutil -flushcache` does not clear the `mDNSResponder` resolver cache it would advertise
- `devtrim status --watch` is a live dashboard: sampling runs on a worker thread and the interface redraws when a report lands, so a slow probe delays the numbers rather than the keyboard. Every metric keeps a fixed row slot and an unreadable one renders as `unavailable`, so a number never moves because a probe failed once. Quitting does not join the sampler: the stop flag is only observed between samples, so joining would make `q` wait out an in-flight probe and a hung system command would block the exit entirely. It has no JSON form and says so instead of ignoring the flag
- `devtrim uninstall <app>` lists the paths macOS keys by an application's exact bundle identifier, read from the bundle's own `Info.plist`: support directories, caches, containers, preferences, saved state, HTTP storages, WebKit data, and launch agents. Matching is exact — `com.example.thing` never selects `com.example.thingy`, and a display name never selects by word — which is why it works at all: Amazon Kindle is `com.amazon.Lassen`. It is a conservative report rather than an inventory, and says so: an app storing data under a product name is invisible to identifier matching, and group containers are omitted because their names come from an arbitrary entitlement. Report-only, because `safety::is_protected` refuses `/Applications` and everything under `~/Library` outside a four-entry allowlist, and widening that would weaken every command rather than only this one

## [0.7.0] - 2026-09-01

### Added
- `devtrim status` reports read-only machine vitals — uptime, load, memory, disk, battery, thermals, cumulative network, busiest processes — and a health score that names every input it could not read instead of scoring over the gap. Each value comes from a fixed-argv system tool through a parser that fails closed on malformed input. Disk is measured on the writable Data volume rather than the sealed root, because `df /` reports a nearly full machine as 17% used; memory used is stated as `active + wired + compressed`, because counting reclaimable inactive pages reports a healthy machine at 96%
- `devtrim analyze [path]` is an interactive, read-only disk explorer: it measures each child on a worker thread and streams results in as they land, so a directory that takes minutes to size never freezes the interface, and leaving a directory cancels its in-flight walk. Symbolic links are reported at their own size rather than followed, a different device is never entered, and unreadable entries are disclosed as `(partial)` lower bounds. `--json` emits one document; every mutation flag is rejected
- The terminal interface honors `NO_COLOR`, degrading every style to a modifier that preserves the same distinction — the danger ladder stays ordered as dim, plain, bold, bold+reversed — so the interface remains usable with color stripped entirely
- `?` opens a full keybinding reference over any screen, deliberately except the confirmation prompt, where a second overlay would obscure the plan being approved; the footer keeps only the few keys that apply to the current screen
- `clean installers` reclaims downloaded installer archives (`dmg`, `pkg`, `mpkg`, `iso`, `xip`) left as direct children of `Downloads` and `Desktop` after the configured active window, refusing symlinks, nested copies inside extracted project trees, and any target outside those two directories at apply time

### Changed
- Terminal styling moved from 30 inline color literals to semantic tokens in `src/theme.rs`, so call sites name what a span means and one module decides how it looks; colors remain named ANSI rather than RGB so they keep resolving through the user's own terminal theme
- Every tracked `*.sh` plus the pre-commit hook now pass `shellcheck` before local commits and in CI through one fail-closed, NUL-safe helper; CI installs the official ShellCheck 0.11.0 arm64 asset only after checksum verification
- CI and non-Intel release jobs move from the deprecated `macos-14` image to the supported `macos-15` arm64 image with exact runner-policy checks; the deterministic x86 release gate remains on `macos-15-intel`
- Ordinary PR/main CI now installs checksum-verified arm64 Gitleaks 8.30.1 and TruffleHog 3.97.1, proves Gitleaks detects a non-allowlisted synthetic PAT, then runs the same full-history secret scans that release gates already run

### Fixed
- `clean docker` under-reported reclaimable space by roughly 7x because `docker system df` measures only inside the guest: the host-side OrbStack/Docker Desktop VM disk image is now disclosed as a report-only finding measured in allocated blocks, with a note stating that pruning frees guest space but never shrinks that sparse file until the runtime compacts it
- The Docker VM disk image is now reported even when the daemon is not running, which is the one state where it is invisible to `docker` and still occupying the host; a refused remote endpoint and a malformed `docker` response remain hard errors
- Artifact scanning and apply now both refuse targets below every ASCII-case variant of `node_modules`, closing the sibling dependency-namespace deletion path with an end-to-end surviving-sentinel regression
- `trash-empty` now warns and leaves a direct `.git` case variant in place without letting that protected item block other exact previewed Trash children
- Permanent and Trash preflight reuse each directory listing for Git-marker checks instead of enumerating every directory twice, while retaining the final mutation-time recheck
- Git-backed unit fixtures now disable ambient commit signing and hooks, so maintainer Git configuration cannot make the Rust suite fail
- Release policy now proves the Gitleaks positive control runs before the scanner directory reaches `PATH`, and both workflows syntax-check that control script explicitly
- `node-modules` apply now reasserts the scanner's exact target shape before deletion, refusing non-directory and symlink targets, symlinked category ancestors, forged non-`node_modules` leaves, plus ASCII-case-insensitive `.git` and outer `node_modules` ancestors and non-normal paths
- The landing page and packaged manual now declare a compact project favicon instead of generating a browser-level `/favicon.ico` 404 on every fresh visit
- The landing-page hero caption now keeps readable contrast over every part of its image instead of combining muted text with a translucent overlay
- The ShellCheck helper now fails before linting with an actionable error when `shellcheck` is unavailable, and release policy proves that path does not invoke ShellCheck
- `CODING_STANDARDS.md` no longer tells review to skip gates that run only at release (`cmp -s AGENTS.md CLAUDE.md`, the fuzz targets, `actionlint`), and now lists the `video/`, shell, and secret-scanning merge gates it had omitted, so a reviewer no longer spends the budget on checks that already block
- `CODING_STANDARDS.md` corrects an S1 precedent that no search could find, S12's incomplete list of approved dynamic call sites, S6's unstated denylist, and the ast-grep escape hatches sanctioned by the deletion-sink rule
- The binary entry point now carries the `//!` module contract that S4 requires of every file under `src/`

### Security
- Git metadata is now denied ASCII-case-insensitively by project scanners, ownership and category checks, target validation, and open-handle Trash/permanent preflight, closing actionable `.GIT` findings on case-insensitive macOS filesystems
- Common local environment, private-key, and signing-material files are ignored, while checksum-pinned full-history Gitleaks and TruffleHog scans now block ordinary PR/main CI as well as releases
- CI and release refuse a Gitleaks binary that cannot trip a runtime positive control, so a version string and clean scan cannot mask a no-op detector

## [0.6.3] - 2026-08-28

### Changed
- Global mutation flags are now capability-scoped: report-only commands reject flags they cannot honor, while `scan --shred` and Trash purge retain only their meaningful controls
- Docker and simulator cleanup now reject `--shred` instead of accepting a flag that cannot affect their exact typed command actions
- Release version validation now checks the authoritative changelog heading and exact, unique README and manual version declarations instead of accepting substring matches

### Fixed
- The TUI now filters configured protected Trash items before it calculates danger or asks for approval
- Bare `devtrim --json` now rejects the implicit TUI before terminal launch, matching explicit `devtrim tui --json` and preserving automation-only JSON behavior
- A present but missing, broken, escaping, or otherwise invalid `swift-latest.xctoolchain` reference now blocks toolchain cleanup instead of producing an empty successful scan
- The production landing page stayed on the actual stable v0.6.2 archive and release while the v0.6.3 candidate was in beta staging

### Security
- Human command previews escape the complete action string, closing terminal control-character injection through dynamic but validated command arguments without altering JSON data
- Xcode and Swift toolchain apply now reassert each scanner's exact direct-child target shape before the shared deletion sink, so a forged nested finding cannot borrow the category's authority
- Release verification passed current and MSRV suites, strict Clippy, structural positive controls, root and fuzz dependency audits, all five 60-second fuzz targets, the arm64 build, PTY cancellation, workflow/shell/secret gates, P3 autoreview, Matt Pocock standards/spec review, video build/render/container checks, desktop/mobile browser checks, and a fresh independent verifier

[0.6.3]: https://github.com/mneves75/devtrim/compare/v0.6.2...v0.6.3

## [0.6.2] - 2026-08-28

### Changed
- Production release closeout now re-verifies the immutable artifact, updates and audits the Homebrew tap, upgrades the maintainer installation, and proves the sole `/opt/homebrew/bin/devtrim` reports the released version
- The crate now forbids `unsafe` and denies `unwrap`/`expect`/`panic`/`unreachable`/`todo`/`unimplemented`/`dbg!` and unreasoned lint suppression outside tests, and structural lints with positive-control tests now cover shell invocation and binding names alongside the deletion sink
- `CODING_STANDARDS.md` documents the review-time rules that tooling cannot check, as citable `S<n>` entries

### Fixed
- Filesystem size and artifact/toolchain evidence checks now treat metadata errors as blocking failures instead of silently reporting an absent or empty path
- Build-process liveness checks now reject every nonzero `lsof` result after `pgrep` finds candidate processes instead of treating an uncertain probe as no activity

### Security
- Docker cleanup rejects remote contexts, previews the exact absolute local Unix-socket endpoint, and pins that endpoint into the typed command authority used by apply
- Simulator cleanup previews and authorizes one validated UDID per finding, then rechecks that exact device is still unavailable before deletion
- Trash-mode directory cleanup now rejects foreign filesystem devices and nested Git repository/worktree markers before the path-based Trash call, matching the permanent-deletion preflight
- Release verification passed the full and MSRV test suites, strict Clippy, structural controls and positive controls, dependency audits, five 60-second fuzz targets, the arm64 build, PTY TUI cancellation, workflow and shell policy checks, secret scans, P3 autoreview, video build and render, and desktop/mobile layout and accessibility checks

[0.6.2]: https://github.com/mneves75/devtrim/compare/v0.6.1...v0.6.2

## [0.6.1] - 2026-08-27

### Changed
- `devtrim icloud` now reports a recursive inventory of large iCloud Drive files with logical and locally allocated sizes; it no longer infers upload progress from filesystem allocation
- Scanner and apply preflights now treat unreadable roots, traversal gaps, Git ownership/activity failures, liveness-probe failures, and nonzero owner-tool exits as blocking errors instead of silently producing partial authority

### Fixed
- Every `--json` invocation, including Clap help/version/parse failures, emits exactly one JSON document with a truthful operation, error list, and nonzero exit; empty applies report a zero summary
- Failed human and TUI applies no longer render as successful, simulator cleanup measures the previewed device directory, and Docker/simulator discovery distinguishes an absent tool from a failed one
- Journal history reverse-scans a bounded newest tail with per-line and total-byte caps, pairs legacy records across rotations, waits for active guarded applies, serializes complete synced records, refuses symlinked path components, and creates no lock file

### Security
- Permanent recursive deletion now rejects device crossings and Git repository/worktree markers at every depth, rechecks macOS file generation as part of identity, and revalidates configured `protect` aliases immediately before mutation
- The release chain runs project and dependency code only in read-only jobs, executes all five bounded fuzz targets, audits and monitors the separate fuzz lockfile, pins Actions and downloaded tools, requires the current default-branch head plus exact-commit CI/autoreview, and gives only the no-checkout publisher release-write and OIDC authority
- Production promotion verifies immutable beta provenance, signer workflow, exact asset names, and checksums before reusing the same archive without rebuilding

[0.6.1]: https://github.com/mneves75/devtrim/compare/v0.6.0...v0.6.1

## [0.6.0] - 2026-08-27

### Added
- Identity-verified, parent-anchored deletion: every finding records its target's device/inode at preview, and the sink re-verifies that identity through an open parent-directory handle (cap-std) and deletes through the same handle — a target renamed or swapped after preview is refused; Trash calls re-verify identity immediately before the path-based call, with the residual window documented
- `devtrim largest [--top N]`: read-only ranking of the biggest directories under the scan roots, with skipped-entry disclosure and the standard one-document JSON envelope
- Journal rotation: writer-owned shift-and-rename at startup only (10 MiB, keep 3), never truncation, never mid-apply; history reads rotated files so attempt/result pairs cannot split, and records are synced to disk before an apply reports success
- The release workflow explicitly ad-hoc signs and verifies the built binary before packaging; Developer ID signing and notarization are documented as a runbook pending CI credentials
- The structural deletion lint now also blocks method-call deletion primitives (`.remove_file`, `.remove_dir_all`, …) outside the sink, with positive controls

### Changed
- The landing demo video shows the current interface (Build artifacts entry, `i` for iCloud status) with a version-neutral caption

[0.6.0]: https://github.com/mneves75/devtrim/compare/v0.5.0...v0.6.0

## [0.5.0] - 2026-08-26

### Added
- `devtrim clean artifacts`: multi-ecosystem build artifacts (`target`, `.venv`, `__pycache__`, tool caches, `Pods`, `.gradle`, `.next`-family, `.build`, `.dart_tool`, `.zig-cache`, and valid `CACHEDIR.TAG` directories) in conclusively stale Git repos, each requiring ecosystem corroboration before it can even be previewed; ambiguous names such as `build`, `dist`, `vendor`, `bin`, and `obj` are deliberately never matched
- Write-ahead apply journal at `~/.local/state/devtrim/journal.jsonl` (`$XDG_STATE_HOME` honored): an attempt record before every deletion or fixed-argv command and a result record after; an unwritable journal blocks the apply, and `devtrim history [--limit N] [--json]` renders records, flagging attempts without results as interrupted
- `protect` config list: user-declared paths that the deletion sink refuses and previews filter out; entries expand `~`, must be absolute, and malformed entries fail closed
- Liveness guards: `node-modules` and `artifacts` skip and refuse repos owning the working directory of a running build or package process, and `xcode` refuses DerivedData while `xcodebuild` runs; a probe that cannot complete blocks instead of passing
- `devtrim completions <bash|zsh|fish>` and `devtrim manpage`; both refuse `--json` with the standard error envelope
- Fuzz targets for the deletion-path validator, path normalizer, Docker size parser, and config parser join the documented local release gates
- Homebrew tap `mneves75/devtrim` installs the attested release binary with generated completions and man page

### Security
- Independent pre-release reviews found and fixed a set of `protect` weaknesses before any release shipped: matching is now Unicode-normalization-insensitive (NFC config entries protect NFD on-disk names, the common macOS state), deleting an ancestor of a protected entry is refused, symlinked entries also match their resolved location, unresolved entries warn instead of failing quietly, and Trash purge previews filter protected items
- The stale-repository gate clears ambient `GIT_DIR`/`GIT_WORK_TREE`-style variables so an inherited environment cannot make an active repo read as stale, and the ambiguous artifact-name denylist matches ASCII case variants (`Build`, `DIST`) before any positive evidence is considered
- A journal write that fails after a successful deletion keeps the summary truthful while surfacing the failure in `errors` with a nonzero exit, and `history` exits nonzero when journal lines were skipped so a partial audit is never silent

### Changed
- The TUI menu adds Build artifacts and opens entries by their listed key; iCloud status moved to `i`
- Stdout writes tolerate a closed pipe, so `devtrim … | head` ends quietly instead of aborting
- The landing-page demo video shows the v0.4.0 Ratatui interface with a matching transcript and caption; the file stays video-only with no silent audio stream

[0.5.0]: https://github.com/mneves75/devtrim/compare/v0.4.0...v0.5.0

## [0.4.0] - 2026-08-25

### Added
- Original Ratatui terminal interface for interactive scan, preview, Trash-first apply, explicit permanent mode, iCloud status, and Trash purge; bare `devtrim` opens it only when stdin and stdout are terminals
- Deterministic TestBackend coverage plus manual PTY verification for navigation, non-color risk labels, small terminals, warnings, non-TTY behavior, and confirmation state

### Changed
- CLI and TUI now derive confirmation requirements from one safety policy; automation subcommands and the one-document JSON contract remain unchanged
- Ratatui 0.30.2 and Crossterm 0.29 raise the MSRV from Rust 1.85 to 1.88; Ratatui's optional layout cache stays disabled
- Release validation now installs the demo-video lockfile exactly, audits its npm graph, and runs lint, formatting, and production-build gates

### Fixed
- Removed the demo video's entirely silent audio stream, added an explicit silent-video caption linked to its transcript, and made scrollable install commands keyboard-focusable
- The TUI now blocks hidden confirmation input below 64×18, retains scanner diagnostics inside the alternate screen, and lets users scroll long outcomes to partial-apply errors
- The landing-page “Read the manual” button now opens `MANUAL.html` instead of the in-page command section
- Protected system roots, their descendants, and protected user roots reject ASCII case variants at the shared deletion boundary

### Security
- TUI apply requires an internal approval capability carrying the exact current preview and calculated danger; CLI bypass flags are rejected by the TUI and cannot pre-authorize an action
- Permanent plans require typed size confirmation, while Trash purge requires the exact `PURGE <gb>` acknowledgment before the existing Trash and deletion boundaries execute
- Replaced transitive `lru 0.12.5` after RustSec reported two soundness advisories, including potential use-after-free; Ratatui 0.30 resolves the patched `lru 0.18.2`
- `trash-empty` now previews each exact child and applies only that immutable set, so items arriving in Trash after preview are preserved
- Terminal-facing findings, errors, and outcome notes escape control and bidirectional-control characters while internal `PathBuf` deletion identity stays unchanged
- Release builds run with read-only repository and Actions permissions; a separate publisher receives only packaged inputs and alone holds release and OIDC authority
- Release retries safely replace the intermediate handoff artifact and refresh immutable state inside the publisher, so a post-publication verification retry verifies the existing release instead of attempting to recreate it
- The structural deletion rule exempts only the typed sink and test cleanup scopes, with a positive control proving a second sink is rejected
- External command findings require a private closed command authority that must match the exact serialized preview before fixed-argument execution
- Upgraded the demo-video ESLint toolchain past GHSA-xffm-g5w8-qvg7, added weekly npm Dependabot coverage, and replaced permissive inline-script CSP directives with exact SHA-256 hashes

[0.4.0]: https://github.com/mneves75/devtrim/compare/v0.3.2...v0.4.0

## [0.3.2] - 2026-08-24

### Added
- Human apply displays an AS-IS data-loss warning, and CLI help plus public documentation explain risk, backups, and manual macOS permission decisions

### Changed
- Every interactive mutation now confirms: `-y` skips normal y/N prompts and `--yolo` skips interactive prompts, while operation-specific acknowledgments such as `trash-empty --confirm=<gb>` remain mandatory

### Fixed
- Manual layout keeps the table of contents and document content in their intended desktop columns, with keyboard access to scrollable examples
- Production promotion selects beta tags without generating invalid jq regex escapes
- Actionable-size and apply-summary aggregation saturate instead of wrapping, so extreme totals cannot lower danger or misstate results
- iCloud allocated-size inspection now fails on metadata or arithmetic errors instead of silently presenting a partial value
- The shared protected-system boundary explicitly rejects `/bin`, `/sbin`, and `/var` aliases

[0.3.2]: https://github.com/mneves75/devtrim/releases/tag/v0.3.2

## [0.3.1] - 2026-08-23

### Fixed
- Directory sizing now fails closed on traversal, metadata, or overflow errors and never follows a symlink supplied as the scan root
- Configuration files reject unknown fields instead of silently accepting misspelled safety settings
- Docker disk-usage parsing recognizes documented petabyte and exabyte units while rejecting missing, unsupported, negative, non-finite, and out-of-range values

### Security
- Release preparation now actually executes Gitleaks and TruffleHog before tagging, matching the documented release contract
- The privileged local preflight queries GitHub's immutable-release setting directly, while hosted jobs verify the published release is actually immutable
- Actionable scans refuse to build a cleanup plan when their logical-byte measurement cannot be completed truthfully

[0.3.1]: https://github.com/mneves75/devtrim/releases/tag/v0.3.1

## [0.3.0] - 2026-08-23

### Added
- A private `VerifiedTarget` capability at the shared filesystem deletion sink; unvalidated paths cannot reach physical removal
- Deterministic property tests for protected roots, managed `~/Library` exceptions, cleaned parent aliases, and non-UTF-8 target identity
- A positive-control ast-grep rule, pre-commit hook, CI step, and release gate that reject direct filesystem deletion outside the shared sink

### Changed
- Findings retain exact internal `PathBuf` identity while serialized paths remain presentation-only
- Apply derives Trash versus permanent deletion from each previewed typed action and reports successful work before a later failure
- npm and Homebrew owner-reported cache paths are constrained to exact program namespaces and revalidated immediately before apply
- Release validation now fails when the Rust 1.85 MSRV gate cannot execute instead of silently skipping it
- Release automation now builds immutable `-betaN` prereleases on hosted CI with signed provenance, then promotes the exact verified beta artifact to production without rebuilding

### Security
- Fixed an owner-cache protected-path bypass that accepted arbitrary hidden directories and parent-component escapes under the user home
- Added forged-action tests proving Docker volumes and simulator erase-all cannot cross command allowlists
- Release requires `cargo audit`, Gitleaks, TruffleHog, full tests, strict Clippy, MSRV tests, an arm64 build, and independent autoreview on the exact commit before publication
- The remaining pathname TOCTOU limitation is explicit: validation does not hold a directory descriptor across deletion and assumes no hostile concurrent local mutation

[0.3.0]: https://github.com/mneves75/devtrim/releases/tag/v0.3.0

## [0.2.1] - 2026-08-23

### Added
- macOS CI for formatting, strict Clippy, tests, Rust 1.85 MSRV coverage, dependency audit, and explicit arm64 release builds
- Regression coverage for physical-path validation, symlinked Trash, fail-closed Git/toolchain checks, immutable `node_modules` plans, JSON output, and owner-command failures
- `SECURITY.md` threat model, safety design, reporting guidance, and known limitations
- Exact Rust 1.98.0 release-toolchain pin and weekly Cargo/GitHub Actions Dependabot checks

### Changed
- `--json` now emits one response envelope per invocation, including empty, partial, and failed results
- Unprovable state degrades to a skipped target with a warning instead of failing an entire scan: repos whose Git activity cannot be read, and hosts where `simctl` is unavailable
- `node-modules` applies exact previewed paths, prunes dependency/`.git` traversal, and requires conclusive Git activity
- `leftovers` is report-only because worktree or mission staleness cannot be proven safely
- Simulator cleanup reads `simctl` JSON and only deletes unavailable devices; `--yolo` bypasses confirmation but never adds erase-all
- Swift toolchains are eligible only when `swift-latest` and every other symlink reference resolve safely
- Release packaging now requires successful exact-commit CI/MSRV evidence, runs local gates, builds/verifies arm64 explicitly, starts from clean artifacts, and includes the full Apache-2.0 license

### Fixed
- Protected paths could be permanently deleted through a symlinked ancestor
- `trash-empty` mutated without `--apply`, accepted the wrong documented flag spelling, and bypassed the shared deletion owner
- Config `~/` roots were not expanded or physically resolved, while malformed config silently fell back to another root
- Failed Docker/cache/simulator actions could return success or inflate reclaimed-byte summaries
- Human apply prompts appeared before the reviewed findings, and JSON TTY prompts polluted stdout
- `--shred` previews and notes incorrectly described permanent deletion as recoverable Trash
- Aggregate actionable size did not consistently drive danger escalation
- `active_days = 0` in config silently disabled the active-repo guard; it now clamps to 1
- The Docker finding described `image prune -a` as "unused images" without stating that untagged local builds are removed too
- `scripts/release.sh` compared against a possibly stale remote ref and ignored a failed remote-tag query

### Security
- Deletion now validates both literal policy and the canonical existing parent immediately before mutation; resolution is deny-only
- Unknown ownership/activity and failed external commands fail closed
- Cache roots reported by `npm` and `brew` are user-controlled configuration and are now refused unless they resolve inside a home cache location
- Git activity checks neutralize repository-controlled configuration (`core.fsmonitor`, `core.hooksPath`) when inspecting untrusted clones
- `cargo audit`, Gitleaks, and TruffleHog found no dependency vulnerabilities or committed secrets before release

[0.2.1]: https://github.com/mneves75/devtrim/releases/tag/v0.2.1

## [0.2.0] - 2026-08-22

### Added
- Landing page + GitHub Pages site (mneves75.github.io/devtrim) with lazy-loaded demo video and visual transcript
- 12s product demo video rendered with Remotion (`media/demo.mp4`)
- `scripts/release.sh` — reproducible release automation: clean-tree and existing-tag guards, locked release build, zip + SHA256SUMS, tag, GitHub release from changelog
- PRODUCT.md / DESIGN.md design-system docs; AGENTS.md + CLAUDE.md agent guidance

### Fixed
- Release-notes extraction used an awk character class, truncating published release bodies (v0.1.0 repaired retroactively)
- Landing stylesheet blocked by its own CSP (`style-src` now allows self)
- Reveal-on-scroll left content invisible without JavaScript (`noscript` fallback)

### Security
- CSP (`default-src 'none'`, `style-src 'self' 'unsafe-inline'`) + `referrer: no-referrer` on all shipped HTML

[0.2.0]: https://github.com/mneves75/devtrim/releases/tag/v0.2.0

## [0.1.0] - 2026-08-21

First public release.

### Added
- `scan` — read-only report across all reclaimable categories, `--json` output
- `clean caches` — HuggingFace / npm / Homebrew / uv / node caches (Trash-first)
- `clean node-modules` — stale-repo sweep with active-repo guard (commit recency)
- `clean simulators` — delete unavailable devices; erase-all behind `--yolo`
- `clean xcode` — DeviceSupport + DerivedData (Archives exempt by design)
- `clean docker` — unused images + build cache; volumes never touched
- `clean toolchains` — old swift.org toolchains, `swift-latest` preserved
- `clean leftovers` — agent scratch dirs and `.supergoal` artifacts
- `icloud` — upload status for large queued iCloud Drive files
- `trash-empty --confirm=<gb>` — typed-size acknowledgment gate
- Safety core: danger scoring 1–10 with size escalation, protected-path denylist,
  Trash-first deletion, non-TTY refusal, preview-by-default (`--apply` to mutate)
- 6 unit tests covering scanner helper logic
- MANUAL.html: single-file interactive manual (dark/light, CSP hardened)
- Landing page (GitHub Pages) + release automation script

### Security
- CSP (`default-src 'none'`) and `referrer: no-referrer` on shipped HTML
- No network access at runtime except package-manager subprocesses
[0.1.0]: https://github.com/mneves75/devtrim/releases/tag/v0.1.0
