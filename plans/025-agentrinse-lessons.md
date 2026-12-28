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
| An empty Git answer is not proof (#229) | With `.git/index` missing, emptied, or partial (or staged `git rm --cached`), `ls-files` alone offered committed `node_modules` and `Pods` | Fixed: index and last commit are both checked; `unborn_branch` requires empty `for-each-ref` without `--count=1` (D-24) |
| A status without its header is not clean (#229) | `parse_porcelain_status(b"")` returned "no changes" | Fixed: the branch header is required |
| Temporary Git packs (`git-inventory`) | 18.6 GiB in two `tmp_pack_*` files that no report named | `clean leftovers` lists each file |
| A clean worktree can hold commits on no branch, tag, or remote-tracking branch (#222) | `detached HEAD; clean` said nothing about commits unreachable from branches, tags, or remote-tracking branches (removing it drops its `HEAD` and reflog unless another worktree or custom ref holds them); no such worktree existed that day | `worktrees` counts them and withholds `clean` if counting fails |

## Decisions

- **Always combine the index and the last commit's tree, not only when the index is empty.** A lost index with one newly staged file, or a staged `git rm --cached`, leaves `ls-files` non-empty while `HEAD` still tracks the committed folder. Combining both keeps linked worktrees (and a bare `.git` whose `HEAD` resolves) judged as before without dropping `HEAD` protection; before the first commit (`unborn_branch` confirming symbolic `HEAD`, `refs verify`, empty `for-each-ref`, and a complete commit-free object listing) the index decides alone, and any other unreadable `HEAD` refuses.
- **One row per temporary pack, never one for `objects/pack`.** A row naming the folder with a size beside it would read as a target, and the rest of that folder is the repository.
- **The note names `git gc` with a condition.** Git removes `tmp_*` files there once they are older than `gc.pruneExpire`, two weeks by default (git v2.51.0 `builtin/prune.c`; confirmed in a throwaway repository). Its configuration can name a program (`gc.recentObjectsHook`), hence "in a repository you trust".

## Considered and not built

| Idea | Why not |
|---|---|
| Log rules for 20 more agents | Measured sizes: OpenCode 1 MB, Hermes 1 MB, Copilot 0.1 MB, Grok 3 MB, Gemini 0.2 MB. T3 Code's 0.7 GB is under 30 days old and rotates itself. A history root must be worth its preview lines (`docs/agents/cleanup.md`) |
| Removing finished worktrees | `plans/README.md` rejects whole-worktree deletion permanently |
| Deleted files still held open (`lsof +L1`) | 2.2 GiB here, mostly programs replaced by updates and spread over many processes. Worth a later report; it needs its own `lsof` parser, fuzz target and planted cases |
| Quarantine with undo | The Trash already does this |
| Database compaction | Outside a disk-hygiene tool's authority; the owner runs it |

## Known limits

- `project::records_submodule` reads a missing superproject index as "no submodule recorded". This affects whether an outer build holds the submodule's output and, since 0.26.2, whether the outer checkout's `DISK_SPACE_KEEP` pauses it (D-44). Reading the last commit there would refuse every worktree beside a bare `.git` whose HEAD names a branch that does not exist. `ls-tree HEAD` fails for those worktrees.
- `TrackedIndex::resolve` filters tracked entries with `entry.components().count() > depth`, so an uninitialized gitlink submodule (`160000`) recorded directly at `node_modules` or a corroborated artifact name (with no `.git` marker inside) is not matched by `TrackedIndex`. Pre-existing before this branch; left out of this change so `resolve` does not `lstat` every sibling regular file without mode filtering.

## At the 0.24.0 release

The release included the `leftovers` and `worktrees` documentation updates in
`MANUAL.html`, `llms.txt` and `index.html`. The current [release procedure](../docs/agents/reference.md)
distinguishes source documentation from published downloads.
