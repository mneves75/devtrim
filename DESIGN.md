# DESIGN.md — devtrim site visual world (v6, replaces v5)

v6 (2026-11-21) keeps v5's visual world (dark ground, one lime accent, real
binary frames, zero external fonts/JS deps, hash-only CSP) and applies 2026+
web platform craft for 0.16.0 (plan 020): single-row horizontal tab scrolling
with `@property` scroll-driven edge fades and forced-colors-safe border
underlines (with progressive `anchor-name` sliding underline), `hidden="until-found"`
+ `beforematch` so inactive walkthrough steps stay searchable, a container-queried
`.table-wrapper` for the commands table, `color-scheme: only dark` on `.term`,
sticky translucent top bar with architectural hairlines, a `subgrid`-aligned
pillars strip, and fixed `frames.py` captures (`tui:overview` 100 columns with
category sizes visible, `tui:progress` live mid-apply progress bar).

Kept deliberately: the headline, the pitch, the palette and every token. The
two reference products studied for ideas (fix-storage, poo) contributed ideas
only: open on the user's question, show the product working above the fold, and
state what each label means. No copy, layout, palette or visual came from them.

## Direction
- **The proof is the product.** The pictures are devtrim's own screens,
  rendered in their real colours from the real binary
  (`scripts/site/frames.py`, which maps the TUI's `38;5;0-15` and `30-37/90-97`
  colours to the frame classes); no mock-ups, stock imagery or illustration.
  A screen that `frames.py` cannot capture honestly is left out, never drawn.
- **One world.** Dark near-black ground, one lime accent, the platform sans
  for reading and the monospace face only for code, commands, keys and
  terminal frames. No gradients, glows, glass, decorative shadows, pill
  buttons, bento grids, numbered or monospace eyebrow labels, cream or
  off-white grounds, italic accent words, logo walls, counters or testimonials.
- **One set of tokens.** `styles.css` holds the tokens, the top bar, the type
  scale, code and the terminal frames. `scripts/site/csp.py --write index.html`
  embeds the stylesheet in the landing page and updates its CSP hash.
  `MANUAL.html` has one inline stylesheet, also admitted by hash. Keep its
  shared tokens in sync with `styles.css`. Tokens are `light-dark()` pairs; the landing page
  is dark only, and the manual adds light mode by switching `color-scheme`.
- **Surfaces** separate by a step in tone, never a line or a shadow; real
  tables keep their row lines. Near-square corners (`--radius: 0.25rem`).
  Banded sections carry `class="band"`; position never decides a band, so a
  section that is not shown cannot flip the ones after it.
- **Order is shown by position and words**, never by `01/02/03` numbering; a
  real sequence is an `<ol>`.
- **Commands are grouped by what happens**, in the TUI's own words:
  READ-ONLY (see before anything moves), TRASH (moves to the Trash first),
  PERMANENT (a typed command, `trash-empty`, or `--shred`).

## Slots
A slot is a pair of markers such as `<!-- tui:NAME -->` and `<!-- /tui:NAME -->`.
`frames.py` fills both `tui:` and `cli:` slots. Until it does, CSS (`:has(.term-frame)`) keeps its step or
section out of the page, on screen and on paper, and the walkthrough script
leaves it out of the rail, so the page never shows an empty box or a claim
without its screen. Filling a slot is the whole change: no markup edit follows.
Copy inside a slot describes plan 019's behaviour and is reviewed against the
built binary before the frame is regenerated.

## Landing page
1. **First viewport** (1440×900): the headline "Clean your Mac like you deploy
   code.", the pitch, the install command `brew install mneves75/devtrim/devtrim`
   with a Copy button, a text link to the manual, and the walkthrough with its
   whole first screen. At 390×844 the install command and the first step's
   name sit above the fold; the frame follows.
2. **Walkthrough**, in the order a person meets it: Scan (`tui:scanning`),
   Overview (`tui:overview`), Preview (`tui:results`), Leave one out
   (`tui:select`), Confirm (`tui:confirm`), Apply (`tui:progress`). Every
   walkthrough frame shares one type size (`--term-max: 1rem`, `--cols: 100`)
   and one box, so a narrower capture (`tui:select` and `tui:confirm` are 84
   columns today) keeps the size of the 100-column ones; new captures are 100
   columns.
   - Without script every step shows in order with its caption.
   - With script the captions become a rail of tabs (one `button role="tab"`
     per step, named by the step's name and described by the rest of its
     caption). On ≥ 72rem, where a 100-column frame keeps about 13 px type, the
     rail stands beside the screen, vertical, and only the selected step shows
     its note; narrower, it is a single scrollable row of names with
     scroll-driven fade masks above the screen and the caption shown in the panel.
   - Keys follow the APG tabs pattern as vercel-labs/ui implements it: the
     arrows of the rail's own axis (Up/Down beside the screen, Left/Right
     above it), wrapping at the ends, Home, End, roving tabindex, automatic
     activation; `aria-orientation` follows the layout.
     The selected step carries the TUI's own cursor `›` in the accent, set on
     the tab outside the span that names it, so it is never read aloud.
   - All panels share one grid cell; inactive ones use `hidden="until-found"`
     with a `beforematch` listener (no `inert`) and `visibility: hidden` so
     find-in-page can reveal them while the rail never moves when a shorter
     screen shows.
   - The Apply step (`tui:progress`) is captured by `frames.py` mid-apply
     (waiting for `"1 of 4"`) in permanent mode inside a disposable demo home,
     keeping anything out of the developer's Trash while showing live progress.
3. **Demo video**, secondary, with its transcript; no autoplay.
   **Desktop film** (`#desktop`) follows in its own section and video card. It is a silent 30.5 s
   slideshow of eight `devtrim-desktop --scene` snapshots (fixture data, debug
   build, disposable home), `media/desktop.mp4` with `media/desktop-poster.webp`,
   and a transcript that states each number the frames show. It has no sound,
   so it carries no captions track.
4. **Find where the space went** (`#analyze`, slot `tui:analyze`): the
   `analyze` screen beside two sentences and the five verdicts as a `<dl>`
   (OFFERED, HOLDS, IN OFFER, PROTECTED, NOT OFFERED), set in ink, not danger colours,
   because a verdict is not a danger level. The frame is captured at 80
   columns so it reads at the column's width without falling to the 11 px floor.
5. **Commands**: one `<table>` (command, what it does in one line, what
   happens) grouped by the written label, coloured and spelled out; every
   command links to its card in the manual (`MANUAL.html#cmd-<name>`). Below
   a 44rem container width it stacks into two-line rows. A last group, "For coding
   agents", holds `mcp` and `skill`. A command whose plan mixes outcomes (`free`)
   carries both labels. The `devtrim scan` frame follows it.
6. **Safety**: a short "never touched" list beside the real refusals frame,
   then the release verification commands and a link to SECURITY.md.
7. **Install**: Homebrew, the Apple-silicon download, the source build and the
   commands that bundle the optional Desktop companion.

Ids the demo film quotes stay put: `hero-h`, `brew-hero`, `step-preview`,
`step-select`, `step-confirm`, `demo-h`, `commands-h` (`video/film/facts.json`
records each fact with its anchor). Page text changes make that file stale:
regenerate it with `video/film/scripts/facts.py`.

## Manual
Same top bar, tokens and code styling as the landing page; a reading scale
of its own (title `clamp(2.25rem, …, 3.5rem)`, sections up to 2.25rem) so the
docs do not shout at landing-page size; a sticky contents rail with search
(accent caret) and the theme toggle; tables use tabular numerals; command
cards carry `id="cmd-<name>"` and open when a link lands on them. Light mode
is neutral white, never cream. Every existing id stays: other pages and the
README link to them. The version beside the title
(`    <span class="chip g">v…</span>`) and in the footer
(`  <span>devtrim <b>v…</b></span>`) are whole lines that `scripts/release.sh`
matches exactly; keep their markup and indentation.

## Palette
Dark: bg #0a0a0a · surface #121212 · raised #1a1a1a · high #262626 · ink
#efefec · muted #b4b4ae · accent #c8ff38 on ink #101400 · amber #ffc53d ·
red #ff6b57. Light (manual): bg #ffffff · surface #f3f3f3 · ink #141414 ·
muted #4d4d4d · accent #3a6300 · amber #7a4d00 · red #ad2a19.

Measured 2026-11-17 from computed colours in Chrome, every text node against
its composited background (`color-mix` surfaces included), all details open:
no pair below 4.5:1. Resting text nodes only: pseudo-element text (the `$`
prompt, the rail cursor), placeholders and hover, focus and Copied states were
not walked. Lowest: landing 5.87:1 (frame dim grey on #050505);
manual dark 6.68:1 (red label on #121212); manual light 5.22:1 (danger-scale
numeral #111111 on the #e8553f fill), then 5.37:1 (accent command name on the
`:target` card tint).

Terminal frames stay dark in both themes on #050505: ink #d9d9d4 14.4:1, red
7.3:1, amber 12.9:1, green 17.3:1, cyan 11.8:1, blue 8.8:1, magenta 9.2:1,
dim grey `k` #8a8a84 5.9:1.

## Rules
1. Danger semantics: green = safe, amber = think, red = irreversible, and each
   meaning is also written (READ-ONLY, TRASH, PERMANENT).
2. Terminal frames: unitless line-height 1.18 so box drawing joins, the
   monospace stack led by `ui-monospace` and `SF Mono`, no letter-spacing, one
   font size per frame (walkthrough frames share one size), an 11 px floor,
   and a frame wider than its box scrolls inside it, focusable and named.
3. All content reflows at 320 px with no sideways page scroll; headlines take
   two lines or fewer.
4. Copy buttons only on single safe commands; multi-step recipes copy nothing.
5. Inline scripts and styles are admitted by CSP hash only; no `style`
   attributes, none set from script either; elements limited to `ELEMENTS` in
   `scripts/site/csp.py`.
6. Motion is transform and opacity, short, inside
   `prefers-reduced-motion: no-preference`; nothing reveals on scroll; print
   shows every filled step and card and no empty slot.
7. Targets at least 24×24 px (controls 44 px tall), visible focus rings, AA
   contrast, hover only where hover exists.

## Offline disk dashboard

The generated dashboard is an Operate surface with an explicitly requested
light disk-map design. Use white panels, cool neutral ground and system sans
text. Compact summary metrics lead directly to the map, with category preview
rows alongside on desktop and below on narrow screens. The map owns the first
viewport; avoid marketing headlines, hero whitespace and decorative animation.

Parent headers and one nested map level show hierarchy; drilldown, breadcrumbs,
search and the paginated list expose retained detail. Layout uses actual CSS
pixels so visible labels stay legible at narrow widths. Small tiles keep
equivalent list controls. Category color never implies an ancestor is removable.
The output is an immutable offline snapshot with text-only path rendering,
keyboard focus and useful empty/partial/error states. Mapped allocated blocks and
available filesystem space stay separate. There is no apply control.

## Terminal interface
- Preserve the semantic palette: red = permanent, amber = review, blue =
  read-only, and the Trash, the norm, stays quiet. Every meaning also appears as
  text (`to Trash`, `PERMANENT`, `read-only`, and each finding's `danger-N`) so
  color is never the only signal. The home is one column; after Scan everything
  it highlights the largest category that moves to the Trash, never a permanent
  or read-only one. Result rows lead with size and name; the danger and the
  effect close each row and never give way to a long name or path.
- Minimum viewport is 64×18. Smaller terminals show a resize instruction rather
  than clipping controls or confirmation copy, and accept only quit input.
- Arrow keys and `j`/`k` are equivalent; direct number keys open operations;
  `Esc` always cancels a confirmation.
- The exact preview comes first. The following confirmation state leads with
  what the plan does and whether it can be undone, then repeats the data-loss
  warning and exact requested acknowledgment before apply.
- Results, errors, and outcomes use the same arrow/Vim scrolling; scanner
  diagnostics remain in the alternate-screen state instead of leaking to stderr.

## Terminal behavior

Read before changing terminal navigation, progress, selection, confirmation, or outcome handling.

- The TUI runs each scan and apply on a worker thread while its loop keeps drawing (the working screen counts the seconds elapsed) and reading keys: every key typed meanwhile is dropped except a quit and, during an apply, `x`, and input still queued when the result is drawn is discarded. Keys typed before a plan is displayed must never toggle permanent mode or approve it; `scripts/tests/tui.py` proves this in a real PTY with a positive control. A key carrying a modifier other than Shift is ignored on every screen except Ctrl-C (Alt+y arrives as `ESC y`), and the TUI turns bracketed paste on, so a paste is one `Event::Paste` no screen acts on; `tui.py` proves a pasted answer and Alt-modified keys refused on the typed confirmation, with the typed answer as positive control. During a scan `q` or Ctrl-C restores the terminal, kills every command the scan started and exits 130. During an apply no key quits until it returns, since quitting could leave a target half moved or half deleted, and the working screen says so; SIGINT, SIGTERM and SIGHUP still restore, kill and exit 130, 143 or 129 as the CLI does, leaving the attempt `history` reports as interrupted. `scripts/tests/tui.py` proves each stop of a scan blocked on a stubbed probe that never answers, with the probe running until the stop as its positive control, and that an apply blocked the same way in its liveness preflight refuses `q` and Ctrl-C yet stops on SIGTERM with nothing removed.
- The TUI home is one column: the home volume (`volume`) and the local APFS snapshot count (`safety::local_snapshot_count`, display only, read off the drawing thread) on one line, then every operation on one row with its key, after a scan its last offer from `report::CategoryTotal` (the same totals `scan` prints), and one effect word (`to Trash`, `PERMANENT`, `read-only`; `tui::Effect`). Scan everything records its result as a results screen does, so a failure keeps the exit status, then ends on the home: a headline names the total, the largest category that moves to the Trash and how many failed, and the highlight lands on that category (`Overview::suggestion`), never on a PERMANENT or read-only operation however large; with nothing offered it stays on Scan everything. `v` opens that scan's full report, unjudged findings, diagnostics and failures included, while no apply has marked a category it measured, the same condition that keeps the headline; at 64×18 the headline shares its row with the free space, and the largest category's name outranks the free space and the category count. Where a lower bound is smaller the size is `report::size_range` (`1.9–21.8 GB`, the bound first); a row too narrow for it shows only `≥` the lower bound, never the upper; an apply marks its category for a rescan instead of keeping a stale size. `report::comes_back_note` names what recreates a target only from evidence the category already has (the corroborating manifest, the lockfile, `REBUILT_BY_COMMAND`). All of it is display: no total, danger or confirmation reads it.
- The TUI's working screens show progress from evidence the run already has. A Scan everything lists all ten categories in registry order as done (actionable size, finding count, unjudged count), failed (its reason) or waiting, with how many are done beside the clock; other scans keep the status and the clock. An apply shows `n of N · X of Y · <category> <item>` from a `journal::ApplyMonitor` the TUI sets on `Ctx` for that one apply (`Ctx::with_apply_monitor`, cleared on every exit; the CLI never sets one), updated only at `journal::begin` (the item) and the attempt's finish (the count, and its bytes only on success), which changes no journal byte. `x` asks it to stop; the footer offers "x stop after this item", or "x stops after this command" while a typed command runs, and the screen then says it is stopping after the current item or command. The stop acts only between attempts: `journal::begin` checks it before opening, creating or writing anything and refuses with `journal::ApplyStopped`, so the attempt in progress always finishes and every later attempt, in whatever category loop, leaves no record and its target untouched. Rechecks and probes a category runs before `begin` (a `simctl list` per device, the Gradle probe) still run for each remaining finding. The uv cache, whose lock file is written before its `begin`, decides the stop once, before taking the lock (`journal::admit`): refused there with nothing created, or admitted through that one `begin`, so a stop arriving in between never leaves the lock unjournaled; an admission that never reaches `begin` admits nothing after it. `ApplyOutcome::fail` counts those refusals apart from errors and `settle_stop` reports them as one error line, "stopped by you: K not attempted", counting from the plan so a loop that stops at its first failure (Docker) is covered; the outcome status says how many were done and not attempted, and the run exits nonzero. `q`, Ctrl-C and SIGINT, SIGTERM and SIGHUP keep their apply behavior. `scripts/tests/tui.py` proves in a real PTY the category list of a Scan everything blocked on its probe, and `x` between targets (`q` and Ctrl-C refused, the later target byte for byte intact and only the finished one journaled) and during a stubbed `docker image prune` (the builder prune never runs).
- `src/tui.rs` is a presentation adapter over existing `Op` scan/apply owners. It must not duplicate scanners, deletion logic, or danger policy. TUI apply requires a matching typed approval; CLI bypass flags never pre-authorize it.
- TUI selection only narrows. Space leaves an actionable finding of an applying operation out, `A` toggles all or none, and the plan is the displayed findings minus those left out, so the approval, danger and typed confirmation are computed over exactly that subset; changing the selection invalidates an earlier approval. Read-only and non-actionable rows are never choices. Rows are one line each and read size, name, then path; the danger and the effect word close the row as fixed columns at its right end, where a row is cut, so the label and then the path give way and the safety words never do. The detail pane is the only place a long path appears whole, so it grows to hold the highlighted finding, places the selection state before the path, never leaves a space in a row's last cell (where it would read as padding and join two names), and when the terminal is too short says how many lines it hides rather than cutting them silently, and that `Enter` shows them: a full detail view that scrolls within its content, where no key reaches the plan and `Esc` returns to the results unchanged; every row and the pane show the action and danger the current mode gives the finding, through `report::effective_actions`, never a local copy of that policy. The mode leads the results title so it survives the minimum width; the confirmation leads with what the plan does, then whether it can be undone (one permanent item makes the whole plan `PERMANENT: this cannot be undone.`; a Trash-only plan is recoverable from the Trash until it is emptied, which promises no Put Back), keeps the data-loss notice for every plan, states how many findings it covers and how many were left out, and reports a mismatch or a refused key under the answer, since the footer leaves its status line blank on the confirmation screen; a typed answer stops at 32 characters; the footer offers Space, `A` and `a` only when there is something to select, and names what the next `A` does ("A none" while nothing is left out, "A all" after). No action key passes in silence: one that cannot act — every action key in a read-only view, Space on a report row, `s` turning permanent mode on with no Trash item selected (turning it off always works) — sets a status saying why, and in Scan everything that status names the highlighted finding's own category view ("b, then 2 (caches)") only when that view can apply it, using the scan's category sections, so the read-only scan never gains an apply path. Every footer key line and status fits whole at 64×18, which a render test asserts, because the footer does not wrap. A key line too wide for the terminal drops `Enter details`, then `r rescan`, then `s permanent`/`trash`, in that order; `q quit`, `b back` and `? keys` never drop, and `?` lists every key.
- `src/theme.rs` is the only place that decides how a span looks. Render code names a semantic `Token`; no `Color::` literal may appear in `src/tui.rs`. Colors stay named ANSI rather than RGB so they resolve through the user's terminal theme, and `NO_COLOR` degrades every token to a modifier that keeps the same distinction, with the danger ladder ordered. A render-level test asserts no screen paints a cell under `NO_COLOR`, paired with a positive control proving the colored theme does paint.
- The footer shows only the keys valid on the current screen; `?` opens the complete reference, which must fit whole at the minimum 64×18 — a test renders it there. That overlay is refused on the confirmation screen, where it would obscure the exact plan being approved, and while it is open no key reaches the screen beneath it.
- Scanner diagnostics go through `Ctx`: explicit CLI commands may render stderr, while the TUI captures, escapes, and retains them in its own state.
- TUI results treat localized `Finding::scan_error` as failure on every results route. Failure is cumulative for the session: a later successful scan must not clear the nonzero exit status; error rows remain non-actionable. The results title counts every failure — each Scan everything category that failed outright and each finding that could not be judged — and the status names what failed and that `r` retries, which also rescans from the Error screen; a title too wide for the terminal drops its words before its numbers, so the mode, the danger and the failure count fit whole at 64 columns.

## Demo film

Read before changing the film, its sources, or its release artifacts.

- Demo video: a 24 s, 60 fps film with synthesized music (`video/film/brief.txt` records every decision). Scenes live in `video/src/film/`, one component per scene; every start, cut, keystroke and beat comes from `video/film/timing.json`, and every on-screen string from `video/film/copy.json` through `line()`. Each copy line cites a fact in `video/film/facts.json`, which `video/film/scripts/facts.py` regenerates from `index.html` and `MANUAL.html` (ids are text digests, so an edited page line breaks only the copy that quotes it); `check_facts.py` requires every line to be a verbatim substring of its fact and ESLint's `react/jsx-no-literals` refuses text written straight into the film's JSX. Build from `video/` with `python3 -B film/scripts/build.py`: it checks that `facts.json` still matches the pages, the facts trace, `npm run lint` and contrast (six colours, every text pair at least 4.5:1), synthesizes the music, brings it to -14 LUFS with true peak at most -1 dBTP, renders, muxes H.264 yuv420p + AAC 48 kHz with +faststart, checks size, rate (counted frames at an even presentation interval, not only the timestamp base) and duration, checks that every cut and keystroke sounds within one frame of its picture (`check_sync.py`, which fails on audio 2 frames late, and finds each click, hit and swish in its own effects stem, since a click on a kick would otherwise pass on the kick), and writes contact sheets. Ship `video/out/film/film.mp4` as `media/demo.mp4` and frame 0 as `media/demo-poster.webp`; an independent reviewer who sees only the MP4 and `facts.json` must say ship first.
