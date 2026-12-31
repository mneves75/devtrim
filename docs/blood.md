# devtrim in Blood

**0.29.0-alpha.20 is an experimental build.** The current release
installation instructions apply to the Rust line. Keep that executable for
cleanup. The new CLI and Desktop share native Blood code and build separately
from Cargo and Rune. The shared `blood/` package declares the services it
needs. Only `blood-cli/` and `blood-desktop/` provide them at their entry
points. See [ADR-0002](adr/0002-blood-workspace.md).

## Build and verify

Use an Apple Silicon Mac with macOS 15 or newer, Xcode command-line tools,
Git, Python 3.10+ and [Blood 0.0.27](https://github.com/anomalyco/blood/releases/tag/v0.0.27)
on PATH. Project reviews require `/usr/bin/git --no-lazy-fetch --version`
to succeed with a clean environment. A newer Git on PATH cannot replace
the system executable for that check. Verify the macOS arm64 archive against SHA-256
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
comparison, navigation and protection errors through the accessibility tree.
Set `BLOOD_TEST_INSTALL_PARENT` to a trusted, user-owned scratch directory
with no shared writable ancestors to also exercise the actual sibling
lookup and worker. The test creates a temporary app layout there. It
binds all test moves to an isolated profile and uses an exclusive local
rename. The hosted macOS check enables it automatically.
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

For an older x86-64 test host, Blood can also emit
[Linux LLVM IR](https://github.com/anomalyco/blood/blob/v0.0.27/docs/targets.md)
on an Apple Silicon Mac. Start from a verified checkout with its pinned
dependencies and use a fresh output directory on the build drive.

```sh
BLOOD_CPU=generic blood build devtrim_cli.main --dev --frozen \
  --target linux-x64 --emit ir -o "$BUILD_DRIVE/linux-x64-ir"
```

Keep the manifest, all numbered LLVM files and the native sources together.
Verify the archive digest across the transfer and compare each native source
with the same revision. For a local development check, run the following in
the extracted directory on Linux with a compatible Clang.

```sh
clang -O0 -ffp-contract=off -fPIC -march=x86-64 --target=x86_64-unknown-linux-gnu \
  ./[0-9]*.ll native/p0000/*.c -lm -o devtrim-blood
./devtrim-blood --version
```

The five CLI, PTY, apply, status and installer suites passed on an Intel
Core i7-2620M with Clang 23.1.5 using alpha.20 and this procedure.
The unoptimized executable is for compatibility checks. It cannot validate
the production optimizer, an Apple application bundle or a macOS Trash move.

For a checkout on a mounted Mac disk, keep the compiler cache and build
output there. The macOS CLI checks use a disposable home under `/private/tmp`
for configuration, journal and Trash fixtures. A second fixture in the
checkout lets the tests check rejection of dashboard output on a volume
mounted with `noowners`. Built-in protection still covers `/Volumes`.

## Compare with Rust 0.28.0

See the [feature comparison](blood-compatibility.md) for the alpha.20
results and the remaining differences. The extra
feature suite checks populated command output, unreadable directories,
all advertised MCP tools, bilingual terminal interaction and the offline
dashboard. It exits nonzero on any difference, including sampled values.
Keep its result separate from the general byte comparison below.

Apple Silicon CI also runs
`python3 -B scripts/tests/blood-surface.py <rust-cli> <blood-cli>`
against the two builds from the same checkout. It checks command and
category discovery, both help forms, shell completions, argument parsing, the skill,
seeded history and six MCP configurations. With a populated default checkout
and an independent cache, it compares 96 CLI invocations and 192 MCP replies
across six root selections, including both orders of mixed roots.
It also runs the populated feature
and plan comparisons and both terminal languages. It rejects identical binaries,
unexpected fixture changes, missing replies and changes to the dashboard
assets. The only live values allowed to vary are individually checked
timestamps and free-space samples. Differences remain visible in CI.
Keep the comparison against the published binary as a separate check.

On the Mac mini, optimized alpha.14 at `798e2b6` matched all 48 populated
cases and all 48 package comparisons. The separate recorder matched
10 of 10 command cases. The strict run exited 1 at 102 of 106 matches.
All exits, stderr streams and required findings matched. Four stdout
streams differed. The manual has a date and different line wrapping,
MCP reports the alpha version, and the two live samples differed in
process and disk readings for status and free bytes for growth.
The [verification record](../tests.json) includes the exact field names.

Alpha.13 at `0d2246f` matched all 48 populated cases, 24 package and
goal comparisons and six recorded command cases. The strict comparison
returned 1 in both runs, each with 102 of 106 byte-for-byte matches.
Every exit code, stderr stream and required finding matched.
The candidate identifies its own version in MCP. Its manual has a date
and wraps long source lines. The rendered body matched after removing
the margins, substituting the version and collapsing whitespace.

The second run records differing JSON field names from the same pair of
executions. No live process values are saved in the comparison report.
The status differences involved the sampled process list. The differing
growth field was available disk space. The first run differed on a separate
growth case without field diagnostics. A repeat of that case matched in
11 of 12 pairs. The remaining pair differed on timestamp and daily burn.
All differences count against the raw comparison.

On the Mac mini, alpha.12 at `2418309` matched all 48 populated cases and
103 of 106 general cases. All exits, stderr and required findings matched.
The strict comparison exited 1. The generated manual has a valid date and
wrapped source lines, and MCP reports the candidate version. The JSON
status report differed. On a diagnostic repeat only resident
bytes of live processes differed in status JSON. The manual
passed `mandoc -Tlint`. Past the title line, only the version token differed
after collapsing whitespace. These checks do not establish feature parity.

On macOS, point `RUST_CLI` at the verified 0.28.0 executable. The harness
checks its SHA-256 against `tests.json`. Set `CANDIDATE_SHA256` to the
executable digest from the build receipt. Use a private, ownership-enforcing
directory for `FIXTURE_PARENT` outside protected paths such as `/Volumes`.
The argument comparison preserves empty values and checks the exit code,
stdout, stderr and fixture after each invocation. It runs separately so
parser cases cannot dilute the counts for the general comparison.

```sh
python3 -B scripts/tests/blood-parity.py "$RUST_CLI" target/blood/dev/devtrim \
  --candidate-sha256 "$CANDIDATE_SHA256" --parent "$FIXTURE_PARENT"
python3 -B scripts/tests/blood-parity.py "$RUST_CLI" target/blood/dev/devtrim \
  --candidate-sha256 "$CANDIDATE_SHA256" --parent "$FIXTURE_PARENT" --arguments-only
python3 -B scripts/tests/blood-features.py "$RUST_CLI" target/blood/dev/devtrim \
  --candidate-sha256 "$CANDIDATE_SHA256"
python3 -B scripts/tests/blood-plan-parity.py "$RUST_CLI" target/blood/dev/devtrim \
  --candidate-sha256 "$CANDIDATE_SHA256"
python3 -B scripts/tests/blood-packages.py "$RUST_CLI" target/blood/dev/devtrim \
  --candidate-sha256 "$CANDIDATE_SHA256"
python3 -B scripts/tests/blood-command-parity.py "$RUST_CLI"
```

The package comparison expects the Apple Silicon Homebrew layout with
npm and Go installed. It uses synthetic owner replies for the Rust
reference. Only the inode-bound test build can move fixture contents.
The simulator and Docker checks in `init.sh` compile extra temporary
copies that replace the fixed executable paths with recorders. They
exercise the plan, approval and journal without contacting a device or daemon.
The Docker control binds a private Unix socket and uses a synthetic Mach-O
header, fixture owner and private paths. It exercises the native socket
check and refuses a regular file, symlink and writable parents. It does
not validate Docker Desktop's real installation layout. The Buildx recorder
checks a named context, a redirected socket, repeated or conflicting rows,
worker changes during measurement and two different receipt failures.
The general comparison keeps system simulator tools off the scan path.
Its two snapshot queries compare denied access under the macOS sandbox.
A disposable Desktop build uses a synthetic Time Machine response to
exercise successful parsing without querying the host.

This local comparison runs each pair of commands in a disposable home.
It compares exit status and the bytes of stdout and stderr, checks JSON
output and checks the files before and after each command. The seeded
cases also check for the expected findings on both sides. A mismatch
fails the run, including changes in live measurements such as free bytes.
The first harness covers selected CLI cases, MCP discovery and calls. The
second exercises caches, installers, Xcode output and Swift toolchains. It
compares individual and aggregate previews, free-space selections, exclusions and
MCP dry runs. It compares growth totals and exercises eight working-directory
states. A process holding a deleted child of a targeted checkout still
blocks the plan. A short kernel path outside it can identify an unrelated
deleted tree. Blood conservatively refuses uncertain, possibly truncated
names and live names whose inode no longer matches.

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
samples. Elapsed time includes the `/usr/bin/time -l` wrapper. The paired
measurements below use optimized alpha.20 at `8af73e8`.

| Command with `--json` | Rust median | Blood median | Rust / Blood median peak RSS in bytes |
| --- | ---: | ---: | ---: |
| `clean caches` | 27.10 ms | 14.61 ms | 6,209,536 / 5,726,208 |
| `scan` | 27.97 ms | 15.65 ms | 6,995,968 / 5,750,784 |
| `free 1GiB` | 26.47 ms | 14.91 ms | 7,036,928 / 5,865,472 |

On this fixture the median elapsed times were 44–46% lower in Blood.
Median peak memory was 8–18% lower. The fixture keeps simulator tools
off PATH for both CLIs. Older aggregate timings with those tools visible
are not directly comparable. The experiment covers local previews only.
It measures neither an actual cleanup nor network traffic.
The fixture, platform and candidate hashes are in [tests.json](../tests.json).

To compare just the native preflight check on two trusted source checkouts,
run `python3 -B scripts/perf/blood-preflight.py PATH_TO_C1CCEF9 PATH_TO_44DBC86`
on macOS. Both probes see the same 32,768 empty payload files, 32 markers
and one cache tag. Across eight alternating pairs, median peak RSS fell from
10,125,312 to 3,751,936 bytes. Both medians were 0.45 s. Both probes rejected
a nonempty Git marker and left the lock absent. This measures the standalone
preflight process. It does not time or measure the memory cost of deletion.

## Apple Silicon test archive

Successful arm64 jobs save a `devtrim-blood-macos-arm64-test-*` artifact
for five days. Unpack that download and run `shasum -a 256 -c SHA256SUMS.txt`
next to the inner zip before extracting it. The archive contains the
`devtrim-blood` CLI, `devtrim Blood.app`, these instructions and the license.
The signed bundle includes the same CLI beside the Desktop executable.
Desktop checks the sibling's location and version before requesting a move.
After extraction, run `./devtrim-blood --version` from its folder.

The app has an ad hoc signature for testing. It has no Developer ID signature
or [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
If macOS blocks the download, use the source build above. Leave Gatekeeper enabled.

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

In the TUI, press `1` to watch each category finish. A read-only total
can include exclusions. A failed scan has no reliable total. Press `o` on
an eligible result to open its category. Project artifacts and node_modules share
one walk. Press Escape to return to the menu. A scan already in progress
finishes in the background and its result is discarded. A new scan can
start after it finishes. Use `v` for the last completed report, then `r`
to refresh it. At least 64 columns and 18 rows are required. On supported
category results, mark the items with Space and press `a` to review.
Press `s` to switch eligible files between Trash and permanent deletion.
Agent data can only go to Trash. Press `0` from the menu to select
entries to delete from Trash. Docker and simulator commands bypass Trash.
Check the command and every selected item before continuing.
Scroll to the end of the review. Type the eight displayed hexadecimal
digits. Permanent deletion and emptying Trash also require the hyphen
and whole GB shown, including `-0` for less than 1 GiB. Press Return.
Paste, bulk input or a resize cancels confirmation. The terminal checks
the selection again and shows the current item, elapsed time, number
of attempts and estimated bytes processed. Press
`x` during execution to stop before the next attempt. The current
attempt finishes and retains its receipt. The result distinguishes
completed items from those never attempted. Quit is unavailable during
execution. After a voluntary stop with confirmed receipts, press `r` for
a fresh scan, then `a` to review again. Nothing resumes automatically.
The menu keeps measurements for unaffected categories. A project skipped
by the shared walk appears once. If it disappears when you refresh only
one of the two categories, refresh the other category or press `1` before
opening the combined report again.
Trash measurement runs in the background so `q` remains available.

The macOS status menu raises the current window, requests a fresh scan,
previews a 20 GiB goal or opens Explorer or Growth. It can quit the app
unless an apply is in progress. A partial scan shows no free-space figure
in the menu. The menu has no approval action. Windowless runs skip it.
Settings (⌘,) offers System, Light and Dark for the current session.
The MCP example in Settings starts the server read-only.
System follows the app's effective appearance. Changing the permanent
deletion setting requires a fresh preview. To confirm a permanent file
operation, enter the whole GB shown for that review and choose
**Delete permanently**. A new review clears the field. Turn permanent
deletion off to request Trash moves. Docker and simulator commands
always bypass Trash and have a separate command review.

Select a recovery cost to filter a successful inventory. Each subtotal
counts eligible bytes in the original result. Search and marks can narrow
the list further. Press Escape to clear one filter at a time. Filtered
lists and marked subsets cannot serve as approval for the whole plan.

In a complete Desktop overview, **Largest 6** shows up to six matching
items with actions, ordered by size. Ties keep their scan order.
The view preserves marks and blocks approval. Choose **Scan order**
to restore the list. Neither view changes the plan.

Desktop measures all categories once when it opens. Overview then shows
free space, usage, estimated days until full, the reclaimable total and a
size beside each category that has one. A blank size means nothing
reclaimable was measured there. You can open any other page meanwhile.
Its request runs after the launch measurement on the same worker. The
launch figures carry no paths, digest or approval. Confirming a plan
clears them. Leaving its receipt measures the disk again. An incomplete
measurement shows no totals at all.

A complete overview groups findings by category before ranking the
seven largest totals. It shows disk usage and estimates days until full
when a prior sample and the current measurement show a decline in free
space. It can suggest the largest category eligible
for Trash. Preview opens a fresh review and requires separate confirmation.
The inspector can also request a new preview of the entire category.
Growth compares baseline and current free space on one scale. Save a
complete sample from the terminal with `devtrim growth --record`.
Growth shows local snapshots that may retain blocks, and up to eight
uncategorized folders. If coverage is incomplete it withholds the folder
list. A verified move shows the category, item count and estimated size
in Trash. Those items still occupy storage and remain recoverable in Finder.
Choose a category with Tab and Return or enter a target such
as `1.5GiB` and press Return to preview a plan. A zero or invalid target
disables Preview. Command-comma shows the effective settings. To request
an action, review an eligible full plan and explicitly confirm it. Desktop
requires a matching native `devtrim` next to the executable, under a trusted
directory hierarchy. It binds the version, executable identity and preview
roots and checks the ordered paths, typed actions, sizes and receipt totals.
An unknown outcome blocks further requests to apply in that session, even if you
dismiss the result. Check history and Trash before doing anything else.

| Surface | Behavior in this build |
| --- | --- |
| `disk` | Home volume capacity and available bytes, including decimal and binary warning thresholds. |
| `growth [--since DAYS] [--record]` | Compare available space with the prior sample closest to the requested date. Defaults to seven days. Only an explicit `--record` can save a complete sample. |
| `trash-empty [--only-devtrim]` | Estimate allocated bytes in the private Trash. The journal-filtered view is always read-only. Permanent purge of a nonempty Trash requires `--apply`, explicit size acknowledgment and consent. |
| `status` | Sample macOS or Linux metrics once or use `--watch` in a terminal. The report includes process names. Partial reports exit with status 1. If all inputs are missing, the verdict is unknown. macOS JSON preserves Rust's starting score of 100 and lists all four `health.missing_inputs`. Linux returns `null` for the score. |
| `dashboard [PATH] [--output FILE.html] [--no-open]` | Create a new private, offline HTML report. The CSP permits only the embedded script and style with matching hashes. An interactive Mac terminal opens it unless you pass `--no-open` or `--json`. It retains up to 10,000 entries across six levels. Each parent includes the size of omitted descendants. The default output is a timestamped file under HOME. |
| `free SIZE` | Rank eligible items by recovery cost, danger and decreasing size. Select only the prefix needed for the goal. On incomplete review, exit 1 with zero selected bytes and the inventory. |
| `analyze`, `largest`, `tui` | Explore directories, rank project folders or browse the interactive category menu in English or Brazilian Portuguese. Use `--json` for noninteractive analysis. |
| `suggest`, `explain PATH` | Find directories outside the supported inventory or explain a path's relationship to its rows. Read `protect` from `~/.config/devtrim.toml`. Refuse incomplete configuration. |
| `scan`, `clean [category]`, `purge` | Use `scan --all` for the full inventory. A complete, nonempty cleanup preview includes a digest in JSON. An incomplete review keeps measured rows for inspection, omits the digest and exits 1. |
| `app-storage` | WhatsApp group container metadata and Screen Studio bundles under explicitly supplied roots. |
| `worktrees [--root DIR]...` | Check linked checkouts against the main repository's registry. Report possible submodules separately. Never execute Git or use a gitfile as a path to open. |
| `uninstall APP` | Inspect an installed bundle and support paths keyed by its exact identifier. Accepts a name or an immediate bundle path in `/Applications` or `~/Applications`. |
| `optimize [--task NAME]...` | Preview fixed programs and arguments for `quicklook`, `fonts` and `launch-services`. Repeated selections keep their first position. Execution requires `--apply`, consent and the current macOS account's home. |
| `icloud` | Large-file metadata and local allocation estimates. No content reads or eviction. |
| `snapshots` | Read-only `/usr/bin/tmutil listlocalsnapshots /` with a fixed environment and timeout. |
| `history` | Locked reading of the existing journal and three rotated generations. A missing journal stays absent. |
| `mcp` | Discovery lists 12 tools over stdio. They are `overview`, `scan`, `list_findings`, `explain_path`, `growth`, `snapshots`, `suggest`, `history`, `disk`, `plan`, `free_plan` and `apply`. Read-only by default. History accepts limits of 1 through 200. |
| `skill`, `manpage`, `completions` | References for the preview and Bash, Zsh and Fish completions. |
| Desktop | Inspect folders and categories, mark items for comparison, review costs and preview a free-space goal. In Explorer, ⌘↑ opens the parent folder and Escape restores the previous path and mode. Use ⌘E on a finding to check protections. From Overview, ⌘, shows the effective scan roots, retention, protection rules and journal path. Refresh with ⌘R. |

The project inventory recognizes local Git directories and regular gitfiles,
project manifests and pause markers. It never reads a gitfile pointer to infer
permission to clean. A withheld path shows the reason and zero measured bytes.
Cache coverage includes fixed tool locations and selected pnpm metadata.
The following stores require a verified installation and explicit settings.

| Owner | Supported setting | Review boundary |
| --- | --- | --- |
| npm | `NPM_CONFIG_CACHE` or `npm_config_cache` set to `$HOME/.npm`, `$HOME/.cache/npm` or a profile below either | Only the configured root's `_cacache`. The pins must agree. Keep `_npx` and logs. |
| Homebrew | `HOMEBREW_CACHE=$HOME/Library/Caches/Homebrew` | The whole cache, or eligible direct children when Git checkouts are present. Split plans leave links, hidden names and checkouts in place. |
| Go | `GOMODCACHE=$HOME/go/pkg/mod` | The root must be writable and contain a real `cache/download`. Read-only descendants can move with it. Trash only. |

For example, a pin of `$HOME/.npm/team/test` selects only
`$HOME/.npm/team/test/_cacache`. Profile components must use printable
ASCII and cannot start with a dot or underscore. Protected names, links,
Git markers and paused parents block approval. Changing to another store
requires a new review even when the byte counts match.

Blood never executes npm, brew or a Go binary through a Homebrew link.
A supported system Go installation can answer a restricted offline query.
An unverified owner blocks a complete plan. Do not set a pin to bypass
this check. Confirm it describes the installation you actually use.
Xcode previews separate build output from SwiftPM checkouts and never offer
Archives. Uncertain Xcode process activity withholds DerivedData. An unavailable
simulator can be reviewed in the CLI. Its UDID, home, device identity,
availability, allocation and protection rules are checked again before
dispatch. **The command permanently removes the device and its data.** Toolchain
previews exclude Swiftly-managed versions and targets of local installation
links. An unresolved reference blocks the preview. Installer inventory covers direct, regular
installer files under Downloads and Desktop aged at least the configured
retention period, normally 30 days. Eligible installers produce a reviewed
file identity for previews and free-space goals. The Trash writer pins an
installer without following links, checks its age and allocation again and
rejects multiple links or changed identities.
All ten category names are available in the CLI and the MCP filters.
The three additional inventories have narrower coverage than Rust.

- `clean docker` reports the fixed Docker Desktop and OrbStack sparse
  disk images. They are excluded from cleanup. Core image and builder
  estimates require a verified Docker Desktop executable and an explicit
  `DOCKER_HOST=unix://$HOME/.docker/run/docker.sock` without context or
  configuration overrides. Strict ownership checks may exclude installations
  with shared writable parents. The CLI can prune unused images, including
  local builds, and unused builder cache. Containers and volumes stay
  outside this command set. A change to the socket identity or estimate
  cancels that action. Docker determines the eligible
  objects at execution time. Estimated bytes inside the VM may not become
  free space on the host.
- For [Buildx](https://docs.docker.com/reference/cli/docker/buildx/ls/),
  all nodes of a static `docker-container` builder must be running on
  that socket and report worker IDs. A named context must resolve to the
  pinned socket. The first eligible alias in name order wins unless a
  current alias is selected. The
  [usage estimate](https://docs.docker.com/reference/cli/docker/buildx/du/)
  counts each worker set once. Every query uses a separate private
  configuration containing verified names and socket endpoints. The CLI
  checks the worker IDs after journaling and again after measurement.
  [Prune](https://docs.docker.com/reference/cli/docker/buildx/prune/)
  receives only the reviewed builder. The daemon can still change after
  the final observation. Remote builders, arbitrary plugins and alternate
  config directories are unsupported. If temporary files cannot be removed,
  the batch stops and reports that separately from the journaled outcome.
- `clean agents` previews selected Claude Code, Codex, Pi and OpenCode caches.
  Session history is irreplaceable. The inventory measures metadata, including
  the newest file timestamp, without reading transcripts. History with
  linked, writable-by-others or recent entries stays out. Old Claude Code
  versions are for manual review. On macOS, a Codex standalone preview
  requires an installer lock, a validated current package and an older
  package with corroborating manifest hashes. Running releases stay out.
  Unknown process activity or a missing active version blocks the plan.
  Eligible history includes direct `.sh` files under Claude Code or Codex
  shell snapshots, direct `.jsonl` Codex archives and whole Codex
  `sessions/YYYY/MM/DD` directories. Other layouts are excluded. A fresh
  check after journal sync and another in the native writer require all
  regular files to meet the retention interval. If a writer updates a
  transcript across the move, the final check leaves the attempt pending.
  Check both history and Trash before continuing. Review backups first.
  Neither history nor standalone releases support permanent deletion.

  The [standalone installer](https://github.com/openai/codex/blob/30fdd9bd68b2961ef87377177cf11fad53e3a6f1/scripts/install/install.sh#L712-L742)
  prefers macOS `lockf`, then `flock`, with a directory fallback.
  Blood holds a shared descriptor on `install.lock` through the receipt.
  It checks for `install.lock.d` again before and after dispatch. This
  fallback can still start between checks. An ambiguous result requires
  manual inspection. The checks protect `current` and mapped processes.
  Review custom launchers that point directly into an older release.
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
rows. Enter shows details. The selection determines which items enter
review and updates the size and risk summary. A new scan resets it.
Press R at the menu for project roots. In results,
use / to search and n or N to move between matches without changing marks.
The dashboard supports literal search, English and Brazilian Portuguese,
sorting by size or name, a navigable map and category previews. Search
covers retained descendants of the current folder. The compact HTML and
the full CLI JSON use the same inventory. The viewer bundles the Rust
template, style and script from `src/dashboard/`. Refresh the embedded
copy with `python3 -B scripts/blood-dashboard.py`. The build checks its
content and CSP hashes. The JSON follows the 0.28.0 schema, which uses
`inventory.bytes` and `volume.capacity_bytes` and has no `opened` field.
Scripts using the earlier alpha dashboard shape must update those keys.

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
zero. Docker requires either a verified observation or an absent client. Unknown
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
journal fails the filtered request. Only the unfiltered Trash can be
purged. A size acknowledgment uses the measured items in whole GiB and
allows a difference of up to two GiB. Any unsafe item blocks the batch.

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
errors together. Live calls require the server's `--allow-apply` flag,
`dry_run: false`, `approved_by_user: true`, an identical reviewed digest,
and a supported Trash plan of danger 8 or less.
The preview field `eligible_for_mcp_apply` reports whether the plan fits
that server policy. It conveys no consent. A live call rechecks targets
and journal placement before dispatch. For example, a state directory
inside a proposed cache blocks the entire move.

## Execution and recovery

On macOS, review a fresh plan before any execution. A
`devtrim clean caches --json` preview must be complete and nonempty.
Review every path and size before passing its exact `plan_digest` to
`clean caches --apply --expect-digest`. Interactive confirmation defaults
to no. An automation caller must also explicitly confirm with `-y`.
Automation requires an explicit digest. Interactive users can review the
plan in the same invocation. The CLI supports `clean`, `purge` and `free`
for fixed caches, uv, Gradle, npm, Homebrew, pnpm metadata and eligible project output.
Typed CLI commands bypass Trash even without `--shred`. Inspect every
command in a mixed plan, including goal-based and aggregate plans.
An interrupted child with an unknown outcome leaves a pending attempt.
Selected agent caches, retained history older than the cutoff, standalone
Codex releases and the Go module cache support only Trash moves.
Eligible Xcode output, inactive Swift toolchains and aged installers also
support permanent removal after tree validation. The whole
selection must pass preflight. Unsupported targets, unverified owner
layouts and state directories outside the home block execution.
The published Rust CLI remains the supported way to clean.

The CLI rejects a journal inside the reviewed cache, including case aliases.
It checks the fixed rule, settings, activity and pinned identity again
after syncing the journal. The destination must be the account's private Trash on the
same local APFS volume. The CLI records an attempt before dispatch. It
accepts success only when the receipt names the original object in Trash.
A move to Trash does not immediately free that space.

Run `devtrim history --json` to investigate an interrupted operation.
Check the source and Trash manually. Do not rerun a move with an unknown
outcome. The writer checks all four retained generations while holding
the journal lock. Incomplete lines, mismatched pairs, outstanding attempts,
ambiguous identities and unsafe journal files block subsequent moves.
When another pair cannot fit, the writer rotates completed journals into
free retained slots. It refuses to overwrite the oldest generation. Back
up the complete history before any manual investigation. There is no
automatic repair. Do not erase the journal to clear a failure.

The Apple Silicon test suite replaces the final move with a local rename
inside an isolated fixture. A throwaway build binds the fake destination
to the fixture path, device and inode. The test covers completed operations
and an intentionally missing receipt. It also exercises the production CLI with a
temporary home that must fail the account check. Neither test proves an
actual Foundation move. A separate GitHub-hosted macOS check runs Foundation
against a disposable APFS volume. It cannot prove the full production
account and receipt path. The path lookup in NSFileManager leaves a race
with concurrent changes by the same account. A post-dispatch mismatch
is an unknown outcome and stops the batch.

## Preview boundaries

The CLI accepts `--shred` on compatible filesystem previews. A permanent
preview raises the danger to at least 9 and changes the plan digest.
Only the CLI may execute permanent deletion. The TUI uses the CLI writer
in process. Desktop sends the reviewed digest to the verified sibling
CLI after confirmation. MCP remains Trash-only. `-y` cannot skip the typed
size prompt. `--yolo` skips typing, including on a noninteractive terminal,
but still requires the Trash acknowledgment where applicable. Permanent
operations quarantine each root with exclusive rename and reject unsafe
trees, non-ASCII entries, linked roots and hard-linked files. The nested
symlink rules for projects and toolchains appear below. A partial removal
is not reversible. The scan JSON preserves category declaration
order and omits the internal category field, as in Rust 0.28.0. Use the
MCP `list_findings` tool for category names.

The supported subset covers 18 fixed cache locations, pnpm metadata and
corroborated outputs directly under eligible standalone Git checkouts.
On macOS a default Gradle cache requires a real `modules-2` directory
or a Gradle Wrapper distribution. Running Java or Gradle processes and
uncertain activity block Gradle cleanup. An unrecognized Gradle layout
blocks cache writes even if the directory is empty.

An ordinary uv preview creates no `.lock`. After journaling the attempt,
the writer takes an exclusive, nonblocking lock relative to the pinned
`~/.cache/uv` directory. Contention stops the batch. An empty, single-link
regular file named `.git` is allowed only directly inside `sdists-v<digits>`
under a cache with a valid `CACHEDIR.TAG`. The writer rechecks the tree
under lock and verifies the lock identity through the Trash receipt.
A changed identity after dispatch leaves the outcome unknown. A newly
created lock stays in place even after refusal. Removing the lock could
leave another process waiting on the wrong inode.

For a tagged uv cache, a Trash move also accepts empty, owned, single-link
mode `0666` lock files at the root and in versioned wheel buckets. Only
the root lock can be named just `.lock`. Wheel locks require a name before
the suffix. Wheel links must point back by exactly the directory depth
to a single leaf in
`archive-v<digits>`. The walker checks the link text without following it.
Neither exception applies to permanent removal. This includes
`trash-empty`, which refuses to purge a moved cache with these links
or shared locks. An offline install of a local wheel with uv 0.14.0
produced both layouts on the Mac mini. Rust and
Blood returned the same 28,672-byte plan and digest. The fixture writer
refused while a shared lock was held, then moved the same directory after
release. Both attempts had matching journal outcomes.

Toolchain inventory includes Swiftly-managed installations for context.
Review and execution exclude those rows. Blood checks every local link,
including `swift-latest.xctoolchain`, and refuses a mapped or ambiguous
target. A custom Swiftly home must be inside HOME and outside the target.
An eligible bundle can contain a compiler symlink. For permanent removal,
Blood opens the link itself and checks its identity before removing it.
A link from another toolchain to the bundle still protects the bundle.
Finder may omit `SWIFTLY_HOME_DIR`. Desktop withholds approval when it
cannot see the owner configuration. Review the plan from a terminal with
the correct `SWIFTLY_HOME_DIR` in that case. This blocks the complete
selection, including a free-space plan with such a toolchain. An existing
configuration can be stale. Confirm the active Swiftly home before cleanup.
Activity and Swiftly configuration can still change after the last check.

The planner checks protection, ownership, directory identity and allocation.
For tagged caches it also checks Git activity, tracked files, pause markers
and build processes. It withholds a plan when it cannot establish eligibility,
including configurations that need package-manager discovery or Gradle inspection.
Within Homebrew, Trash can carry an owned link naming one sibling or a
direct file under `downloads/`. Both validators inspect the link text
without following it. Permanent removal refuses these links.
Outside the uv exception, a link in a fixed cache withholds the complete
plan. This can affect model stores and browser caches. Use `scan --all` to
inspect the remaining rows without receiving an incomplete digest.
The digest binds the operation, raw paths, project, identities, actions, danger
and size using the Rust v1 format. A project Trash move can carry an
owned symlink or hard link inside a directory. The walker never follows
the symlink. Permanent removal accepts a nested, singly linked symlink in
a verified project output or Swift toolchain. It still refuses hard-linked
files, linked ancestors and linked roots. The APFS snapshot records each
link as a leaf. Replacing it after the snapshot invalidates the check even
if the replacement points to the same destination.
After an interrupted permanent action, inspect the original parent for
`.devtrim-quarantine-*` and check the journal before attempting recovery.

The Trash preview describes a permanent purge. A hard-linked item carries a
conservative lower bound of zero. Private allocations of APFS clones still
require separate verification.

## Configuration and diagnostics

Explicit `--root` flags replace `roots` in `~/.config/devtrim.toml`. Without
either, discovery uses conventional project directories. Screen Studio
discovery in `app-storage` requires explicit roots. MCP reloads the file
for each tool call and honors roots supplied at server startup. Clients
cannot override the scan roots in a tool request.

An explicit `--root=` selects no projects, even alongside another root.
Omit the flag to use configured or default projects. Independent categories
such as caches can still have entries. With an empty flag, CLI cleanup
requires a fresh preview digest. MCP still requires host opt-in, a matching
digest and explicit approval. Recording growth, opening the TUI and writing
a dashboard require nonempty named roots when supplied.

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
