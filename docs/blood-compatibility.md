# Rust 0.28.0 and Blood 0.29.0-alpha.15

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

The optimized Mac build at `fbe1502` matched **103/106** general cases and
**147/150** expanded cases. Both comparisons exited 1. All 85 expanded
CLI cases matched. The two differing MCP replies sampled available space
and time. Dashboard JSON and embedded data differed in available space.
The current responsive stylesheet is 241 bytes longer than the one in
the release. Its JavaScript matched. No fields were normalized away.

All 48 populated plan comparisons, 48 package previews and 10 recorded
command comparisons passed. The two terminal interactions are assertion
checks, separate from these counts. No combined percentage describes the
remaining write or packaging differences.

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
| `trash-empty [--only-devtrim] [--confirm=N]` | 3/3 | Distinguishes missing, unreadable, mixed and measurable Trash. The journal filter is preview-only. Only the CLI may request a purge. |
| `explain PATH` | 3/3 | Includes explicit roots and protected paths. A literal tilde from an argv element stays literal. |
| `history [--limit N]` | 4/4 | Reads the journal and rotations. Checks include an absent file, a seeded result and invalid limits. |
| `tui` or no command | 1/1 | This count covers rejection of JSON. Both languages have separate interactive checks below. |
| `analyze [PATH]` | 3/3 | Folder sizes and hard links, explorer navigation and noninteractive JSON. |
| `largest [--top N]` | 5/5 | Ranks directories. Checks include explicit roots and the single-result limit. |
| `suggest [--top N]` | 1/1 | Reports unclassified folders. Also checked with a limit and in Desktop Growth. |
| `growth [--since DAYS] [--record]` | 3/3 | Reads a seeded baseline. Only the CLI writes a complete sample under lock. Live bytes and time can vary. |
| `snapshots` | 2/2 | Both binaries handle sandbox denial. A fake Time Machine response checks successful parsing separately. No host snapshots were requested. |
| `status [--watch]` | 2/3 | Live process and volume samples can differ. The general run includes refusal of watch with JSON. |
| `disk [--warn-below SIZE]` | 6/6 | Threshold, invalid input and live capacity checks. |
| `dashboard [PATH] [--output FILE] [--no-open]` | Separate | Private HTML and schema v1, nested map, links, summary limits, category commands, search, sorting and localization. Live bytes and stylesheet differ from the release. |
| `worktrees` | 2/2 | Read-only registry inspection. The fixture suite checks reciprocal links and untrusted markers. |
| `app-storage` | 2/2 | WhatsApp container metadata and explicitly rooted Screen Studio bundles. Checked with and without a root. |
| `icloud` | 2/2 | Sparse-file fixture and local allocation reporting. No download or eviction. |
| `uninstall APP` | 1/1 | Added populated text and JSON checks for an exact bundle identifier and an unrelated prefix match. Inspection only. |
| `optimize [--task NAME]…` | 2/2 | Quick Look, fonts and Launch Services previews, task order and invalid names. Actual account-wide maintenance was excluded. |
| `completions SHELL` | 3/3 | Bash, Zsh and Fish output. |
| `manpage` | 0/1 | The date, source wrapping and truthful version differ. |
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
| `node-modules` | Project markers, Git state and activity can withhold a target. Unreadable directories are disclosed. |
| `artifacts` | Checks include a cache tag and Git exclusions. A renamed or busy target cannot reuse the review. |
| `simulators` | Available and unavailable device records use a recorder. Live device removal was excluded. |
| `xcode` | Populated previews and exclusions. Archives stay protected. |
| `docker` | Recorded image, builder and Buildx cases. Blood requires verified local endpoint and owner evidence. No live daemon or volume operations. |
| `toolchains` | Swiftly, active links and process checks. Desktop verifies the configured owner in a disposable home. |
| `installers` | Age threshold and fresh identity checks on synthetic downloads. |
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
| `growth` | 0/1 | The current sample timestamp differed. |
| `disk` | 2/2 | Fractional and invalid warnings. |
| `snapshots` | 1/1 | Denied probe. |

## Terminal and Desktop

Both interfaces support English and Brazilian Portuguese. The terminal
pair test uses real pseudo-terminals to select a cache, compare the
permanent risk, switch back to Trash and quit without mutation. The Blood
suite also exercises navigation, search, resizing, confirmation, stopping
between attempts and lost receipts. Rust can request permanent actions,
empty Trash and issue owner commands from the terminal. Blood's terminal
can inspect these operations and request reviewed Trash moves only.

Desktop has 14 Blood scene tests and a real sibling CLI worker test.
The comparison below maps the seven Rust sections by purpose. It does
not establish identical pixels, accessibility behavior or keyboard coverage.

| Rust Desktop section | Blood | Evidence or remaining difference |
| --- | --- | --- |
| Overview | Category totals, recommended Trash review and free-space target | Rejects invalid goals and stale replies. A preview never approves itself. |
| Categories | Category links, inspector, search, cost filters, marks, Largest 6 | Ranking and marks change display only. Approval requires an unfiltered full plan. |
| Disk Explorer | Typed paths, parent navigation, Back and largest folders | Scene tests exercise navigation and restoration. |
| Growth & Runway | Baseline, current free space, remaining days, spikes, local snapshots and unexplained folders | Shared-scale bars replace Rust's chart. Both locales were rendered with a fixture. Saving a sample requires the CLI. |
| Machine Vitals | Status report and missing metrics | A live sample is time-dependent. No paired native screen run. |
| History | Journal entries and outcome details | Unknown results block another attempt in that session. |
| Settings & MCP | Scope, effective settings, theme, language, MCP guidance and permanent preview | The Blood sibling accepts reviewed Trash moves only. Rust can request permanent and typed command actions. |

The menu can navigate or request previews. No menu action approves a
write. The Apple Silicon archive is ad hoc signed. Minimum-OS execution,
live menu behavior, a Developer ID signature, notarization and release
packaging are still open. The production workflow continues to ship Rust.
