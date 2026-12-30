# devtrim in Blood

**0.29.0-alpha.1 is a read-only development build.** The current release
installation instructions apply to the Rust line. Keep that executable for
cleanup. The new CLI and Desktop share native Blood code and build separately
from Cargo and Rune. The shared `blood/` package declares the services it
needs. Only `blood-cli/` and `blood-desktop/` provide them at their entry
points. See [ADR-0002](adr/0002-blood-workspace.md).

## Build and verify

Use an Apple Silicon Mac with macOS 15 or newer, Xcode command-line tools,
Git, Python 3.10+ and [Blood 0.0.26](https://github.com/anomalyco/blood/releases/tag/v0.0.26)
on PATH. Verify the macOS arm64 archive against SHA-256
`d057a989731a975d68da322a5cee546b72dff5a0553ae9a7df0bf3cdbe2bf028`.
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
home and builds Desktop. The status check reads the host's system metrics
and process names without storing them. `./init.sh release` selects optimized output under
`target/blood/release`. Neither mode installs anything. Verify the Mach-O
architecture and minimum OS of both executables on a Mac before distributing
a build. Treat Linux results as portability checks only.

For a checkout on a mounted Mac disk, keep the compiler cache, temporary
files and build output on that disk. The CLI test creates its disposable home
inside the checkout. Under `/Volumes`, it verifies that the built-in protection
blocks suggestions even for folders absent from the user's protection list.
On an unprotected volume it verifies the highest-ranked eligible result.

## Apple Silicon test archive

Successful arm64 jobs save a `devtrim-blood-macos-arm64-test-*` artifact
for five days. Unpack that download and run `shasum -a 256 -c SHA256SUMS.txt`
next to the inner zip before extracting it. The archive contains the
`devtrim-blood` CLI, `devtrim Blood.app`, these instructions and the license.
After extraction, run `./devtrim-blood --version` from its folder. Keep the
existing `devtrim` command in place.

The app has an ad hoc signature for testing. It has no Developer ID signature
or [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
If macOS blocks the download, use the source build above. Leave Gatekeeper enabled.

## Scope

| Surface | Behavior in this build |
| --- | --- |
| `disk` | Home volume capacity and available bytes, including decimal and binary warning thresholds. |
| `growth [--since DAYS]` | Compare available space with the prior sample closest to the requested date. Defaults to seven days. The preview never records a sample. |
| `trash-empty` | Estimate the allocated bytes of each item in the current user's private `~/.Trash`. No item can be removed. |
| `status` | Sample macOS metrics once or use `--watch` in a terminal. Missing values appear in `unavailable`. The report includes process names. With no health inputs, `health.score` is `null`. Partial reports exit with status 1. |
| `analyze`, `largest`, `tui` | Directory inspection, allocated sizes, ranked project directories and interactive traversal. Use `--json` for noninteractive analysis. |
| `suggest`, `explain PATH` | Find directories outside the supported inventory or explain a path's relationship to its rows. Read `protect` from `~/.config/devtrim.toml`. Refuse incomplete configuration. |
| `scan`, `clean [category]`, `purge` | Size inventory only. The text scan shows the largest five items in categories with more than eight findings. Use `scan --all` or `scan --json` for all rows. No action plan or reclaim estimate is produced. |
| `app-storage` | WhatsApp group container metadata and Screen Studio bundles under explicitly supplied roots. |
| `worktrees [--root DIR]...` | Measure possible linked checkouts. A regular `.git` file also occurs in submodules and separate Git directories. This command never reads its target or invokes Git. |
| `uninstall APP` | Inspect an installed bundle and support paths keyed by its exact identifier. Accepts a name or an immediate bundle path in `/Applications` or `~/Applications`. |
| `optimize [--task NAME]...` | Describe `quicklook`, `fonts` and `launch-services`. Repeated selections keep their first position. No maintenance runs. |
| `icloud` | Large-file metadata and local allocation estimates. No content reads or eviction. |
| `snapshots` | Read-only `/usr/bin/tmutil listlocalsnapshots /` with a fixed environment and timeout. |
| `history` | Locked reading of the existing journal and three rotated generations. A missing journal stays absent. |
| `mcp` | Stdio only. `disk`, `largest`, `history`, `snapshots`, `scan` and `list_findings` have closed argument schemas. History accepts limits of 1 through 200. Explicit roots and writes are unavailable to clients. |
| `skill`, `manpage`, `completions` | References for the preview and Bash, Zsh and Fish completions. |
| Desktop | Blood UI in English or Brazilian Portuguese. Enter an absolute directory and request a scan. Results arrive from a worker. |

The project inventory recognizes local Git directories and regular gitfiles,
project manifests and pause markers. It never reads a gitfile pointer to infer
permission to clean. A withheld path shows the reason and zero measured bytes.
Cache coverage includes fixed tool locations and selected pnpm
metadata. Dynamic package-manager locations remain outside this build.
Xcode, simulator and Swift toolchain rows describe storage used, including
potentially active installations. Installer inventory covers direct, regular
installer files aged at least 30 days under Downloads and Desktop.
All ten category names are available in the CLI and the MCP filters.
The three additional inventories have narrower coverage than Rust.

- `clean docker` measures allocated blocks in the fixed Docker Desktop and
  OrbStack sparse VM images. It never contacts a daemon, reads container
  files or estimates the space a guest prune might release.
- `clean agents` measures selected Claude Code, Codex, Pi and OpenCode caches
  and the Codex and Claude installation directories. Versions in active use
  can be included. Session history stays out of this inventory.
- `clean leftovers` reports local Ollama and LM Studio model stores, recognized
  scratch names directly under each project root, and Supergoal evidence
  and performance directories under the root or its immediate children.
  A matching name cannot establish staleness. Git temporary objects and
  repository `.scratch` directories still require Git ownership checks.

The aggregate rows can overlap. Do not sum the results to predict free space.

`worktrees` stops discovery at each repository marker. Pass another root
explicitly to inspect a nested checkout. Branch names, liveness, dirtiness,
ownership and removal eligibility remain unknown.

`uninstall` accepts a regular, single-link `Contents/Info.plist` of at most
4 MiB. The reader supplies the bytes to the system `plutil` through stdin.
It checks the [bundle identifier](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundleidentifier)
against directory entries with exact spelling. Group containers are excluded.
The process check refuses a known running app or a failed probe. A successful
probe does not prove the app will stay closed.

`growth` reads the existing `devtrim/snapshots.jsonl` under an absolute
`XDG_STATE_HOME` or `~/.local/state`. The file must be a single-link regular
file owned by the current user, at most 4 MiB. Invalid records suppress the
forecast. Missing history leaves it unmeasured. Samples less than an hour apart
give a change in bytes only. The CLI cannot compare category totals because
Rust recorded bytes eligible for cleanup and Blood measures storage in use.
It rejects `--record`.

`trash-empty` reports estimates per top-level item. Hard links count once
within each item, so adding rows can overstate usage. A link, Git metadata,
a mount crossing or a failed measurement withholds the affected item and
returns status 1. The preview refuses `--only-devtrim` because it cannot
verify which items were moved by devtrim. It also refuses `--apply`.

`status --watch` refreshes two seconds after each sample. Press q or Escape to
quit. The terminal reports a partial sample even when the rows do not fit.
Use `status --json` for automation. Combining JSON and watch mode exits with
status 2.

MCP `scan` and `list_findings` inspect only the requested category when
one is supplied. Use `min_bytes`, `max_danger`, `query` and `limit` to narrow
the list. `total_matched` counts matches before the limit. When a scan is
incomplete, the response carries `isError`, details and any measurements
that succeeded. This preview cannot assess rebuild costs or issue plan digests.

Use `--root` to set project roots explicitly. The default discovery list
does not use config overrides. Protection matching checks whole path components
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
