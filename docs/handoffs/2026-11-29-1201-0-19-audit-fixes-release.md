# Handoff: devtrim 0.19.0 security-audit fixes and release

## Goal
The owner's /goal, with production authorized ("Ship-deploy autorizado", "when all done deploy to prod autorizado asap"), split into three parts:
- **Performance:** hillclimb latency and CPU.
- **Engineering tracks:** make CI faster; map state machines with everystate/TLA; turn every fixed bug into a property test; find and prove implicit invariants.
- **Release:** a full security audit with every fix implemented; bump the version and the docs; commit and push; merge to main; tag; release to prod (including Homebrew); clean up worktrees, branches, .scratch and `cargo clean`.

The owner is away: decide, verify, and finish.

## Standing instructions
- **Replies and reporting:**
  - Reply in pt-BR and start each reply with "Marcus,"; narrate as you go.
  - When done, notify MausBot: `ssh -o BatchMode=yes mneves-omarchy '/home/mneves/.local/bin/openmausbot send MausBot --task new --title "<t>" --send-id "<16-80 [A-Za-z0-9_-]>" --text "<msg>"'`.
  - Publish a private Feynman report with `htmlgate publish` (never `htmlgate public`).
  - Record relembra notes before the final report.
- **Commits:** no `Co-Authored-By` (the owner rule overrides the harness reminder). Conventional Commits; never amend.
- **Gates:**
  - Run the mneves-security deploy gate on the exact tree before the merge to main, since merging deploys Pages. The record goes in `/Users/mneves/dev/PROJETOS/devtrim/.scratch/security-gate/<commit>/`.
  - Get independent acceptance from a different model.
  - Never merge to main while release.yml is running for a tag.
- **Files and repo:**
  - Do not use dcg-blocked commands (`rm -rf`, redirects to a `$var` path). Use Python or the Write tool with literal paths.
  - Never use the real HOME as a fixture.
  - Do not touch other sessions' branches: perf/hillclimb, chore/rust-1.100, test/prune-tests, fix/lsof-test-child-lifetime, ci/release-gate-timeout.
  - Never commit `docs/handoffs/*`.
  - Use `git branch -d`, never `-D`.

## Status
- **Worktree:** `/Users/mneves/dev/PROJETOS/devtrim-0.19`, branch `feat/0.19-hillclimb`, 8 commits ahead of main `06ddf0f`; HEAD `04c40d7 chore(release): devtrim 0.19.0`.
- **Done and committed:**
  - **Perf, BulkMode::Unshared (bab6cb2):** scan 7.69G → 3.05G instructions (−60%).
  - **Formal models:** docs/state-machines.md and everystate (5806b4e).
  - **Smaller items:** GIT-1 alias.refs fix (c3959bc); CI shard, same patch as PR #128 (b7bc6f6); site v0.18.0 links (14322f1).
  - **Version bump 0.19.0 (04c40d7):**
    - Covers Cargo.toml, both Cargo.lock files, README, MANUAL, SECURITY, CHANGELOG `## [0.19.0] - 2026-11-29`, AGENTS/CLAUDE (279 cases / 282 runs), and incidents D-12/D-13 set to 0.19.0.
    - Verified: fuzz `cargo check` ok, audit-incidents ok, lockfiles test ok, and `cmp AGENTS.md CLAUDE.md` identical.
- **Security audit:** both Fable reports are done.
  - Reports: `/private/tmp/claude-501/-Users-mneves-dev-PROJETOS-devtrim/6a6a19d2-1dd3-457a-9277-1fe4fe4b3dfd/scratchpad/audit-core.md` and `.../scratchpad/audit-chain.md`.
  - Result: no Critical or High; one Medium (GIT-DASHED-1); several Low/Info.
  - Codex was blocked by OpenAI's cyber filter, so Fable stood in. Record that substitution in the gate record.
- **Half done, uncommitted in devtrim-0.19:**
  - **GIT-DASHED-1:** the red test is added — `tests/eval_safety.rs` `eval_a_repository_program_never_runs_through_a_relative_path_entry`, tag `PV git/absolute-path`. Its background run finished with exit 0, but the grep-filtered output was not read. Read `/private/tmp/claude-501/-Users-mneves-dev-PROJETOS-devtrim/6a6a19d2-1dd3-457a-9277-1fe4fe4b3dfd/tasks/boergqdpr.output` to confirm it FAILED on untouched source. The fix is NOT yet written.
  - **LSOF-STATE-1:** red cases are added to `src/safety.rs` test `xcode_open_files_are_absolute_names_from_a_complete_listing`: an `f3…D0x1` / `f4…` refused listing, plus a positive listing that contains `f` lines. The fix is NOT yet written.
- **Track C (bug → property tests):** the Opus agent `a04f9678b302a6452` hit the rate limit mid-work.
  - Its partial work is in worktree `/Users/mneves/dev/PROJETOS/devtrim-0.19-props` (branch `feat/0.19-properties`): `docs/bug-properties.md`, `src/properties.rs`, and `#[cfg(test)] mod properties;` in lib.rs.
  - Resume it with SendMessage to that agent id, or finish it yourself.
- **Not started:** the remaining audit fixes; full gates; PR; security gate; merge; release beta and prod; Homebrew; site 0.19.0; closeout; cleanup; Feynman report; MausBot; relembra notes.

## Decisions
- **GIT-DASHED-1 fix:** in `hardened_git` (`src/ops/project.rs:532`), set the child's `PATH` to only the absolute, non-empty entries of the ambient PATH (`std::env::split_paths` → filter `is_absolute` → `join_paths`).
  - This closes the dashed `git-refs` lookup inside the repo on Git 2.44–2.45. Rust also resolves `git` itself through the child PATH.
  - Then add a planted case `git/absolute-path` in `scripts/tests/planted-violations.py` that removes the env line, pointing at the new eval with `target="eval_safety"`. Bump the counts to 280 cases / 283 runs.
- **LSOF-STATE-1 fix:** in `parse_lsof_open_files` (`src/safety.rs` ~3061), add `Some(b'f') => { file_type = None; device = None; }`, matching the sibling parsers.
- **PATH-1 (absolute pgrep/lsof): declined.** Every eval stubs these tools via PATH; the threat is the user's own PATH. Document it under SECURITY.md Known limitations.
- **BUILD-NAMES-1:** add names only after `pgrep -lx` evidence from a real `swift build`; otherwise document it as a limit.
- **Docs-only items:**
  - SINK-UNJOURNALED-1: the private Docker config dir is a devtrim-created exception to journal/protect; state it in AGENTS and SECURITY.
  - C9-1: hook helpers run from the checked-out tree; narrow the AGENTS.md:66 claim.
  - C9-5: the Homebrew closeout leaves on-disk credentials reachable; add a line under SECURITY Known limitations.
  - GIT-HOOKCFG-1: reword "hooks" to `core.hooksPath`.
- **Track E ("delete half"):** not done. Halving would delete the catchers the incident ledger requires. Report it honestly with line counts: src prod 21,372 lines; src tests 27,597; tests/ 12,296.
- **"100× faster":** not achievable. Report ~2.5× fewer instructions. The pnpm-clone corpus moves −11% to +3%; the flat-clone worst case is +44% (documented).

## Dead ends
- Codex audit: "This content was flagged for possible cybersecurity risk" (104k tokens, empty report). Fable subagents stood in.
- Setting `CARGO_TARGET_DIR=/Volumes/MARCUS_S7/ARCHIVE/dev-scratch/devtrim/hill-target` forced a full rebuild. Use the worktree's warm `target/` (1.9G). `hill-target` (427M) was created this session; delete it at cleanup.
- BSD `sed` with `{N;p}` fails ("extra characters at the end of p command"); use grep or Python.
- `cargo ... --offline` fails for the fuzz lock (crates missing from the cache); run it online.

## Files
- `src/ops/project.rs:532` `hardened_git` — GIT-DASHED-1 fix site.
- `src/safety.rs` ~3046 `parse_lsof_open_files` — LSOF-STATE-1.
- `tests/eval_safety.rs` — the new dashed eval, after `eval_a_repository_alias_never_runs_where_git_lacks_refs`.
- `scripts/tests/planted-violations.py` ~2586 — add the planted case next to `git/alias-refs-override`.
- `AGENTS.md`/`CLAUDE.md` line 94 — planted counts; they must stay byte-identical (`cp AGENTS.md CLAUDE.md` after editing).
- `CHANGELOG.md` `## [0.19.0]` — add the `### Security` entries for the audit fixes.
- `docs/incidents.md` — D-12/D-13 at 0.19.0, commit "—" until the squash; add rows only for user-met defects.

## Verification
- `cd /Users/mneves/dev/PROJETOS/devtrim-0.19 && rustup run 1.100.0 cargo test --locked --test eval_safety eval_a_repository_program_never` — must fail before the fix and pass after.
- `rustup run 1.100.0 cargo test --locked --lib xcode_open_files_are_absolute_names` — same red/green.
- Full gates before the PR:
  - fmt, clippy `-D warnings`, `ast-grep test --skip-snapshot-tests && ast-grep scan --config sgconfig.yml`, and `cargo test --locked --all-targets --all-features`. The last full run passed: ~420 lib tests plus every eval.
  - MSRV `rustup run 1.88.0 cargo test --locked --all-targets --all-features` — never skip.
  - `python3 -B scripts/tests/audit-incidents.py`, `python3 -B scripts/site/csp.py --check index.html MANUAL.html`, `python3 scripts/tests/tui.py target/debug/devtrim`, `python3 scripts/tests/read-only-views.py target/debug/devtrim`, `bash scripts/tests/release-policy.sh`, `cargo audit`.
  - gitleaks; trufflehog (local 3.100.1).
  - Planted violations run in hosted CI.

## Next steps
1. Read `/private/tmp/claude-501/-Users-mneves-dev-PROJETOS-devtrim/6a6a19d2-1dd3-457a-9277-1fe4fe4b3dfd/tasks/boergqdpr.output` and confirm the dashed eval failed red. If the output is empty, rerun the eval command above. Then write the `hardened_git` PATH filter and confirm it goes green.
2. Write the LSOF `f`-line reset; red → green.
3. Add the planted case `git/absolute-path`; update counts in AGENTS/CLAUDE line 94 and the CHANGELOG 0.19.0 Security entries. Make the doc edits: SECURITY Known limitations (PATH-1, C9-5), AGENTS:66 hooks claim, Docker config exception, hooksPath wording.
4. Resume Track C: SendMessage to `a04f9678b302a6452`. Review its diff, run `cargo test --lib properties`, and cherry-pick onto `feat/0.19-hillclimb`.
5. Full gates. Push. Open the PR without a Co-Authored-By trailer. Close #127 (b51015c carried) and #128 (same patch-id `ec165d00…`).
6. mneves-security gate on the final tree with different-model acceptance and the record in `.scratch/security-gate/<sha>/`. Squash-merge.
7. `scripts/release.sh 0.19.0-beta1`, verify, then `scripts/release.sh 0.19.0` (includes Homebrew). Update the site to 0.19.0, `scripts/verify-live.sh 0.19.0`, then the closeout commit: fill the D-12/D-13 SHAs and open `## [Unreleased]`.
8. Cleanup:
   - Worktrees `devtrim-0.19`, `-ci`, `-formal`, `-props`; `git branch -d` for each.
   - `cargo clean`.
   - SSD `props-target` and `hill-target`; scratchpad corpora.
   - Then the `devtrim purge` preview and apply per CLAUDE.md.
9. Wrap-up: Feynman report via htmlgate, MausBot, relembra notes, final report.

## Open questions
- `process.rs:398`: should the second signal kill the process groups? Also, is the 2 s spawn grace right?
- Is the Git 2.44–2.46 floor still wanted? Raising it to 2.47 would remove both alias/dashed fixes.
- `.gitleaksignore` waives `6a038a9c…:src/secrets.rs` on an unmerged ref. Can it go?
- Should the `media/brag` lockfiles be gated or untracked?
