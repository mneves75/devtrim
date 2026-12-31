# Rust 0.28.0 and Blood 0.29.0-alpha.20

**Keep Rust as the production executable.** Blood exposes all 25 Rust
command names, all ten categories and all 12 MCP tools. Some operations
still differ. A passing help screen says nothing about whether a cleanup
can run. Here is what the checks actually cover.

The baseline is the released [Apple Silicon executable](https://github.com/mneves75/devtrim/releases/tag/v0.28.0),
not a new build of the Rust sources on this branch. See
[tests.json](../tests.json) for binary digests and the observed results,
and [the Mac procedure](blood.md#compare-with-rust-0280) to repeat them.
All comparisons use disposable profiles. The writes in recorder builds
are confined to synthetic inputs. A matching preview is evidence for
selection, ordering and output only.

The alpha.20 Mac build at `8af73e8` matched **101/106** general cases and
**146/150** expanded cases. Both comparisons exited 1. All 106 exit codes
and stderr streams matched. The general differences were in the manual,
both live status displays, the MCP version and one free-space sample in
`growth --json`. Alpha.19 matched 102 because that sample agreed. All 85
expanded CLI cases matched. Three MCP replies and the dashboard sampled different available
space. The current dashboard stylesheet is 241 bytes longer than the one
in the release. Its JavaScript matched. No fields were normalized away.

All 52 populated plan comparisons, 48 package previews and 10 recorded
command comparisons passed. The plan cases need a Mac where Xcode is not
running. See the `xcode` row below for the difference when it is. The two terminal interactions are assertion
checks, separate from these counts. No combined percentage describes the
remaining write or packaging differences.

### Argument handling

The Apple Silicon comparison checks 803 distinct argument vectors. The
alpha.17 build at `5701809` matched 221. Of the 582 differences, 28 included
a different exit code. The updated parser matched all 803 on the same
fixture. These checks exercise spelling errors, short flags, literal
arguments, numeric bounds, empty paths and competing diagnostics. Each
invocation must leave the disposable profile unchanged. A suggestion
never selects a command.

### Explicit project roots

The [scope comparison](../scripts/tests/blood-surface.py) puts a tagged
project under `~/dev` alongside an independent GitHub CLI cache. An omitted
root and a valid flag both select the project. Rust treats the empty path
as a parent of every project root. One empty flag, two empty flags or an
empty flag alongside a valid root in either order select no projects.
The cache remains visible. This corrects the earlier mixed-root conclusion
from a fixture that could not distinguish the two selections.

| Same disposable inputs against Rust 0.28.0 | alpha.18 | alpha.19 |
| --- | ---: | ---: |
| CLI exit, stdout and stderr | 54/96 | 96/96 |
| MCP responses in read-only and opt-in modes | 112/192 | 192/192 |

The MCP comparison includes empty plans, independent cache previews,
missing consent and stale digests. It never sends a valid authorization.
CLI `explain` and MCP `explain_path` now use the same reviewed action,
danger and rebuild notes. The CLI JSON omits the category, while MCP
includes it on each offer.

At `d78b9e4`, the project explanation differed once. A repeat and ten
more groups of 192 MCP calls did not reproduce it. The cause is unknown.
At `5bf648f` the new diagnostics identified a separate difference in
`eligible_for_mcp_apply`. With the journal inside the proposed cache or
outside the home, Rust reported plan eligibility and Blood refused it.
Blood now reports eligibility from the reviewed actions, errors, danger
and host policy. A confirmed request with an unsafe journal still failed.

The [guarded checks](../scripts/tests/blood-guarded.py) replayed a genuine
project digest after adding a blank flag. Both CLI and MCP refused before
writing a journal entry. Separate approved cache moves preserved the
reviewed inode and produced matching receipts in the disposable sink.
The interactive CLI refused a blank root without a digest.

### Status and versioned output

With no available probes, both Mac programs exited 1 and printed
`health unknown`. Both JSON documents list four missing inputs and
Rust's initial score of 100. Check `missing_inputs` before interpreting
that number. The comparison also checks that each manual and MCP
handshake identifies its own binary. The manual body tokens agree
apart from the version, and the rest of the handshake matches.

### Nested links in reviewed output

In six paired cases the original Blood build at `f3beb1a` matched all
three Trash previews and refused all three permanent previews. The same
fixtures at `eb3d2ab` matched Rust in both modes. The cases used Swift
toolchains, `node_modules` and tagged project output. A fourth permanent
plan in the full suite covers Cargo `target`.

The fixture CLI removed rebuilt `node_modules`, Cargo `target` and tagged
output while preserving the Git metadata their links referenced and
the earlier Trash copies.
The APFS harness separately replaced a link with one naming the same
destination after the native snapshot. Blood restored the directory
without removing the replacement. These checks do not cover every
concurrent change between the last check and unlink.

Blood refuses nested symlinks with more than one name or with group or
other write bits. The native harness confirmed refusal for a two-name
link. The Rust source has no corresponding mode check in its removal
walk. No paired executable measurement establishes the outcome for
unusual link permissions. See the [review notes](handoffs/2026-12-31-1329-blood-permanent-review.md).

### Process activity during a review

With 800 short-lived processes, a read-only Mac experiment found 19
inconclusive observations in 60 samples before the fix and zero in 60
after it. Blood rechecks a process that is changing identity or has
no named mapping yet. A mapped file in the fixture blocked a
previously reviewed operation. Closing the mapping restored the digest.
These checks never repeat a move.

That fix covered file mappings only. The separate check for running
Gradle, Xcode and build tools still gave up on the first process it caught
starting or exiting. With other work running on the same Mac, alpha.20
before the fix refused 8 of 612 cache previews that Rust accepted. Both
checks now follow Rust. They ask again every 10 ms while the process
belongs to the same user and drop it once it has left that list, as `ps`
and `sudo` do from their start. About a second without an answer still
withholds the plan. The corrected build refused none of 531 previews on
the same fixture. A guarded test keeps short-lived processes running
during 40 previews and then confirms that a Gradle daemon still blocks.

### How future changes are checked

Apple Silicon CI runs [the interface comparison](../scripts/tests/blood-surface.py)
against Rust and Blood from the same checkout. It checks command names,
complete help, all three completions, seeded history, six MCP configurations,
populated CLI output, tool calls, project selection, the dashboard and
both terminal locales. The fixed status and metadata checks run here too.
The same check runs the 52 populated plan cases, including selection order,
excluded paths, disclosures, digest changes and active project checks.
It logs differences in live free space and time after validating the types,
bounds and sample time. A missing sample, altered stylesheet or changed
plan fails CI. The release comparisons above still count live differences.
The two checks answer different questions. The current Rust sources
already include the same responsive dashboard styles as Blood.

## CLI

The middle column counts strict matches out of cases in
[blood-parity.py](../scripts/tests/blood-parity.py). The separate
[feature checks](../scripts/tests/blood-features.py) cover populated
output, alternate help forms, flag combinations, refusals, the dashboard
and terminal interaction. The two columns have different denominators.

| Rust command | Strict | Blood behavior and additional evidence |
| --- | ---: | --- |
| `scan [--all]` | 3/3 | Groups results, keeps JSON order and shows the largest five in a long group. The summary preserves explicit roots and errors. A healthy category stays visible when another is unreadable. |
| `clean [all\|CATEGORY]` | 15/15 | Same category names and selected populated plan digests. A partial report cannot authorize a write. See the category checks below. |
| `purge` | 2/2 | Shared project walk for build output and dependencies. Explicit root, Git and paused checkout rules still apply. |
| `free SIZE` | 2/2 | Ranks by recovery cost and danger, then size. Populated checks compare selection and shortfall. Incomplete reviews select zero bytes. |
| `trash-empty [--only-devtrim] [--confirm=N]` | 3/3 | Distinguishes missing, unreadable, mixed and measurable Trash. The journal filter is preview-only. The CLI and TUI can request a purge. |
| `explain PATH` | 3/3 | Includes explicit roots and protected paths. A literal tilde from an argv element stays literal. |
| `history [--limit N]` | 4/4 | Reads the journal and rotations. Checks include an absent file, a seeded result and invalid limits. |
| `tui` or no command | 1/1 | This count covers rejection of JSON. Both languages have separate interactive checks below. |
| `analyze [PATH]` | 3/3 | Folder sizes and hard links, explorer navigation and noninteractive JSON. |
| `largest [--top N]` | 5/5 | Ranks directories. Checks include explicit roots and the single-result limit. |
| `suggest [--top N]` | 1/1 | Reports unclassified folders. Also checked with a limit and in Desktop Growth. |
| `growth [--since DAYS] [--record]` | 3/3 | The seeded baseline matched on this run. Only the CLI writes a complete sample under lock. Live bytes and time can vary. |
| `snapshots` | 2/2 | Both binaries handle sandbox denial. A fake Time Machine response checks successful parsing separately. No host snapshots were requested. |
| `status [--watch]` | 1/3 | Both live reports differed. In JSON the only difference was process resident memory. Both rejected watch with JSON. |
| `disk [--warn-below SIZE]` | 6/6 | Threshold, invalid input and live capacity checks. |
| `dashboard [PATH] [--output FILE] [--no-open]` | Separate | Private HTML and schema v1, nested map, links, summary limits, category commands, search, sorting and localization. The responsive stylesheet and live free space differed. |
| `worktrees` | 2/2 | Read-only registry inspection. The fixture suite checks reciprocal links and untrusted markers. |
| `app-storage` | 2/2 | WhatsApp container metadata and explicitly rooted Screen Studio bundles. Checked with and without a root. |
| `icloud` | 2/2 | Sparse-file fixture and local allocation reporting. No download or eviction. |
| `uninstall APP` | 1/1 | Added populated text and JSON checks for an exact bundle identifier and an unrelated prefix match. Inspection only. |
| `optimize [--task NAME]…` | 2/2 | Quick Look, fonts and Launch Services previews, task order and invalid names. Actual account-wide maintenance was excluded. |
| `completions SHELL` | 3/3 | Bash, Zsh and Fish output. |
| `manpage` | 0/1 | The title case, date, source wrapping and version differ. Blood passes `mandoc -Tlint`. The rendered command descriptions match. |
| `mcp [--structured-only] [--allow-apply]` | 3/4 | The server reports its own version. See tool calls below. |
| `skill` | 1/1 | Embedded reference compared with the release. |

The remaining general cases cover help and parser errors. Global flags
include `--json`, repeated `--root`, `--apply`, `-y` or `--yes`, `--yolo`,
`--shred` and `--expect-digest`. Prompt flags alone remain previews.
Blood requires an exact digest for unattended reviewed cleanup. A changed
mode requires a new review. Blood keeps agent data Trash-only, including
the suggestion shown by a permanent-mode inventory.

## Categories

| Category | What the comparison or control demonstrates |
| --- | --- |
| `caches` | Fixed caches, tagged uv layout, Gradle and pnpm boundaries. Four npm profiles, Homebrew and Go use owner fixtures. A private rename tests the guarded path. |
| `node-modules` | The permanent preview of a project with internal, external, dangling and cyclic symlinks matches Rust. Git, age and activity checks still apply. |
| `artifacts` | Named Cargo output and a tagged directory with nested symlinks match Rust’s permanent plans. A renamed or busy target cannot reuse the review. |
| `simulators` | Available and unavailable device records use a recorder. Live device removal was excluded. |
| `xcode` | DeviceSupport permanent removal and split DerivedData controls. Removing the checkout evidence blocks dispatch. Archives stay protected. **Open difference:** while Xcode runs, Rust skips only the DerivedData that changed recently or is open and plans the rest. Blood refuses the whole Xcode plan. |
| `docker` | Recorded image, builder and Buildx cases. Blood requires verified local endpoint and owner evidence. No live daemon or volume operations. |
| `toolchains` | The Desktop worker permanently removed a linked fixture and preserved the active compiler outside it. Replacing a link after the snapshot restored the bundle in the APFS harness. A hard-linked compiler blocked the permanent preview. |
| `installers` | Age threshold and fresh identity checks. A regular fixture succeeded. A package directory and a hard-linked disk image were refused. |
| `agents` | Cache, history, active writers and standalone release contention. Metadata checks do not inspect transcript contents. No permanent removal. |
| `leftovers` | Report-only Git and scratch evidence, local models and incomplete traversal. |

[Plan comparisons](../scripts/tests/blood-plan-parity.py) check populated CLI and
MCP results. [Package comparisons](../scripts/tests/blood-packages.py)
use the pinned executables for previews and isolated builds for moves.
[Command comparisons](../scripts/tests/blood-command-parity.py) use recorders
for command evidence. They cannot certify a live daemon or a personal Mac.

## MCP

Both servers advertise the same tool list. These figures compare the
decoded replies from a single session per binary. They count refusals
with matching errors as matches. A successful write is checked separately
with explicit consent and a pinned fixture.

| Tool | Matches | Cases |
| --- | ---: | --- |
| `overview` | 0/1 | Free bytes changed between samples. |
| `scan` | 11/11 | All categories and each one individually. |
| `list_findings` | 12/12 | All categories, individual scope and combined filters. |
| `plan` | 14/14 | Categories, aggregate operations, missing or invalid arguments. |
| `apply` | 16/16 | Defaults, rejected writes, invalid operations and a size goal. No live execution. |
| `explain_path` | 2/2 | Home notation and a relative path. |
| `suggest` | 1/1 | Limited result. |
| `history` | 1/1 | One-entry limit. |
| `free_plan` | 2/2 | Valid and invalid sizes. |
| `growth` | 0/1 | The current free-space sample changed. |
| `disk` | 1/2 | The sample with a fractional warning changed. The invalid warning matched. |
| `snapshots` | 1/1 | Denied probe. |

## Terminal and Desktop

Both interfaces support English and Brazilian Portuguese. The terminal
pair test uses real pseudo-terminals to select a cache, compare the
permanent risk, switch back to Trash and quit without mutation. The Blood
suite also exercises navigation, search, resizing, confirmation, stopping
between attempts and lost receipts. Both terminals can request permanent
file actions, empty Trash and issue Docker and simulator commands. Blood
binds each confirmation to eight digest digits. Permanent deletion adds
the whole GB to the challenge. Its progress screen shows the current item,
time elapsed, item count and estimated bytes processed. A stop lets the
current attempt finish. Nothing is retried automatically.

Desktop has 16 Blood scene tests and a real sibling CLI worker test.
The comparison below maps the seven Rust sections by purpose. It does
not establish identical pixels, accessibility behavior or keyboard coverage.

| Rust Desktop section | Blood | Evidence or remaining difference |
| --- | --- | --- |
| Overview | Measured when the app opens and after an applied plan, as in Rust. Disk usage, capacity forecast, reclaimable total, a size per category, seven largest category totals, suggested Trash review and free-space target | Aggregates interleaved rows before ranking. Rejects invalid goals and stale replies. Rust shows rebuild costs and the largest items here. Blood shows them after **Scan all categories**. |
| Categories | Category links, inspector, search, cost filters, marks, Largest 6 | Ranking and marks change display only. Approval requires an unfiltered full plan. |
| Disk Explorer | Typed paths, parent navigation, Back and largest folders | Scene tests exercise navigation and restoration. |
| Growth & Runway | Baseline, current free space, remaining days, spikes, local snapshots and unexplained folders | Shared-scale bars replace Rust's chart. Both locales were rendered with a fixture. Saving a sample requires the CLI. |
| Machine Vitals | Status report and missing metrics | A live sample is time-dependent. No paired native screen run. |
| History | Journal entries and outcome details | Unknown results block another attempt in that session. |
| Settings & MCP | Scope, effective settings, theme, language, MCP guidance and permanent mode | The sibling verifies the digest for Trash, permanent files and typed commands. Wrong GB, stale revisions and duplicate confirmation cannot approve a second action. |

The worker sent one Trash move and four permanent file actions through the
disposable CLI. Docker and simulator requests reached recorders. The
ordered receipt must match the reviewed actions, paths, sizes and totals.
After a lost receipt the app refuses further applies in that session.
MCP still requires explicit opt-in and remains limited to eligible Trash
moves. Neither interface can empty Trash.

The menu can navigate or request previews. No menu action approves a
write. The Apple Silicon archive is ad hoc signed. The
[macOS 15.8.3 job](https://github.com/mneves75/devtrim/actions/runs/53003984774/job/164120262185)
downloaded the macOS 26 job's exact archive by ID, checked its signature,
rendered both locales, ran CLI guard and status checks, and exercised
installation and rollback. Live menu behavior, a Developer ID signature, notarization and release
packaging are still open. The production workflow continues to ship Rust.
