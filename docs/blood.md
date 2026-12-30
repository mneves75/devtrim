# devtrim in Blood

**0.29.0-alpha.7 is an experimental build.** The current release
installation instructions apply to the Rust line. Keep that executable for
cleanup. The new CLI and Desktop share native Blood code and build separately
from Cargo and Rune. The shared `blood/` package declares the services it
needs. Only `blood-cli/` and `blood-desktop/` provide them at their entry
points. See [ADR-0002](adr/0002-blood-workspace.md).

## Build and verify

Use an Apple Silicon Mac with macOS 15 or newer, Xcode command-line tools,
Git, Python 3.10+ and [Blood 0.0.27](https://github.com/anomalyco/blood/releases/tag/v0.0.27)
on PATH. Verify the macOS arm64 archive against SHA-256
`cc95dee3f8a31e936fe7514a99278d6b0498cbb72079a117b37cb08515e1ce2a`.
The workspace pin and the committed package lock select the toolchain and
the exact sources of the 11 UI dependencies and the TOML parser.

```sh
./init.sh
target/blood/dev/devtrim --help
target/blood/dev/devtrim disk --json
target/blood/dev/devtrim analyze "$PWD" --json
target/blood/dev/devtrim-desktop
```

The script fetches locked packages, switches to offline mode, checks and
lints the workspace, builds the CLI, runs black-box checks in a temporary
home, exercises installation and rollback, and builds Desktop on macOS.
It tests both terminal locales through a pseudo-terminal. The windowless
Desktop test drives real scene events with fixture replies and verifies
comparison, navigation, refusal and recovery through the accessibility tree.
On macOS a separate test build embeds a temporary home and replaces the
system Trash move with an exclusive rename inside it. It is never packaged.
The status check reads the host's system metrics
and process names without storing them. `./init.sh release` selects optimized output under
`target/blood/release`. Neither mode installs anything. Verify the Mach-O
architecture and minimum OS of both executables on a Mac before distributing
a build.

Linux builds the CLI only. Set `BLOOD_CPU=generic` for older x86-64 hosts.
The upstream x86-64 compiler itself needs AVX2. Use a capable build host or
an emulator if necessary. Verify the resulting executable natively on each
target. Linux reads procfs, `df` and `ps`. It omits macOS thermal and battery
probes from its health inputs. Mac-specific operations such as listing APFS
snapshots still need macOS. Use a Clang release outside the
[known optimizer issue](https://github.com/anomalyco/blood/blob/635fdfc3b31d20361847ba01d5da6d3fd8193937/compiler/drive_core/toolchain/link_toolchain.blood#L677-L688)
for optimized Linux builds.

For a checkout on a mounted Mac disk, keep the compiler cache and build
output there. The macOS CLI checks use a disposable home under `/private/tmp`
for configuration, journal and Trash fixtures. A second fixture in the
checkout lets the tests check rejection of dashboard output on a volume
mounted with `noowners`. Built-in protection still covers `/Volumes`.

## Compare with Rust 0.28.0

On macOS, point `RUST_CLI` at the verified 0.28.0 executable. The harness
checks its SHA-256 against `tests.json`. Set `CANDIDATE_SHA256` to the
executable digest from the build receipt. Use a private, ownership-enforcing
directory for `FIXTURE_PARENT` outside protected paths such as `/Volumes`.

```sh
python3 -B scripts/tests/blood-parity.py "$RUST_CLI" target/blood/dev/devtrim \
  --candidate-sha256 "$CANDIDATE_SHA256" --parent "$FIXTURE_PARENT"
python3 -B scripts/tests/blood-plan-parity.py "$RUST_CLI" target/blood/dev/devtrim \
  --candidate-sha256 "$CANDIDATE_SHA256"
```

This local comparison runs each pair of commands in a disposable home.
It compares exit status and the bytes of stdout and stderr, checks JSON
output and checks the files before and after each command. The seeded
cases also check for the expected findings on both sides. A mismatch
fails the run, including changes in live measurements such as free bytes.
The first harness covers selected CLI cases, MCP discovery and calls. The
second exercises caches, installers, Xcode output and Swift toolchains. It
compares individual and aggregate previews, free-space selections, exclusions and
MCP dry runs. It compares growth totals and checks that starting a process in a tagged cache withholds
the Blood plan until the process exits.

On an M5, alpha.4 at `f5b3e54` matched 68 of 106 general cases and all
seven additional previews. The version, advertised commands, terminal
rendering and live measurements still differ. These tests cannot establish
cleanup safety or Desktop parity. See [the verification record](../tests.json).

On a Mac mini, the optimized alpha.5 CLI at `815a636` matched 71 of
106 general cases. All exit codes and standard error streams matched.
The seven additional plans and two populated project previews matched.
Neither interactive command produced an identical raw terminal stream in
either language. The two machines sampled different live system values.

The optimized alpha.6 build for the Mac mini passed 44 paired populated
comparisons. These include the scan JSON, guarded CLI and MCP previews,
history retention, Codex packages, Git exclusions and free-space selection.
The general comparison matched 70 of 106 cases. Exit codes and stderr
matched throughout. The remaining differences were in help, integrations,
MCP capabilities, the reported version and live status and growth readings.
Those differences still block a release.

The optimized alpha.7 at `939dfce` matched 46 of 46 populated comparisons
and 71 of 106 general cases. No exit code, stderr stream or required
finding differed. The 35 stdout differences comprised 26 help pages,
three completions, the manual, the agent skill, MCP initialization and
three live measurements. Run the populated comparison while Xcode is
idle. The reference correctly withheld DerivedData during an active build.
The separate guarded fixture covered nine successful moves, a lost receipt
and a blocked follow-up. A real Foundation move remains unverified.

### Reproduce the Mac mini measurements

Build with `./init.sh release`. Check the candidate SHA-256 against the
artifact under evaluation, then run this from the workspace root.

```sh
python3 -B scripts/perf/blood.py "$RUST_CLI" target/blood/release/devtrim \
  --candidate-sha256 "$CANDIDATE_SHA256"
```

The script pins the Rust binary, rejects an incorrect candidate hash and
requires matching populated previews. It adds 2,048 files of 4 KiB each
across 64 directories to a disposable pnpm cache. It alternates which
binary goes first, discards two warmups, times twelve runs of each binary
per command and checks the fixture afterward. The output includes the raw
samples. Elapsed time includes the `/usr/bin/time -l` wrapper.

| Command with `--json` | Rust median | Blood median | Rust / Blood median peak RSS in bytes |
| --- | ---: | ---: | ---: |
| `clean caches` | 28.27 ms | 13.03 ms | 6,209,536 / 5,472,256 |
| `scan` | 84.44 ms | 83.81 ms | 11,190,272 / 11,182,080 |
| `free 1GiB` | 84.18 ms | 83.30 ms | 11,190,272 / 11,182,080 |

On the alpha.6 fixture the cache preview was 2.17 times as fast and used
11.9% less peak memory. Repeating the procedure for alpha.7 gave these medians.

| Command with `--json` | Rust median | Blood median | Rust / Blood median peak RSS in bytes |
| --- | ---: | ---: | ---: |
| `clean caches` | 29.57 ms | 14.29 ms | 6,193,152 / 5,398,528 |
| `scan` | 89.27 ms | 89.30 ms | 11,223,040 / 11,182,080 |
| `free 1GiB` | 92.85 ms | 89.89 ms | 11,214,848 / 11,190,272 |

The cache preview took 52% less time and used 12.8% less peak memory.
The small gaps for full scans and free-space goals can vary with host
load. No network traffic was measured. The fixture, platform and candidate
hashes are recorded in [tests.json](../tests.json).

## Apple Silicon test archive

Successful arm64 jobs save a `devtrim-blood-macos-arm64-test-*` artifact
for five days. Unpack that download and run `shasum -a 256 -c SHA256SUMS.txt`
next to the inner zip before extracting it. The archive contains the
`devtrim-blood` CLI, `devtrim Blood.app`, these instructions and the license.
After extraction, run `./devtrim-blood --version` from its folder.

The app includes a second copy of the CLI beside its executable, checked
against the standalone file after extraction. The app has an ad hoc signature
for testing. It has no Developer ID signature
or [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
If macOS blocks the download, use the source build above. Leave Gatekeeper enabled.

After a local `./init.sh release`, set `RUNNER_TEMP` to a disposable
directory on local APFS and run `bash scripts/ci/blood.sh --package-only`
to reproduce the archive checks with those binaries. CI performs the full
build. On the Mac mini the extracted app timed out while Launch Services
inspected an external volume. The identical archive rendered both languages
after extraction on local APFS. Keep the 40-second render timeout.

## Select the CLI

Obtain the executable's SHA-256 from a trusted build receipt. The ZIP
checksum verifies the archive separately. With `BINARY` and `SHA256` set to
the executable path and its digest, run these commands from this checkout.

```sh
scripts/install-blood.sh "$BINARY" "$SHA256"
scripts/install-blood.sh --default "$BINARY" "$SHA256"
command -v devtrim
devtrim --version
```

The first command installs `~/.local/bin/devtrim-blood`. The second also
selects it as `~/.local/bin/devtrim`. The installer never edits shell startup
files. Check that this directory precedes Homebrew in your shell. If an
existing user-owned symlink already occupies that name, review its exact
absolute target and supply it as `--preserve-link TARGET` with `--default`.
This keeps the previous executable accessible as `devtrim-rust`. Existing
regular files are never replaced. Run `scripts/install-blood.sh --rollback`
to restore the previous selection. It retains versioned binaries.

## Scope

In the TUI, press `1` to watch each category finish. Counts describe disk
usage and can include exclusions. Project artifacts and node_modules share
one walk. Press Escape to return to the menu. A scan already in progress
finishes in the background and its result is discarded. A new scan can
start after it finishes. Use `v` for the last completed report, then `r`
to refresh it. At least 64 columns and 18 rows are required.

On Desktop, choose a category with Tab and Return or enter a target such
as `1.5GiB` and press Return to preview a plan. A zero or invalid target
disables Preview. Command-comma shows the effective settings.

| Surface | Behavior in this build |
| --- | --- |
| `disk` | Home volume capacity and available bytes, including decimal and binary warning thresholds. |
| `growth [--since DAYS] [--record]` | Compare available space with the prior sample closest to the requested date. Defaults to seven days. Only an explicit `--record` can save a complete sample. |
| `trash-empty [--only-devtrim]` | Estimate allocated bytes in the current user's private `~/.Trash`. Optionally restrict the preview to items matching recorded moves. No item can be removed. |
| `status` | Sample macOS or Linux metrics once or use `--watch` in a terminal. Missing values appear in `unavailable`. The report includes process names. With no health inputs, `health.score` is `null`. Partial reports exit with status 1. |
| `dashboard [PATH] [--output FILE.html] [--no-open]` | Create a new private, offline HTML report. The CSP permits only the embedded script and style with matching hashes. Open it manually. It displays the largest 250 direct entries and JSON includes all entries. The default output is a timestamped file under HOME. |
| `free SIZE` | Rank eligible items by recovery cost, danger and decreasing size. Select only the prefix needed for the goal. On incomplete review, exit 1 with zero selected bytes and the inventory. |
| `analyze`, `largest`, `tui` | Explore directories, rank project folders or browse the interactive category menu in English or Brazilian Portuguese. Use `--json` for noninteractive analysis. |
| `suggest`, `explain PATH` | Find directories outside the supported inventory or explain a path's relationship to its rows. Read `protect` from `~/.config/devtrim.toml`. Refuse incomplete configuration. |
| `scan`, `clean [category]`, `purge` | Use `scan --all` for the full inventory. A complete, nonempty cleanup preview includes a digest in JSON. An incomplete review keeps measured rows for inspection, omits the digest and exits 1. |
| `app-storage` | WhatsApp group container metadata and Screen Studio bundles under explicitly supplied roots. |
| `worktrees [--root DIR]...` | Check linked checkouts against the main repository's registry. Report possible submodules separately. Never execute Git or use a gitfile as a path to open. |
| `uninstall APP` | Inspect an installed bundle and support paths keyed by its exact identifier. Accepts a name or an immediate bundle path in `/Applications` or `~/Applications`. |
| `optimize [--task NAME]...` | Preview the fixed program and arguments for `quicklook`, `fonts` and `launch-services`. Repeated selections keep their first position. No maintenance runs. |
| `icloud` | Large-file metadata and local allocation estimates. No content reads or eviction. |
| `snapshots` | Read-only `/usr/bin/tmutil listlocalsnapshots /` with a fixed environment and timeout. |
| `history` | Locked reading of the existing journal and three rotated generations. A missing journal stays absent. |
| `mcp` | Discovery lists 12 tools over stdio. They are `overview`, `scan`, `list_findings`, `explain_path`, `growth`, `snapshots`, `suggest`, `history`, `disk`, `plan`, `free_plan` and `apply`. The default is read-only. History accepts limits of 1 through 200. |
| `skill`, `manpage`, `completions` | References for the preview and Bash, Zsh and Fish completions. |
| Desktop | Inspect folders and categories, mark items for comparison, review costs and preview a free-space goal. Use ⌘E on a finding to check protections. From Overview, ⌘, shows the effective scan roots, retention, protection rules and journal path. Refresh with ⌘R. |

The project inventory recognizes local Git directories and regular gitfiles,
project manifests and pause markers. It never reads a gitfile pointer to infer
permission to clean. A withheld path shows the reason and zero measured bytes.
Cache coverage includes fixed tool locations and selected pnpm
metadata. Go module previews require an explicit default `GOMODCACHE`,
a verified native Go installation and the expected download tree. npm
and Homebrew helpers are never executed. If either is present, Blood can
inventory its conventional cache and reports incomplete cache coverage.
This also blocks aggregate previews and recording a growth sample.
Xcode previews separate build output from SwiftPM checkouts and never offer
Archives. Uncertain Xcode process activity withholds DerivedData. An unavailable
simulator can show a command preview, which cannot be executed. Toolchain
previews exclude Swiftly-managed versions and targets of local installation
links. An unresolved reference blocks the preview. Installer inventory covers direct, regular
installer files under Downloads and Desktop aged at least the configured
retention period, normally 30 days. Eligible installers produce a reviewed
file identity for previews, free-space goals and guarded moves. A file
with more than one hard link cannot be moved.
All ten category names are available in the CLI and the MCP filters.
The three additional inventories have narrower coverage than Rust.

- `clean docker` measures allocated blocks in the fixed Docker Desktop and
  OrbStack sparse VM images. It never contacts a daemon, reads container
  files or estimates the space a guest prune might release. A Docker CLI
  on PATH blocks Docker, aggregate cleanup and free-space plans until the
  daemon and its builders can be verified. Individual other categories
  can still be inspected.
- `clean agents` previews selected Claude Code, Codex, Pi and OpenCode caches.
  Session history is irreplaceable. The inventory measures metadata, including
  the newest file timestamp, without reading transcripts. History with
  linked, writable-by-others or recent entries stays out. Old Claude Code
  versions are for manual review. On macOS, a Codex standalone preview
  requires an installer lock, a validated current package and an older
  package with corroborating manifest hashes. Running releases stay out.
  Unknown process activity or a missing active version blocks the plan.
- `clean leftovers` reports local Ollama and LM Studio model stores, recognized
  scratch names directly under each project root, and Supergoal evidence
  and performance directories under the root or its immediate children.
  Temporary Git object directories and packs appear for manual review in
  local stores. A matching name cannot establish staleness. For a local
  standalone checkout, the system Git must confirm that `.scratch/` is
  ignored and untracked in both the index and HEAD. This never authorizes
  deletion.

The aggregate rows can overlap. Do not sum the results to predict free space.

`worktrees` stops discovery at each repository marker. Supply both roots
when a linked checkout lies outside the main checkout's parent. Confirmation
requires reciprocal absolute gitfiles, a conventional common directory
and safe metadata. The report identifies a branch or detached HEAD and any
lock. A registered checkout outside the discovery set appears with zero
measured bytes. Its recorded path is never opened. Activity, uncommitted work
and removal eligibility remain unknown.

In a TUI category, Space toggles a reviewed row and A toggles all eligible
rows. Enter shows details. Press lowercase `a` to review the marked rows.
Read the paths and totals, then type the eight displayed hex digits and
press Enter. Escape cancels. A new scan resets the selection. Press R at
the menu for project roots. In results,
use / to search and n or N to move between matches without changing marks.
The dashboard supports literal search, English and Brazilian Portuguese,
sorting by size or name, folder filters and keyboard navigation.

`uninstall` accepts a regular, single-link `Contents/Info.plist` of at most
4 MiB. The reader supplies the bytes to the system `plutil` through stdin.
It checks the [bundle identifier](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundleidentifier)
against directory entries with exact spelling. Group containers are excluded.
The process check refuses a known running app or a failed probe. A successful
probe does not prove the app will stay closed.

The dashboard can inspect an external disk even if macOS ignores ownership
on it. Save the report on a volume that enforces ownership, for example
`devtrim dashboard /Volumes/External --output "$HOME/usage.html"`.
On macOS the writer checks the pinned parent before inspection and the
open file before writing. It refuses volumes with Apple's
[`MNT_IGNORE_OWNERSHIP`](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/mount.h)
flag because mode 0600 alone cannot protect the contents there.

The dashboard writer checks the output size and closes the new report
before returning. On macOS it does not force the entire device cache to
stable storage. After a power loss, regenerate the report if necessary.
An interrupted write can leave an incomplete file. Choose a new output
name when retrying. Never use a dashboard as a recovery record.

`growth` reads the existing `devtrim/snapshots.jsonl` under an absolute
`XDG_STATE_HOME` or `~/.local/state`. The file must be a single-link regular
file owned by the current user, at most 4 MiB. Invalid records suppress the
forecast. Missing history leaves it unmeasured. Samples less than an hour apart
give a change in bytes only. Rust samples count bytes eligible for cleanup.
Blood uses the preview checks for caches, installers, Xcode, project output,
toolchains, agent data and simulator commands. The estimate includes
eligible irreplaceable history. Leftovers and excluded rows contribute
zero. Docker requires evidence of zero eligible bytes. Unknown
totals appear in `errors` and the command exits with status 1. A storage
inventory alone cannot establish eligibility.

Only the CLI accepts `growth --record`. It requires a complete measurement
of the volume and all ten categories. The writer checks the state directory
and its ancestors, locks `snapshots.lock` and rereads the history before
committing. It rejects links, foreign files and unsafe permissions. It keeps
up to 720 samples, syncs a private `.snapshots.tmp` and publishes it by
rename. Look for `recorded: true` in the JSON response. A failed measurement
leaves the state directory untouched. Desktop and MCP only read samples.

`trash-empty` reports estimates per top-level item. Hard links count once
within each item, so adding rows can overstate usage. A link, Git metadata,
a mount crossing or a failed measurement withholds the affected item and
returns status 1. With `--only-devtrim`, the CLI reads the apply journal
and checks each item's device, inode, birth time and change time against
recorded moves. Missing identity evidence excludes the item. An unreadable
journal fails the filtered request. Both modes refuse `--apply`.

`status --watch` refreshes two seconds after each sample. Press q or Escape to
quit. The terminal reports a partial sample even when the rows do not fit.
Use `status --json` for automation. Combining JSON and watch mode exits with
status 1.

Older preview clients can still call `largest` directly. MCP omits it from
`tools/list` to match Rust 0.28.0.

MCP `scan` and `list_findings` inspect only the requested category when
one is supplied. For `list_findings`, use `min_bytes`, `max_danger`, `query`,
`limit` and `rebuild_cost` to narrow the list. Cost estimates are `none`,
`redownload`, `rebuild` or `irreplaceable`. `total_matched` counts matches
before the limit. Check `structuredContent.errors` even when `isError` is
false. A successful tool call can include partial measurements and scan
errors together.

## Guarded Trash moves and recovery

Use Rust 0.28.0 for routine cleanup. The Blood workflow is experimental.
On macOS, every path to the writer requires a complete reviewed selection,
danger at most 8 and a fresh digest. A preview alone grants no permission.

- **CLI** — Review the full JSON from `clean [category]`, `purge` or
  `free SIZE`. The same command requires `--apply --expect-digest` with
  the exact `plan_digest`. Confirmation defaults to no. Automation also
  needs `-y`. Even `--yolo` cannot skip the digest, rules or journal.
- **MCP** — Start with `plan` or `free_plan`. The default server cannot
  write. With `mcp --allow-apply`, check `eligible_for_mcp_apply`, show
  the plan and obtain explicit approval. Only then may `apply` receive
  `dry_run: false`, `approved_by_user: true` and the exact `plan_digest`.
- **TUI** — The confirmation applies only to the rows on the review
  screen. Pasted or queued keys cannot confirm a move.
- **Desktop** — Clear marks and filters before choosing **Review full Trash
  plan**. Check the full list, acknowledge it and confirm once. Desktop
  verifies the sibling executable and runs the CLI with the digest. A
  verified refusal permits a new preview. A missing reply blocks a retry.

The supported targets are fixed caches, selected pnpm metadata, aged
installers, verified Xcode output and device support, selected project
output and four agent cache locations. Linked files, unsafe permissions,
unsupported actions or an unverified owner layout can block the whole
plan. A cache tag on its own cannot authorize a move. The uv, Gradle
and Go module caches, agent history, toolchains and maintenance commands
stay outside this writer. A plain uv tree can be previewed without
creating a lock. Embedded Git metadata withholds that preview.

The CLI rejects a journal inside a target, including case aliases.
It checks the category rule, settings, activity and pinned identity again
after syncing the journal. The destination must be the account's private Trash on the
same local APFS volume. The CLI records an attempt before dispatch. It
accepts success only when the receipt names the original object in Trash.
A move to Trash does not immediately free that space.

Run `devtrim history --json` to investigate an interrupted operation.
Check the source and Trash manually. Do not rerun a move with an unknown
outcome. The writer checks all four retained generations while holding
the journal lock. Incomplete lines, mismatched pairs, outstanding attempts,
ambiguous identities and unsafe journal files block subsequent moves.
This build has no automated repair or rotation. It refuses a journal
without room for another pair. Do not erase the journal to clear a failure.

The Apple Silicon test suite replaces the final move with a local rename
inside an isolated fixture. It also exercises the production CLI with a
temporary home that must fail the account check. Neither test proves an
actual Foundation move. The path lookup in NSFileManager leaves a race
with concurrent changes by the same account. A post-dispatch mismatch
is an unknown outcome and stops the batch.

## Preview boundaries

The CLI accepts `--shred` on compatible filesystem previews. A permanent
preview raises the danger to at least 9 and changes the plan digest. No
permanent deletion can run. The scan JSON preserves category declaration
order and omits the internal category field, as in Rust 0.28.0. Use the
MCP `list_findings` tool for category names.

The supported subset covers 18 fixed cache locations, pnpm metadata and
corroborated outputs directly under eligible standalone Git checkouts.
On macOS a default Gradle cache requires a real dependency cache or Wrapper
distribution. Running Java or Gradle processes and uncertain activity block
the preview. The cache writer refuses the entire plan if either Gradle
cache directory is present or cannot be checked, even when empty.
The planner checks protection, ownership, directory identity and allocation.
For tagged caches it also checks Git activity, tracked files, pause markers
and build processes. It withholds a plan when it cannot establish eligibility,
including configurations that need package-manager discovery or Gradle inspection.
Any symlink or multiply linked file in a fixed cache withholds the complete
plan. This can affect model stores and browser caches. Use `scan --all` to
inspect the remaining rows without receiving an incomplete digest.
The digest binds the operation, raw paths, project, identities, actions, danger
and size using the Rust v1 format. A digest can describe a preview that
the writer refuses. Eligibility requires checking every selected target.

The Trash preview describes a permanent purge. A hard-linked item carries a
conservative lower bound of zero. Private allocations of APFS clones still
require separate verification.

## Configuration and diagnostics

Explicit `--root` flags replace `roots` in `~/.config/devtrim.toml`. Without
either, discovery uses conventional project directories. Screen Studio
discovery in `app-storage` requires explicit roots. MCP reloads the file
for each tool call and honors roots supplied at server startup. Clients
cannot override the scan roots in a tool request.

`active_days` defaults to 30. When `retain_days` is omitted, retention is
the greater of 30 days and `active_days`. Zero means one day for either
setting. The inventory includes caches and releases under validated
`codex_homes` entries. The CLI, Desktop and MCP share retention and profile
settings for category scans. The inventory does not decide eligibility
based on `active_days` or `protect`. Invalid settings fail ordinary CLI
commands. Desktop can still display history, system status, iCloud and
the directory explorer when the scan configuration is invalid.
`history`, `skill`, `manpage` and `completions` remain available for recovery
and shell integration.

Protection matching checks whole path components
with simple Unicode case folding. It cannot resolve every name alias on APFS.
Missing coverage in `suggest` or `explain` never establishes that a path can be removed.

The CLI exits with 1 on incomplete measurements and 2 on unsupported
arguments. Check the exit status and the JSON errors array (`unavailable` for `status`). Paths are
untrusted data. Never send a path from a report to a deletion command.
The walker opens directory components without following symlinks, checks
device and inode when descending and bounds recursion. On macOS both executables set and verify the process [file materialization
policy](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/resource.h)
before scanning. Directory listings are live observations and can change.
On close, Desktop requests cancellation between entries. If the read-only
worker is still waiting after a 50 ms grace period, Desktop exits without
waiting on the blocked call. APFS clones can share blocks.

## Release criteria

- Compare every CLI verb, flag, exit status, JSON contract, locale, TUI flow,
  MCP tool and Desktop workflow with 0.28.0. Include config and environment
  overrides, worktrees, growth, dashboard, alias resolution, free,
  uninstall, optimize and Trash workflows.
- Complete all ten categories with the original ownership, liveness, retention
  and Git checks. Match the exact plan digest, confirmation, write-ahead
  journal, recovery and no-retry semantics across CLI, MCP and Desktop.
  Revalidate file identities at the sink. Exercise hostile names, symlink
  swaps, interrupted moves, shared files and concurrent writers on APFS.
- Run the relevant formal models and negative controls against the new
  implementation. Require zero unexpected mutations and no silently omitted
  failures. A mismatch blocks publication.
- Verify release builds on supported Macs, compare cold and warm scans of
  identical trees, exercise the signed Desktop package and prove a rollback.
  Review minimum OS support and update the pinned release workflow, provenance,
  packaging and Homebrew checks before a tag. The existing release workflow
  builds the Rust line.
