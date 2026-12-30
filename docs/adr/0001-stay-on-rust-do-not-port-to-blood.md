# ADR-0001: Stay on Rust; Do Not Port `devtrim` to Blood

- **Status:** Accepted for the Rust line. [ADR-0002](0002-blood-workspace.md) supersedes the decision on developing a successor.
- **Date:** 2026-12-28
- **Decision record:** Council session `20261228-devtrim-blood-46fdd5df` (round 1 of 1; `claude`, `codex`, `pi`; `agy` skipped to avoid same-model self-consultation with the lead session).

## Context

We evaluated porting all of `devtrim` (`v0.27.0`, 79,476 LOC Rust across `src/`, `crates/`, `desktop/`, `tests/it/`, and `fuzz/`) to Blood (`https://blood-lang.org/`, `anomalyco/blood` `v0.0.25`, early pre-alpha).

## Decision

Keep `devtrim` in Rust. Do **not** port the CLI or the excluded `desktop/` companion to Blood today.

Instead, capture Blood's highest-leverage testing idea directly inside Rust `devtrim`: add a test-only `ENOSPC`/sync fault-injection seam in `src/journal.rs` and live conformance checks binding `JournalWAL` and `PlanApplyBinding` behavior to the shipping Rust code.

## Evidence

1. **Assurance-clock reset:** `devtrim`'s safety evidence is bound directly to Rust source and functions (`SECURITY.md`, 49 incident-ledger rows, 16 bounded TLA+ models, 38 fixed-seed `proptest` suites, 346+ planted-violation mutations in `scripts/tests/planted-violations.py`, and 5 `cargo-fuzz` libFuzzer targets). Porting invalidates that evidence base onto a compiler whose own `.github/SECURITY.md` (`dev`) notes that its ownership checker still accepts some unsafe programs.
2. **Widened `unsafe`/FFI surface:** Root `Cargo.toml` and `desktop/Cargo.toml` forbid `unsafe_code`. All `unsafe` today sits in **20 `unsafe {` blocks** (`13` in `crates/apfs-size/src/lib.rs`, `7` in `crates/processes/src/lib.rs`). Because Blood's `allow_ffi: true` grants full native privileges (not a sandbox), rewriting APFS private/sharing attrs, ACLs, `libproc`/`PROC_PIDREGIONPATHINFO2`, `NSFileManager` Trash, `renameatx_np` `RENAME_EXCL`, crypto, and a menu-bar tray widens the trusted native surface drastically.
3. **macOS deployment-target regression:** `devtrim`'s documented runtime floor is `macOS 13+` (`MANUAL.html`, `index.html`), while `otool -l` on the published `0.27.0` arm64 binary reports a Mach-O deployment target of `minos 11.0` (`sdk 15.5`). Blood's `macos-arm64` target floor is macOS `15.0` (`docs/targets.md`), which would drop documented macOS 13–14 support and raise `minos` from `11.0` to `15.0`.
4. **Unaudited cryptography and pre-1.0 churn:** `std.crypto` is marked early pre-alpha and unaudited ("Do not use it in production"). `v0.0.24` (`41b020de0f82`) shipped 135 migration rules from `v0.0.23`; `v0.0.25` (`427981f4d5a5`) patched ownership/check/ThinLTO regressions. `anomalyco/blood` accepts no outside PRs.
5. **No demonstrated runtime gain:** No comparative Blood benchmark was run, and `docs/performance.md` reports sub-second indicative runs with mixed fixtures/versions. Blood's headline 1.4x–2.4x benchmarks target CPU/SIMD parsing and compression workloads, not `devtrim`'s kernel syscalls and external subprocess mix.
6. **Missing macOS and verification primitives:** `pkg/walk/darwin_bulk.blood` lacks `ATTR_CMNEXT_PRIVATESIZE`, `EF_MAY_SHARE_BLOCKS`, `ATTR_DIR_ENTRYCOUNT`, `SF_FIRMLINK`, ACLs, and `MNT_IGNORE_OWNERSHIP`; `apps/bpm` is not a reusable `pkg/` and lacks `PROC_PIDREGIONPATHINFO2`; no Trash package, Unicode NFC/NFD normalization, `RENAME_EXCL` wrapper, `NSStatusBar` tray in `pkg/ui`, native coverage-guided libFuzzer, or stored capturing closures (Ownership Rule 15).
7. **Contained `desktop/` / `anomalyco/rune` risk:** `SECURITY.md` notes `desktop/` is an excluded workspace not shipped in release artifacts or CI, pinned to one `rune` revision, and delegating mutations through the digest-bound CLI. Porting `desktop/` to Blood `pkg/ui` would add correlated pre-alpha risk plus a C ABI over Rust without `rune::Tray`.

## Rejected Alternatives

- **Full port to Blood now:** Rejected due to items 1–6.
- **Hybrid port (`desktop/` on `pkg/ui` or a Blood `staticlib`):** Rejected due to item 7 and dual-toolchain attestation/gate cost.
- **Generic "parallel `getattrlistbulk(2)`" rewrite:** Already implemented across up to 8 workers via `AtomicUsize` in `src/largest.rs` and `src/analyze.rs`. Recursive work-stealing is deferred unless profiling shows worker imbalance on skewed trees.
- **Throwaway Blood `SimFs` `eio_at` prototype of `src/journal.rs`:** Deferred; the `#[cfg(test)]` fault-injection seam exercises `src/journal.rs`'s shipping write-ahead control flow directly in test builds without duplicating logic (while `#[cfg(not(test))]` compiles direct `write_all`/`sync_data` delegation with zero runtime fault-injection surface).

## Re-evaluation Gates

Revisit Blood for `devtrim` only when **all** of these hold:

1. Ownership-checker soundness gaps are closed, with at least two tracked releases free of miscompile fixes.
2. `1.0` API stability (or an explicit backward-compatibility guarantee).
3. Audited cryptography (`SHA-256`) or a sanctioned, audited FFI binding story.
4. Deployment-target compatibility with `devtrim`'s documented macOS 13+ runtime support and Mach-O `minos 11.0` deployment target (or an explicit owner decision to raise both to macOS 15+).
5. Maintained first-party macOS primitives for APFS private/sharing attrs, ACLs, `MNT_IGNORE_OWNERSHIP`, `PROC_PIDREGIONPATHINFO2`, `RENAME_EXCL`, Trash, Unicode NFC/NFD, and menu-bar Tray (if `desktop/` is included).
6. A measured prototype benchmark showing a material gain on a real `devtrim` workload.

## Notes on Provenance

Blood primary sources were fetched on 2026-12-28 (`blood-lang.org`, `blood-lang.org/changelog.html`, and `raw.githubusercontent.com/anomalyco/blood/dev/...`); `dev`-branch raw fetches did not record a pinned commit SHA, and council members had no web access. All `devtrim` facts were verified directly against the repository and binary.
