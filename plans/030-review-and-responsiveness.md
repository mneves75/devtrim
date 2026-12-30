# First review and responsiveness

Baseline is upstream `4f87d47`, version 0.27.2. The question for a new user
is which safe action is worth reviewing now. The success criterion is a
review with measured scope, recoverability and a way back, without typing a
category or guessing a number of GiB. A shorter path that hides an error,
changes authority or bypasses confirmation fails.

## Evidence to start from

* [Poo's overview](https://github.com/morajabi/poo/blob/c01d22b9b86b81d4f24ec8084bc252b924c5001b/app/Sources/Poo/OverviewView.swift#L65-L90)
  makes review depend on measured candidates. [Issue 97](https://github.com/morajabi/poo/issues/97)
  reports that three APFS clones of nominally 629 MB could release zero unique
  bytes. Treat that report as a test case. Do not promise immediate free space.
* [Mole's menu](https://github.com/tw93/Mole/blob/4dd5c5a7cd04e9e3d9f1d7a4c912fc546a0b938b/mole#L233-L249)
  explains the consequence of each choice. Its [analyzer](https://github.com/tw93/Mole/blob/4dd5c5a7cd04e9e3d9f1d7a4c912fc546a0b938b/cmd/analyze/view.go#L26-L40)
  distinguishes live data from refresh. Compare published source and issues,
  without inferring speed, usability scores or behavior of closed components.
* Inspect real JSON, isolated directory trees, the incident ledger, channel
  send results and browser performance entries. A user study would measure
  time to a correct review, cancellations, and mistaken approval separately.
  Automated timings alone cannot establish a preference.

## Execution order and acceptance

1. Build the pinned CLI with an isolated home and caches. Compare the same
   fast-release profile and fixture before and after each change. Record median
   wall time, maximum resident memory, output bytes, errors and result counts.
   Exercise small and large inputs. Preserve exact digests, order and error
   status on equivalent inputs. Keep the raw measurements in the work log.
2. Inspect `src/largest.rs`, `src/suggest.rs`, `src/tui.rs`, `src/free.rs`
   and `src/engine.rs`. Reproduce a suggestion hidden by 100 protected
   directories. Apply the limit to eligible results and retain stable ties.
   Remove redundant ownership and repeated full-list work where measurements
   justify it. Use `cccc` before adding tests. Exercise qualifying paths via
   the existing CLI and property suites. Never widen deletion scope.
3. In `desktop/src`, route the first action through the existing category
   review. Exclude stale, mixed, empty and failed scopes. Distinguish a rejected
   send from loss of a reply. Drain pending replies before declaring loss.
   Never retry a cleanup automatically. Check both languages and the tray.
   Model these transitions in `formal/` with a passing configuration, failing
   mutants and reachability controls. Run `python3 -B scripts/formal/check.py`
   with the pinned WASM package. Check the separate Remotion timeline against
   actual TypeScript and timing data. State finite bounds and exclusions.
4. Run `python3 -B scripts/perf/site.py /usr/bin/chromium` on both shipped
   pages before and after. Check the generated dashboard separately. Inspect
   long data, layout shifts after input, touch, motion and visual hierarchy,
   in order. Require no shift, clipped controls or new external requests.
   Recompute CSP hashes and verify the controls. Record cold bytes separately
   from local CLI output. A 50% transfer cut and 100× improvements in latency,
   peak memory and tests are targets to measure, never reasons to drop content.
5. Refresh compatible locks, compare CI critical paths and validate all gates.
   Check incident coverage and prune only demonstrably redundant tests.
   Keep path decisions, ranking, consent and recovery deterministic. An LLM
   would need evidence of improved comprehension without privacy exposure
   before adding it to this offline tool.
6. Record results in `tests.json` and `progress.md`. Stage version 0.28.0.
   Require independent review, exact-commit CI and the release gates in
   `docs/agents/reference.md` before tagging. Keep download links on the last
   verified release until the published binary passes live verification.
