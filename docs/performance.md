# devtrim performance measurements

## 0.28.0 candidate (2026-12-29)

The Linux microbenchmark copied the ranking and selection routines from
`4f87d47` and the candidate into an optimized Rust 1.100.1 executable. The
synthetic finding owned label, display path, target, note and project strings.
Each of 100,000 rows had size `(index * 3571) % 9781`. Times are medians
of 13 iterations with input and output behind `black_box`. Peak RSS comes
from Linux VmHWM and includes the fixture and correctness checks.

| Operation | Baseline | Bounded selection | With cutoff, final replay |
|---|---:|---:|---:|
| Top five, 100,000 rows | 78.714 ms | 1.873 ms | 0.698 ms |
| Peak process RSS | 83,356 KiB | 38,336 KiB | 38,296 KiB |
| Top five, 100 rows | 27.803 µs | — | 0.749 µs |

On the large input this isolated operation took 113 times less time and
peak RSS fell 54%. The omitted subtotal stayed 488,929,780 bytes. The
fixed-seed property `scan_highlights_match_full_ranking` compares the
actual report routine with a stable full sort and a wider integer sum.
Looking up the middle highlighted row 100 times without filtering fell from
69.789 ms to 395 ns in the harness. An indexed lookup does almost no work.
That result excludes keyboard events, rendering and scanning.

For the Linux CI installer, the serial runs took 18.258 and 13.276 s.
Parallel runs took 9.787 and 8.031 s. The medians fell 43.5% (15.767 to
8.909 s). A checksum mismatch and a failed download both withheld all tool
paths. Two runs cannot isolate network noise or predict total CI duration.

### Mac mini whole scan

On an M4 Mac mini, Rust 1.100.1 built `4f87d47` and `73cf6e2` with
`--profile fast-release --locked`. The compiler reported a debug-symbol
stripping warning for both local binaries. The measurements below cover
those builds. The hosted release has its own build and verification steps.

`scripts/perf/corpus.sh` created 32,179 entries with the default parameters.
`scripts/perf/ab.sh` warmed each executable three times and measured 15
runs per executable in each order. The first two attempts exceeded the
host load limit of 5.0 before or during measurement (5.23 and 5.37).
The accepted run stayed below it at all four checkpoints (3.17 to 4.44).
No override was used. Both binaries returned 110 findings, zero errors
and 46,575 identical JSON bytes before and after timing.

| Metric, 30 runs per executable | 0.27.2 | 0.28.0 candidate |
|---|---:|---:|
| Median wall time | 132.270 ms | 131.764 ms |
| p95 wall time, nearest rank | 135.789 ms | 135.348 ms |
| Median peak resident memory | 9,306,112 B | 9,314,304 B |

Seven further runs per binary with `scripts/perf/counters.py` recorded
87 child processes each and median CPU time of 0.60 s including children.
The small differences in time and memory do not establish a meaningful
end-to-end improvement. The fixture exercises a local preview with stubbed
package managers. It cannot predict speed on a different disk or workload.

### Mac mini text scan and ranking

With plain `scan`, the two large categories had 80 and 20 findings. The only output change was the 91-byte Review first line. Across 30 runs per binary the median went from 132.105 to 131.560 ms and p95 from 139.589 to 137.627 ms. The direction of the small median change depended on run order.

The fixture shape, compiler and build profile were the same as above.
Each executable ran three warmups and 15 measurements per order. All five
load readings stayed under 4.41 on ten CPUs. Median peak resident memory
was 9,289,728 B before and 9,183,232 B after. The candidate was 0.18 ms
slower in the first order and 1.30 ms faster in the second.

In a separate instrumented build, 30 text scans made exactly two ranking calls apiece. Together the calls took a median 2.40 µs per scan, or 0.00181% of elapsed time. Both `scan --json` and `scan --all` bypass ranking. These timings do not compare programming languages.

We timed just the call to `scan_highlights` using `Instant`, before logging.
The p95 was 4.75 µs including clock overhead. No measurements from the
instrumented program entered the binary comparison. Both omitting the
suggestion and altering a finding count failed the output check.

## Page budget (2026-12-28)

Run `python3 -B scripts/perf/site.py <chrome>`. It serves the tracked site
with gzip level 6, excludes the local dashboard template and disables the
browser cache. Each page gets three measured navigations at 1280×800 and
390×844 in both en-US and pt-BR. Chrome emulates 400 ms latency, 500 kbit/s
down and 250 kbit/s up. Loading and largest contentful paint must each take
less than 1,000 ms in **every** sample. Interaction checks run once per
combination. Switching languages deliberately changes text, so the probe
checks translation and search separately from unexpected layout shifts.

Before the change, a timing-only probe on GitHub Pages exceeded the budget
on 12 of 24 navigations. Peak load/paint was 1,133.9/1,152 ms for the home
page and 1,014.9/624 ms for the manual. Hosting and machine load affect
timings. A checkout measurement cannot establish live delivery time.

The landing page no longer needs a separate blocking stylesheet request.
`scripts/site/csp.py --write index.html` embeds `styles.css` and hashes it.
Waiting for the translated content before painting prevented a Portuguese
mobile paragraph from moving the install box down one line. The copy button
reserves space for “Selecionado”. Chrome exercises successful copy, verified
selection and manual selection. The manual shrank from 33,173 to 30,167
bytes compressed locally. The table below records maxima, including misses
on the shared development machine. A miss fails that run even on a busy host.

| Local trial | Home load / paint | Manual load / paint | Under 1 s | Unexpected shifts |
|---|---:|---:|---:|---:|
| Embedded CSS and copy feedback | 780.8 / 824 ms | 958.2 / 624 ms | 24/24 | 0 |
| Shorter manual, concurrent builds | 800.1 / 916 ms | 934.4 / 1,052 ms | 23/24 | 0 |
| Reserved space for the manual title | 804.6 / 828 ms | 943.2 / 628 ms | 24/24 | 0 |
| Shared server for real and broken pages | 823.9 / 860 ms | 931.2 / 596 ms | 24/24 | 0 |

Chrome on [Linux](https://github.com/mneves75/devtrim/actions/runs/52218806714/job/161479620039)
caught a shift that the Mac missed. Translating the manual title moved its
version label at 1280×800. The title now takes the available space on its
line, with the same starting width in both languages. The browser check
also compares the label's position before and after switching languages.

On [Linux at bd9fd66](https://github.com/mneves75/devtrim/actions/runs/52219656173/job/161482340725)
all 24 visits passed with zero unexpected shifts. Home load and paint peaked
at 717.5 and 744 ms. The manual reached 916.8 and 556 ms. That leaves
83.2 ms on the slowest load. At 500 kbit/s another 5 kB would take roughly
80 ms to transfer. Check compressed size when expanding the manual.

### Release measurements at `190ff11`

The [main job](https://github.com/mneves75/devtrim/actions/runs/52228363685/job/161510168890)
used a local server on Linux. The two macOS clients measured the public
GitHub Pages site directly. All used the same slow profile with 24 cold
visits each and observed zero unexpected shifts. The deployed HTML and
CSS matched the commit. These runs preceded the release-link update.

| Source and client | Peak load | Peak paint | Under 1 s |
|---|---:|---:|---:|
| Checkout, Linux CI | 916.3 ms | 744 ms | 24/24 |
| GitHub Pages, busy Mac | 1,091.2 ms | 2,208 ms | 15/24 |
| GitHub Pages, second Mac | 929.9 ms | 752 ms | 24/24 |

On the busy Mac all six mobile home-page paints exceeded one second.
Three desktop manual visits also exceeded the limit. Differences between
clients and network paths prevent attributing the misses to a single cause.
The budget rejects every miss. To repeat a direct measurement, run

```sh
node scripts/perf/pageload.mjs google-chrome https://mneves75.github.io/devtrim/ 3 1000 --slow-flows index.html MANUAL.html
```

## 0.27.0 measurements (2026-12-27)

Paired LTO `--release` comparison (`devtrim-0.26.2` at `e352d21` vs `devtrim-step2` at `2b6f387`,
3 runs each via `scripts/perf/counters.py --compare`, byte-identical stdout):

| Fixture | Command | Instr (self) | CPU s (+kids) | Peak MiB | Spawns (PATH) | Wall s* |
|---|---|---:|---:|---:|---:|---:|
| `hotpaths` (6 repos × 2 worktrees, superproject, `.gradle`) | `worktrees --json` | 654.5M -> 555.8M (-15.1%) | 1.29 -> 0.86 (-33.3%) | 3.5 -> 3.6 | 84 -> 72 (-14.3%) | 2.04 -> 0.27 (7.56x) |
| `hotpaths` | `scan --json` | 875.4M -> 777.7M (-11.2%) | 0.56 -> 0.45 (-19.6%) | 7.9 -> 4.7 (-40.5%) | 29 -> 29 | 0.23 -> 0.14 |
| `hotpaths` | `clean caches --json` | 218.2M -> 177.5M (-18.6%) | 0.07 -> 0.06 (-14.3%) | 3.2 -> 2.9 (-9.4%) | 2 -> 2 | 0.10 -> 0.12 |
| `corpus` (20 stale, 5 recent, 20k noise) | `scan --json` | 1,916.9M -> 1,808.1M (-5.7%) | 1.80 -> 1.68 (-6.7%) | 5.3 -> 5.1 | 87 -> 87 | 0.70 -> 0.66 |
| `corpus` | `purge --json` | 1,584.3M -> 1,544.2M (-2.5%) | 1.55 -> 1.49 (-3.9%) | 4.9 -> 4.7 | 85 -> 85 | 0.65 -> 0.70 |
| `corpus` | `worktrees --json` | 778.2M -> 745.7M (-4.2%) | 0.20 -> 0.19 (-5.0%) | 3.2 -> 2.8 (-12.5%) | 0 -> 0 | 0.25 -> 0.22 |

\* Wall time is indicative on a busy Mac; `hotpaths` was an ad-hoc local synthetic fixture (not checked in), `/bin/ls -lde` spawns are outside `PATH` shims (`-0.43 s` CPU on `worktrees --json`), and post-review commits were not re-benchmarked because D-48 intentionally changed CLI behavior for `java Main -jar absent.jar`.

An earlier run, before the clipboard selection change, used
`pageload.mjs --slow-flows` (cache off, 400 ms RTT, 500/250 kbit/s, desktop `1280x800` &
mobile `390x844`, `en-US` & `pt-BR`). It passed 12/12 with **0 layout shifts** and 0 CSP
violations (`index.html` 69,830 B, `MANUAL.html` 100,766 B, paginated 1,000-entry
`dashboard.html` 53,745 B).

## 0.26.0 measurements (2026-12-24)

`purge --json` on a disposable home with 241 projects, the released 0.25.1 and a debug
build of this version run in turn, nine times each, on a Mac with about 2,000 processes
and a load average above 800:

| | 0.25.1 | 0.26.0 |
|---|---:|---:|
| Median time | 7.93 s | 0.34 s |
| Slowest | 12.19 s | 0.61 s |
| Gave up because processes kept changing | 9 of 9 | 0 of 9 |

The difference is one question, which builds are running. 0.25.1 started `pgrep` and
`lsof` for it, and started over when a process had come or gone meanwhile; 0.26.0 asks the
kernel (incident D-33). The rest of a scan costs what it did.

| Checks, on GitHub's runners | 0.25.2 | 0.26.0 |
|---|---:|---:|
| Planted violations | four jobs of 499, 399, 463 and 374 s | two jobs of 131 and 151 s |
| macOS checks, MSRV tests and release build | one job of 394 s | three jobs side by side, 146, 92 and 142 s |

Every planted fault is now compiled into one build and chosen at run time, instead of one
build for each of 321 runs. The MSRV tests and the release build no longer wait for the
tests, and the integration tests are linked once instead of twelve times.

| Size | 0.25.2 | 0.26.0 |
|---|---:|---:|
| `src` and `crates`, lines added and removed | | +2,203, −3,347 |
| `tests` and `scripts`, lines added and removed | | +1,317, −1,911 |
| `index.html`, gzip-6 | 11,996 B | 12,014 B |
| `MANUAL.html`, gzip-6 | 32,887 B | 32,926 B |

`pageload.mjs --slow-flows` (cache off, 400 ms round trip, 500 kbit/s) reports no layout
shift on load or after interaction for `index.html`, `MANUAL.html` and a 241-child
dashboard, at desktop and phone width, in English and Portuguese.

## 0.25.0 measurements (2026-12-22)

Other work kept the measuring machine's load average above 300, so nothing here
is a local wall-clock time. Processes, CPU time of the process tree
(`scripts/perf/counters.py`), bytes and layout shifts depend little on load; CI
times come from GitHub's own runners.

| Workload | 0.24.0 | 0.25.0 | Reason |
|---|---:|---:|---|
| Both site videos | 7,599,807 B | 3,482,032 B | re-encoded; mean VMAF 94.7 or more against the previous files |
| `index.html`, gzip-6 | 11,974 B | 11,996 B | language marks |
| `MANUAL.html`, gzip-6 | 32,531 B | 32,665 B | a `DEVTRIM_LANG` paragraph |
| Previews that failed in a busy home folder | 6 of 150 | 0 of 300 | incident D-25 |
| Checks before a release may build, beta and production | 67 and 73 min | 13 and 14 min | the shared, sharded `gates.yml`; GitHub starts only some of the macOS jobs at once |

A scan costs what it did: `scan --json` starts 89 processes in both versions, and
CPU time and instructions differ by 3% or less for `scan`, `purge` and
`clean node-modules`. One `git ls-files -z --with-tree=HEAD` per repository instead
of `ls-files` and `ls-tree` started 69 and used 15% less CPU, but in a sparse
repository it stores tree objects, and a preview must store nothing
(`eval_a_preview_stores_nothing_in_a_sparse_repository`). It was taken out.

Building three planted mutants at once instead of two took the four CI shards from
398, 454, 487 and 353 s to 341, 342, 413 and 362 s.

`pageload.mjs --slow-flows` (cache off, 400 ms round trip, 500 kbit/s) reports no
layout shift on load or after interaction for `index.html`, `MANUAL.html` and a
240-child dashboard with its warning banner, at desktop and phone width, in
English and Portuguese. What moved before, and why:

| What moved | Cause | Fix |
|---|---|---|
| Copy buttons, in Portuguese | the translated label is wider | the width fits both languages |
| Site header, below 626 px | its links wrapped onto a second row | one row down to 320 px |
| Dashboard header, banner and "Disk explorer" heading | Chrome painted them before the buttons beside them had arrived | `rel="expect"` holds the first paint until the page is parsed |
| Dashboard legend, in Portuguese | it was painted in English and then translated | the same |

The dashboard is one file opened from disk, so holding its first paint costs
nothing a reader can see. The two site pages are not held: they arrive over a
network, and showing text early matters more there.

## 0.24.0 measurements (2026-12-19)

Local Apple silicon measurements comparing `0.24.0` working tree (`devtrim-after`)
against `650729c` and Homebrew `0.23.0`. Note that the `hyperfine` after-run
occurred under elevated host load (so compare `650729c` and `devtrim-after`
within the same noisy batch rather than across quiet vs loaded runs).

| Workload | Before | After | Delta / Reason |
|---|---:|---:|---|
| Full scan `hyperfine` (15 runs, quiet baseline) | `0.23.0`: 120.86 ms median (121.88 ms mean) | `650729c`: 152.21 ms median (152.29 ms mean) | +25.9% from sequential `ls-files` + `ls-tree` |
| Full scan `hyperfine` (15 runs, same loaded host batch) | `650729c`: 247.03 ms median (245.71 ms mean) | `0.24.0`: 236.14 ms median (231.40 ms mean) | −10.9 ms median (−5.8% mean) via concurrent `TrackedIndex` + skipping `symlink_metadata` on `Info`/`None`; `0.23.0` in same batch: 219.80 ms median (237.55 ms mean) |
| 3,021-node dashboard HTML (`dash-10k`, raw) | 148,288 B | 118,810 B | −29,478 B (−19.9%) via positional `CompactNode` tuples |
| 3,021-node dashboard HTML (`dash-10k`, gzip-6) | 13,333 B | 14,880 B | +1,547 B (embedded `pt-BR` copy & CLS styles) |
| 240-child dashboard HTML (`dash-src`, raw) | 50,717 B | 51,069 B | +352 B (embedded `pt-BR` copy & CLS styles) |
| 240-child dashboard HTML (`dash-src`, gzip-6) | 11,766 B | 14,043 B | +2,277 B (embedded `pt-BR` copy & CLS styles) |
| `media/desktop-poster.webp` (1770×1140) | 65,494 B | 51,900 B | −13,594 B (−20.8%) re-encoded WebP |
| `media/demo-poster.webp` (960×540) | 9,434 B | 8,970 B | −464 B (−4.9%) re-encoded WebP |

### Slow-network browser loads & layout stability (`0.24.0`)

Measured with cache disabled over HTTP/1.1 gzip (400 ms RTT, 500/250 kbit/s)
using `scripts/perf/pageload.mjs --slow-flows` (3 runs each, `en-US`) and a
separate `pt-BR` load + EN↔PT toggle script (`cls-pt.mjs`).

| Page & viewport | Before (`650729c` EN load / LCP / wire B) | After (`0.24.0` EN load / LCP / wire B) | EN shifts / CSP | `pt-BR` load+toggle shifts / CSP |
|---|---:|---:|---:|---:|
| `index.html` desktop (1280×800) | 987.5 ms / 996 ms / 15,848 B | 1001.2 ms / 1012 ms / 17,447 B | 0 / 0 | 0 / 0 |
| `index.html` mobile (390×844) | 983.4 ms / 988 ms / 15,848 B | 985.1 ms / 996 ms / 17,447 B | 0 / 0 | 0 / 0 |
| `MANUAL.html` desktop (1280×800) | 899.1 ms / 516 ms / 31,558 B | 943.4 ms / 548 ms / 32,831 B | 0 / 0 | 0 / 0 |
| `MANUAL.html` mobile (390×844) | 915.2 ms / 528 ms / 31,558 B | 939.8 ms / 540 ms / 32,831 B | 0 / 0 | 0 / 0 |
| `dashboard.html` desktop (1280×800) | 618.9 ms / 552 ms / 12,048 B | 665.8 ms / 536 ms / 14,343 B | 0 / 0 | 0 / 0 |
| `dashboard.html` mobile (390×844) | 616.1 ms / 528 ms / 12,048 B | 635.2 ms / 500 ms / 14,343 B | 0 / 0 | 0 / 0 |

Initial `pt-BR` checks caught and fixed layout shifts on `index.html` desktop
(`0.00048`), `MANUAL.html` desktop (`0.00128`) and mobile (`0.23867`), and
`dashboard.html` desktop (`0.0042`) and mobile (`0.1644`). Root-cause fixes:
fixed inline widths on `.bar-links a`, `.manual-title h1`/`.chip`,
`#theme-toggle` (`text-align: start; white-space: nowrap`), `.snapshot-label`,
`.capture`, `.capture strong` (flex gap instead of bare space text node),
`.panel-heading button`, and mobile `.preview-count`, plus `min-block-size`
reservations on `#rec-intro` (`5lh`) and `#rec-note` (`3lh`).

`pageload.mjs` now pins `navigator.languages = ["en-US", "en"]` (macOS headless
Chrome ignores `--lang=en-US` when reporting `navigator.languages`).

`[profile.dev.package."*"] debug = false` trims dependency debuginfo in dev/test
builds, and `scripts/tests/planted-violations.py` schedules worker 0 on the
heaviest integration target first (LPT). Baseline cold `cargo test --locked
--all-targets --all-features` took 73.03 s (`lib` 23.90 s, `evals` 13.55 s,
`app_storage` 12.36 s, `eval_system` 4.35 s, `eval_safety` 3.12 s); warm
re-runs were not directly comparable to that cold baseline.

## 0.23.0 measurements

Local Apple silicon measurements against `1e2299e`, taken on 2026-12-13.
Individual changes were measured separately. These figures do not predict
total CI time or speed on a different filesystem.

| Workload | Before | After | Reason |
|---|---:|---:|---|
| Match 5,000 findings to reversed journal results | 748.225 ms | 0.411 ms | Build exact-key indexes once |
| Normalize 6,144 roots to 2,048 siblings | 483.236 ms | 3.447 ms | Each subtree is contiguous after sorting |
| MCP top three caches | 177.23 ms | 29.09 ms | Scan one requested category |
| MCP top three across all categories | 177.74 ms | 179.41 ms | Full scan still required |
| CLI scan | 177.57 ms | 180.82 ms | Overlapping ranges, no measured improvement |
| Dashboard More, synchronous click and layout | 89.90 ms | 47.85 ms | Keep existing rows |
| 17 terminal scenarios | 23.336 s | 6.864 s | Up to four independent PTYs |
| 64 model configurations | 5.604 s | 1.761 s | Up to four workers |
| Cold test build, 16 executables | 21.902 s | 15.822 s | Line tables only |
| Simulated Git hang | 30.01 s | 0.45 s | Only the timed query hangs |

The journal timing isolates the join in a release test with LTO off and 16
codegen units. Nine runs checked path, index and status. The root stress
case used a parent, a subfolder and a target for each sibling. Generated
tests compare both algorithms to simple reference implementations. These
two stress cases account for the large speedups.

The terminal and model numbers are medians of three runs. The build used
the mean of two fresh targets per profile in ABBA order. The Git fixture
comparison is one run per version. Production timeouts are unchanged.

One reliability change adds time. Creating a sibling fixture can change
the common directory's ctime while the CLI checks its configuration. A
concurrent stress run produced five refusals in 240 previews. The shared
test harness now allows concurrent commands but holds off sandbox setup
and removal during `run`. The replay had zero refusals in 240 previews.
Eight runs of the 40 system tests passed in 2.83–3.04 s each, up from
about 2.1 s. This lock covers one test process. Run separate builds'
integration suites sequentially when they share a checkout.

## Data transferred

| Workload | Before | After | Reduction |
|---|---:|---:|---:|
| Home and manual cold loads, desktop | 128,228 B | 52,355 B | 59.2% |
| Home and manual cold loads, mobile | 128,220 B | 52,349 B | 59.2% |
| CLI scan stdout | 57,765 B | 47,415 B | 17.9% |
| MCP scan, default | 110,407 B | 98,686 B | 10.6% |
| MCP scan, structured only | 110,407 B | 47,680 B | 56.8% |

The final HTTP/1.1 trial used gzip, one fresh Chrome context per page
and width, and counted headers. Desktop requests fell from 5,412 to
4,071 B and responses from 122,816 to 48,284 B. The manual response grew
by 510 B. Scrolling to both posters transfers another 76,592 B on desktop.
With scripting disabled, native video controls and text
links remain available without posters. These savings apply to initial
loads. The offline dashboard added 93–121 B to render stable notices.

CLI and MCP use local pipes. The MCP counts include an 87-byte request.
Run `bash scripts/perf/corpus.sh <fresh-home> 20 5 100 20000`, then use
the generated home and stub PATH as in `scripts/perf/ab.sh`. Compare
`scan --json` and MCP `scan` with empty arguments. For `list_findings`, set
`limit` to 3 with and without `category` set to `caches`. Timings are medians
of 16 alternating process runs per binary. Full scans returned 110 findings.
Require empty errors and matching decoded results before comparing times.
The filtered call only reports errors in the selected category.

## Layout stability

Run the [slow browser flows](agents/verification.md#performance-and-regression-checks)
with cache disabled at 390×844 and 1280×800, 400 ms RTT and 500/250 kbit/s.
The observer includes entries immediately after input. Search, navigation
and copy feedback produced eight shifts in the manual before the layout
changes. Dashboard fixtures produced 76 shifts across four runs. Reserving
the result area and rendering warnings up front removed the jumps. The
final two pages and a generated 240-child dashboard returned zero shifts
at both widths. Copy checks simulate both success and denial without
writing to the system clipboard. The separate dashboard batch timings
used 1,250 nodes.
