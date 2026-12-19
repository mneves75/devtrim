# CODING_STANDARDS.md — devtrim

Rules a reviewer checks in a diff. Read at review time, not implementation time.

Cite a finding as `CODING_STANDARDS.md S<n>`. Precedence when sources disagree:
this file, then `SECURITY.md`, then `AGENTS.md` and its referenced conventions,
then generic code smells.

**Hard** rules block. **Judgement** rules are raised as a suggestion and never
block on their own.

## Already enforced — do not report

These are automated by `.githooks/pre-commit` and/or required CI. A diff that
violates one cannot merge, so reporting it wastes the review.

| Gate | Covers |
| --- | --- |
| `cargo fmt --all -- --check` | all formatting |
| `cargo clippy --all-targets --all-features -- -D warnings` | every default clippy lint, plus `unsafe_code = "forbid"`, `unwrap_used`, `expect_used`, `panic`, `unreachable`, `todo`, `unimplemented`, `dbg_macro`, and `allow_attributes_without_reason` |
| `ast-grep scan --config sgconfig.yml` | `no-direct-filesystem-delete` and `no-unowned-filesystem-delete-in-owner-module` (which pin the sink signature `fn remove_path(target: VerifiedTarget, permanent: bool, expected: FileIdentity)` and sanction `crate::ops::remove_test_path` and the file's `#[cfg(test)] mod tests` as the test escape hatches); `no-shell-invocation`; `no-unbounded-subprocess` (an `output`, `status` or `spawn` outside `src/process.rs`, tests, and the unbounded report-only `src/status.rs` and `src/uninstall.rs`); `no-abbreviated-bindings` |
| `cargo test --all-targets --all-features` | unit and CLI integration coverage |
| `rustup run 1.88.0 cargo test` | MSRV |
| `python3 scripts/tests/tui.py target/debug/devtrim` | real PTY menu/help/cancel/quit with isolated HOME/PATH, explicit dimensions, visible-content assertions, and restored terminal state; release-policy tests reject a non-rendering executable |
| `cargo audit` (root and `fuzz/`) | advisories |
| `scripts/tests/shellcheck-tracked.sh` | every tracked `*.sh` plus both Git hooks; the helper uses a temporary NUL-delimited Git-index manifest, preserves whitespace, protects leading dashes, and fails before linting if ShellCheck is unavailable or worktree discovery/enumeration fails |
| `bash -n` separately for each Bash script, `sh -n` separately for the hook and POSIX helpers, then `scripts/tests/release-policy.sh` | shell syntax (additional filename arguments to `-n` are not parsed), positive controls for difficult filenames, missing ShellCheck, and worktree failure, and that the hook, `ci.yml`, and `release.yml` still carry each pinned safety clause |
| `npm run lint` in `video/` (ESLint followed by the explicit native TypeScript 7.0.2 CLI) | Remotion lint rules and TypeScript types; classic TypeScript 5.9.3 remains for tooling APIs |
| `npm run format:check` in `video/` (prettier) | all `video/src` formatting |
| `npm ci --strict-allow-scripts` + `scripts/video-audit.py` | video advisories at any severity unless waived in date in `video/audit-waivers.json`, and lifecycle scripts restricted to the `allowScripts` allowlist |
| `npm run build` in `video/` (`remotion bundle`) | the video bundle still builds |
| `gitleaks git --redact --no-banner .` and `trufflehog git "file://$(pwd)" --results=verified,unknown --fail --fail-on-scan-errors --no-update --no-color` | full-history secret scans in ordinary PR/main CI and release gates; the Gitleaks installer first proves detection with a non-allowlisted synthetic PAT assembled at runtime |

Some gates run only in `release.yml`, so a pull request can merge without them
and review still owns what they cover: the five bounded fuzz targets
(report missing fuzz coverage for a changed parser or safety boundary),
the agent-doc source check (S11),
and `actionlint`.

`no-abbreviated-bindings` and `no-shell-invocation` each have a stated blind
spot, and the blind spot is where review still has work to do.
`no-abbreviated-bindings` checks binding positions —
`let` patterns, closure parameters, function parameter patterns, tuple, struct,
and tuple-struct patterns — against a fixed denylist, so an abbreviation
outside that list is S6's job. `no-shell-invocation` matches the program name
only where it appears as a literal at the call site; a shell reached through a
variable is invisible to it, which is S12's job.

## Inherited invariants — cite, do not restate

The architecture invariants are documented once, elsewhere. Check the diff
against them and cite the source; do not copy them here.

| If the diff touches | Cite |
| --- | --- |
| the deletion path, `VerifiedTarget`, `src/safety.rs` | `SECURITY.md` § Defense layers 4, 5, 5b |
| a new or changed `Action`, `CommandAuthority`, or confirmation flag | `AGENTS.md` § Conventions — flags gate, never widen |
| probes, parsers, size measurement | `SECURITY.md` § Defense layers 10, 12 |
| `src/tui.rs` | `AGENTS.md` § Conventions and `DESIGN.md` § Terminal interface and § Terminal behavior |
| journal records | `SECURITY.md` § Defense layers 13 |
| `src/ops/artifacts.rs` name matching | `AGENTS.md` § Conventions and `docs/agents/cleanup.md` § Project cleanup |

## Standards

### S1 — Tautological and vacuous tests

**Hard.** An assertion the setup already guarantees, or a negative assertion
with nothing proving the mechanism fired. A test that cannot fail is worse than
no test: it reports coverage it does not have.

Fix: assert the observable outcome, and pair every negative assertion with a
positive control. Precedent, by searchable phrase: a surviving sentinel in
`src/ops/mod.rs` (`"keep"`), proof the stub actually ran in `tests/cli.rs`
(`the fake npm owner command was not exercised`), and a real existing parent so
the fuzz oracle is not vacuously false in `fuzz/fuzz_targets/validate_path.rs`
(`A real existing-parent control`).

**Planted-violation proof.** For a new or changed safety-refusal assertion,
show three things: that the fixture reaches the intended boundary, that an
eligible control still succeeds, and that deliberately permitting the forbidden
case fails *that* assertion. A count, survival alone, or text the target path
already contains is not proof — an unrelated refusal satisfies all three. Where
the branch can be mutated repeatably, add it to
`scripts/tests/planted-violations.py`, which tags the assertion and rejects a
mutant that fails elsewhere, does not compile, or selects no test. That script
covers only the cases it names; every other assertion is review's to judge.

Precedent, by searchable phrase: `PV agents/history-symlink` in
`src/ops/agents.rs` — deleting the symlink branch alone is not enough there,
because the file-type check below also rejects a link, so the mutation makes a
symlink positively eligible instead.

### S2 — Change-detector tests

**Hard.** A test that mirrors *how* the code works instead of *what* it does:
asserting on `Finding` internals, re-deriving the danger arithmetic in the test,
pinning an exact `note` string, or checking that a helper was called. It breaks
on a refactor that preserved behaviour, and stays green when the behaviour
actually breaks.

Fix: assert the observable contract — exit code, the single JSON document, what
survives on disk — and use a real fake process (`sandbox.script(…)`) rather than
a mirror of the call graph.

Deliberate exception: `rules/no-unowned-filesystem-delete-in-owner-module.yml`
pins `remove_path`'s exact signature on purpose, because there the shape *is*
the contract. Say so in the test when you mean it.

### S3 — Comments carry only what the code cannot

**Hard.** A comment restating the statement below it.

Fix: delete it, or replace it with the constraint, threat, or platform reality
that forced the code. Precedent: the residual Trash rename window
(`src/ops/mod.rs`, `a residual rename window`), case-insensitive filesystems
forcing denylist ordering (`src/ops/artifacts.rs`, `case-insensitive and
case-preserving`), Darwin's transient `ENOENT` under a create race
(`src/journal.rs`, `transiently report ENOENT`).

### S4 — Every module opens with a `//!` contract line

**Hard.** A new file under `src/` without one. Existing modules have one,
and several state a prohibition — `src/ops/xcode.rs`: "Archives are deliberately
exempt release artifacts."

Fix: one or two lines naming what the module owns and what it must never do.

### S5 — A deliberate panic carries its proof

**Hard.** Clippy now requires an `#[allow(…, reason = …)]` to panic at all, so
the remaining risk is a reason that restates the macro instead of proving the
branch unreachable.

Fix: the reason must say *why* control cannot arrive here, as the
`context-free commands return earlier in run()` arm in `src/app.rs` does.

### S6 — Names are spelled out

**Judgement.** An abbreviation outside the gated denylist — which is
`e err md dst tmp val idx res ret cnt num arr obj str` — so `op`, `f`, `n`,
`s`, `cfg`, `buf`, `ctx` in a new position are review's to catch.

Fix: `operation`, `file`, `count`, `source`, `configuration`, `buffer`. Only
serialized JSON keys keep short forms (`Summary.op`), and `ctx` is established
for the existing `Ctx` parameter.

### S7 — Errors are anyhow, refusal reason first

**Hard.** A new error path that invents an error type, drops context, or
reports a failure without saying what was refused.

Fix: `bail!("refusing …: {}", path.display())` for a policy refusal,
`.with_context(|| format!("cannot …: {}", path.display()))` for I/O, and
surface with `{error:#}` so the chain survives into JSON.

### S8 — Failure is refusal, not omission

**Hard.** A probe, parse, metadata read, or arithmetic overflow that yields a
smaller plan and exit 0. A silently shorter plan is indistinguishable from a
clean machine.

Fix: block the affected findings and report the error. Only
`ErrorKind::NotFound` may become an empty success (`src/safety.rs`). Block
only what the failure touched: a repository whose checks fail, or a folder a
project walk cannot read, is one error finding while the rest of the category
is judged (`project::unjudged_finding`, `project::unread_folders_finding`).
A state the scanners positively identify and treat as not stale is a gate,
not an omission, and is named in a skip note: a worktree whose repository is
gone (`project::orphaned_worktree`) and a repository on an unborn branch
(`project::unborn_branch`, which accepts only a new repository: no commit
object, a symbolic HEAD, sound reference storage, and every reference
resolving). Measured
bytes use `checked_add` and error on overflow (`dir_size` in `src/safety.rs`);
saturating arithmetic is for display aggregation only (`actionable_bytes` in
`src/report.rs`).

### S9 — The crate surface stays closed

**Hard.** A new `pub` item escaping the crate. `src/lib.rs` exposes only
`pub mod app` and the `#[cfg(fuzzing)] fuzz_api`.

Fix: `pub(crate)`. A fuzz target gets a thin bool-returning re-export in
`fuzz_api`, not a widened module.

### S10 — Tests run the real binary in a disposable home

**Hard.** An integration test touching the developer's real `HOME`, real
`PATH`, or the network.

Fix: use the `Sandbox` harness (`tests/support/mod.rs`): a unique temp directory,
`env!("CARGO_BIN_EXE_devtrim")`, `HOME` and `PATH` pinned to the sandbox,
`XDG_STATE_HOME` removed, and every external binary stubbed with
`sandbox.script(…)` — or, where only the real tool can prove the claim (Git
activity, tracked files, hostile configuration), a stub that execs it by
absolute path with the sandbox `HOME`, as the project evals in
`tests/evals.rs` do. A new `proptest!` block pins `rng_seed` and sets
`failure_persistence: None`, as the block in `src/safety.rs` does.

### S11 — A change lands with its docs and its justification

**Hard.** A new or changed flag, subcommand, JSON field, or exit-code path
without `README.md`, `MANUAL.html`, and `CHANGELOG.md` in the same commit. Or a
new `Cargo.toml` dependency with no note on why the standard library or an
existing dependency cannot do it — the bar is `next_quarantine_name` in
`src/ops/mod.rs`, which uses `RandomState`'s SipHash keys "without adding a
dependency."

Fix: update all three documents; justify the dependency in the diff and record
it in `SECURITY.md` § Supply chain. Keep shared instructions canonical in
`AGENTS.md` and validate `CLAUDE.md` with
`printf '%s\n' '@AGENTS.md' | cmp -s - CLAUDE.md`. The old automated equality
and hook-install pointer assertions still gate delivery until they are migrated.

### S12 — Process execution names a fixed program

**Hard.** `Command::new` reached through a variable whose value is not a
`&'static str` from a closed enum. `no-shell-invocation` only sees a literal at
the call site, so `let program = "sh"; Command::new(program)` passes the lint.

Fix: name the program as a literal at the call site, or take it from
`CommandAuthority::parts()`. The approved dynamic call sites in production are
exactly four:

- `run_command_authority` in `src/ops/mod.rs` — every typed Docker, simulator,
  and maintenance command, taking program and arguments only from
  `CommandAuthority::parts()`. Docker's absolute local Unix-socket endpoint and
  the simulator UDID must be validated and carried by that closed authority.
- `capture` in `src/status.rs` — `SystemTool::parts()`, the same closed-enum
  shape.
- `command_path` in `src/ops/caches.rs` — `"npm"` or `"brew"` from
  `owner_cache_path` and `"go"` from `go_module_cache`, its two callers,
  trusted only inside that owner's cache namespace.
- `hardened_git` in `src/ops/project.rs` — `"git"`, from `repo_last_activity`
  through `hardened_git_log`, and as a literal from `TrackedIndex::list`,
  `unborn_branch`, `worktree_listing`, `commits_on_no_branch`, `worktree_dirty_count`, `git_common_dir`, `ignores_path` and `records_submodule`, its
  only production callers.

The only other variable programs in the tree are inside `#[cfg(test)] mod
tests`: `std::env::current_exe()` re-invoking the test binary in
`src/journal.rs`, and a uniquely named symlink to `/usr/bin/time` that makes a
known ancestor of `pgrep` in `src/safety.rs`. Neither takes a shell or a script.
The bounded-subprocess tests add uniquely named symlinks to `/bin/sleep` in
`src/safety.rs`, which stand in for the coding agents' process names, and run
literal system programs (`/bin/sleep`, `/usr/bin/seq`, `/bin/cat`,
`/usr/bin/false`, `/bin/kill`). A shell appears only where it is the thing
under test: four kinds of script in `src/process.rs` (one records its pid and waits, with
or without a background `sleep`; one records its pid and exits; one writes to
stderr and exits 3; one leaves a background `sleep` holding the pipes) and a `git` stand-in in `src/ops/project.rs` that ignores Git's
arguments and sleeps.
A fifth production site is a finding.

## Adding a rule

Add one rule per review miss you actually observed — not per rule you can
imagine. If a gate can check it, write the gate instead: a clippy lint in
`Cargo.toml` or an ast-grep rule in `rules/` with a positive control in
`rule-tests/`. Delete a rule from this file the moment a gate absorbs it.
