# devtrim

Developer-machine disk hygiene for macOS: **measure, classify, trim — safely.**

Born from a cleanup session that reclaimed 250+ GB across model caches, stale
`node_modules`, simulator storage, Xcode support files, Docker bloat, and old
Swift toolchains.

**[Website](https://mneves75.github.io/devtrim/)** · **[Manual](https://mneves75.github.io/devtrim/MANUAL.html)** · **[llms.txt](https://mneves75.github.io/devtrim/llms.txt)** · **[Releases](https://github.com/mneves75/devtrim/releases)**

This source tree and its packaged documentation describe devtrim v0.28.0.

**Blood development build** · 0.28.0 is the final Rust line. The
[0.29.0-alpha.20 build and installation guide](docs/blood.md) covers the
CLI on Apple Silicon and Linux, plus Desktop on Apple Silicon. The
[feature comparison](docs/blood-compatibility.md) lists the tested behavior
and remaining differences for each Rust command, category, MCP tool and
Desktop section. The CLI
can inspect ten categories, show live system metrics, compare free space
and save an offline disk map with folder navigation and category previews. The CLI and MCP preview supported
caches, aged installers, agent history, Xcode output and Swift toolchains.
Desktop measures the disk when it opens, groups the seven largest
categories, estimates days until the disk fills from prior samples and
previews the largest Trash-only category.
You can inspect recovery costs, compare marks and rank the six largest items. Use
**Scan order** to leave the ranked view before reviewing a plan.
The macOS menu bar opens a 20 GiB preview. Growth compares free space
with a prior sample. Settings includes a read-only MCP configuration.
Use ⌘, for appearance and permanent deletion settings. Use ⌘↑ in Explorer
to open the parent folder. In the TUI, press `1` to watch all ten categories,
then `v` to open the report or `/` in results to search. Press `s` to toggle
permanent mode for eligible files. Use `0` to review Trash contents.
Press `a`, review every page and type the plan challenge. Permanent file
removal requires the size in whole GB. Follow the current item, bytes
processed and elapsed time. Press `x` to stop before the next attempt.
Incomplete plans return an error.
`growth --record` refuses to save a sample
when any category is unmeasured. The [user installer](docs/blood.md#select-the-cli)
can select Blood as `devtrim` and restore the previous command.
The macOS alpha supports reviewed actions on fixed caches, pnpm metadata,
explicitly configured npm, Homebrew and Go stores,
eligible project outputs, old installers, selected Xcode output and agent
caches. It can move eligible old shell snapshots, Codex session days,
archives and verified older standalone releases to Trash. Session history
cannot be regenerated. It checks for active uv and Gradle users before cleanup. It can
also move an unreferenced Swift toolchain to Trash while keeping versions
managed by Swiftly. The CLI can also review unavailable simulator devices
and selected Docker storage on a verified local endpoint, including
running Buildx container builders. A worker change cancels the prune. These actions
are irreversible. Desktop and the TUI can request these actions through
the guarded CLI. Only the CLI and TUI can empty Trash. Agent data and
opt-in MCP cleanup remain Trash-only.
Desktop Growth shows local snapshots and uncategorized folders. After a
verified move, Desktop shows the item count and estimated size in Trash.
Review the [execution limits](docs/blood.md#execution-and-recovery)
before use. Keep Rust as the default during verification. The commands and Homebrew
instructions below describe that release.

## Install

With Homebrew:

```bash
brew install mneves75/devtrim/devtrim
```

Or download the Apple silicon archive for the version you intend to run from
[GitHub Releases](https://github.com/mneves75/devtrim/releases), then verify it.
The checksum comes from the same release as the archive, so it proves only an
intact download; the build attestation proves which workflow built it from
which commit:

```bash
shasum -a 256 -c SHA256SUMS.txt
gh attestation verify devtrim-<version>-macos-arm64.zip --repo mneves75/devtrim \
  --signer-workflow mneves75/devtrim/.github/workflows/release.yml \
  --deny-self-hosted-runners
```

Or build from source:

```bash
git clone https://github.com/mneves75/devtrim
cd devtrim
cargo build --release --locked
cp target/release/devtrim /usr/local/bin/
```

## Principles

- **Preview by default.** CLI cleanup and maintenance require `--apply`. The TUI and MCP have their own approval steps. `dashboard` writes a report and `growth --record` saves a sample without `--apply`.
- **Immutable plans.** Apply consumes only paths shown in the preview; it never rescans for new deletion targets. Xcode and Swift toolchain apply reassert exact direct-child authority — for a DerivedData folder holding Swift package checkouts, its directories but `SourcePackages`; `node_modules` apply reasserts a real authorized directory leaf and rejects symlinks plus `.git`, nested dependency-tree, and non-normal ancestors.
- **Trash-first.** Filesystem deletions go to macOS Trash. `--shred` explicitly previews permanent deletion and raises danger to critical.
- **Untrusted repositories stay inert.** devtrim's Git queries, including the activity probe and tracked-file check, disable every repository-configurable path by which they could run a program: hooks, fsmonitor, signature verification through `gpg.program`, and lazy fetches through a promisor remote's `uploadpack`. Previewing a directory that arrived with a hostile `.git/config` runs nothing. A `git` too old for `--no-lazy-fetch` refuses the repository.
- **Fail closed.** Unknown Git activity, incomplete size measurement, broken toolchain links, unknown or malformed config fields, symlinked ancestors, failed owner commands, and failed liveness probes block mutation. A failure blocks only what it touches: a repository whose Git query or tree check fails offers nothing and is reported as an error, so the run exits nonzero, while every other repository is still judged; a folder the walk cannot read, a cache whose size cannot be measured, or an Xcode DeviceSupport or DerivedData folder that cannot be read or measured is reported as an error too, and nothing in it is offered while the other caches still are. A failed liveness probe blocks the scope it guards. For example, if devtrim cannot establish Xcode activity, it withholds DerivedData but still checks DeviceSupport. An external command that does not answer in time is a failure too: it is killed and reaped, and the repository, category or probe that asked refuses with an error naming the command and its limit (two minutes for Git, `simctl`, `docker`, `npm`, `brew` and `go` queries, fifteen for the Docker, simulator and maintenance commands an apply runs; a timeout kills the command's whole process group), while the other categories still complete. Interrupting a run with Ctrl-C or SIGTERM kills every command it started before devtrim exits with 130 or 143; the TUI restores its terminal first and then does the same, and `q` or Ctrl-C typed during a TUI scan stops it the same way (exit 130).
- **Liveness guards.** `node-modules` and `artifacts` refuse a repo that is the working directory of a running build or package process; while Xcode, `xcodebuild`, or the build services Xcode.app builds run through are running, `xcode` offers only DerivedData folders untouched for longer than the activity window that no Xcode process holds a file open in, and apply judges each again. A probe that cannot complete blocks instead of passing; a build tool that exited between the process list and the directory lookup is not mistaken for one.
- **Identity-verified deletion.** Each actionable filesystem finding records its target's device/inode at preview (plus file generation on macOS); the sink re-checks that identity through an open parent-directory handle. Every directory action rejects foreign devices and Git repository/worktree markers at any depth before mutation; the one exception is the empty `.git` uv writes into its own source-distribution bucket, which Git itself rejects as an invalid gitfile, tolerated only in that exact shape under a tagged cache root that `clean caches` holds uv's lock on or `trash-empty` finds in the Trash. Permanent deletes additionally quarantine the verified leaf and drive recursion through open handles. A target swapped after preview is refused. Trash remains path-based because macOS has no fd-anchored Trash API; that residual window is documented, not denied.
- **Write-ahead journal.** Every apply records an attempt before deletion and a result after it in `~/.local/state/devtrim/journal.jsonl` (`$XDG_STATE_HOME` honored). Symlinked path components and journal/lock files with another owner or multiple hard links are refused; complete records are serialized and synced, and an unwritable journal blocks apply. Rotation (10 MiB, keep 3) cannot split an in-flight pair. `devtrim history` is read-only, waits for guarded applies before snapshotting, pairs legacy records across generations, reverse-scans only the bounded newest tail needed for the requested limit, and reports a genuinely unmatched attempt as interrupted.
- **Danger scores.** Actionable findings carry 1–10; aggregate size can raise the plan score:
  - 1–8: y/N prompt (`-y` skips it); non-TTY apply needs `-y`/`--yolo`
  - ≥9: typed numeric confirmation (`--yolo` skips confirmation only)
- **Typed deletion boundary.** Exact `PathBuf` targets must become an internal `VerifiedTarget` immediately before the single deletion sink can consume them. Display strings are never deletion authority.
- **Typed command boundary.** A displayed command action is not enough to execute; a private closed capability binds the exact operation and its validated arguments. Docker cleanup accepts only the previewed absolute local Unix-socket endpoint; simulator cleanup accepts only the previewed device UDID and rechecks that it is still unavailable.
- **Protected physical paths.** System roots (`/Volumes` among them, so another mounted disk is never cleaned), user secrets, the home root and every folder above it, Trash root, paths reached through symlinked ancestors, and owner-reported cache paths outside npm/Homebrew namespaces are refused.
- **Volumes are sacred.** Docker volumes are never pruned.
- **Archives are sacred.** Xcode Archives are visible but never actionable.
- **Capability-scoped flags.** Mutation flags are rejected when a command cannot use them; they never become silent no-ops. `scan --shred` remains meaningful because it changes the previewed action, while report-only commands reject it.
- **Color is never the only signal.** The terminal interface styles through semantic tokens and honors `NO_COLOR`, degrading each token to a modifier that preserves the same distinction; the danger ladder stays ordered even with color stripped. Colors are named ANSI, so they resolve through your own terminal theme instead of a fixed palette that matches nowhere.
- **Menus in English and Brazilian Portuguese.** The menus, headings and keys of the interactive surfaces (TUI, Desktop companion, offline dashboard, landing page, and manual) are in both languages. Findings, reasons, refusals, `analyze`, `status` and the manual's text are in English, so a safety message has one wording. The surfaces detect `en-US` or `pt-BR` automatically (`DEVTRIM_LANG` > `LC_ALL` > `LC_MESSAGES` > `LANG`, `AppleLanguages` on Finder-launched Desktop, `navigator.languages` on web pages) and expose `EN`/`PT` toggles in Desktop and web UIs. Machine-readable `--json` schemas stay English and locale-invariant.
- **Agent-friendly.** Every `--json` invocation emits exactly one JSON document and failures return nonzero.

## Data-loss risk, warranty, and macOS permissions

devtrim is free, open-source software provided **AS IS**, without warranties or
conditions of any kind; the [Apache-2.0 license](LICENSE) is authoritative.
Cleanup can delete files. Safety checks reduce risk but cannot replace a current
backup or your review of the preview. By applying a plan — including with `-y`
or `--yolo` — you accept the risk of data loss for the exact targets shown.

Preview first, prefer Trash, and use `--shred` or `trash-empty` only when you
intend permanent removal. macOS may deny access or ask you to authorize Files &
Folders, App Management, Automation, or Full Disk Access in System Settings;
grant access manually only when you understand the request. devtrim never
bypasses macOS protections. Apple documents these controls under
[Privacy & Security](https://support.apple.com/guide/mac-help/mchl211c911f/mac).

## Usage

```bash
devtrim                                   # interactive TUI when stdin/stdout are terminals
devtrim tui                               # explicit TUI launch
devtrim scan                              # read-only report: categories first, then the largest findings
devtrim scan --all                        # every finding of every category
devtrim scan --json                       # one machine-readable envelope, always complete
devtrim purge                             # stale node_modules + build artifacts, by project, largest first
devtrim purge --apply                     # scan again, confirm, then move the approved items to Trash
devtrim free 20GiB                        # least-regret goal planner (ranks by rebuild cost, then danger)
devtrim free 20GiB --apply                # scan again and apply the new goal plan via owning categories
devtrim clean                             # preview every actionable category in one plan (alias: clean all)
devtrim clean --apply                     # review the fresh plan and apply through owning categories
devtrim clean caches --apply -y           # tool download caches (HF, uv, npm, brew, cargo, bun, gh, mise, Yarn, Poetry, Gradle, Go, …)
devtrim clean node-modules --apply -y     # exact paths in Git repos with no recent activity
devtrim clean artifacts --apply -y        # corroborated build artifacts in stale Git repos
devtrim clean simulators --apply -y       # delete exact previewed unavailable devices; working ones are only reported; no Xcode, nothing to do
devtrim clean xcode --apply -y            # exact iOS/watchOS/tvOS/visionOS DeviceSupport and DerivedData children; package checkouts stay
devtrim clean docker --apply -y           # local daemon images, build cache, and local Buildx builder caches; never volumes
devtrim clean toolchains --apply -y       # only swift.org toolchains no symlink or swiftly references
devtrim clean installers --apply -y       # stale installer archives in Downloads/Desktop
devtrim clean agents --apply -y           # agent caches + older Codex releases + stale session history
devtrim clean leftovers                   # report-only hints, ignored .scratch, temporary Git packs and tmp_objdir, local AI models
devtrim growth --since 7                  # read-only: category deltas, spikes, and days-until-full runway (--record appends a sample)
devtrim snapshots                         # read-only: local APFS / Time Machine snapshots with name-based hints, ownership unverified
devtrim suggest --top 20                  # read-only: unexplained large directories under scan roots
devtrim mcp                               # stdio JSON-RPC 2.0 MCP server for coding agents (read-only by default; apply is digest-bound and Trash-only)
devtrim mcp --structured-only             # for clients that consume structuredContent directly
devtrim skill                             # print embedded SKILL.md agent instructions
devtrim worktrees                         # report-only: linked worktrees with size, dirty/in-use/clean state, and activity
devtrim app-storage                       # report-only: WhatsApp storage, metadata only
devtrim app-storage --root ~/Movies       # also find saved Screen Studio projects here
devtrim icloud                            # large iCloud Drive files and local allocation
devtrim trash-empty --confirm=14          # preview permanent Trash purge
devtrim trash-empty --confirm=14 --apply  # perform the verified purge
devtrim trash-empty --only-devtrim        # preview entries matching devtrim's recorded Trash moves
devtrim history                           # recent journaled applies; --json for one document
devtrim analyze                           # interactive read-only disk explorer (never deletes)
devtrim analyze ~/Library --json          # one-shot breakdown of a directory
devtrim dashboard                        # open a local, read-only HTML disk map of your home folder
devtrim dashboard ~/dev                  # map a chosen folder; cleanup roots keep their configured scope
devtrim dashboard ~/dev --output disk-map.html --no-open # save a private offline snapshot
devtrim status                            # read-only machine vitals and a health score
devtrim status --watch                    # live dashboard; q quits
devtrim uninstall AltTab                  # paths named for an app's bundle id (report-only)
devtrim optimize                          # preview macOS maintenance tasks
devtrim optimize --task quicklook --apply # run one selected task
devtrim largest --top 20                  # read-only: biggest directories under scan roots
devtrim explain ~/dev/app/node_modules    # read-only: why a path is or is not offered
devtrim disk                              # read-only: free space on the home volume
devtrim disk --warn-below 20GiB           # warn only below 20 GiB (exit 0 either way)
devtrim completions zsh                   # shell completion script (bash | zsh | fish)
devtrim manpage                           # man page in roff format
```

A complete `devtrim scan` highlights the largest measured category whose
actions all move items to the Trash. Run the suggested `devtrim clean`
command to review its contents. The command leaves files in place. A
partial or permanent-deletion preview gets no recommendation. Sizes are
estimates, and moving a file to the Trash does not immediately free space.

### Native macOS Desktop & Menu Bar App (`desktop/`)

`desktop/` ships an optional, standalone GPU-rendered macOS companion (`devtrim-desktop`, excluded from the root crate's MSRV 1.88 workspace) built with [`anomalyco/rune`](https://github.com/anomalyco/rune). It links read-only `devtrim::engine` in-process for browsing, adds a macOS Menu Bar status item, and routes every mutation through the exact `devtrim --apply --expect-digest <sha256>` subprocess after interactive danger confirmation.

The Overview offers a shortcut to review one eligible category. Inspect
the targets and confirm separately. Opening Growth requests the detailed
walk once per scan. If the worker stops during cleanup, check
`devtrim history` and the Trash before trying again. A missing reply
does not tell you which items moved.

```bash
# Build and bundle Devtrim.app (pairs devtrim-desktop + devtrim in Contents/MacOS/)
desktop/scripts/bundle-app.sh desktop/dist
open desktop/dist/Devtrim.app
```

The app icon is a layered Icon Composer document, `desktop/assets/AppIcon.icon`.
`desktop/scripts/build-icon.sh` (Xcode 26 or later) compiles it into the two
committed files the bundle carries: `Assets.car`, which macOS 26 and later
render as Liquid Glass in the default, dark, clear and tinted appearances, and
`AppIcon.icns`, the flat image earlier systems read.

Global flags are capability-scoped. Read-only/report-only commands reject
`--apply`, `-y`, `--yolo`, and `--shred` instead of pretending to honor
them. `scan --shred` is the exception because it explicitly previews
permanent actions. Docker and simulator cleanup reject `--shred` because they
execute exact typed commands rather than filesystem deletion actions.
`trash-empty` accepts apply/confirmation flags but rejects `--shred`: its
preview already describes permanent removal. An actionable purge also
requires `--confirm=<gb>`. An empty plan needs neither this acknowledgment
nor interactive confirmation.

Moving to Trash frees nothing yet: the bytes stay on the same volume until the
Trash is emptied. Apply summaries say so — "~17.8 GB moved to Trash; it is freed
once the Trash is emptied (devtrim trash-empty)" — and `devtrim trash-empty`
shows the recommended `--confirm=<gb>` value.

For an actionable CLI plan, devtrim reads the home volume's free space
before and after apply. The human summary shows the readings under the
estimate: `free space on the home volume: 64.1 GB → 65.3 GB (+1.2 GB), measured;
other processes also write`. It is an observation, never what devtrim claims to
have freed: Trash moves, APFS clones, snapshots and other programs move it too.
A failed read says `not measured (…)` and never changes the exit status.

`devtrim disk` prints that free space on its own. With `--warn-below SIZE`
(`20GiB`, `500MB`, `1.5T`; K/M/G/T and KiB–TiB are powers of 1024, KB–TB powers
of 1000) it prints a warning only when free space is below SIZE and exits 0
either way, so it fits a Claude Code `SessionStart` hook:

```json
{ "hooks": { "SessionStart": [ { "hooks": [ { "type": "command", "command": "devtrim disk --warn-below 20GiB" } ] } ] } }
```

An unreadable volume exits 1; a malformed SIZE is a usage error (exit 2).

## For AI agents

`devtrim` ships an agent-ready reference at [`llms.txt`](llms.txt) (also served live at [`https://mneves75.github.io/devtrim/llms.txt`](https://mneves75.github.io/devtrim/llms.txt)) summarizing common commands, JSON response shapes, exit codes, safety boundaries and a Trash-first workflow.

Point coding agents or MCP/tool prompts to it directly:

```bash
curl -fsSL https://mneves75.github.io/devtrim/llms.txt
```

Core contract for automated callers:
- Every `--json` call emits one JSON document to stdout (`0` = clean, `1` = partial/runtime error including unknown `optimize --task`, `2` = CLI usage or capability-scoped flag refusal).
- Report-only commands reject mutation flags (`--apply`, `-y`, `--yolo`, `--shred`) with exit `2`.
- Non-TTY applies with actionable findings require `-y` (danger ≤ 8) or `--yolo` (danger ≥ 9). Empty plans skip confirmation. Each CLI `--apply` scans again. Supply `--expect-digest` to require a match with an earlier preview. When actions run, apply JSON includes per-action `results` and, unless aborted by a fatal error, `summary` (with `home_volume` when measured).
- Prefer Trash-first filesystem commands over `--shred`, `trash-empty --apply`, or permanent command-based cleanups (`clean docker`, `clean simulators`) unless permanent removal is explicitly requested.

**Review a plan across CLI invocations.** A successful `clean`, `purge` or
`free` JSON preview with actionable findings includes `plan_digest`. For
example, review `devtrim purge --json`, then supply the reviewed value to
`devtrim purge --apply --expect-digest <SHA256>` with the same roots and
options. A changed action list, file identity, danger score or byte estimate
stops the apply before confirmation. The digest has no expiry and grants no
permission. Do not replace it with a newly fetched digest on a mismatch.

**Pause cleanup in one checkout.** Create an empty file named
`DISK_SPACE_KEEP` at the Git repository or linked worktree root. This convention
comes from [hostctl](https://github.com/Git-on-my-level/hostctl). While the
entry exists, devtrim skips that checkout’s `node_modules` and build artifacts,
even when an agent is paused with no running process. Each category checks
again during apply. The submodules the checkout records are paused with it, at
any depth. Other worktrees, and repositories that only happen to lie inside it,
have their own roots. The marker does not cover unrelated categories or other
cleanup tools.
Remove your marker when you are ready to resume project cleanup.

`devtrim explain <PATH>` and MCP `explain_path` report the marker that pauses a
path under `protected.project_keep` (its path or `null`).

`devtrim explain <PATH>` answers why a path is or is not offered: whether
built-in protection or a `protect` entry refuses it (and which rule), and every
finding from one fresh, read-only scan whose target is the path, holds it or
lies inside it. When nothing offers it, it says so and names the scan roots if
the path lies outside all of them. It never applies and exits nonzero when the
scan had errors.

`purge` is the project view of two existing categories, not a new authority:
stale `node_modules` and corroborated build artifacts in one plan, ordered by
project with the largest first. Each finding keeps its category's staleness and
build-liveness gates and is applied by that category, which reasserts its exact
shape. Like Mole's `mo purge`, it skips a directory holding files its
repository tracks, and a build directory holding a Solana program keypair or a
nested Git repository. Unlike `mo purge`, it never
matches ambiguous names such as `build`, `dist`, or `coverage`, never deletes
permanently unless you pass `--shred`, and never touches a repository with
recent Git activity. A project with no repository of its own is never judged
by an enclosing repository at or above your home folder, such as dotfiles
kept as a repository at `~`.

`purge`, `clean node-modules`, `clean artifacts`, `largest`, `worktrees`, and the
project portions of `scan` and `clean leftovers` search the scan roots. By
default, devtrim checks the following folders if they exist under your home directory:
`~/dev`, `~/Developer`, `~/Development`, `~/Projects`, `~/Code`, `~/GitHub`,
`~/Repos`, `~/Workspace`, `~/www`, `~/.codex/worktrees`, `~/.t3/worktrees`,
`~/.local/share/opencode/worktree`, `~/.windsurf/worktrees` and
`~/.cursor/worktrees`. Claude Code
puts its worktrees inside the repository (`.claude/worktrees/`), which the
repository's own root already covers. `--root` or `roots` in the config replaces
the defaults. You can explicitly include your home directory. A root only says
where to look; roots at or below `.git`, or below `node_modules` (in any ASCII
case), are excluded from both project cleanup categories, including explicit
and configured roots. A root exactly at a top-level `node_modules` install
may offer that install, never nested installs. Each project cleanup finding still needs a corroborated name, Git owner
and evidence of staleness. Folders macOS guards with a privacy prompt (Desktop,
Documents, Downloads), cloud storage, and `~/Library` stay out unless you name
them. Every human preview of these commands begins with an `info scan roots:`
line naming the roots, where they came from, and how to change them, so an empty
result never reads as a clean machine when devtrim looked in one place. The skip
notes name what is holding findings back: the activity window, the
repositories where a build process is running, and repositories that cannot be
judged yet — a linked worktree whose repository is gone, or a repository
created with `git init` and not yet committed to.

A `node_modules` counts as an install only when the `package.json` it was
installed from sits beside it, because only that manifest lets a later install
recreate it. React Native copies package images into
`<App>.app/assets/node_modules`, so every archived or unpacked iOS build holds a
`node_modules` with no manifest, and removing it would break the bundle's
signature; a packaged tool such as corepack's pnpm ships its dependencies in
`dist/node_modules` the same way. Neither is offered, and apply refuses one.

A `node_modules` inside a repository's own build output — Next.js
`output: 'standalone'` copies one into `.next/standalone` — belongs to that
output, which is offered or kept whole; it is never a finding of its own, so one
plan never counts the same bytes twice, and apply refuses one. When that output
is kept — it holds a tracked file, a keypair, or a repository — the
`node_modules` inside stays with it. The walk never enters build output below a
scan root, which also keeps a stale repository left inside a Cargo `target` out
of the plan; like the roots themselves, that bounds where devtrim looks rather
than what apply may remove.

`clean artifacts` deletes a directory only when its name is on a closed list
**and** its ecosystem corroborates it — `target` next to `Cargo.toml`, `.venv`
containing `pyvenv.cfg`, `Pods` next to `Podfile`, `.next` next to
`package.json`, Android's native build folder `.cxx` next to `build.gradle`,
`.terragrunt-cache` next to `terragrunt.hcl`, Nuxt's `.output` next to
`nuxt.config.*`, a valid `CACHEDIR.TAG` signature, and so on (the Python tool caches
`__pycache__`, `.pytest_cache`, `.mypy_cache` and `.ruff_cache` are matched by name
alone, since no other tool writes them) — inside a Git repo
whose last activity is conclusively stale. Ambiguous names such as `build`,
`dist`, `vendor`, `bin`, and `obj` are deliberately never matched, and the
scanner/apply owner refuse artifacts below every ASCII-case variant of
`node_modules`. A directory holding any file its repository tracks is part of
the repository, not build output — CocoaPods recommends committing `Pods` — so
neither `artifacts` nor `node-modules` offers one. `artifacts` also never offers
a tree holding a Git repository anywhere below its root — a SwiftPM `.build`
keeps its dependencies as Git clones — nor one holding an entry named
`*-keypair.json`: `cargo build-sbf`, which
`anchor build` runs, writes a Solana program's keypair into `target/deploy`
once, and a rebuild after removal mints a different program address. Both
checks run again at apply. A tree holding Terraform state (`*.tfstate`) is never offered either:
Terraform's local backend writes it into the working directory Terragrunt
runs it in, inside `.terragrunt-cache`, and nothing regenerates it.

`clean installers` considers only direct children of `Downloads` and `Desktop`
whose extension is on a closed list (`dmg`, `pkg`, `mpkg`, `iso`, `xip`) and
which have been untouched for longer than the configured retention window
(`retain_days`). Age is the file's modification time, so a copy that preserves
it — a Finder copy from another disk, for example — counts as old immediately;
the preview shows the age it judged. Scanning is deliberately non-recursive,
because those directories routinely hold extracted project trees whose bundled
installers are not loose clutter. Formats that can carry source or user data,
such as `zip` and `tar`, are never matched. Apply re-checks the whole shape and
refuses symlinks and any target outside those two directories.

`clean agents` checks standalone releases separately from caches and history.
It can offer older Codex releases for removal. Superseded Claude Code releases
are informational only. *Regenerable caches* — the Claude Code metadata cache, the Codex
catalog cache, the Pi web-search cache, the OpenCode cache — are exact paths
their owner rebuilds on demand, so they are offered unconditionally at a low
danger score. *Session history* — Claude Code shell snapshots; Codex shell
snapshots, session and archived-session trees — is **not regenerable**, so a
child is offered only once the newest regular file anywhere in its subtree is
older than the configured retention window (`retain_days`), its note says the
content does not come back, and its danger score reflects that. Codex nests
sessions as `<year>/<month>/<day>`, so the day directory is the unit; waiting
for a whole year to go stale would never offer the current one. Authentication
material (`auth.json`, `.credentials.json`), configuration, memories, skills,
agent definitions, installed plugins and the `.claude.json` backup copies are on
neither list and are never candidates. Apply reasserts the full shape — tier
membership, exact depth below the configured root, no symlink, and the age gate
re-read from disk — so a session resumed after preview falls out of the plan.
Agent *scratch worktrees* are a different question and stay where they were:
`clean leftovers` lists them for review and never deletes them, because a
worktree's staleness cannot be proven from its name. It also lists the folders
inside a repository's top-level `.scratch` when Git ignores that folder and
tracks nothing in it, labelling a linked worktree there as one, and the
temporary files an interrupted fetch or repack leaves in `.git/objects/pack`,
one row per file with its size and last write. It reports `.supergoal/evidence`
and `.supergoal/perf` for manual review. It also checks the model stores at
`~/.ollama/models` and `~/.lmstudio/models` independently of scan roots.

`devtrim worktrees` shows where linked worktrees take space. For repositories
that may have linked worktrees, it runs `git worktree list --porcelain -z`
through its hardened Git invocation and shows the branch or detached HEAD
and any lock or prune reason. A detached HEAD also shows how many of its commits are unreachable from any
branch, tag, or remote-tracking branch, since removing that worktree drops its `HEAD` and reflog (leaving them unreferenced unless another worktree or custom ref holds them). A listed path is the repository's claim, so it is measured only
when it is a real directory inside a scan root whose `.git` file leads back to
that repository; the main worktree is listed unsized. Sizes follow no link,
stay on one device, never count a nested worktree twice, and are lower bounds
when entries cannot be read; such a row stays listed and the run exits 1. The report never says safe, stale or removable
and adds no deletion authority; `git worktree remove` runs the repository's
configured programs, so use it only where you trust the repository. The manual's
[Keeping worktrees small](MANUAL.html#recipes) recipe covers sparse checkouts,
per-worktree installs and APFS clones.

`clean agents` also offers older Codex standalone releases when the installer lock
is available, `current` resolves to a verified package, and each candidate is a
direct child with Codex's versioned package manifest, required executable files,
and only resource names checked against the audited 0.156.1 bundle. A voice
manifest is required; packages without one stay untouched. Voice files
and the main executable must match the manifest's SHA-256 digests. This follows
the [standalone installer's package checks](https://github.com/openai/codex/blob/0a2eb4696c26ac33204bcd255721ab30220a4774/scripts/install/install.sh). A
release with the same or a newer major/minor/patch version is kept. Apply checks
the installer lock, current target, and package shape again. A release one of
your running processes executes is skipped; apply asks again for each release.
This reduces interruption risk for an agent started before an upgrade, but
other users' processes are not seen and a process can start after the check.
Trash is the default; moving releases there reduces
`~/.codex` but does not reclaim physical disk space until Trash is emptied.
If the lock or current package cannot be verified, the preview shows a read-only
refusal, exits nonzero, and still lists eligible caches and stale history. An
invalid older candidate is omitted without an error and left in place. Package
checks cannot prove that a modified voice manifest still describes only vendor
files, or that a nonempty executable reports the manifest's version. Inspect a
release before permanently shredding it.

Two of those rules exist because the obvious design was wrong. A shell snapshot
is *not* a cache: Claude Code writes one per session and sources that exact file
on every later shell call, and nothing rewrites it if it disappears — so it sits
in the age-gated tier. Age is the right signal there because Claude Code sweeps
the same directory itself once an entry passes its own retention period.

And `~/.claude/projects` is not a root at all. It holds Claude Code auto memory
at `<project>/memory/`, keyed by repository root while the transcripts beside it
are keyed by working directory — and since v2.1.248 Claude Code retains a
transcript originating in Claude Desktop or Cowork at any age, with nothing in
the filename to distinguish one. File age is therefore not evidence that
anything under that root is finished with, and identifying the exception would
mean reading transcript contents. It returned 0.00 GB on the machine this was
built against, so the honest trade was to leave it alone.

`clean caches` also reaches a closed list of exact `~/Library/Caches`
subdirectories — Playwright browsers, the VS Code HTTP cache and its Squirrel
update staging, SwiftPM, pip, pnpm, Go, CocoaPods, TypeScript, mise and Yarn
Classic. For Poetry only `pypoetry/cache/repositories` and `pypoetry/artifacts`
are eligible. The protection boundary also recognizes exact managed paths for
Homebrew, Xcode and toolchains. The rest of `~/Library` stays protected.

Homebrew's cache, found through `brew --cache`, is offered whole unless it is
the standard `~/Library/Caches/Homebrew` and holds a Git clone Homebrew keeps for a Git-sourced formula (`<name>--git`).
devtrim never removes a repository, so such a cache is offered as its other
direct children — `downloads`, `api`, `Cask`, and so on — and the clones stay;
links Homebrew left at the top are left for `brew cleanup`.

Two boundaries inside that are worth stating, because a shorter list would
over-claim. The pnpm entry is offered only as its metadata folders, the ones
`pnpm cache delete` removes, never its `dlx` installs, which a running
`pnpm dlx` command loads, and never the content-addressable store at
`~/Library/pnpm/store` that installed `node_modules` trees hard-link into.
npm's cache is offered only as `_cacache`, what `npm cache clean --force`
removes; its `_npx` installs, which a running npx tool such as an editor's
language server loads, stay. No other cache is offered while it holds npm's
or pnpm's cache folder, even linked there, or lies inside one, and neither is
npm's store or pnpm's metadata while it holds the other's. And editor *logs* and application data are not covered at all: VS Code
keeps its logs, `CachedData` and webview caches under `~/Library/Application
Support/Code`, and JetBrains keeps logs under `~/Library/Logs` — both outside
`~/Library/Caches`, both mixed in with real user state, and neither reachable
without a second carve-out this release does not make. `~/Library/Caches/JetBrains`
is excluded for a stronger reason: on macOS that is the IDE *system directory*,
and each product subdirectory holds `LocalHistory`, the per-file change history
the IDE keeps for files Git never saw. Nothing regenerates it.

`analyze` is navigation, never deletion, and that boundary is deliberate. Every
cleanup category binds deletion to structural corroboration — a `target` beside
`Cargo.toml`, a `.venv` containing `pyvenv.cfg` — and an explorer that deleted
whatever the cursor was on would swap that evidence for the operator's aim. It
measures on a worker thread and streams results in, so a directory that takes
minutes to size never freezes the screen; leaving a directory cancels its walk.
Symlinks are reported at their own size rather than followed, a different device
is never measured or entered, and a size with an unreadable part is a lower
bound, marked `+`. A lower bound is a partial result, so `analyze --json`
lists each one in `errors` and exits nonzero, as quitting the explorer does.

Each folder in the explorer names the chain below it that holds most of its
space — `mostly in app/node_modules/ · 77%`, where each step holds at least half
of the one above — and `m` goes straight to its end. The chain stops at a
Git repository, a `node_modules` install or a bundle such as an `.app` rather
than splitting it, and reads as a lower bound when part of it was unreadable. `v`
runs one fresh read-only scan with your roots and marks each entry by the
findings `devtrim explain` uses: `OFFERED` (the command and whether it moves to
the Trash), `HOLDS n` (a folder holding n offered entries), `IN OFFER` (inside an
offered target), `PROTECTED` (with the rule) or `NOT OFFERED` (outside the scan
roots and every finding); an entry inside the roots that nothing offers has no
tag. `f` then hides the entries no offer reaches, and quitting while the
verdicts still load exits 130. None of it grants deletion: the command a verdict names is the way to act on it.

`status` reads machine vitals through fixed-argv system tools and reports a
health score that **names every input it could not read** rather than scoring
over the gap. Memory used is stated as `active + wired + compressed`: counting
macOS's reclaimable inactive pages as used reports a healthy machine at 96%.

### Application storage without cleanup

`devtrim app-storage` measures four known WhatsApp Group Containers using
metadata only: media, the ChatStorage database and WAL/SHM files, and other data.
It never reads messages or decides which attachments are duplicates or disposable.
`devtrim app-storage --root ~/Movies` also discovers saved `.screenstudio`
projects under that explicit root; default/configured project roots are not
searched. Screen Studio allows custom project locations, so an empty report
does not establish absence elsewhere. Saved projects are source data, not cache.

The report rejects every mutation flag and preserves existing journals. Both
inventories refuse linked roots/ancestors and skip links and other devices.
Screen Studio discovery and bundle measurement also skip Git metadata, dependency/build
trees, virtual environments, `.cache` and packaged apps/frameworks/photo libraries/
archives. Its scope row names these exclusions. At most 100 bundles keep individual
detail; an aggregate retains omitted measured bytes. Errors are bounded, disclosed
and return nonzero. Sizes count each physical file once across the report,
including hard links and aliases of overlapping roots; APFS clones count in full
though they share blocks. It is a live snapshot, never deletion authority.

### HTML disk map

`devtrim dashboard` generates a local HTML snapshot of your home folder and
opens it in your default browser. Supply a directory to map that folder instead:

```bash
devtrim dashboard ~/dev
devtrim dashboard ~/dev --output disk-map.html --no-open
```

The light dashboard combines an interactive treemap, folder breadcrumbs,
searchable details and cleanup previews. It works offline without a server,
external fonts or uploaded data. The generated file contains local paths and
sizes; keep it private when sharing files. Output files are private and an
explicit `--output` refuses an existing file or symlink.

Available disk space comes from the selected folder's filesystem. Mapped sizes
are the blocks files hold on disk, each hard-linked file counted once, as `du`
counts them; APFS clones count in full though they share blocks. Unreadable content is disclosed as a
partial lower bound; the command still saves the useful report and exits nonzero.
Symlinks are measured at their own size, and other filesystems are not traversed.
The overview retains up to six levels and 10,000 entries. Detail beyond that
limit is summarized; its measured bytes stay in the totals. Search covers the
retained overview. Generate a new report rooted at a folder for a closer view.

The dashboard never deletes. Cleanup previews come from the existing categories
and keep their configured project roots; mapping your home does not authorize
cleanup across it. Copied commands start a fresh CLI preview, where you review
the current findings before any apply. The HTML is a snapshot, so rerun the
command to refresh it. `--no-open` saves the report without starting a browser.
Copied root-scanning previews preserve explicit `--root` overrides. Roots are
quoted as data; control-character quoting requires zsh, Bash or a POSIX.1-2024
shell. If a resolved root cannot be represented faithfully, the report explains
why a copy command is unavailable. It never substitutes a lossy display path.

### Local data and removal

devtrim has no account, backend or telemetry store. It creates local reports
and an apply journal. You can also record growth samples. Copies you export
or share have their own lifetime.

| Data | Location and retention |
| --- | --- |
| HTML disk maps | The path printed by `dashboard`, or your explicit `--output`. The default is `devtrim-dashboard-<random>.html` in the operating system's temporary directory. devtrim does not expire reports; temporary-directory cleanup is controlled by the OS. |
| Apply history | `~/.local/state/devtrim/journal.jsonl`, or `<XDG_STATE_HOME>/devtrim/journal.jsonl` when `XDG_STATE_HOME` is absolute. Rotation starts at 10 MiB and retains `.1`, `.2` and `.3`; this is size-based, not a time-to-erasure guarantee. `journal.lock` in the same directory coordinates access. |
| Growth samples | `growth --record` keeps the newest 720 samples in `snapshots.jsonl` beside the journal. `snapshots.lock` coordinates access. |
| Exported output | Your chosen files for redirected JSON, `history`, terminal logs, screenshots or copied commands. devtrim does not track or expire these copies. |

Reports and history can contain local paths, names, sizes, commands and errors.
To remove them, first let every apply and growth recording finish and
exit the TUI. Locate the exact report/export files and, if you choose to discard
history, the current journal, its retained generations and any growth samples. Remove only
those files you own, using your file manager; do not remove or replace a lock
while another devtrim process may use it. Removing the journal loses its audit
trail and the ownership evidence used by `trash-empty --only-devtrim`: older
Trash items can no longer be recognized through the deleted records.

Separately remove copies you chose to keep in backups, cloud storage, messages,
logs or other exports, following each location's retention and restore policy.
Restoring a backup can restore the data. Moving a report to Trash leaves it on
disk until you decide to empty it; deleting a file is not a guarantee of physical
erasure from SSDs, snapshots or backups. There is no backend deletion request
for devtrim to process. Keep any history needed for an ongoing investigation.

## Where devtrim stops, and why

Other Mac cleaners delete more. These boundaries are choices with reasons:

- **`uninstall` reports; it does not remove.** It resolves an app's bundle
  identifier and lists the paths macOS keys by it — the hard part — but it is a
  conservative report, not an inventory: an app storing data under a product
  name is invisible to it, as Visual Studio Code's `~/Library/Application
  Support/Code` is. It does not delete because `is_protected` refuses
  `/Applications` and everything under `~/Library` outside a closed allowlist
  of developer-managed paths, and widening that would weaken every command,
  not just this one.
- **`optimize` is three tasks, not twenty-two.** Rebuilding a Spotlight index,
  running the periodic scripts and purging memory all need root and cost more
  than they return. A DNS flush is absent too: on modern macOS the resolver
  cache lives in `mDNSResponder`, so `dscacheutil -flushcache` would report
  success without clearing what it names. `--apply` requires an explicit
  `--task`, because one confirmation must not cover unrelated work.
- **`analyze` never deletes.** Navigation and deletion authority stay separate:
  every cleanup category binds deletion to structural corroboration, and an
  explorer that removed the highlighted path would replace that with your aim.
- **No Dock or login-item surgery, and no "speed up your Mac" claims.** devtrim
  measures and trims; it does not tune.

`clean docker` also reports the host-side VM disk image for OrbStack and Docker
Desktop, as a report-only finding that is never actionable. `docker system df`
measures space *inside* the guest, while the host pays for a sparse image that a
prune shrinks only once the runtime returns the freed blocks — OrbStack documents
that as automatic and Docker Desktop as taking seconds, but neither is
guaranteed, so scan again to measure what came back. The build-cache estimate is
"up to" the full cache size when no record is in use, because `builder prune -a`
also removes cache shared with images that Docker does not count as reclaimable,
and otherwise "at least" the reclaimable figure. The VM image finding is measured in allocated blocks rather
than logical length, and it is shown when `docker` is not installed at all.
When `docker` is installed but its daemon is down, the category fails — a
silently shorter plan would read as nothing to reclaim — and its error names
the image and its size, which is the one state where the cost is invisible to
`docker` and still present.

`clean caches` offers Gradle's `caches` and `wrapper/dists` under
`GRADLE_USER_HOME` (default `~/.gradle`), never that folder itself, which holds
`gradle.properties` and `init.d`, and only when each folder holds what Gradle
writes there (`caches/modules-2`, or a `gradle-<version>-bin`/`-all`
distribution) and the Gradle home is not inside a Git repository:
`GRADLE_USER_HOME` alone never makes a folder a cache. Gradle locks those files only among its own
processes, so while a Gradle daemon, build or Wrapper runs they are left out of
the preview, and apply refuses them if Gradle started after it; `gradle --stop`
ends the daemons. For `java` processes, `devtrim` checks `-jar` only among JVM
options before the main class, `--`, or `-m`/`--module` (so an application's own
`-jar` flag does not fail the probe; known value-taking JVM flags including
`--enable-native-access` consume their value, `--disable-@files` is recognized
as boolean, unlisted `--long-option` flags without `=` skip one non-flag token,
and when an unexpanded `@argfile` appears before `--disable-@files`, visible
`-jar` flags after it are still scanned conservatively). The Go module cache is the folder `go env GOMODCACHE` reports,
offered only when it lies inside the home folder and holds Go's
`cache/download`. Go keeps that cache read-only, so a move to the Trash works
but `--shred` refuses it whole rather than stopping half-way. Once it is in the
Trash, `devtrim trash-empty` purges it: that confirmed purge gives a read-only
folder you own its owner's write permission just before emptying it. `go clean
-modcache` is Go's own way to delete it in place.

`clean toolchains` keeps every toolchain swiftly installed. swiftly, the
installer swift.org recommends on macOS, selects the toolchain in use through
`~/.swiftly/config.json` (or `$SWIFTLY_HOME_DIR/config.json`) rather than a
symlink, so each toolchain it lists, and the one it has in use, is shown as a
report-only finding naming `swiftly uninstall <version>`, swiftly's own way to
remove it, and apply reads the configuration again. A configuration that cannot
be read, parsed or mapped to toolchain folders withholds the whole category
with an error.

`trash-empty` previews each current top-level Trash item as an exact target.
`--apply` scans again. In an interactive run, review that fresh list before
typing the confirmation. `--yolo` skips the prompt, so a newly trashed item
can be purged without a second review. The
`--confirm=<gb>` check sums the current plan's actionable bytes, divides by
2³⁰ and rounds down. It accepts an integer within ±2 of that value. Excluded
items do not count. Anything moved to Trash after confirmation remains.

The Trash is shared with every other program and session, so `--only-devtrim`
lists entries that match devtrim's recorded moves. Since 0.17.1 it is preview-only and
refuses `--apply`: the journal cannot prove that the move which set an entry's
recorded time was devtrim's own, and a permanent purge needs that proof. Each move to the Trash
journals the item's device, inode and birth time, which survive the move while
the Trash renames the item at will, and the entry's status-change time read
just after the move, which any later rename changes; only a Trash item matching
both is offered, so an item restored and trashed again, a file with another
name (a hard link), and items moved before 0.17.1 stay. Everything else stays and is counted in a note; an apply
journal that cannot be read whole blocks this preview and offers
nothing, because the record that tells an item apart could be the one missed.
Ownership reads every retained generation (current plus three rotated files),
independently of `history`'s 1,000-entry display limit. Malformed or unreadable
records, records over 64 KiB, or a snapshot above 42,205,188 bytes (about
40.25 MiB) block the entire narrowed preview. Records already rotated out are
not recoverable ownership evidence.
A direct item named as an ASCII-case variant of `.git` is warned about and left
in Trash instead of blocking the other exact items.

The TUI offers the same scanners and apply owners behind a keyboard interface:
arrow keys or `j`/`k` navigate, `Enter` previews, `a` starts confirmation, `s`
switches an already-previewed Trash action to permanent mode and back, and `r`
rescans. The home lists every operation on one row with its key and what it
does, and its first line shows the home volume's free space and how many local
APFS snapshots the volume keeps, since a snapshot holds space no scan can see.
Scan everything ends on the home: a headline names the total it found, the
largest category that moves to the Trash and how many categories failed, every
row names what its last scan offered, and the highlight lands on that largest
category, so `Enter` previews it; a PERMANENT or read-only operation is never
picked, however large. `v` opens the scan's full read-only report, every
finding, note and failure included, until an apply changes what it measured;
`1` scans again. Where APFS
clones share blocks, the size is a range from what it frees at least to what it
holds, such as `1.9–21.8 GB`, and a category changed by an apply asks for a
rescan instead of showing a stale size. Findings name what brings a target back
when there is evidence for it (`comes back with: cargo build`). `Esc` goes back one screen: a confirmation or the full detail view
returns to the results, the results, an apply outcome or a failure return to
the menu, and on the menu `Esc` quits.
A scan or apply runs while the screen stays live and counts the seconds it has
taken, since measuring a large tree can take minutes on a loaded machine. Scan
everything lists the ten categories as each finishes, with its size, or why it
failed; an apply shows the item it is on and how many items and bytes are done.
During an apply `x` stops after the current item or command: what is in progress
finishes, nothing later is attempted or journaled, and the outcome counts what
was not attempted. During a
scan `q` or Ctrl-C stops it and quits, killing every command it started; during
an apply no key quits until it returns, because quitting could leave a target
half removed. A SIGINT, SIGTERM or SIGHUP, whenever it arrives, restores the terminal
and kills every command devtrim started, exiting 130, 143 or 129. A category that
failed to scan, such as one whose liveness probe did not answer, is counted in
the results title and named in the status line, and `r` retries it, from the
failure screen too.
A preview lists one finding per line: its size, name and path, then its danger
and what applying it does, which stay whole at the end of the row however long
the name or path. A detail pane grows to show the highlighted one whole; a terminal too short to hold it says how many lines it
hides, and `Enter` shows the finding in full in a view that scrolls, where no
key changes the plan and `Esc` returns to it. `?` lists every key, whole even at
the minimum size.
Each operation on the home ends with what it does, and the status line
describes the highlighted one: `read-only` reports and never changes anything,
`to Trash` changes nothing until you press `a` and approve, then moves what you
kept selected to the Trash, and `PERMANENT` deletes for good after its own
confirmation. The Scan everything report is read-only, so its selection
and apply keys do not act there; they name the category view that can act on
the highlighted finding, such as "b, then 2 (caches)". Inside a category view,
`Space` leaves the highlighted finding out of the plan or adds it back and `A`
toggles every finding between selected and left out; everything starts
selected, so the footer reads "A none" until something is left out and
"A all" after. A key that cannot act on the highlighted row says why in the
status line instead of doing nothing. The confirmation then covers exactly the
selected findings and says how many that is and how many were left out, so
leaving out a critical item can lower a typed-size confirmation to y/N. Selection only narrows what was previewed, and changing it
after confirming discards that confirmation. `p` opens the project purge view.
Results show retained scanner warnings as rows after the findings; outcomes
scroll with arrows or `j`/`k`, including partial-apply errors. Risk labels are written as text as well as
color. Below 64×18, the interface blocks operation input and asks you to resize;
only quit remains available. The interface requires an
interactive stdin and stdout; bare `devtrim` prints help and exits nonzero when
piped, while automation continues to use explicit subcommands and `--json`.

TUI confirmation is deliberately separate from CLI bypass flags. `devtrim tui`
rejects `--apply`, `-y`, `--yolo`, `--shred`, and `--json`; ordinary actions
require `y`, critical plans require their displayed numeric size, and Trash
purge requires the exact phrase `PURGE <gb>`. The confirmation comes after the
exact preview and before authorization. It leads with what the plan does and
whether it can be undone: a plan holding any permanent item says it cannot,
and a Trash-only plan says it is recoverable from the Trash until the Trash is
emptied. The data-loss warning follows, for every plan.

`-y` acknowledges the data-loss warning and bypasses normal y/N prompts;
critical plans still require typed confirmation. `--yolo` acknowledges the
risk and skips interactive prompts, but it never bypasses operation-specific
acknowledgments such as `trash-empty --confirm=<gb>` or adds an operation that
was absent from the preview.

Localized scan failures remain visible and non-actionable in the TUI and make
its eventual exit nonzero; a later successful scan does not clear that failure.
devtrim asks macOS which builds are running and where, at preview and again
before each removal, and an answer it does not get refuses. It sees only your
own processes, so a build another user (root, say) runs inside your repository
is not seen.

`status` uses the Data volume when layout inspection finds its directory.
A failed or malformed Data metric stays unavailable with a reason and nonzero
status. Root-filesystem fallback requires a positively absent Data layout;
an unreadable or non-directory layout is unavailable.

## Config — `~/.config/devtrim.toml`

```toml
roots = ["~/dev", "~/sandbox"]    # scan roots (default: the project folders above that exist)
active_days = 30                  # project build output: repos with newer Git activity are active (0 means 1)
retain_days = 30                  # agent history and installers: offered only after this many days untouched
protect = ["~/dev/keep"]          # never delete these paths or their children
codex_homes = ["~/.codex-work"]   # more Codex homes, judged by `agents` like ~/.codex
```

The file must be a regular file owned by you or by root, and only its owner may
be able to change it: a config its group or others can write, or one an
extended ACL grants access to, is refused; check its contents, then fix it
(`chmod go-w ~/.config/devtrim.toml`; for an ACL, `ls -le` lists the entries and
`chmod -a# <index> ~/.config/devtrim.toml` removes the granting one, leaving
any deny entry in place). A config on a volume mounted to ignore ownership is
refused too.

`codex_homes` names additional Codex homes, folders Codex uses as its
`CODEX_HOME`, for example one per account. `clean agents` applies every Codex
entry to each of them exactly as to `~/.codex`: the catalog cache, the shell
snapshots, session and archived-session history, and older standalone
releases, at scan and again at apply, each finding labelled with its home.
Nothing is inferred from a folder's name, so a home not listed is never
touched. An entry must expand to an absolute path naming a real directory inside
the home folder, reached through no link, that is neither `~/.codex` (by
spelling or as the same folder) nor inside or around it or another entry;
anything else, or a value that is not a list of strings, is a configuration
error and the command refuses to run.

`protect` entries expand `~`, must be absolute, and are enforced deny-only at
the single deletion sink — a protected target is refused even if a scanner
offers it, and previews filter it out with a diagnostic. Relative or malformed
entries are an error, never silently ignored; an entry that does not resolve to
an existing path warns loudly. Matching is Unicode-normalization-insensitive
(NFC config text protects an NFD on-disk name) and ASCII-case-insensitive,
symlinked entries also protect their resolved location, and deleting an
ancestor of a protected entry is refused too.

There are two windows because they answer different questions. `active_days`
decides when a repository's regenerable output — `node_modules`, build artifacts
— is offered: a repository is active when its HEAD commit or its newest HEAD
reflog entry is inside it. A shorter window frees more sooner, at the cost of
reinstalling or rebuilding a project you return to, and it cannot see edits you
have not committed, so keep it longer than the gap between your commits on a
project you are still working on. A build or dev server whose working directory
is in the repository protects it at any window, when its process name is one
devtrim recognizes (`node`, `cargo`, `python3`, `go`, and the like). The reflog
is what a clone, checkout, or pull writes, so an old project cloned today —
whose dependencies were just installed — is not offered; a repository with
reflogs disabled is judged by its commit date. `retain_days` decides when files
nothing can regenerate — agent session history and installer archives — are
offered. Unset, it is `active_days` or 30, whichever is longer, so lowering
`active_days` to free build output never shortens how long those are kept.

Explicit `--root` flags replace configured roots, which replace the default
project folders. Existing roots are resolved before preview; an explicit root
that does not exist is warned about instead of silently scanning nothing, a bare
`~` names the home folder, an explicit root that is the home folder or contains
it is scanned with a warning, a
default folder that is absent is simply not scanned, and one that cannot be
resolved or read, or that links to the home folder or above it, is skipped with
a warning. Two names for one folder are
scanned once. An unreadable, malformed, or unknown config field is an error;
devtrim never silently falls back to another root.

## JSON contract

The CLI writes one compact JSON document followed by a newline. The example below
shows the cleanup envelope with indentation for readability.

MCP returns both `structuredContent` and equivalent compact JSON text by default.
Use `devtrim mcp --structured-only` only with a host that reads the structured
field. It sends `content: []` on success and keeps error text. The flag grants
no permission to apply a plan. A `list_findings` request with a `category` now
scans just that category and reports errors from that scope. Unknown categories
return an error. Omit the filter for all ten categories.

```json
{
  "operation": "caches",
  "applied": false,
  "findings": [],
  "errors": []
}
```

`applied` is true once the apply phase has started, even when every target is then refused; it is false for a preview and for an apply refused before it starts — a declined confirmation, a missing consent flag, or a journal that cannot be opened for writing, which is checked even when the plan has nothing to apply. Applied commands additionally include `summary` (absent when the apply stopped with an error) and `results`: one entry per actionable finding, in plan order, `{"finding": <index into findings>, "path": …, "status": "ok" | "error" | "not_attempted", "error": …}`. `ok` and `error` repeat the result the journal recorded for that exact target or command; `not_attempted` is a finding the category refused before journaling it — uv busy with its cache, a failed recheck, a preflight that stopped the plan — or never reached, and its reason, when there is one, is in `errors`. If a target fails, the summary still records the work that succeeded, `errors` names each failure, and the process exits nonzero; `caches`, `agents`, `trash-empty`, `xcode`, `installers`, `toolchains`, `simulators`, `artifacts`, and `node-modules` continue past a refused item — `artifacts` and `node-modules` after a preflight of every finding, which stops the whole plan untouched when a probe or recheck fails — the other categories stop at their first failure, and `purge` runs its `node-modules` and `artifacts` halves independently. Each action is typed (`trash`, `shred`, `command`, `info`, or `none`) rather than encoded as a shell string. `summary.bytes_trashed_estimate` is the part of `bytes_freed_estimate` that was moved to Trash and is still on disk until the Trash is emptied. `summary.home_volume` is the home volume's free space read around the mutation, `{"free_before", "free_after", "gained_bytes"}` (signed), or `{"error"}` when it could not be read; an actionable apply that returns a summary includes this observation even if no item succeeded. Findings from `node-modules`, `artifacts`, and `purge` carry `project`, the repository that owns the target — for grouping only, never deletion authority.

`devtrim history --json` emits its own single document —
`{"operation":"history","entries":[…],"truncated":false,"errors":[…]}` — where
each entry is a journal record with numeric `ts`, `phase`, `op`, `action`, and
either `target` or the exact `argv`. The newest 20 entries are shown unless
`--limit` says otherwise (up to 1,000); `truncated` is true when older entries
exist, and the human list ends by saying so. `completions` and `manpage` have no JSON form and return
the standard error envelope when `--json` is passed.

`devtrim status --json` is also its own single document: a vitals report with
`uptime_seconds`, `load_average`, `cpu_count`, `memory`, `disk`, `battery`,
`thermal`, `network`, `top_processes`, `health` (`score` and the
`missing_inputs` it was computed without), and `unavailable` — one reason per
metric that could not be read. Unread optional metrics are `null`. A failed
process probe leaves `top_processes` empty and adds a reason to `unavailable`.
The process exits nonzero whenever `unavailable` is not empty. `status --watch`
is interactive and rejects `--json`.

`devtrim disk --json` emits
`{"operation":"disk","available_bytes":…,"total_bytes":…,"warn_below_bytes":…|null,"below":bool,"errors":[]}`;
an unreadable volume uses the standard error envelope with exit 1.
`devtrim explain <PATH> --json` emits
`{"operation":"explain","path":…,"protected":{"builtin":bool,"config":entry|null,"project_keep":marker|null},"findings":[…],"errors":[…]}`.

`devtrim dashboard --json --no-open` emits its snapshot metadata: `root`,
`output_file`, `inventory`, `coverage`, `volume`, `recommendations` and `errors`,
with `schema_version: 1`. Volume metrics are nullable with a reason; coverage
discloses partial lower bounds and summarized detail. A recommendation category
has `preview_command` or a null command with `preview_unavailable` explaining
why. Startup/argument failures use the standard error envelope. `--json` alone
does not suppress opening the browser; use `--no-open` for automation.

### For agents

devtrim is built to be operated by automation and AI agents without ambiguity:
every `--json` invocation emits exactly one JSON document, actions are typed rather than
parsed from display strings, partial failure exits nonzero with earlier work
reported, and CLI cleanup requires `--apply`. Non-interactive actionable plans
also require explicit consent flags. An agent can audit journaled attempts with
`devtrim history --json`. Nothing devtrim does depends on parsing human-facing
output.

## Safety model

| Layer | Rule |
|---|---|
| Preview | CLI cleanup and maintenance require `--apply` |
| Candidate set | apply uses exact previewed findings |
| Category authority | Xcode and toolchain apply reassert exact direct-child targets, and a DerivedData folder holding Swift package checkouts only its directories but `SourcePackages`; `node_modules` apply reasserts its scanner's leaf and ancestor rules |
| Trash | recoverable by default; permanent mode is explicit |
| Danger gate | maximum finding score plus aggregate estimated bytes on disk |
| TUI consent | approval capability must match the current preview, its selection, and the danger requirement of the selected findings; selection can only narrow the preview |
| Target identity | exact internal `PathBuf` plus preview-time device/inode; display text is never parsed back into authority |
| Anchored deletion | the sink verifies identity through an open parent-directory handle; permanent deletion continues through that handle and drift refuses |
| Deletion sink | only `VerifiedTarget` reaches physical removal; action selects Trash vs. permanent mode |
| Command execution | serialized action and private closed authority must match the operation and its validated arguments |
| Physical path | literal and resolved parent must agree; deny-only resolution |
| Directory preflight | foreign devices and nested Git repository/worktree markers are refused before Trash or permanent mutation; only uv's own empty `.git` in `sdists-v<N>` under a `CACHEDIR.TAG` root is tolerated, where uv's lock or the Trash grants it |
| Activity | unknown Git/toolchain ownership is ineligible |
| Liveness | a repo containing the working directory of a running build process, including a coding agent (Codex, Claude Code) by its own working directory, is refused; while Xcode runs, a DerivedData folder changed within the activity window or holding a file Xcode has open is refused; a probe that fails or does not answer in time blocks |
| Protect config | user-listed `protect` paths are refused at the deletion sink and filtered from previews |
| Journal | a write-ahead attempt/result record precedes and follows every deletion; an unwritable journal blocks apply |
| Measurement | incomplete traversal, metadata, or numeric state blocks an actionable plan |
| Automation | one JSON document; partial/failed work returns nonzero |
| Terminal output | complete human-facing actions, findings, errors, and notes escape control and bidirectional-control characters before rendering |
| Release authority | build code is read-only; a separate publisher receives packaged inputs and holds release/OIDC permissions |

Sizes are estimated bytes on disk: the blocks each file holds, as `du` counts
them, so a sparse file counts what it occupies rather than its length and a
small file counts a whole block. A hard-linked file counts once within a
target, yet removal frees nothing while a link outside it remains (a pnpm
store). APFS clones count in full though they share blocks: no attribute shows
the blocks a clone edited after `cp -c` still shares, so every total, danger
level and confirmation uses the blocks a target holds. On an APFS volume holding
no snapshot a finding also shows what removing it frees at least, the sum of its
files' APFS private sizes, when that is smaller: a pnpm `node_modules`, made of
clones of pnpm's store, reads `1.37 GB` and `frees at least 78 MB: APFS clones
share the rest`. That lower bound grants and gates nothing. Snapshots (`diskutil
apfs listSnapshots`), the Trash and container-VM compaction can keep space from
coming back at once; the apply summary's measured free-space line shows what
actually moved.
devtrim refuses to invent an estimate when traversal or metadata is incomplete.

## Build and verify

See [performance measurements](docs/performance.md) for workload sizes,
before and after timings, browser checks and limits on the results.

Use the pinned Rust 1.100.1 toolchain for builds; a standalone Cargo installed
before rustup on PATH can otherwise bypass `rust-toolchain.toml`. MSRV remains
1.88.0. Install the toolchains and gate tools once, then use the local helper:

```bash
bash scripts/verify.sh focused
bash scripts/verify.sh offline
```

`focused` verifies the `CLAUDE.md` import, runs the site, live-verification and
video-audit controls, then the Rust checks (format, structural lints, Clippy,
tests, build) and the real terminal smoke tests. `offline` adds shell syntax,
ShellCheck, actionlint, the release-policy tests, the planted violations and
their controls, the film controls, MSRV, cached dependency audits, and
Gitleaks with its positive control. Both stop at the first failing gate and
exit nonzero. Neither installs tools nor substitutes for fresh advisory
scans, TruffleHog, fuzzing, the video install, audit, lint, format and build,
and review before delivery. Cached audit success does not prove that
the advisory database is current.

The PTY smoke test can also run against an already built binary:

```bash
python3 scripts/tests/tui.py target/debug/devtrim
python3 scripts/tests/read-only-views.py target/debug/devtrim
```

It uses an isolated HOME and PATH, explicit terminal dimensions, visible
content assertions, and bounded waits.

Feature evals (`eval*.rs` in `tests/it`) run the real binary against
planted fixtures. Report evals check fixture-derived content and exit codes;
previews must change nothing on disk, and applies must change exactly the
previewed targets while preserving near misses. Named planted mutants in
`scripts/tests/planted-violations.py` prove the assertions they select can
fail; other assertions remain review obligations. The apply stop protocol has
a bounded model, `journal::tests::stop_model`. It runs every plan of up to
three attempts, with the stop arriving before each step, through the real
journal, and it must fail on the order 0.15.0 fixed. [The incident ledger](docs/incidents.md)
names the check for each recorded incident, and
`scripts/tests/audit-incidents.py` fails when that check is renamed or
removed. CI rejects a smaller ledger on a pull request and requires
distinct negative controls for at least 90% of the recorded incidents.
The [historical inventory](docs/bug-properties.md) separately maps fixes
to CI checks and identifies exceptions that still need review. The shared removal-root
device check is tested with injected device metadata, not a real mounted
volume or a real Trash move, which would land in the developer's own Trash.
For an optional Docker check, `scripts/tests/native-docker.sh target/debug/devtrim`
runs `clean docker` against a disposable engine in Apple's `container`.

Portable CI runs `python3 -B scripts/perf/site.py <chrome>` on the checkout.
Each cache-disabled load and largest contentful paint (LCP) must stay below
one second. See the [browser profiles](docs/agents/verification.md#performance-and-regression-checks).
After eager-image decode and font readiness, `scripts/perf/pageload.mjs`
requires LCP to remain unchanged for 250 ms within five seconds. Later
dynamic content is outside this measurement. The controls in
`scripts/tests/pageload-controls.py` cover healthy, slow, delayed/larger paint,
broken, CSP and blank pages, plus failed Chrome starts and profile cleanup.
The delayed-paint check first supplies an empty DevTools file, a port alone
and a partial browser ID. The probe must wait for Chrome’s complete record.
The slow-profile checks in `scripts/tests/site-controls.py` serve broken
pages through the same server as the site and require specific errors for
missing pages, layout shifts and broken manual interactions.
Samples include the observed LCP element ID; delayed-paint controls require
their intended element, so a slow initial paint cannot satisfy them. The
browser-free `python3 -B scripts/tests/pageload-controls-validation.py` checks
that stale candidates fail and complete reports pass; local checks, CI and
read-only release gates run it.
Use `tests/it/cli.rs` fixtures for JSON,
probe failures, and deletion sentinels. Debug a failing scenario in its
disposable fixture; do not grant broader permissions or run cleanup in your
real home merely to make a test pass.

For authorized parallel worktrees, set a distinct `CARGO_TARGET_DIR`, evidence
directory, benchmark corpus, and local-server port for each checkout. Record
the starting commit and assign one writer to each changed file. A benchmark
compares the same successful workload and compiler on both binaries; keep
intentional security/output changes separate from optimization baselines.

Build a disposable scan corpus with `bash scripts/perf/corpus.sh <new-home>`.
Then run `bash scripts/perf/ab.sh <baseline> <candidate> <corpus-home>` with
Hyperfine installed. The harness refuses unsuccessful or unequal scan output,
keeps both execution orders, and records binary hashes and machine load.
Set `PERF_BASELINE_BUILD_INFO` and `PERF_CANDIDATE_BUILD_INFO` to the compiler,
target, and build profile used for each binary. `python3 scripts/perf/test.py`
checks that the harness accepts equivalent work and rejects invalid evidence.

The individual delivery gates remain available below:

```bash
rustup run 1.100.1 cargo fmt --all -- --check
ast-grep test --skip-snapshot-tests
ast-grep scan --config sgconfig.yml
rustup run 1.100.1 cargo clippy --locked --all-targets --all-features -- -D warnings
rustup run 1.100.1 cargo test --locked --all-targets --all-features
rustup run 1.88.0 cargo test --locked --all-targets --all-features
cargo audit
cargo audit --file fuzz/Cargo.lock
rustup run 1.100.1 cargo build --release --locked --target aarch64-apple-darwin
(cd video && npm ci --strict-allow-scripts && python3 -B ../scripts/video-audit.py && npm run lint && npm run format:check && npm run build)
bash scripts/tests/release-policy.sh
scripts/tests/shell-syntax.sh
scripts/tests/shellcheck-tracked.sh
actionlint
printf '%s\n' '@AGENTS.md' | cmp -s - CLAUDE.md
scripts/tests/gitleaks-positive-control.sh "$(command -v gitleaks)"
gitleaks git --redact --no-banner .
trufflehog git "file://$(pwd)" --results=verified,unknown --fail --fail-on-scan-errors --no-update --no-color
```

The verifier, push hook and release workflow require `CLAUDE.md` to contain
exactly `@AGENTS.md` followed by one newline. The release policy also checks
`AGENTS.md` and `.githooks/pre-push` for the `scripts/install-hooks.sh` pointer.

Run each target under `fuzz/fuzz_targets/` for 60 seconds with the current
nightly compiler before release. See the [nightly PATH setup](docs/agents/reference.md#commands).
Keep output and exit status for each gate. A push request authorizes source
delivery; publishing a release and promoting it to production are separate
actions.

See [`SECURITY.md`](SECURITY.md) for the threat model and reporting process.
Release notes live in [`CHANGELOG.md`](CHANGELOG.md). After committing and
pushing a version bump, enable GitHub immutable releases and run
`scripts/release.sh <version>-beta<N>` for staging. Each retry uses a new
counter. Run local checks before committing. Before tagging, the script checks
the clean tree, the current default branch, CI on that commit, the autoreview
report for that commit and tree, and the security verdict for the deployment
target. Production also requires passing independent acceptance. The privileged
preflight checks release provenance without running project or dependency code.
Hosted read-only jobs rerun the deterministic, fuzz, dependency, UI, video, and secret
gates and build the arm64 archive. A no-checkout publisher alone receives
release-write and OIDC authority, signs provenance, publishes the immutable
prerelease, and verifies the downloaded asset. Production uses
`scripts/release.sh <version>`; the workflow promotes the exact highest
verified beta artifact from the same commit without rebuilding it.
After the production release and attestation verify, the same script invokes
the idempotent `scripts/update-homebrew.sh <version>` closeout. It validates the
exact archive and checksum again, updates only `Formula/devtrim.rb` in
`mneves75/homebrew-devtrim` with a normal push, audits the updated tap, upgrades
the existing local formula, runs its test, and requires the only visible binary
to be `/opt/homebrew/bin/devtrim` at the released version. Beta releases never
touch Homebrew. If this post-release step fails, rerun the helper directly; the
immutable GitHub release and tag are not moved or reused.
