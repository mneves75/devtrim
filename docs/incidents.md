# Incident ledger

One row per defect a user, a review or a release gate met after it was
committed. `scripts/tests/audit-incidents.py` checks every row in CI:

- **Shipped**: a `CHANGELOG.md` version, or `Unreleased`.
- **Commit**: a commit reachable from `HEAD`. It may be `—` only while
  Shipped is `Unreleased`, or the version `Cargo.toml` declares and no
  `v<version>` tag exists yet, since a squash merge rewrites the branch
  commit.
- **Catcher**: names the check that now fails on the defect. It is either a
  `Case` in `scripts/tests/planted-violations.py`, which mutation-proves it,
  or `workflow-policy/<refusal>` for a refusal that
  `scripts/tests/workflow-policy.rb --plant` proves, or a `pageload/<page>`
  fixture that `scripts/tests/pageload-controls.py` requires Chrome to reject,
  or exactly one test `cargo test --list` names and does not list again
  under `--ignored`, so a test compiled out or ignored does not count. A
  bare name defined more than once must be written as its full path.

A catcher renamed or deleted fails the audit. It must not silently stop
guarding its incident: `33fe4e2`'s two tests were removed in 0.11.0 and
nothing noticed until this ledger.

## What CI counts

Keep IDs consecutive and append new incidents. The audit compares the row
count with the last two committed versions of the ledger on the first-parent
history. This catches a local deletion and a pull request that removes rows
from its base, even after the ledger grows. Reviewers still check that an
existing ID describes the same incident.

CI requires at least 90% as many **distinct** planted cases as ledger rows.
A test name alone does not increase this number. D-10 and D-15 share a case,
so they earn one credit. With 49 rows the minimum rises from 44 to 45.
If a new incident shares a case, add a distinct control for an uncovered
incident to keep the ledger above the threshold.
The shards run each case against the original code first, then require its
named assertion to fail on the changed code. D-14 uses the workflow policy
control. D-49 feeds the probe three incomplete startup records before launching
Chrome and requires a late paint from the expected element in every sample.
A timeout or an unrelated error proves nothing.

At the 48-row baseline, 34 distinct negative controls exercised these
regressions. Ten additional mappings brought that to 44/48 (91.7%).
The browser failure and empty Toolchains directory bring the total to 46/50 (92%). D-06,
D-11 and D-12 retain ordinary executable checks. D-15 also relies on the
simulator fixture completing in time. The ledger measures known incidents.
A changelog entry can describe several problems, an editorial correction
or an earlier version of the same bug. See [the history audit](bug-properties.md)
for the wider review and limits.

## Ledger

| ID | Shipped | Class | Commit | Catcher |
|---|---|---|---|---|
| D-01 | 0.7.0 | `clean docker` apply refused the report-only VM disk image, so every machine with one could not prune | 33fe4e2 | docker/info-only |
| D-02 | 0.7.0 | The TUI menu was a hand-written list, so `clean installers` was unreachable | 33fe4e2 | tui/installer-route |
| D-03 | 0.9.4 | A preview ran a program named in a scanned repository's `.git/config` | 728ec4f | git/signature-program |
| D-04 | 0.10.5 | One unreadable folder (`.fseventsd`) emptied `node-modules` and `artifacts` | b118350 | node_modules/unread-folders-reported |
| D-05 | 0.10.5 | A fresh `git init` repository emptied both project categories | b118350 | project/unborn-branch |
| D-06 | 0.12.6 | A version bump left `fuzz/Cargo.lock` stale, failing the release's clean-checkout gate | 13ccd96 | every_lockfile_pins_the_version_cargo_toml_declares |
| D-07 | 0.15.0 | A stop between the stop check and uv's lock left `<cache>/.lock` with no journal record | cf7962b | journal-stop/model |
| D-08 | 0.17.2 | `clean caches` offered npm's whole cache, including `_npx` installs a running language server loaded, and pnpm's `dlx` (Mole I-11) | 2d2989d | caches/npm-store-name |
| D-09 | 0.17.2 | An invalid `.git` marker let `hardened_git` walk upward into an ancestor repository (including `$HOME`) to judge project staleness | 2d2989d | git/discovery-ceiling |
| D-10 | 0.17.2 | `clean simulators` ignored configured `protect` entries covering simulator device folders at preview and apply | 2d2989d | simulators/protect-apply |
| D-11 | 0.17.2 | Documented `git config core.hooksPath .githooks` let any checked-out branch supply and run Git hooks before review | 2d2989d | eval_local_hooks_installer_keeps_hooks_outside_working_tree |
| D-12 | 0.19.0 | A busy disk-image helper (`hdiutil create` → `Resource busy`) failed the device-boundary test on hosted runners, blocking two release gates | 7186f00 | a_busy_disk_image_create_is_retried |
| D-13 | 0.19.0 | On Git 2.44–2.45, which lack the `refs` builtin, the new-repository check's `git refs verify` ran a scanned repository's `alias.refs` shell alias during a preview | 7186f00 | git/alias-refs-override |
| D-14 | 0.19.0 | The planted-violation table outgrew the harness's fixed 3600-second budget, so the hosted release gate for `v0.19.0-beta1` stopped with 200 of 290 test runs done | 7186f00 | workflow-policy/needs a limit of |
| D-15 | 0.19.1 | The `simulators/protect-apply` mutant reached the runner's real `xcrun simctl` and timed out past 120 s in CI (`PR #132` shard 4/4) | cb43c57 | simulators/protect-apply |
| D-16 | 0.19.1 | `worktrees` `leads_back` accepted a trailing-slash symlink `gitdir:` (POSIX `O_NOFOLLOW` traversal), a final `/..` that opened the entry's parent, and resolved `commondir` through `metadata` instead of `symlink_metadata` | cb43c57 | worktrees/gitdir-trailing-slash |
| D-17 | 0.19.1 | `authorize_xcode_target` accepted a non-normal `DerivedData/<pkg>/..` path that normalized to `DerivedData` itself, and `is_source_packages` missed APFS Unicode casefold (`ſourcePackages`) | cb43c57 | xcode/non-normal-target |
| D-18 | 0.19.1 | `Artifacts::apply` accepted a non-normal `..` path (`<stale>/sub/../../<active>/target`), judging repo ownership/activity/tracked-files on the stale repo while deleting inside the active repo | cb43c57 | artifacts/non-normal-target |
| D-19 | 0.20.0 | `protect_component_matches` ran NFC before ASCII-only case comparison, so `CafÉ` / `CafE\u{301}` and APFS Unicode full-casefold equivalents (`ſ`, `K`, `ß`) bypassed configured `protect` entries | 217b7e6 | protect/unicode-casefold |
| D-20 | 0.21.1 | `load_config` checked group and other write access only on a root-owned config and read no ACL, so a user-owned `~/.config/devtrim.toml` that another local account could write still set `codex_homes`, the activity windows and `protect` | 6b223cc | safety/config-file-mode |
| D-21 | 0.21.1 | MCP `apply` capped unattended plans by danger and the Shred action only, so with `--allow-apply` a typed permanent command (simulator delete at danger 4, Docker prune at danger 6) ran on the caller's `approved_by_user` alone, and `free_plan` called such a plan eligible | 6b223cc | mcp/trash-only |
| D-22 | 0.21.1 | The Desktop companion drew scanned names, journal records and CLI output raw, and its toolkit reorders after a bidirectional override and breaks at a newline, so a confirm row could read as another target | 6b223cc | desktop/escape-text |
| D-23 | 0.21.1 | The Trash move checked only the target's own folder for APFS or HFS+, so an Apple volume mounted below a normalization-sensitive filesystem passed although Foundation resolves the path again in a decomposed spelling | 6b223cc | trash/ancestor-volume |
| D-24 | 0.24.0 | The tracked-file check consulted only `git ls-files` and read an exit-0 empty (or partial) listing as untracked, so a repository whose index file was missing, emptied, or partial (including staged `git rm --cached`) had its committed `node_modules` or `Pods` offered by `clean`, `purge` and `free`, and apply's recheck agreed | ce84a62 | project/empty-index |
| D-25 | 0.25.0 | Loading the settings refused to run when a parent folder of `~/.config/devtrim` gained or lost an entry between the two reads of its permissions, so in a busy home folder about 1 in 25 previews failed with no fault to fix | fe0d23b | safety/config-one-state |
| D-26 | 0.25.0 | In Portuguese the TUI's results footer needed 66 columns and lost its last key, the one that lists the others, on a 64-column terminal | fe0d23b | tui/portuguese-footer |
| D-27 | 0.25.0 | Every `growth --record` that failed to write, for example on a full disk, left another temporary file in the state folder | fe0d23b | growth/staging-reuse |
| D-28 | 0.25.3 | `explain` and the MCP `explain_path` returned only an error for a path below a folder the user cannot list, or below a plain file, because looking for `DISK_SPACE_KEEP` ended the whole answer | f7671dc | explain/unreadable-parent |
| D-29 | 0.25.3 | `growth --record` could replace a readable history with one that an inherited access rule kept its owner from reading | f7671dc | growth/read-back |
| D-30 | 0.25.3 | A repository created around a target while its last check was asking Git about the previous owner did not stop the removal, even with `DISK_SPACE_KEEP` in it | f7671dc | project/owner-recheck |
| D-31 | 0.25.3 | `plan_digest` left out the project of each item, so a target that changed repository between preview and apply kept its digest | f7671dc | preview/project-binding |
| D-32 | 0.26.0 | Gradle's `caches` and Wrapper distributions were offered while a Wrapper of Gradle 8.14 or later ran, since devtrim looked for the class name it no longer passes | 5cec3b4 | caches/gradle-running-scan |
| D-33 | 0.26.0 | On a busy Mac `purge`, `worktrees` and `status` took 15 s to look for running builds and mostly gave up, because new processes kept appearing between `pgrep` and `lsof` | 5cec3b4 | liveness/moving-build |
| D-34 | 0.26.0 | `clean leftovers` passed over a repository whose `.git` it could not read, with no message | 5cec3b4 | leftovers/unread-repository |
| D-35 | 0.26.0 | The commands that `scan`, `analyze` and MCP refusals suggest left out `--root`, so they looked in other folders and their digest could not match | 5cec3b4 | commands/same-roots |
| D-36 | 0.26.0 | The MCP `scan` tool, asked for one category, left out what that category could not read | 5cec3b4 | mcp/scan-errors |
| D-37 | 0.26.0 | `analyze` showed the entries found so far as a whole folder when its walk ended early | 5cec3b4 | analyze/dead-walk |
| D-38 | 0.26.0 | In `analyze` a long name, or a 64-column terminal, cut off the mark that a size is only a lower bound | 5cec3b4 | analyze/lower-bound |
| D-39 | 0.26.0 | Asking `analyze` for verdicts again with the filter on moved the cursor to another entry | 5cec3b4 | analyze/cursor-kept |
| D-40 | 0.26.0 | A row of the TUI's menu kept saying "rescan" or "failed" after its category had been scanned again | 5cec3b4 | tui/rescanned-row |
| D-41 | 0.26.0 | Xcode was asked once for a whole apply, so a project opened while it ran could lose its DerivedData folder | 5cec3b4 | xcode/apply-asks-each-time |
| D-42 | 0.26.1 | A shell that became a build's next step under the same process id was not asked again, so in that instant the build's project could be offered | 909949d | liveness/same-id |
| D-43 | 0.26.1 | Gradle's `caches` and Wrapper distributions were offered while a Wrapper started by `java -jar`, without its script, ran | 909949d | caches/gradle-jar |
| D-44 | 0.26.2 | `node_modules` and build artifacts of a submodule were offered while `DISK_SPACE_KEEP` paused the checkout that records it | aeac850 | project/superproject-keep |
| D-45 | 0.26.2 | `scan` and `clean agents` failed on every Mac whose Claude Code keeps its versions in app bundles, as 2.1.352 and later do | 3c5c193 | agents/claude-bundles |
| D-46 | 0.26.2 | With `HOME` set to another folder, `clean simulators` offered and deleted the unavailable devices of the account that ran it | 3c5c193 | simulators/other-home |
| D-47 | 0.26.2 | Gradle's `caches` and Wrapper distributions were offered while a Wrapper whose jar had been renamed ran, started without its script | 3c5c193 | caches/gradle-renamed |
| D-48 | 0.27.0 | `started_jar` scanned past the main class, `--`, `-m`, and JVM option values, so benign Java processes passing `-jar` as an application argument failed the Gradle probe | 318dd94 | liveness/started-jar-boundary |
| D-49 | 0.27.0 | The Chrome probe stopped with an invalid URL before measuring delayed paint on PR #181. Reading an incomplete `DevToolsActivePort` file reproduces the failure. The commit identifies the original reader. | adbadf4 | pageload/latepaint.html |
| D-50 | 0.27.2 | With only Xcode selected, Swiftly created an empty Toolchains directory and devtrim failed the scan because it required a `swift-latest` link there | 680c8de | toolchains/empty-directory |
| D-51 | 0.28.0 | A full page of larger protected directories hid every eligible suggestion. The original CLI fixture could also pass on an empty result from an unreadable root. | 3811c0e | suggest/eligible-results |
