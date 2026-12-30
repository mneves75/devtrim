# Implementation Plans

These plans record proposals and measurements at their stated revisions.
Use [the changelog](../CHANGELOG.md) for shipped scope and the
[verification guide](../docs/agents/verification.md) for current checks.

Generated on 2026-08-23 from devtrim commit `8dbbd6c`, after comparison with
`tw93/mole` commit `9f2a9a3` and independent reviews by Claude Opus 5 and
GPT-5.6 Sol. Plans 001–007 intentionally hardened devtrim's narrow cleanup
product without importing Mole's broader uninstall, optimize, sudo, or
app-protection scope. Plan 008 is the pre-release audit of the later original
Ratatui interface and its shared safety/release boundaries.

## Execution order & status

| Plan | Title | Priority | Effort | Depends on | Status |
|------|-------|----------|--------|------------|--------|
| 001 | Make every destructive path physically safe and explicitly applied | P0 | M | — | DONE |
| 002 | Make cleanup plans immutable, conservative, and truthful | P0 | M | 001 | DONE |
| 003 | Stabilize JSON, config, errors, and exit status | P1 | M | 002 | DONE |
| 004 | Add release-blocking tests, CI, and artifact safeguards | P1 | M | 001–003 | DONE (MSRV runs in CI; `scripts/release.sh` requires a green exact-commit run) |
| 005 | Release devtrim 0.2.1 with synchronized documentation | P1 | S | 004 | DONE |
| 006 | Make invalid deletion targets unrepresentable | P0 | M | 001–005 | DONE |
| 007 | Build attested betas and promote exact artifacts | P0 | M | 006 | DONE (immutable attested beta and exact-byte production promotion verified) |
| 008 | Harden the 0.4.0 release boundary | P0 | M | 006–007 | DONE |
| 009 | Close the 0.5.0 production-readiness gaps | P0 | M | 008 | DONE |
| 010 | Anchor deletion identity and close 0.6.0 | P0 | L | 009 | DONE |
| 011 | Harden shared boundaries and ship 0.6.1 | P0 | L | 010 | DONE |
| 012 | Add feature evals, audit security and validate page measurement | P1 | L | 011 | DONE (shipped in 0.10.9; owner waived the failed 50 ms release condition) |
| 013 | Fix five adversarial-review findings and release 0.10.9 | P1 | M | 012 | DONE (immutable beta/stable, exact artifact promotion, Homebrew and Mac installation verified) |
| 014 | Report worktrees and agent scratch; delete neither | P2 | M | 013 | DONE in 0.11.0 (`devtrim worktrees`, `.scratch` rows in `clean leftovers`; repositories found anywhere under the roots, not only one level down) |
| [015](015-html-dashboard.md) | Complete the offline HTML dashboard and verified release candidate | P1 | M | 014 | DONE in 0.12.0 |
| [016](016-ux-and-audit-0.13.md) | Redesign the site and terminal UI; fix the whole-project audit | P1 | L | 015 | DONE in 0.13.0 |
| [017](017-comment-prune-and-audit.md) | Prune comments, plan workaround refactors, fix the audit | P1 | M | 016 | DONE in 0.13.1 |
| [018](018-measured-space-and-explain.md) | Measure what an apply frees, size APFS clones, explain a path | P1 | L | 017 | DONE in 0.14.0 |
| [019](019-overview-and-explorer.md) | Overview on open, scan and apply progress, stop between targets, culprit and verdicts in analyze | P2 | L | 018 | SHIPPED 0.15.0 |
| [020](020-agent-era-perf-ux.md) | APFS `getattrlistbulk` walks, local Docker buildx pruning, enriched worktrees/leftovers, Mole-inspired TUI & 2026+ site | P1 | L | 019 | SHIPPED 0.16.0 |
| [021](021-tui-clarity.md) | TUI overview, decision-first rows and confirmations | — | — | — | SHIPPED 0.17.0 |
| [022](022-mole-lessons.md) | Mole lessons and incident checks | — | — | — | SHIPPED 0.17.2 |
| [023](023-0.19-hillclimb.md) | Performance measurements, state models and regression properties | — | — | — | SHIPPED 0.19.0 |
| [024](024-poo-lessons-and-rune-desktop.md) | Disk planning, MCP and the native macOS companion | — | — | — | SHIPPED 0.21.0 |
| [025](025-agentrinse-lessons.md) | Lessons from agentrinse: an empty Git answer is not proof; temporary packs and detached commits in the reports | P1 | M | 024 | SHIPPED 0.24.0 |
| [026](026-0.25-hillclimb.md) | Update dependencies, cut processes, bytes and gate time, fix an audit's findings | P1 | L | 025 | SHIPPED 0.25.0 |
| [027](027-0.25.2-audit.md) | Audit what 0.25.1 shipped without one, and fix what it finds | P1 | S | 026 | SHIPPED 0.25.3 |
| [028](028-0.26-overhaul.md) | Read processes from the kernel, one build for every planted fault, fix a second audit's findings | P1 | L | 026 | SHIPPED 0.26.0 |
| [029](029-0.27-overhaul.md) | Process liveness, ACL checks, worktree reporting and formal verification | — | — | — | SHIPPED [0.27.0](https://github.com/mneves75/devtrim/releases/tag/v0.27.0) |
| [030](030-review-and-responsiveness.md) | Find a useful first review, keep large previews responsive and report worker loss | P0 | L | 029 | In progress |

Status values: TODO | IN PROGRESS | DONE | STAGING | SHIPPED | BLOCKED | REJECTED

## Dependency notes

- 001 owns the shared deletion boundary and must land before op-specific fixes.
- 002 changes finding/apply behavior; 003 must serialize the final contracts.
- 004 locks all safety contracts in tests and release gates.
- 005 only starts after every local gate and independent review is clean.
- 006 replaces the deletion-owner convention with a private verified-target capability and structural enforcement.

## Review record

Independent fresh-context reviews (Claude Opus 5 and GPT-5.6 Sol) plus P3
`autoreview` closeout passes ran against this work. Accepted findings were
fixed; the rejected ones are listed below with their reason.

## Findings considered and rejected

- Mole feature parity: rejected; `PRODUCT.md` defines a narrower developer-disk
  hygiene tool, not an all-in-one Mac maintenance suite.
- Porting Mole code/tests: rejected; Mole is GPL-3.0 while devtrim is Apache-2.0.
  Reuse principles only.
- Async runtime, plugin system, generic cleanup DSL, transaction journal, sudo,
  and app-protection databases: rejected as unnecessary complexity.
- Whole-worktree deletion by naming or branch heuristics: rejected permanently;
  worktree staleness is not safely decidable.
- Whitelists, operation history, broad command timeouts, Homebrew distribution,
  Intel artifacts, signing, and notarization: deferred until measured user or
  distribution needs justify the added surface.
- "CI cannot run the arm64 binary on `macos-14`": rejected; GitHub documents
  `macos-14` as an arm64 (M1) runner.
- "Apply must consume a plan saved by an earlier invocation": rejected; a CLI
  without a persisted plan file cannot promise that. The real gap — confirming
  before the plan was displayed — was fixed instead.
- Byte-reproducible archive metadata: deferred; checksums plus exact-commit CI
  evidence already bind the artifact to a reviewed commit.
- Porting `devtrim` or `desktop/` to Blood (`v0.0.25`): rejected after
  independent council deliberation; see
  [ADR-0001](../docs/adr/0001-stay-on-rust-do-not-port-to-blood.md).
