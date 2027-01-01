# Progress

## Blood 0.29.0-alpha.20 (2026-12-31)

- Desktop measures the disk once when it opens and again after an applied
  plan. A runner test drives the real timer. Nine deliberate breaks each
  failed the intended test.
- A repeated comparison on a busy Mac found 8 refusals in 612 cache
  previews that Rust accepted. The Gradle and Xcode process check gave up
  on processes that were starting, exiting or running `ps`. `ecac49c`
  follows Rust and the same measurement found 0 in 531. Repeat a preview
  under load before calling a single match parity.
- `blood-history-guard.py` failed once with no results in the apply reply
  and passed five later runs. The cause is unknown.
- An unrelated `xcodebuild` stopped the plan comparison, which passed
  52/52 on the same binary once it had ended. A stand-in process then
  showed a real difference: with Xcode running, Blood refuses the whole
  Xcode plan and Rust skips only the DerivedData in use. Match that next,
  in the preview and again before each move.

## Blood 0.29.0-alpha.19 (2026-12-31)

- Compare exact responses, including failure paths, on a tagged checkout
  under the default root and a separate cache. Confirm that changing
  project scope invalidates the original digest before journaling.
- Replayed the populated comparison on alpha.18 and the updated Mac CLI.
  CLI matches rose from 54/96 to 96/96 and MCP from 112/192 to 192/192.
  A blank root anywhere suppresses the entire project selection. The
  earlier mixed-root assumption was incorrect. Explanations now use
  verified findings on both surfaces.
- At `d78b9e4`, Mac release and preview packaging passed. One comparison
  differed on the MCP explanation of project output. A diagnostic
  repeat and 1,920 more calls across ten profiles did not reproduce it.
  Retain the failure and log field paths on any future disagreement.
- An empty tool search path exposed a separate Mac JSON difference.
  Rust returns 100 with all four health inputs missing, while the
  headline is unknown and the process exits 1. Check all three outcomes.
- At `5bf648f` the diagnostic identified a difference in
  `eligible_for_mcp_apply`. A separate controlled fixture reproduced a
  policy discrepancy with two journal locations. The preview now reports
  the Rust policy and the confirmed operation still rejects an unsafe
  journal. No confirmed request went to the released Rust executable.
- The release build at `2aca732` matched the 96 CLI and 192 MCP scope
  cases, 803 argument vectors, 52 plans, 48 package cases and 10 command
  recordings. Both raw comparisons exited 1, with 102/106 and 146/150
  matches. See [the comparison](docs/blood-compatibility.md).
- The Mac release suite, 16 Desktop scenes, packaging, manual lint and
  175 configurations across 23 bounded models passed. After independent
  review, `85de12f` verified blank-root refusal with an interactive
  terminal and digest drift across MCP server launches. The CLI and MCP
  refused the changed selection without writing to the fixture journal.
- All five Linux suites passed using the generic x86-64 build from the
  same sources. The two Mac CLIs produced identical previews on the
  2,048-file benchmark. Blood reduced median time by 42–46% and median
  peak RSS by 8–17% on these three commands.

## Blood 0.29.0-alpha.18 (2026-12-31)

- Require identical exit code, stdout and stderr on the released Rust
  CLI and a pristine disposable home after each argument comparison.
- At `5701809` the new comparison matched 221/803 argument vectors with
  28 different exits. The revised parser matched 803/803. Separate
  exploratory runs matched 561, 1,320, 42 and 29 cases with overlap.
- Keep empty paths distinct from absent paths. No suggestion changes
  dispatch. The CLI continues to reject empty roots for writes.
- At `0dc3425` all [seven checks](https://github.com/mneves75/devtrim/actions/runs/53003984774)
  passed, including the package on macOS 15.8.3. Mac release checks,
  16 Desktop scenes, five Linux suites and 175 configurations of 23
  bounded models passed. A populated project verified that an explicit
  empty root skips the default tree. Both write requests were refused.
- Against Rust 0.28.0 the argument comparison passed 803/803, populated
  plans 52/52, packages 48/48 and recorded commands 10/10. The two
  broader comparisons exited 1 at 102/106 and 146/150. See the
  [feature matrix](docs/blood-compatibility.md) for every difference.
  The Mac preview remains ad hoc signed. Production remains on Rust.
- The Apple Silicon CI comparison now reuses the populated plan fixtures.
  The pinned release run produced the same 52 results before and after
  extraction. A wrong candidate digest was refused before launching it.
- Review follow-up restored the bare-filename diagnostic and Rust's
  scan hint for an unresolved root. Two read-only MCP configurations
  now run in CI. An empty root still precludes a write-capable plan.
- On the rebuilt `15869ae` Mac package, all six MCP configurations matched.
  The same eight raw differences remained in the broader comparisons.
  The safety difference for opt-in planning with an empty root is
  recorded separately in `tests.json`.

## Blood 0.29.0-alpha.17 (2026-12-31)

- Compare linked output trees with the published Rust 0.28.0 CLI.
  Require matching permanent previews, no access to the destination,
  restoration after a stale snapshot and refusal for hard links.
- On the Mac mini the six paired preview checks changed from three to
  six matches. All 52 populated cases, the APFS harness, the guarded
  terminal and the Desktop sibling tests passed at `eb3d2ab`.
- [Seven checks passed](https://github.com/mneves75/devtrim/actions/runs/52998109502)
  at `57cebf7`. A macOS 15.8.3 runner retrieved the macOS 26 artifact
  by ID, verified the ad hoc signature, rendered both locales and exercised
  CLI guards, status, installation and rollback. The workflow policy rejects
  a different artifact ID or relaxed checksum.
- The Mac release suite, 16 Desktop scenes, five Linux suites and 175
  configurations of 23 bounded models passed. Raw comparisons matched
  103/106 and 148/150. Both exited 1. See [the matrix](docs/blood-compatibility.md)
  for the five differences. All 52 populated plans, 48 package previews
  and ten recorded commands matched.
- The extended CLI fixture removed named, tagged and Node output with links
  to Git metadata. All three receipts matched and the metadata and previous
  Trash copies survived. The review still lacks live interactive Mac
  evidence, signing, notarization and production packaging.
- In the same Swift bundle a single symlink allowed review and adding
  a hard link to the compiler blocked it. The APFS harness also refused
  a symlink with two names. The command guard blocked the separate
  permission probes before execution. That comparison is unverified.

## Blood 0.29.0-alpha.16 (2026-12-31)

- [The comparison](docs/blood-compatibility.md) covers 25 CLI commands,
  ten categories, 12 MCP tools, both TUI languages and seven Desktop
  sections. The optimized Mac build at `55fd1b2` matched 101/106 general
  and 148/150 expanded cases. Both strict runs exited 1. All 106 exit
  codes and stderr streams matched. Differences involved the manual,
  version metadata, process readings, free space and its derived growth
  estimates, and the responsive dashboard stylesheet.
- All 85 expanded CLI cases, 48 populated plans, 48 package previews and
  ten recorded command comparisons matched. The new same-checkout Mac
  check ran all 150 expanded cases and both terminal languages on GitHub
  at `54a08bc`. The hosted Foundation check verified two receipts on an
  isolated APFS volume. It did not use a personal Trash.
- Desktop grouped interleaved findings correctly and passed 16 scenes.
  Its fixture worker completed a Trash move, four permanent operations
  and two recorded commands. The TUI also handled selected Trash entries
  and stopping after the current item. A linked Swift bundle no longer
  receives a permanent digest. Its Trash move preserved the link.
- A standalone Codex plan comparison stopped on a missing structured MCP
  reply. More precise diagnostics identified an inconclusive process
  check. With 800 short-lived children, the read-only probe went from
  19 inconclusive samples in 60 to zero in 60. All 60 paired comparisons
  across 20 fresh profiles passed after the change. A file held in memory
  still prevented the reviewed operation.
- The optimized Mac suite, ad hoc package, installation and rollback
  passed. All five generic Linux suites passed. The first Linux run
  missed the early stop window during terminal transcript replay. The
  test now waits for the new frame, with the same outcome assertions.
  Both locales passed on both platforms with unchanged executables.
  The bounded checks produced 175 expected results in 23 models.
  Raw output, linked-file handling, interactive coverage, minimum macOS,
  signing and distribution remain open. Keep Rust 0.28.0 in production.

## Blood 0.29.0-alpha.15 (2026-12-31)

- [The comparison with Rust](docs/blood-compatibility.md) maps all 25 CLI
  commands, ten categories, 12 MCP tools and seven Desktop sections.
  On Apple Silicon at `fbe1502`, 103/106 general cases and 147/150
  expanded cases matched. Both strict commands exited 1. The differences
  involved manual formatting and version, live disk and process data,
  the MCP server version, a sample timestamp and dashboard CSS.
- All 85 expanded CLI cases matched, including an installed fixture app,
  unreadable folders, control characters in roots and prompt flags. The
  37-folder purge fixture matched both error rows and withheld approval.
  The 48 populated plans, 48 package comparisons and ten recorded command
  cases passed. No live device, Docker daemon or user Trash was used.
- The new terminal risk preview returns to Trash in both locales. Desktop
  shows a free-space comparison and a read-only MCP configuration. All
  14 Desktop scenes, the private sibling worker, installation, rollback
  and the ad hoc Mac package passed. All five generic Linux suites passed.
- The offline dashboard retained 10,000 nodes and all allocated bytes in
  the summary test. Chromium showed no layout shifts in two runs with
  80 total interactions. One of eight largest-contentful-paint samples
  exceeded one second at 1,160 ms. Its repeat was 600 ms.
- All 175 formal configurations returned the expected outcomes. The
  models cover bounded states. Additional TUI and Desktop write requests
  need permission. Signing, notarization and minimum-OS verification
  remain open. Rust is still the production release.

## Blood 0.29.0-alpha.14 (2026-12-30)

- The optimized Mac mini build at `798e2b6` passed the CLI, bilingual PTY,
  14 Desktop scenes, real sibling worker, installer and rollback tests.
  The extracted preview passed its ad hoc signature and CLI checks.
  Metal rendered distinct English and Portuguese overviews. All five
  Linux suites passed on the generic development build.
- Against Rust 0.28.0, 48/48 populated cases, 48/48 package comparisons,
  10/10 command recorder cases and 14 additional parser pairs matched.
  The strict run exited 1 at 102/106. Only stdout differed, in the
  manual, MCP version, process and disk samples, and growth free bytes.
  [The verification record](tests.json) preserves the differing fields.
- On the same 2,048-file fixture, median cache preview time fell from
  25.23 to 14.04 ms. Both binaries ran without simulator tools on PATH.
  These measurements describe previews and exclude actual cleanup.
- Two populated npm stores with identical sizes produced distinct plans.
  Switching the store blocked the approved MCP move before journaling.
  The first nested-profile writer reached the injected dispatch for a
  `.TFSTATE` parent. The corrected writer rejected it and still accepted
  valid profiles in both namespaces. The guarded fixture recorded five
  CLI and two MCP moves.
- A changed Buildx worker blocked dispatch even at the same estimate.
  A failed journal write left the command pending. A failure removing
  temporary files preserved a confirmed command and stopped the batch.
  All 175 configurations of 23 models gave the expected outcomes,
  including six deliberately faulty Buildx variants.
- The [macOS 15 arm64 check](https://github.com/mneves75/devtrim/actions/runs/52840836420/job/163573779786)
  established that Apple Git 2.39.5 rejected `--no-lazy-fetch`. The
  shared arm64 gate now requests macOS 26. The local workflow policy
  rejected the old runner and passed with the new pin. Packaging
  rejected a mismatched deployment target and accepted both macOS 15.0
  executables. Actual Blood runtime coverage on macOS 15 remains open.
  The release jobs and the Rust production package remain unchanged.
- Hosted Foundation verification, live menu behavior, additional
  installation layouts, full interaction parity and distribution signing
  still need evidence. No alpha installation or production deployment.

## Blood 0.29.0-alpha.13 (2026-12-30)

- Verified the optimized Mac mini build at `0d2246f`. The 11 Desktop scenes,
  disposable sibling CLI, macOS menu routing, terminal interactions, guarded
  writers, installer, rollback, archive checks and two Metal renders passed.
  The five Linux development suites passed on the same CLI sources.
- Matched 48/48 populated, 24/24 package and 6/6 recorded command cases.
  Both strict runs exited 1 at 102/106. The manual, process sample, growth
  sample and MCP version differed. No exit, stderr or required finding
  differed. Field diagnostics now identify differences on the original run.
- A session resumed after journal sync stayed in place. On `155914b` a
  resumed transcript across rename was reported as success. The new
  receipt check returned unknown, kept the attempt pending and prevented
  a second dispatch. The standalone installer test held off macOS `lockf`
  through the receipt and detected a late directory lock.
- All 162 configurations of 22 bounded models gave expected results.
  Desktop review raised the risk of discarding selection when raising
  the window. Activation now preserves the preview and marks. The menu
  can quit during a scan and after a result. An accepted move must finish.
- No real Trash, simulator, package store or daemon was used for cleanup.
  Live menu registration, the hosted Foundation move, broader package
  layouts, Buildx, full interaction parity and signing remain open.

## Blood 0.29.0-alpha.12 (2026-12-30)

- On the Mac mini, `2418309` passed the optimized build, 10 Desktop
  scenes, sibling worker, installer and rollback, guarded fixture moves,
  archive inspection and both Metal renders. All five Linux suites passed.
  All 149 configurations of 21 bounded models returned expected results.
- Matched Rust 0.28.0 in 48 populated cases, 24 owner and goal comparisons,
  and six CLI and MCP previews using recorders. The strict general run
  exited 1 with 103/106 matches. Manual formatting, candidate version and
  live resident memory differed. No exit, stderr or witness mismatch.
- The Docker fixture now verifies a private socket and rejects a file,
  symlink or writable path before probing. The simulator fixture rejects
  replacement of the data directory even at the same size. Neither test
  validates a real installation. Unknown outcomes block another dispatch.
- A new disposable profile exposed the next gap. Blood offered an old
  shell snapshot, a session day and an archive, then refused the reviewed
  batch at preflight. Rust remains the release line.

## Blood 0.29.0-alpha.11 (2026-12-30)

- Reproduced a native preflight that accepted a nameless shared wheel
  lock. The APFS control failed on `2ea6101`, then passed on `bb66f34`.
  The corrected Mac build passed all eight Desktop scenes, installer,
  guarded writers, offline uv test and packaging. It matched 48/48 seeded
  and 102/106 general comparisons. The strict run exited 1 for the manual,
  text and JSON status, and MCP version. Growth matched on this run.
  All five Linux suites also passed with the corrected source.
- Verified `2ea6101` on Apple Silicon and Linux x86-64. All 48 populated
  previews matched Rust 0.28.0. The strict comparison exited 1 with
  102/106 matches. The manual and MCP version differ. The status sample
  captured different processes. Growth matched on repeat. All exits,
  stderr, required findings and 14 additional parser cases matched.
- Fixed a false refusal by installing a local wheel offline with uv 0.14.0
  in a fresh Mac profile. Both binaries measured 28,672 bytes and returned
  the same digest. A shared lock prevented dispatch. After release the
  fixture moved the exact inode and kept the installed package. The
  journal showed the refusal and success. The tag, empty lock and relative
  wheel pointer exceptions remain narrowly scoped. Permanent removal
  accepts neither shared modes nor links.
- Checked Gradle layout and activity, Swiftly ownership and link changes,
  dashboard launch suppression, eight Desktop scenes and the paired CLI
  worker. The optimized release suite, ad hoc package, two Metal renders
  and five portable Linux suites passed. All 134 configurations of 20
  bounded models produced their expected outcomes.
- Measured a 62.9% reduction in median peak RSS for a 32,768-file
  preflight at `44dbc86` versus `c1ccef9`. Both medians were 450 ms. The
  cache preview at `2ea6101` took 13.83 ms versus Rust's 26.20 ms. Full scan
  and free-space planning were within 1 ms. See `tests.json` for samples.
- Keep the candidate separate from the Rust release. The Mac used an
  exclusive rename in disposable fixtures. The hosted Foundation probe
  remains unverified locally. Docker and simulator commands, owner-managed
  stores, category coverage and interactive equivalence remain open.
  An independent reviewer inspected metadata in an existing uv cache.
  No cleanup was performed there. The reproduction used a fresh profile.

## Blood 0.29.0-alpha.10 (2026-12-30)

- Verified source `6f25d82` on the Mac mini and Linux x86-64. See
  `tests.json` for executable hashes, paired samples and check outcomes.
  The Mac release suite passed, including eight Desktop scenes, a real
  Desktop worker with a fixture CLI, stop between moves, lost receipt,
  repeated MCP refusal, installation and rollback. Both Metal renders and
  the extracted ad hoc signature passed. All five Linux suites passed.
- Reproduced an unrelated deleted working directory blocking every apply.
  Compared against Rust's kernel path rules, then checked eight cases.
  A whole removed tree outside the selection can now be distinguished
  from an active or removed child inside it. Replaced and possibly
  truncated names still withhold the plan.
- Matched 46/46 populated comparisons and 102/106 raw cases. All exit
  codes, stderr and required findings matched. The raw check exits 1.
  The remaining stdout differences were the generated manpage, MCP
  version, live status JSON and free bytes in growth JSON.
- Pinned everystate returned all 125 expected results across 19 models.
  The cache preview took 14.07 ms versus 26.46 ms in Rust. Full scan and
  goal selection were slightly slower. No production release or real
  account Trash operation was performed.

## Blood 0.29.0-alpha.9 (2026-12-30)

- The terminal accepts stop before or between reviewed attempts. A test
  initially waited for a particular cache name, which appeared second in
  the terminal. The corrected fixture waits for whichever inode moves
  first. The receipt and journal show one move. The second inode and its
  contents remain untouched. Bilingual queued-stop checks also passed.
- A disposable Desktop/CLI pair exercised the real resolver and channel,
  the version probe, four untrusted layouts, duplicate confirmation, a
  changed digest, a successful rename and loss of the receipt. Only the
  isolated fixture can substitute the final Trash dispatch.
- The Mac mini passed the optimized release suite with zero lint findings,
  seven Desktop scenes, install and rollback. The ad-hoc signed archive
  rendered both locales at 1600x1200 after extraction. No default changed.
- All 46 populated previews and 102/106 general cases matched Rust 0.28.0
  byte for byte. All exit statuses and stderr matched. The separate repeat
  isolated version differences in the manual and MCP and the live process
  list in status JSON. Growth matched on repeat. Keep the raw failures.
- Integrated the two Blood models from 48bf918. The pinned everystate
  0.4.13 WASM runner returned the expected verdict in all 122 configurations
  across 19 models. They cover message ordering and recovery after an
  interrupted move, not the behavior of the actual system Trash.
- The M5 verified the archive hash, signature, CLI version and sibling bytes.
  Metal rendering could not start within the host lock timeout.
- The emulated alpha.8 compiler exited 143 on the older Linux machine.
  For alpha.9, emitted generic Linux x86-64 LLVM IR on the Mac, verified
  the transfer and all native inputs and linked locally with Clang 23.1.5
  at -O0. CLI, PTY, apply guards, status and installation/rollback all
  passed natively on the non-AVX2 processor. This is a development build.

## Blood 0.29.0-alpha.8 (2026-12-30)

- Incorporated additional category checks and adapted the isolated positive
  control from dc94589. The same Home and pinned inode are required by the
  test dispatcher. The production binary contains no runtime override.
  Checked CLI, MCP, terminal, missing receipt and no-retry behavior.
- Apple Silicon release checks passed. The extracted ad-hoc signed app
  included the matching CLI. Metal rendered both languages from a private
  APFS location. Earlier, launching the alpha.7 bundle from an external
  mount timed out in Launch Services while Metal initialized.
- On the Mac mini, the final alpha.8 pair matched all 44 populated cases.
  Of 106 general comparisons, 102 matched byte for byte. All exits and
  stderr matched. The manual, MCP initialize, live status JSON and growth
  differed. Raw measurements include all differences. See tests.json.

## Blood 0.29.0-alpha.7 (2026-12-30)

- Integrated the 3291178 changes on the Blood branch. All three packages
  build with Blood 0.0.27. The macOS release suite passed, including
  bilingual terminal consent, six Desktop checks and installer rollback.
- Compared the published Rust CLI with the optimized candidate on the
  same host. All 26 help topics, three completion scripts and bundled
  skill matched. The manpage differs in its two version strings. An active
  Xcode build affected project observations during the first comparison.
- CLI, opt-in MCP, Desktop and terminal now share a reviewed Trash path.
  The CLI adds permanent quarantine, Trash acknowledgment and maintenance.
  Tests use disposable data. Do not infer a live deployment from these
  checks. See tests.json for exact binary hashes and outstanding gates.

## Blood parity with Rust 0.28.0 (2026-12-30)

- `939dfce` defers the extra output walk until a client requests eligibility.
  The writer still checks each target before and after journaling.
  With 12 alternating pairs the median cache preview fell from 17.81 ms
  in the previous run to 14.29 ms. The Rust reference took 29.57 ms.
  The full Mac suite and archive verification on local APFS passed.
- The two-scan model explores 2,645 distinct states. A warning in the
  first scan cannot satisfy a partial second scan. The guarded move
  model explores 26 states, including lost receipts and a blocked request
  after restart. All 122 configurations across 19 models produced the
  expected results. The two new models have 14 mutation controls.
- The manual passed `mandoc -Tlint` and seven Bash completion contexts
  passed on the mini. Zsh syntax passed. Fish was unavailable.
- `dc94589` adds one guarded writer for the CLI, opt-in MCP and TUI.
  Desktop delegates to a verified CLI beside the executable. It distinguishes
  a known refusal from a lost response. The optimized build passed
  `./init.sh release` on the Mac mini, including all six Desktop checks.
- A separate build confined nine successful moves to an APFS fixture.
  Dropping a receipt after another rename left the attempt pending and
  blocked a new operation. No test used the account Trash.
- The packaged app timed out during a macOS volume inspection on external
  storage. The same ZIP passed strict signature verification after extraction
  on local APFS, matched the embedded CLI and rendered both languages.
- All 46 populated comparisons matched Rust, including two uv plans.
  The reference withheld DerivedData while another Xcode build was
  active. The full comparison ran after that build ended.
- The general comparison matched 71/106 byte streams. Every exit status,
  stderr stream and required finding matched. See `tests.json` for the
  remaining stdout differences. This build remains experimental.

### Earlier alpha.6 measurements

- The optimized Mac mini build with the category progress board passed all
  five native Desktop checks. Both terminal locales recovered after resize
  and opened the populated report after each of two scans. The previous
  binary failed the first-frame check. Command-line inspection overlaps
  simulator discovery with local work. Both results arrive before review.
- This build matched 44/44 populated comparisons and 70/106 general cases.
  The 36 stdout differences include 26 help screens, five generated
  references, two MCP responses, two status reports and one growth report.
  Exits and stderr matched. The benchmark refused a wrong candidate hash.
  The pnpm cache preview took 13.03 ms vs Rust's 28.27 ms. Aggregate scan
  and goal planning differed by less than 1 ms. No wire savings are claimed.
  Full write workflows and production distribution remain on Rust 0.28.0.

- Optimized alpha.6 on the Mac mini matched 44/44 populated comparisons.
  General parity was 70/106 with matching exits and stderr throughout.
  The remaining differences affect references, MCP metadata and live metrics.
  Three native Desktop checks passed, including real worker verification
  of a custom Swiftly location. Linux passed the five CLI suites against
  the earlier a94f02d binary after isolating PATH from host Docker.
- The second review identified missing Swiftly settings, incomplete Codex
  coverage and misleading Gradle errors. A single environment snapshot
  is now shared. The cache writer refuses missing identities and pairs
  each fixed-cache finding with its reviewed identity before dispatch.
  The current Codex package and older releases are checked while holding
  the installer lock. Git scratch review checks both HEAD and the index.
- The pre-bump candidate matched 37 of 37 populated comparisons against
  Rust on the Mac mini. Added coverage includes higher-risk previews, scan
  JSON, sparse Docker images, local model stores, Gradle, agent caches,
  old session metadata, both native Claude installation layouts and Git
  temporary objects. The Gradle layout check now opens a separate cursor
  after the first run exposed a missing Wrapper distribution.
- The windowless Desktop test passed with actual UI events, page changes,
  comparison, original path preservation and a failed protection lookup.
  Worker replies are synthetic in this check. The new alpha.6 version
  remains a development build.
- A second Mac mini development build matched 19 of 19 populated CLI and
  MCP comparisons. Adding an archive left the Xcode digest unchanged.
  Adding a SwiftPM checkout narrowed DerivedData to the build directory.
  Swiftly ownership excluded the managed version. An unresolved link
  blocked the preview. Measured growth agreed for a tagged Git checkout.
- The independent review found two missing reports. An undiscovered linked
  checkout now appears as unmeasured and a refused snapshot lock retains the
  previous 720 samples in the response. Both regressions failed before the
  changes and passed afterwards. Empty worktree output matches the release.
- The bilingual PTY suite passed roots, search, selection, details and
  refusal. Chromium verified a 9,524-byte offline report at 390 and 1280 px
  in both languages. All four loads had zero layout shifts, no subresource
  requests and no CSP violations. Sorting, filtering, expansion and language
  changes produced between six and ten layout changes per run.
- Started from `815a636`, then fast-forwarded the evidence files to
  `fe01515`. The owner confirmed the released Rust CLI, TUI, MCP and
  Desktop as the reference. The TypeScript files generate video.
- On the Mac mini the released Rust CLI and Blood agreed on 10 populated
  plans, including mixed-case installers, selection order, hashes and MCP
  dry runs. The paired growth fixture measured 86,016 cache bytes and
  8,192 installer bytes on both sides. With a late keep marker no new
  sample was published.
- An overlapping writer changed directory ctime during preflight. The
  writer now rechecks the pinned directory and computes the forecast from
  the validated history under lock. Six batches of eight concurrent writers
  produced 48 different counts and retained all 48 samples on APFS.
- Both terminal locales passed selection, details and return navigation.
  A real Git checkout pair was confirmed. A redirected reverse pointer
  failed closed. Chromium showed no initial shifts at 390 and 1280 px.
  Sorting, filtering and expanding report rows moved content on request.
- The intermediate optimized CLI still matched 71 of 106 raw cases. The
  desktop rendered in both languages. Full UI automation, full execution
  parity and a production release are outstanding.

## Blood cache operations and recovery (2026-12-30)

- Resumed at `aa32232` with `d60f725` included. The Mac mini compiled the
  alpha.5 CLI and Desktop in release mode. The versioned Rust release stays
  on 0.28.0.
- Connected the CLI to a restricted macOS cache mover and a durable journal.
  Reject changed digests, mixed plans and unresolved previous attempts.
  Added an isolated APFS move harness and an interrupted-journal exercise.
- After independent review, sync the drive cache, recheck protection under
  the lock, reject state aliases and distinguish an intact source after a
  failed move from an unknown outcome. Rechecked the resulting `815a636`
  build. Two populated project comparisons passed. An instrumented copy
  verified the receipt, a late Git marker and exit after rename. It used
  a local rename with the same APFS identity checks as the shipping code.
- The raw Mac mini comparison matched 71/106 general cases and 7/7 additional
  reviewed plans. Keep this run separate from the M5 measurements below.
  General output equality, live Foundation moves, full category coverage,
  execution from the other interfaces and distribution remain unverified.
- Verified the extracted Apple Silicon test archive, its ad hoc signature
  and two localized renders. The Linux generic development build ran the
  CLI, apply refusal, status and installer checks. Both hosts passed
  interactive navigation, paste protection and terminal restoration.
  No user defaults, production tags or deployment targets changed.

## Blood plan previews and terminal navigation (2026-12-30)

- Based on `22edf1e`, with `origin/main` at `d60f725` included. The candidate
  is `0.29.0-alpha.4`. Rust 0.28.0 remains the cleanup reference.
- Added a category menu, simulator discovery, system PATH checks, a private
  Trash preview and MCP dry runs. The plan uses directory identities and
  preserves declaration order. An incomplete review exits nonzero.
- Independent review identified missing process checks, package-manager
  coverage, report-only rows and digest ordering. Updated the planner,
  added a same-user build probe and extended the CLI/MCP fixture.
- The first Apple Silicon run timed out on an isolated `growth` call.
  `f5b3e54` respects PATH for simulator discovery and bounds both probes.
  [Apple Silicon CI](https://github.com/mneves75/devtrim/actions/runs/52752404267/job/163272375447)
  passed, including the optimized CLI and Desktop builds. Verified the
  package digests and ad hoc app signature on an M5. The Linux development
  build passed the CLI, status and disposable installation and rollback suites.
- The M5 comparison matched 68/106, up from 52/106. Exit status and stderr
  matched in all cases. All 13 seeded cases had witnesses on both sides.
  No inputs changed. The 38 stdout differences include help (26), completions
  and bundled references (5), MCP capabilities and version (2), and queries
  of live metrics (5). A second JSON comparison found only disk availability,
  derived changes and the live process list differed in the metric responses.
- The additional seven populated CLI and MCP previews matched byte for byte,
  including order, goals and digests. Starting a process in the tagged cache
  withheld the plan. After exit it was available again.
- Raw interactive streams matched 0/4. Navigation, paste protection and
  terminal restoration passed separately in both languages on both systems.
  Execution, recovery, interactive and Desktop parity remain open. No
  production tag, rollout or default selection changed.

## Blood growth recording and maintenance previews (2026-12-30)

- The Apple Silicon [build and tests](https://github.com/mneves75/devtrim/actions/runs/52700915524/job/163099836427)
  passed on `a285521`, including the inherited ACL scenario. The M5's two
  local build attempts timed out in the queue. Verified the CI artifact,
  inner archive, executable and app signature before comparison on the M5.
- On that Mac, 52 of 106 cases matched Rust exactly. Of the remaining 54,
  38 differed only on stdout, 14 only on stderr, and both status commands
  differed on exit and stdout. All 13 populated fixtures had witnesses on
  both sides. No fixture changed. All four interactive captures differed
  despite successful exits. These results still block promotion.
- As a control, `771ea1e` also matched 52 on the M5. Its earlier result of
  64 on the Mac mini belongs to a different host. On the M5 the new
  maintenance preview matched, disk JSON differed and three growth reports
  matched on stdout. Rust reported simulator devices outside the test home.
  The harness omits `/usr/sbin` from PATH. With a normal system PATH both
  programs returned 0 for `status --json`. The original
  score retains the two exit differences.
- The Linux executable now matches the Rust capture for `optimize --json`
  on both streams and exit status. Programs and arguments come from three
  fixed task descriptions. This preview has no execution capability.
- Added opt-in `growth --record` in Blood. A complete sample requires ten
  measured categories. Unknown eligibility still blocks recording. The
  writer rereads history under lock, keeps up to 720 samples and publishes
  by rename. A separate open checks for inherited read restrictions and
  verifies the bytes before publication. Desktop and MCP remain read-only.
- The first Linux write and read passed in an empty disposable profile.
  The M5 verified the pinned toolchain, type check and lint. The first
  build attempt timed out waiting for a test slot.
- On `a285521` the Linux CLI, status and reversible installer checks passed.
  The writer preserved concurrent samples, retained 720 records, refused
  a held lock, malformed input, redirected paths and unsafe staging, then
  recovered after the staging permissions were corrected. The release
  policy passed against its disposable Git remote. These checks do not
  verify cleanup, recovery or Desktop equivalence.

## Blood 0.29.0-alpha.3 compatibility (2026-12-30)

- Pinned the Rust reference to release 0.28.0 at `a274a1f`. Verified the
  reference executable on Apple Silicon and saved 70 command observations
  in an isolated profile. The new comparison harness checks the exit code
  and both raw output streams. Differences fail the check.
- Expanded argument handling, configuration, category reports, history,
  per-item hard-link accounting, project markers, MCP tools and Desktop
  navigation. Added a read-only provenance filter for Trash and per-category
  growth deltas where the inputs are known. This alpha does not apply plans.
- The first integrated arm64 development CLI passed the updated black-box
  suite. The workspace type check passed including Desktop. Completing a
  type check does not prove interactive behavior or distribution readiness.
- Reproduced a failure with a linked configuration file. The new reader
  verifies dotfile links, records protection aliases and rejects a missing
  target or a writable file. CLI, Desktop and MCP now share retention and
  additional Codex profile settings. The macOS release-mode suite passed.
- The first 105-case comparison caught an invalid assertion about relative
  hard-link paths. Corrected the check against both captured outputs. After
  ordering MCP keys and verifying the populated cases, the optimized CLI
  matched 64 cases. All exit codes and stderr matched. The 41 stdout
  differences include help for disabled operations and action-bearing
  previews. Dynamic samples can also vary between consecutive processes.
- Added a thirteenth populated case for a linked configuration and a linked
  protection. It exposed a display difference. Blood now tests both paths
  and reports the configured spelling, matching Rust. On the final arm64
  build, all 13 populated cases found their witnesses on both sides. Of
  106 pairs, 64 matched exactly and 42 differed on stdout alone. No tested
  command changed its fixture. See `tests.json` for digests and mismatches.
- Optimized Apple Silicon and generic Linux builds passed the CLI, status
  and reversible installer checks in disposable profiles. The Mac archive
  passed integrity and ad hoc signature checks. In the Portuguese render
  the iCloud action now fits at 800 × 600 alongside the ten categories.
  A configuration error no longer blocks independent Desktop views.
- The candidate does not implement the reviewed cleanup and recovery path,
  growth recording, full terminal and Desktop workflows or MCP plan/apply.
  There is no production tag or deployment of this version.
- Compared four additional interactive sessions on the Mac mini. Both
  programs exited successfully without changing the fixtures. All four
  terminal streams differed. The macOS PTY was unavailable after exit,
  so restoration remains unverified there. Linux restored terminal settings
  after help and quit in both languages for both commands. On the M5 the
  executable digest, version and ShellCheck passed. The test lanes stayed
  occupied, so the complete M5 suite did not start.
- Keep the installed version separate from the development candidate.
  Any unverified feature or unsafe write blocks promotion and the next rollout.

## Blood 0.29.0-alpha.2 user installation (2026-12-30)

- Upgraded the workspace to Blood 0.0.27 and verified the 12 locked packages.
  The CLI now recognizes all 25 Rust command names. This measures entry
  points only. `dashboard` exports a private static report and `free` lists
  storage by category while selecting zero bytes. Cleanup remains disabled.
- The portable Linux build uses generic x86-64 instructions and the development
  profile. The optimized local build emitted an upstream Clang 23.1.5
  miscompilation warning, so it was excluded from distribution. Linux
  `status` now uses procfs and native process and disk probes.
- The Apple Silicon release build ran on an external APFS disk. Both native
  executables built, the CLI and status checks passed, the extracted app
  signature verified, and Metal rendered both locales at 1600 × 1200.
  The ad hoc signature is only for testing.
- Reviewed the per-user installer, replaced device-number receipts with
  exact, owner-checked link targets and tested interrupted selection and
  repeated rollback. Existing Rust installations remain available separately.
  New login shells on two Macs and three Linux systems resolved the same
  CLI version. No system packages or shell startup files were changed.
- On the M5's external disk, the HTML export twice exceeded 20 seconds.
  Measured full-device flush latency separately and stopped forcing a
  device flush for a regenerable report. The writer verifies the byte
  count and checks for close errors. The full CLI, status and installation
  suites then passed on the same external volume with the original timeout.
  The final executable digests matched on both Macs and all three Linux
  hosts. Both existing Rust executable digests were unchanged.
- Public distribution stays at 0.28.0 pending full plans, APFS recovery,
  MCP and Desktop parity, signing and rollback evidence. See the
  [verification ledger](tests.json) and [release criteria](docs/blood.md#release-criteria).
- Compared Rust 0.28.0 and the Blood alpha on the same M5 in a disposable
  profile. The top-level keys and exit codes agreed for disk, history,
  largest, analyze and an invalid disk threshold. Growth differed in exit
  status and coverage. Running Rust with HOME on an ownership-ignoring
  volume failed before dispatch. Its error envelope was not a valid
  reference for a successful Blood response.
- On two external APFS volumes macOS ignored ownership. At `17bb182` a
  mode 0600 report could still be written there. Blood now checks both
  output descriptors. The same export refused the unsafe destination with
  no file created. Scanning the volume and exporting to a private directory
  passed on both Macs.

## Blood 0.29.0-alpha.1 development (2026-12-30)

- The Rust line ends at 0.28.0. [ADR-0002](docs/adr/0002-blood-workspace.md)
  records the same-repository decision and separate release boundary.
- `26caf1a` introduced the native CLI, shared directory inventory and Blood UI.
  Follow-up work adds project, cache, developer storage and application reports.
- [v0.28.0](https://github.com/mneves75/devtrim/releases/tag/v0.28.0) shipped
  from `a274a1f`. It remains the stable download. The Blood build does not
  replace it or modify the Homebrew formula.
- At `139ef1e`, five hosted checks passed. The [Apple Silicon build](https://github.com/mneves75/devtrim/actions/runs/52662453250/job/162973887299)
  verified the compiler and all 11 dependencies, then refused libc access
  from the CLI entry when the same package was a Desktop dependency.
  Split the entry points from the library and checked the CLI with zero lint findings.
- Added a single `status` sample, grouped scan output, bounded project
  errors and a bounded Desktop shutdown. The isolated CLI passed the compact
  and expanded scan checks. Simulated Mac tools produced a complete report
  and returned exit 1 for invalid volume data. The original terminal parser
  mistook an SS3 function key for Back in a pseudo-terminal.
- The split workspace passed `blood check --frozen`. At `85df3cb` the Mac
  linter rejected a blocking sleep in the Desktop shutdown path. `e6b1f7c`
  uses the task scheduler's cancellation-aware timer. The terminal replay,
  project permission errors, journal lock contention and all three sets of
  simulated status inputs passed in the Linux sandbox.
- The compiler verified the TOML parser at the same pinned revision. The
  Linux CLI passed the updated `suggest`, `explain`, MCP history and snapshot
  checks. The Apple Silicon job now builds a separate temporary test archive.
- On [macOS 15 at e6b1f7c](https://github.com/mneves75/devtrim/actions/runs/52665225313/job/162983071291),
  the release CLI and Desktop compiled and the CLI and status contracts passed.
  The subsequent architecture check failed on misplaced `lipo` arguments.
  Moved the binary before `-verify_arch`. The job now attempts both locales
  using the extracted Desktop when Metal is available.
- Integrated the released site and independent Mac evidence from `d60f725`.
  The Apple Silicon run at `4e61ea5` flagged an empty cancellation handler.
  Cancelling the grace period now exits the read-only Desktop directly.
- Added `status --watch` and replayed a stalled system tool in a Linux
  pseudo-terminal. The original worker waited for the rest of its samples
  on quit. The new implementation cancels, drains and reaps the probe. The
  terminal state was restored on quit, including when a sample was partial.
- The M5 verified the early `26caf1a` commit and the compiler archive hash.
  It had 12.61 GiB free and ran no builds. The hosted Mac at `024cc2c`
  passed the workspace check and lint, then refused to inspect a synthetic
  Screen Studio project under `target`. Reproduced that failure on Linux,
  moved the fixture out of the build tree and verified both a valid bundle
  and the refusal with the same binary. The merged site's 24 local Chromium
  loads had zero shifts. Four of eight profiles missed the one-second limit.
- MCP `scan` and `list_findings` now use the same category selection as the
  CLI. A synthetic inaccessible project root affected the artifact report
  while the cache-only query still succeeded. A limit of two preserved the
  total of ten matches. All six advertised tools remain read-only.
- On December 30, [all six checks](https://github.com/mneves75/devtrim/actions/runs/52668345561)
  passed at `ca0ccad`. Verified the downloaded zip, both Mach-O headers,
  the macOS 15 minimum and the two 1600 × 1200 Desktop renders. These
  checks cover the initial screen and the CLI. Interactive workflows remain open.
- Added read-only Docker, agents and leftovers inventory after that build.
  The ten-category CLI passed in two isolated Linux homes. Replayed a
  failure in the previous harness under a simulated `/Volumes` prefix and
  confirmed that built-in protection suppressed the suggestion there.
  Symlinked cache paths and a nested mount were refused. The native
  external-volume check is tracked separately.
- `a74400d` contains the ten-category inventory. Subsequent CLI work adds
  `optimize`, `worktrees` and `uninstall` inspection. Local lint and both
  test homes passed. A synthetic plist probe accepted a binary property list
  and refused an incorrect value type, a symbolic link and invalid identifiers.
  [All six hosted jobs at `937556e`](https://github.com/mneves75/devtrim/actions/runs/52672901084)
  passed, including the macOS app lookup using system utilities.
- Verified the GitHub artifact digest, the nested zip checksum and both
  executables against the release job at `937556e`. The two localized
  Desktop renders matched the earlier reviewed frames byte for byte.
  [Package hashes](tests.json) identify this specific development build.
  It has an ad hoc signature and has not been notarized.
- [All six jobs at `d9ee3a6`](https://github.com/mneves75/devtrim/actions/runs/52674341810)
  passed. The extracted files and localized screenshots matched `937556e`.
- At [`68b6f92`](https://github.com/mneves75/devtrim/actions/runs/52676997448)
  all six hosted jobs passed. The CLI accepted 23 of the 25 Rust command names. `growth` compares
  available space with existing snapshots. `trash-empty` inspects private
  Trash items and withholds unsafe subtrees. Both are read-only. The Linux
  suite passed in an ordinary home and under a simulated `/Volumes` path.
  The command count measures entry points only. `dashboard`, `free`, recording
  and cleanup were unavailable in that build.
- The M5 confirmed a mounted external SSD. Two early interrupted sessions
  produced no receipts. The later alpha.2 installation used the mounted SSD.
- See [current behavior and remaining release criteria](docs/blood.md) and
  [verification status](tests.json). Production promotion is blocked on feature
  and safety parity, including Trash and recovery.

## 0.28.0 (released 2026-12-29, São Paulo)

[Production](https://github.com/mneves75/devtrim/releases/tag/v0.28.0) promoted the verified beta archive from `a274a1f` after [PR #190](https://github.com/mneves75/devtrim/pull/190) recorded D-51. The downloaded executables matched each other and the Homebrew installation. The website walkthrough was captured again on the Mac mini using that published executable. The manual in the immutable archive still points to the previous release in its footer. The online manual links to 0.28.0.

The four toolchain previews and the suggestion and scan probes on the published program preserved their fixtures. A missing root triggered a warning, contrary to the first probe’s expectation of a failed scan. Denying access to process information produced the intended failure. Both failed categories showed retry commands, with no first review suggestion.

### Candidate evidence (2026-12-29)

[PR #189](https://github.com/mneves75/devtrim/pull/189) starts at `4f87d47`.
See the [source comparisons and acceptance plan](plans/030-review-and-responsiveness.md),
[measurements](docs/performance.md), [checks by commit](tests.json) and
[bounded models](docs/state-machines.md).

[All six hosted gates](https://github.com/mneves75/devtrim/actions/runs/52641734141) passed at `73cf6e2`. Both toolchains passed 724 tests with three ignored each. Hosted Chromium passed all eight site profiles. The local misses below remain part of the record.

[The documentation follow-up](https://github.com/mneves75/devtrim/actions/runs/52627722043/job/162858018369) exposed a race while removing Chrome’s disposable profile. The missing-link check raised the right diagnostic, then a late file made profile removal fail with `ENOTEMPTY`. The browser probe now allows three filesystem retries. The five site controls and nine page-load controls retained their exact expected statuses locally. No page or measurement is retried.

### What changed and why

- The CLI and Desktop direct a first review to a measured Trash-only category from a complete scan. Opening it grants no additional authority. A fresh digest and the existing confirmation still govern cleanup. No claim about user preference or exact disk recovery follows from a review shortcut.
- A hundred excluded folders could hide every suggestion. The CLI now counts eligible rows. An empty array previously satisfied the integration check because the command looked for a relative directory outside the fixture. It now has to return the expected path with success. CI caught a planted early cutoff at that assertion.
- The largest five findings keep stable tie order without a full clone and sort. TUI and Desktop borrow unchanged previews. The explorer reads an unfiltered row directly. The isolated ranking benchmark went from 78.714 ms to 0.698 ms for 100,000 rows. Peak RSS fell from 83,356 to 38,296 KiB. Neither measurement is a whole scan.
- Desktop waits for Growth to open before running its detailed probes. The worker distinguishes a rejected request, an unknown outcome and a delivered result. Refresh invalidates outstanding Free confirmations on every route. The menu bar withholds earlier totals during refresh and partial results.
- Independent CI downloads overlap. Median setup time fell from 15.767 s to 8.909 s across two runs per version. A failed download and a corrupt archive both withheld the entire output path list. This is setup time only.

### Browser evidence

- At 390 px, changing language moved the landing page Copy control by 29 px. Both translations now participate in sizing. Fixed language-button widths remove 2 px of movement. The 320 px search field no longer clips its hint. Tab focus follows keyboard navigation and motion respects the system preference.
- The manual previously left the first matching heading 255 px above the desktop viewport when filtering from the middle. It now appears 194 px from the top. The header reserves its scrollbar gutter and the opening section is a render hint. Two of 13 forced delivery breaks had moved text. None did after the changes.
- The dashboard now uses stable columns for translated legend labels. The 240-child template fixture had a measurable shift before the change. All 12 cold loads passed with pagination, search, reset and language switching.
- Two complete local site runs recorded no unexpected shifts in 48 cold loads. Each also recorded eight expected movements when the reader explicitly filtered to Quick start and cleared the filter. The harness rejects other sources. All 48 largest paints passed. Three manual load events exceeded one second, at 1,156.7, 1,036.9 and 1,022.7 ms. No time limit was relaxed.
- Cold response bytes rose from 17,802 to 17,896 for the landing page and 30,463 to 30,588 for the manual. Scrolling through both deferred posters brought the landing page to 79,366 response bytes. These browser counters omit upload and transport overhead. The 50% transfer target remains open.

### Confirmation animation

The top-level scene schedules passed, but the dialog began appearing before the preview was covered. A separate [210-frame TLA-ts trace](docs/state-machines.md#confirmation-inside-a-scene) reproduced the first violation at frame 965 on `23a7290`. After approval, `3353d43` assigned the first eight frames of the entrance to the cover and the remaining ten to the dialog. The corrected trace passed. The approval cue remains at 1050. Remotion rendered the 3.5-second scene locally at 60 fps. The published MP4 remains unchanged pending the film release checks.

### Mac mini verification

On `73cf6e2`, all 18 native Desktop tests passed. Nine fixture scenes produced distinct 1180×760 images and readable view trees. An unknown scene exited 2. The incident audit found a live check for each of 51 rows, with 47 distinct planted controls. Five nightly fuzz targets completed 2,968,876 executions with no crash in the allotted minute per target.

The optimized binary passed the terminal and read-only view checks, including blocked scans, type-ahead rejection and safe cancellation. All three source log hashes and all nine image hashes were verified. These tests do not exercise an interactive menu bar.

A [JSON scan](docs/performance.md#mac-mini-whole-scan) returned the same 110 findings on both versions. It skips ranking. [Plain text scans](docs/performance.md#mac-mini-text-scan-and-ranking) measured 132.105 and 131.560 ms. The small difference changed direction with run order. Ranking occupied a median 0.00181% of the measured time in a separate instrumented build.

### Scope and release boundary

The application uses Rust and Rune. TypeScript drives two films. Both schedules passed a bounded TLA-ts check and injected gaps and overlaps failed as intended. The 17 everystate models returned all 96 expected outcomes. Six documented limits remain in the [invariant catalogue](docs/invariants.md). The historical audit covers 77 of 81 fix commits through `680c8de` with runnable CI evidence of varying scope. This does not establish a property test for every bug.

The test review found no byte-identical bodies among 702 ordinary Rust tests and retained the distinct safety controls. It replaced a vacuous assertion with a specific outcome. There is no evidence that deleting half the code or replacing deterministic cleanup decisions with a language model would preserve these guarantees. Adding a model for explanations would require a measured comprehension gain, a local privacy boundary and an offline path. No model calls were introduced.

The Rust locks track compatible versions. The Desktop framework remains at its reviewed Rune revision. The source version is 0.28.0. Independent product review passed at `73cf6e2`. Before promotion, a separate production check verified the 0.27.2 archive, checksum, attestation, provenance and the three served files against `4f87d47`.

## 0.27.2 (released 2026-12-29)

Shipped at `38333b5` via [PR #186](https://github.com/mneves75/devtrim/pull/186) and [PR #187](https://github.com/mneves75/devtrim/pull/187).

- Verified four configurations in a disposable home with the published program. Empty and correctly linked directories passed. A dangling link and an unreferenced installation each returned an error. All four previews left the files unchanged.
- Added a regression test and a planted violation for D-50. The suite now checks 355 boundaries with 350 cases. The incident ledger has 46 distinct controls across 50 incidents.
- Promoted the verified beta archive unchanged, tested Homebrew commit `04be126`, and recaptured nine terminal screens with the published program. The film evidence check accepted all 37 citations.
- The bundled manual identifies 0.27.2. Its Releases link still points to 0.27.1, the stable version at packaging time. The [online manual](https://mneves75.github.io/devtrim/MANUAL.html) links to 0.27.2.

## 0.27.1 (released 2026-12-29)

Shipped on 2026-12-29 at `9c5c14d` via [PR #183](https://github.com/mneves75/devtrim/pull/183) and [PR #184](https://github.com/mneves75/devtrim/pull/184). See [ADR-0001](docs/adr/0001-stay-on-rust-do-not-port-to-blood.md), [invariants](docs/invariants.md), and [tests.json](tests.json).

- Kept `devtrim` in Rust after independent council deliberation on Blood (`v0.0.25`); documented six falsifiable re-evaluation gates and clarified the `#[cfg(test)]` fault-injection seam versus `#[cfg(not(test))]` delegation and `macOS 13+` documented support versus Mach-O `minos 11.0`.
- Added test-only `WriteFault::{PartialWriteEnospc, SyncDataIoError}` injection inside `src/journal.rs::append_at`, live `wal_conformance` (`J1`–`J3`, `J6`, `J7` + early-unlock negative control), end-to-end shred-mode tests in `src/ops/mod.rs`, `PlanApplyBinding` matrix test in `src/mcp.rs`, and stale-epoch/truncated-digest checks in `desktop/src/model.rs`.
- Added three planted-violation proofs (`journal/sync-before-mutate`, `journal/enospc-write-ahead`, `journal/torn-tail-newline` — 349 cases / 354 proven boundaries) and promoted `J6` to `mutation-proven`.
- Published immutable `v0.27.1-beta1` and `v0.27.1` with Homebrew tap commit `5c221e8`, recaptured homepage terminal screens from `/opt/homebrew/bin/devtrim`, refreshed CSP hashes and `video/film/facts.json` (`37/37`).

## CI, site and documentation (2026-12-28)

The review started at `8964ee9`. [PR #181](https://github.com/mneves75/devtrim/pull/181)
shipped in 0.27.0 at `190ff11`. The homepage now uses the published
binary for its terminal screens. See [tests.json](tests.json)
for the verification record and [performance](docs/performance.md) for
the browser profile, failed measurements and limits.

- The [incident ledger](docs/incidents.md) now has 45 distinct negative
  controls for 49 cases. The [commit inventory](docs/bug-properties.md)
  separately identifies 76 of 80 fixes with a live CI check.
- The site gate checks each navigation and largest paint against 1,000 ms.
  CI also checks that the embedded CSS, film citations and source pages agree.
  Linux Chrome caught a moving version label in the Portuguese manual.
  After reserving the title width, all 24 local visits passed with no shifts.
- The follow-up review reproduced a ledger that could shrink from 49 to 48
  rows. The count now follows Git history. All 25 audit controls and five
  new browser controls failed for the expected reasons. The same browser
  profile passed all 24 visits to the real pages in the checkout.
- The portable job on `2e7819a` stopped before measuring delayed paint.
  Reading a partial Chrome startup file reproduced the invalid URL.
  The probe now waits for a complete record. The same three incomplete
  writes followed by a real Chrome launch produced the expected delayed
  element in all six samples. The healthy synthetic page exceeded its
  200 ms limit on the busy Mac. All nine browser controls passed in the
  subsequent local run and on main. Both timing limits remain unchanged.
- The terminal tests create project fixtures in the checkout. This keeps
  their configuration on a volume with ownership checks even when the
  binary under test was built on an external drive.

## 0.27.0 (released 2026-12-28)

Prepared on branch `t3/perf-overhaul-full-audit` from `e352d21` (`0.26.2`). See
[plan 029](plans/029-0.27-overhaul.md) and [measurements](docs/performance.md).

- Reusable `ArgBuffer` + zero-alloc `CommandLineRef<'a>` in `crates/processes` (`KERN_PROCARGS2` bypass in `mapped_files()` whenever `DEVTRIM_TEST_TOOLS` is unset; strict NUL termination on `parse_command_line`).
- In-process macOS ACL inspection (`acl_get_fd_np` / identity-checked `acl_get_link_np` with `O_NONBLOCK`) replacing `/bin/ls -lde`.
- `ScanObservations::keep_marker`, `worktree_dirty_count` direct `diff-index --cached HEAD^{commit}` (preserving Git stderr), and two-phase parallel `worktrees::report` (with serialized `isolated_git_dir` initialization).
- Fixed `started_jar` JVM option-value boundary bug (D-48, including `--enable-native-access` and fail-closed unlisted `--long-option` handling) and tightened `is_version` trailing `-` rejection.
- Added `ProcessLiveness`, `SuperprojectKeep`, and `McpFraming` TLA+ models (`everystate@0.4.13`, 88/88 configs across 16 models), explicit `viewState` in `src/dashboard/app.js`, and 4 fixed-seed `proptest` suites (`38/38`).
- Updated eligible >= 7-day dependencies (`libc 0.2.192`, `ordered-stream 0.2.1`, `tokio 1.55.0`, `trufflehog v3.100.2`, `everystate@0.4.13`, `video` deps).
- The legacy web scan reported zero findings. The 12 original browser samples showed no layout shifts before the clipboard fallback changed. Maximum cognitive complexity went from 81 to 64.

## Previous release (0.26.2)

Released on 2026-12-26. PRs [#175](https://github.com/mneves75/devtrim/pull/175), [#176](https://github.com/mneves75/devtrim/pull/176)
and [#178](https://github.com/mneves75/devtrim/pull/178) shipped as
[v0.26.2](https://github.com/mneves75/devtrim/releases/tag/v0.26.2) at `c0a869c`.
Homebrew published that release. See [release checks at the time](https://github.com/mneves75/devtrim/blob/c0a869c07203734dc9332b4c8f2aa8095abbbf6b/tests.json) and
[production history](MEMORY.md).

- `DISK_SPACE_KEEP` also pauses the submodules a checkout records (D-44).
- `scan` and `clean agents` read Claude Code's app bundles (D-45).
- Simulators outside this home are left alone (D-46).
- Gradle's caches are kept while a Wrapper under another name runs (D-47).

## Previous release (0.26.1)

Released on 2026-12-25. PRs [#171](https://github.com/mneves75/devtrim/pull/171), [#172](https://github.com/mneves75/devtrim/pull/172)
and [#173](https://github.com/mneves75/devtrim/pull/173) shipped as
[v0.26.1](https://github.com/mneves75/devtrim/releases/tag/v0.26.1) at `51a1aa8`.
See [production history](MEMORY.md).

- A shell that turns into a build's next step is asked again (D-42).
- Gradle's caches are kept while its Wrapper runs without its script (D-43).
- `scripts/release.sh` refuses to tag without the status file of a finished code
  review. 0.26.0 was tagged before its review had run.

## Previous release (0.26.0)

Released on 2026-12-24. PRs [#166](https://github.com/mneves75/devtrim/pull/166) and [#169](https://github.com/mneves75/devtrim/pull/169)
shipped as [v0.26.0](https://github.com/mneves75/devtrim/releases/tag/v0.26.0) at `a1d458f`.
See [what was done and left out](plans/028-0.26-overhaul.md),
[measurements](docs/performance.md) and [production history](MEMORY.md).

- Cleanup asks macOS which programs run. On a busy Mac `purge` took a median of 0.34 s
  instead of 7.93 s, and no longer gave up (D-33).
- Gradle's caches and an open Xcode project's DerivedData are kept while in use
  (D-32, D-41).
- Suggested commands keep `--root` (D-35), and what a scan could not read is said
  everywhere (D-34, D-36, D-37).
- The dashboard keeps a picked file when the language changes.
- Every planted fault shares one build: two hosted jobs of about 140 s instead of four
  of 374 to 499 s.

## Previous release (0.25.3)

Released on 2026-12-24. PRs [#164](https://github.com/mneves75/devtrim/pull/164) and
[#167](https://github.com/mneves75/devtrim/pull/167) shipped as
[v0.25.3](https://github.com/mneves75/devtrim/releases/tag/v0.25.3) at `2b74b4b`.
See [what the audit found](plans/027-0.25.2-audit.md).

- `explain` answers again for a path below a folder it cannot list (D-28).
- The last check before a removal looks for the owning repository again, so a checkout
  created meanwhile is respected (D-30).
- `plan_digest` covers each item's project, and a refused digest no longer prints the
  new one (D-31).
- `growth --record` keeps the old history when it could not read the new one (D-29).
- 0.25.2 was tagged but never published: its production run stopped at the incident
  ledger. `scripts/release.sh` now refuses to tag in that state.

## Previous release (0.25.1)

Released on 2026-12-23. [PR #157](https://github.com/mneves75/devtrim/pull/157)
shipped as [v0.25.1](https://github.com/mneves75/devtrim/releases/tag/v0.25.1)
at `92193d7`.

- A `DISK_SPACE_KEEP` entry at the checkout root protects that checkout’s
  `node_modules` and build artifacts. CLI and MCP explanations show its path.
- Actionable, error-free JSON previews of `clean`, `purge` and `free` return
  `plan_digest`. Use `--expect-digest` to stop if the reviewed plan changes.

## Previous release (0.25.0)

Released on 2026-12-22 as `v0.25.0` on `a23e94a`, from PRs #161 and
#162. See [scope](plans/026-0.25-hillclimb.md) and [measurements](docs/performance.md).

- **Dependencies:** everything at least seven days old is updated. Newer versions
  wait for their week.
- **CI:** pull requests, `main` and releases run one shared set of gates.
- **Scan:** costs what it did in 0.24.0. A single Git query per repository was
  cheaper but could write to a sparse repository, so it was taken out.
- **Settings:** a busy home folder no longer makes devtrim refuse to start (D-25).
- **Site and dashboard:** nothing moves on a slow connection, only translated
  parts say they are Portuguese, and the videos are 54% smaller.
- **Desktop window:** late replies, missing data and refused applies are shown for
  what they are. No hosted job builds this crate; its checks run locally.
- **TUI and growth:** the Portuguese footer fits 64 columns (D-26); a failed
  `growth --record` leaves nothing behind (D-27).
- **Test harness:** killing a TUI session that still had unread output hung
  forever on macOS. The terminal now closes first.
