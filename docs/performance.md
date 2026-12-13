# devtrim 0.23.0 performance measurements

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
