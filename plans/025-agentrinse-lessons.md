# 025 — Lessons from agentrinse

Base `d5373d7` (0.23.0 plus its site closeout), branch `t3/improve-devtim-agentrinse-learnings`.
[agentrinse](https://github.com/vincentkoc/agentrinse) read at `e33276e` (2026-12-18, MIT):
safety, storage and worktree docs, changelog, provider rules, and its two newest fixes (#222, #229).
Principles only; no code or test was ported.

## What it taught

agentrinse's newest fix (#229) is one rule: an answer that exits 0 and says nothing is not proof
that there is nothing. Its storage reports add a second: show the space and the risk a user cannot
see, with the last write and the owner's own command, and authorize nothing.

Each lesson was measured on the development machine before it was built.

| Lesson | Evidence in devtrim | Result |
|---|---|---|
| An empty Git answer is not proof (#229) | With `.git/index` missing, 0.23.0 offered a committed `node_modules` and `Pods` | Fixed: the last commit decides (D-24) |
| A status without its header is not clean (#229) | `parse_porcelain_status(b"")` returned "no changes" | Fixed: the branch header is required |
| Temporary Git packs (`git-inventory`) | 18.6 GiB in two `tmp_pack_*` files that no report named | `clean leftovers` lists each file |
| A clean worktree can hold the only copy of work (#222) | `detached HEAD; clean` said nothing about commits on no branch; no such worktree existed that day | `worktrees` counts them |

## Decisions

- **The last commit, not a refusal, when the index lists nothing.** A bare `.git` beside its
  worktrees has no index by design, so refusing would fail every run over that layout. Checked with
  the real binary: that layout offers the same two findings as 0.23.0.
- **One row per temporary pack, never one for `objects/pack`.** A row naming the folder with a size
  beside it would read as a target, and the rest of that folder is the repository.
- **The note names `git gc` with a condition.** Git removes `tmp_*` files there once they are older
  than `gc.pruneExpire`, two weeks by default (git v2.51.0 `builtin/prune.c`; confirmed in a
  throwaway repository). Its configuration can name a program (`gc.recentObjectsHook`), hence "in a
  repository you trust".

## Considered and not built

| Idea | Why not |
|---|---|
| Log rules for 20 more agents | Measured sizes: OpenCode 1 MB, Hermes 1 MB, Copilot 0.1 MB, Grok 3 MB, Gemini 0.2 MB. T3 Code's 0.7 GB is under 30 days old and rotates itself. A history root must be worth its preview lines (`docs/agents/cleanup.md`) |
| Removing finished worktrees | `plans/README.md` rejects whole-worktree deletion permanently |
| Deleted files still held open (`lsof +L1`) | 2.2 GiB here, mostly programs replaced by updates and spread over many processes. Worth a later report; it needs its own `lsof` parser, fuzz target and planted cases |
| Quarantine with undo | The Trash already does this |
| Database compaction | Outside a disk-hygiene tool's authority; the owner runs it |

## Known limit

`project::records_submodule` still reads a missing superproject index as "no submodule recorded".
It affects only whether a build running in the outer repository also holds the submodule's output.
Reading the last commit there would refuse every worktree beside a bare `.git` whose HEAD names a
branch that does not exist: `ls-tree HEAD` fails, while both builds judge those worktrees today.

## At release

`MANUAL.html`, `llms.txt` and `index.html` describe the published version, so they change with the
version bump: the `leftovers` and `worktrees` cards and the two `llms.txt` rows.
