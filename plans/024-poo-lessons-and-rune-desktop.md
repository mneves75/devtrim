# 024 — Lessons from `morajabi/poo` and Native macOS Desktop (`anomalyco/rune`)

Base: `5b5ea3c` (v0.20.1), branch: `feat/poo-lessons-and-rune-desktop`, target: v0.21.0.
Primary sources audited directly on 2026-12-06:
- `morajabi/poo` (`main`, pushed `2026-12-06T16:15:16Z`, MIT)
- `anomalyco/rune` (`dev` @ `7327a8767ca7bddf1e6cf4a09aa38fe8be9aac3a`, pushed `2026-12-06T18:17:19Z`, MIT)
- Live host evidence on Apple Silicon macOS (`rustc 1.100.0` active, `1.88.0` MSRV installed)

## Shipped scope

The [0.21.0 release](../CHANGELOG.md#0210---2026-12-06) narrowed the proposal below.
`growth --since <days>` writes only with `--record`. Live MCP apply also requires
`mcp --allow-apply` and a Trash-only plan. Superseded Claude Code versions are
report-only. Snapshot names suggest a source without proving ownership.
Custom `-derivedDataPath` locations gained no cleanup authority.

## Approved Product & Architecture Decisions (Owner Confirmed 2026-12-06)

1. **Desktop ↔ Core Boundary (Hybrid):**
   - `desktop/` lives in an excluded Cargo workspace (`exclude = ["fuzz", "desktop"]` in root `Cargo.toml`) pinned to `anomalyco/rune` `rev = "7327a8767ca7bddf1e6cf4a09aa38fe8be9aac3a"` with all 9 required `[patch.crates-io]` overrides.
   - Root `devtrim` stays MSRV `1.88`, minimal dependencies, `unsafe_code = "forbid"` (outside `crates/apfs-size`), and unaffected by Rune's GPU/windowing dependency graph.
   - **Reads** (overview scan, category findings, `explain`, `analyze` directory tree, `growth`, `history`, `status`, `disk`, `snapshots`, `suggest`) call a narrow read-only `devtrim::engine` Rust API directly in-process for instant zero-IPC responsiveness while keeping `VerifiedTarget`, `CommandAuthority`, and the deletion sink strictly crate-private.
   - **Writes / Mutations** execute strictly through the verified `devtrim` subprocess binary (with an explicit exact-plan manifest / confirmation contract and WAL journal) so the GUI/ObjC/Metal memory space can NEVER bypass `devtrim`'s deletion sink, category reassertions, or danger ladder.
2. **Core `morajabi/poo` Scope (Safety-Preserving):**
   - Typed `RebuildCost` (`none | redownload | rebuild | irreplaceable`) + `rebuild_hint` metadata on `Finding` (additive JSON fields; never deletion authority).
   - Goal-based least-regret planner: `devtrim free <SIZE>` (`--apply`, `-y`, `--yolo`, `--shred`, `--json`) ranking already-authorized previewed findings by `(rebuild_cost, danger, -size_bytes)` until `<SIZE>` is covered; applies each finding through its owning category `Op::apply`.
   - Historical disk-growth & days-until-full forecasting: `devtrim growth [--since <DURATION>]` (read-only), reading/appending bounded ring-buffered snapshots in `~/.local/state/devtrim/snapshots.jsonl` (honoring `XDG_STATE_HOME`, refusing symlinks/foreign owners).
   - Native stdio MCP server: `devtrim mcp` (pure `serde_json` JSON-RPC 2.0, zero new crate deps) + `devtrim skill` / bundled `SKILL.md`. Read-only by default (`overview`, `scan`, `list_findings`, `explain_path`, `plan`, `free_plan`, `growth`, `history`, `disk`, `snapshots`, `suggest`). `apply` requires `dry_run: false`, exact SHA-256 preview plan digest matching a fresh re-scan of exact targets/identities, `approved_by_user: true`, and `danger <= 8` (permanent `--shred` and `danger >= 9` are unconditionally refused unattended in MCP).
   - Vendor-evidenced new coverage & read-only visibility:
     - **Claude Code native versions** (`~/.local/share/claude/versions/<semver>`): verified on this Mac (`~/.local/bin/claude -> ~/.local/share/claude/versions/2.1.337` with 4 binaries totaling 1.63 GiB). Keeps active symlink target, any version `>= active`, AND the newest `< active` rollback version; verifies canonical semver filename, regular executable file (no symlinks), and `lsof -d txt` liveness at both scan and apply.
     - **Corroborated custom `-derivedDataPath`** inside stale Git repos: real directory containing `Build` and `Logs` plus at least one of `Index.noindex`, `ModuleCache.noindex`, `SDKStatCaches.noindex`, or `info.plist`, with zero `.git`, `*.xcodeproj`, `*.xcworkspace`, or `Package.swift`; never removes `SourcePackages` (if `SourcePackages` exists inside, offers non-`SourcePackages` children only or skips `SourcePackages`, matching `xcode.rs`).
     - **Additional verified coding-agent worktree default roots**: `.local/share/opencode/worktree`, `.windsurf/worktrees`, `.cursor/worktrees` (discovery roots only — never deletion authority; only included when present as real directories).
     - **Read-only local APFS / Time Machine snapshots (`devtrim snapshots`)**: parses `tmutil listlocalsnapshots /`, attributes third-party owners (Carbon Copy Cloner, Backblaze, Arq, SuperDuper!, ChronoSync), `Action::Info` only, rejects all mutation flags.
     - **Read-only unexplained space (`devtrim suggest`)**: finds large directories under scan roots not accounted for by any `devtrim` finding, `Action::Info` only, rejects all mutation flags.
3. **Explicit Rejections from `morajabi/poo` (Non-Negotiable):**
   - Rejected: `~/.claude/projects` cleanup (`claude.transcripts`), generic `dist`/`build`/`out`/`vendor` deletion, `--dangerously-include-protected`, arbitrary user TOML deletion mods / `exec` providers, `unsafe libc::signal`, background detached `poo gc` graveyard reaper, and automatic worktree deletion/stashing.
4. **Desktop Form Factor (`desktop/`, `anomalyco/rune` + `rune-kit` + `rune-mac`):**
   - Dual-mode macOS app: Menu Bar status item (`rune::Tray`, live free space + quick actions) + full Native Metal Window (`SplitView` + `Sidebar` + `Toolbar` + Overview, Categories/Findings with Inspector & `explain`, Read-Only Disk Explorer `Tree`, Growth & Machine Vitals `LineChart`/`BarChart`, Confirm & Apply Modal matching TUI danger ladder + typed size gate + data-loss notice + Trash vs Shred indicator, WAL History, Settings).
   - Runnable macOS `.app` bundle script (`desktop/scripts/bundle-app.sh`).
5. **Follow-Up Hillclimb, Formal Verification, Audit & Release Pass:**
   - Explicit state machines + TLA+ model for MCP/Desktop Preview-Plan-Hash-to-Apply (`formal/PlanApplyBinding.tla`) checked with TLC/everystate.
   - Property tests (`proptest`) for new invariants + `cccc` cognitive-complexity discipline + `mneves-prune-tests`.
   - Performance hillclimb (`scripts/perf/counters.py`) + layout-shift audit on `index.html` & `MANUAL.html` with modern web standards & hashed CSP.
   - `interrogate` adversarial review + `security-audit` + independent cross-model review (`gpt-6.2-sol` / `claude-opus-5-5`) + `mneves-verify`.
   - Release closeout (`v0.21.0`): bump version + `fuzz/Cargo.lock`, update `CHANGELOG.md`, `README.md`, `MANUAL.html`, `AGENTS.md`/`CLAUDE.md`, `llms.txt`, `MEMORY.md`, run `mneves-ship-deploy`, clean build caches/scratch, and publish gated HTML Feynman report via `htmlgate` + OpenBot notification.

## Falsifiable Acceptance Criteria

- [ ] Phase 0: `desktop/` compiles cleanly with `rustc 1.100.0`, passes headless `Runtime` test, and emits `--snap` PNG + `--tree` AccessKit dump.
- [ ] Core: `devtrim free <SIZE>`, `devtrim growth`, `devtrim snapshots`, `devtrim suggest`, `devtrim mcp`, Claude native versions, custom `-derivedDataPath`, and `RebuildCost` all pass unit, `proptest`, real-binary evals, and new `planted-violations.py` mutants.
- [ ] Core safety: MSRV `1.88.0` and `1.100.0` `cargo test --locked --all-targets --all-features` green; `ast-grep` green; `verify.sh offline` green; zero new `unsafe` in root `devtrim`.
- [ ] Desktop E2E: headless `Runtime` tests + 2× light/dark `--snap` PNGs + `--tree` AccessKit checks + scripted preview/selection-invalidation/danger-gate/cancel tests pass against isolated temp `HOME`.
- [ ] Formal: new TLA+ model (`PlanApplyBinding.tla`) + mutant configs pass `scripts/formal/check.py`.
- [ ] Adversarial & Audit: `interrogate`, `security-audit`, `mneves-prune-tests`, `mneves-verify`, and independent review PASS with zero unresolved P0/P1/High/Critical findings.
- [ ] Delivery: `v0.21.0` shipped through beta → exact-byte prod promotion → Homebrew → live verification → cleanup → gated Feynman report.
