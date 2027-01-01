# Security Policy and Design

## Scope

devtrim is a local macOS cleanup CLI. Its primary security risk is unintended
local data loss. The optional MCP server uses stdio and opens no network
listener. devtrim uses no credentials and sends no telemetry. Runtime network traffic can still
be initiated by owner tools such as Docker when the user explicitly applies a
command action.

Supported security fixes target the latest release and `main`.

## Blood development build

The [Blood alpha](docs/blood.md#execution-and-recovery) can change or
permanently delete data on macOS. Review every action before approving a
plan. Docker and simulator commands bypass Trash even without `--shred`.
Only the CLI executes these commands and permanent removals. Desktop and
the TUI can request them through the CLI. Only the CLI and TUI can request
a Trash purge. MCP defaults to read-only. Even with `--allow-apply`, it
requires explicit consent and a matching plan digest and can only move
eligible items to Trash.

Blood reads filesystem metadata, cache tag signatures, application manifests, growth
samples and the existing local journal. Ordinary CLI commands, Desktop and
MCP read up to 1 MiB of `~/.config/devtrim.toml`. The CLI can still read
`history` when that configuration is invalid. Configuration links are
resolved one component at a time, with a limit of 32 hops. The reader checks
ownership, permissions and ACLs before accepting a regular file. Protection
entries keep both the supplied and resolved paths. Keep untrusted clients
away from the MCP server, which can expose paths from journal entries.
Previews can run external programs to check project ownership, system
status and available cleanup actions. The status report can include local
process names. Treat those names, paths and journal fields as untrusted.
The Blood dashboard creates a new HTML file with mode 0600. On macOS it
checks ownership enforcement using the open output directory and file
descriptors. Volumes mounted with `noowners` are valid inputs but cannot
hold the private report. Keep the report in a directory you control.
The FFI manifest allows native code in the engine and UI.
Review those sources and package hashes before changing the lock. Do not
substitute this build for the CLI used by the Rust release or Rune Desktop.

## Local HTML dashboard

`dashboard` is a read-only inventory and cleanup-preview surface. It writes the
requested report, never applies a cleanup, and rejects mutation flags. Mapping
the home folder does not widen the configured project cleanup roots. Its copied
commands start fresh CLI previews; the saved report is never an approval token.

Reports contain local paths and sizes and stay on the machine. They are generated
as private, self-contained files with no server, external assets or telemetry.
An explicit output refuses an existing file or symlink instead of overwriting it.
Filesystem names are untrusted input: embedded data must remain inert and labels
must be inserted as text under the report's restrictive Content Security Policy.
Unreadable content remains a disclosed lower bound. Physical free space is an
independent operating-system metric, not the mapped inventory subtracted from capacity.

## Local data lifecycle

`app-storage` is a metadata-only report, never deletion authority. It measures
four known WhatsApp Group Containers, separating media, the ChatStorage database
and its WAL/SHM files, and other data. It does not open message, media or database
contents, infer duplicate/orphan attachments, or test whether they can be removed.
Screen Studio discovery requires explicit `--root` paths; configured and default
project roots do not start an application-data search. Saved `.screenstudio`
bundles are source projects, not cache. Symlink roots/ancestors are refused;
both inventories skip links and foreign devices. Screen Studio discovery and
bundle measurement also skip the documented excluded directories.
The path-based walk is a live snapshot, not a transaction or a guarantee against
concurrent filesystem changes. Partial measurements return nonzero, retained
detail/errors are bounded, and omitted measured bytes stay in the total. Reports
use only `Action::Info`, never enter the cleanup registry/TUI or write a journal,
and reject every mutation flag. No app-data cleanup boundary is added.

The owner controls report and export retention. A dashboard is saved at the
printed path (an explicit output or a `devtrim-dashboard-<random>.html` file in
the OS temporary directory); devtrim does not schedule its removal. Reports,
JSON exports and apply history may contain paths, names, sizes, commands and
errors. There is no devtrim backend, account data store or telemetry processor.

Apply history lives in `~/.local/state/devtrim/journal.jsonl`, replaced by
`<XDG_STATE_HOME>/devtrim/journal.jsonl` when the override is absolute. The current
file rotates past 10 MiB when an apply starts, never during a read-only command, retaining `.1`, `.2` and `.3`. This is a size policy,
not a time-based erasure deadline. `journal.lock` coordinates access in the same
directory. To discard local data, first wait for every apply using that state
directory to finish and exit the TUI, then identify and remove only the exact
owned reports, exports and journal generations you intend to discard. Never
remove or replace the lock while another process may use it. Keep evidence
required for incident response. Removing journal records also removes the
ownership evidence for `trash-empty --only-devtrim`; devtrim never reconstructs
that evidence from names or age. A record names an item only when the move's
finding approved that exact object, and a narrowed preview requires a
match against a successful journal record. The
object alone does not prove the move: an item restored and trashed again keeps
its device, inode and birth time. So the sink holds a descriptor across each
Trash move and journals the entry's status-change time just after it, which
every rename sets to the nanosecond on APFS; the preview requires
the same time as the record. Only tests exercise the sink's recheck of a pinned entry. A file with another name shares the time
with it and records none, nor does an entry off APFS, and records written
before 0.17.1 carry none, so all three stay (CORE-TRASH-PROVENANCE-1, 0.17.1).
That time is read through the descriptor just after the move returns, not by
the move itself, so a rename inside that interval cannot be told from
devtrim's own (CORE-TRASH-PROVENANCE-2). Because a permanent purge needs that
proof, `--only-devtrim` is preview-only since 0.17.1 and refuses `--apply`; the
journal keeps recording both facts for a later release that can prove the move.

The owner must separately account for copied files, terminal logs, screenshots,
cloud shares, backups and restore copies. Their retention is controlled by their
own storage/provider; a restore can bring deleted data back. Moving a file to
Trash is not erasure, and file deletion does not guarantee physical erasure from
an SSD, filesystem snapshot or backup. See README's local-data procedure.

## Reporting

Report suspected vulnerabilities privately through GitHub Security Advisories
for `mneves75/devtrim`, or email the repository owner if private reporting is
unavailable. Do not publish an unpatched deletion-boundary bypass in a public
issue.

There is no `security.txt`. RFC 9116 places it at `/.well-known/security.txt`
on the host root, and the site is a GitHub project page served under
`/devtrim/` on a host this repository does not own, so it cannot publish one
there; this section is the disclosure policy.

Useful reports include the devtrim/macOS version, exact command, preview output,
whether `--apply`/`--shred` was used, and whether symlinks, custom roots, Git,
Docker, Xcode, or Trash were involved.

## Credential or release compromise response

The repository owner coordinates this procedure. Suspected compromise of a
maintainer account, release credential, runner or distributed artifact stops
new publication and promotion until the affected boundary is understood.
These are operator instructions, not authority for an agent to revoke access,
change credentials, delete evidence or contact users without approval.

1. Preserve private evidence: UTC times, commit/tree and artifact hashes,
   workflow/run IDs, affected release tags, security-log events and access
   scope. Keep tokens and private user data out of issues and logs. Use the
   private reporting channel above; do not publish exploit details prematurely.
2. Contain through a trusted device and account. Revoke affected credentials
   promptly, review authorized applications, SSH keys, active sessions and
   recent security events, then issue narrowly scoped replacements. If a
   runner or workflow was compromised, stop its release jobs and assess every
   credential available to that job. Log redaction does not establish that a
   credential stayed secret. See GitHub's [incident response](https://docs.github.com/en/code-security/tutorials/secure-your-organization/respond-to-a-security-incident),
   [credential revocation](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/revoking-your-credentials)
   and [compromised runner guidance](https://docs.github.com/en/actions/concepts/security/compromised-runners).
3. Determine the affected interval and outputs. Compare source, workflow/action
   revisions, immutable release receipts, checksums and attestations with
   independently trusted records. Inspect the Homebrew tap and Pages publication
   as well as the release ZIP. A checksum or attestation alone is insufficient
   when its publishing identity may also have been compromised.
4. Recover from reviewed source on a trusted fresh runner. Restore least
   privilege and environment protections, rerun the exact-candidate security
   and release gates, and validate the installed executable and served docs.
   Publish a new version through the normal beta and exact-byte promotion
   process; never overwrite or reuse an affected immutable release/tag.
5. With owner approval, publish an advisory naming affected versions, the
   supported replacement and concrete user actions. If malicious code may have
   executed, replacing the binary alone does not establish host recovery;
   explain the observed scope and unresolved uncertainty. Keep the incident
   record, evidence and corrective actions for review, and rehearse this
   procedure after the release boundary changes.

This procedure documents the previously deferred SEC-21 response boundary.
It is not evidence that a credential rotation or incident rehearsal has run.

## Threat model

We assume the invoking user intentionally runs devtrim but can make mistakes,
have stale config, or have paths change between inspection and action. The
contents of scanned directories are not trusted: a repository copied in with
its `.git/config` intact, a file or directory named with terminal controls, and
a local process racing a rename are all in scope. We do
not defend against a user who modifies the binary/source to remove safeguards,
or a fully compromised host.

Non-negotiable boundaries:

- Both project cleanup categories exclude roots at or below ASCII-case variants of `.git`, or below `node_modules`, including explicit/configured roots. A root exactly at a top-level `node_modules` install may offer that install; independent apply checks remain required.
- Localized scan errors are non-actionable and preserve a cumulative nonzero TUI exit status even after a later successful scan.
- `status` reads the Data-volume metric when layout inspection finds its directory. Root fallback requires typed absence; inspection failure, a non-directory layout or a failed/malformed present Data metric stays unavailable with its reason and nonzero status.
- Cleanup requires CLI `--apply`, a confirmed TUI plan, or a live `apply` call to an MCP server started with `--allow-apply` (see [MCP server](#mcp-server)).
- Apply uses only exact previewed findings and preserves their exact non-lossy path identity.
- A `DISK_SPACE_KEEP` entry at the owning Git checkout root can only withhold project output. Both project categories check its presence at scan, batch preflight and the last per-target recheck, which looks for the owning checkout again and refuses if it changed. A marker in a superproject also covers the submodules its index records; if Git cannot say what a paused superproject records, the repositories below it are withheld. The checks never read the contents or follow the marker. An inspection error blocks the affected scope. Creating the marker does not cancel a removal already past its final check.
- CLI `plan_digest` is a comparison value for `--expect-digest`. It covers actionable findings and the project each belongs to, not file contents, timestamps, scan errors or the identity of the approving user. Apply still requires the usual confirmation and live checks.
- Xcode and Swift toolchain apply reassert that every target still has the exact direct-child category shape its scanner authorized before the shared deletion sink can consume it. The one deeper Xcode shape is a directory of a DerivedData folder that still holds Swift package checkouts and is not itself a Git repository, never its `SourcePackages`.
- `node_modules` apply reasserts that each target is a real `node_modules` directory leaf inside its owning repository and rejects symlinks, ASCII-case-insensitive `.git` and outer `node_modules` ancestors, and non-normal paths before the shared deletion sink can consume it.
- Artifact discovery never traverses an ASCII-case variant of `node_modules`, and artifact apply independently refuses any target below such an ancestor before corroboration or deletion.
- `artifacts` and `node_modules` never offer or apply a directory holding a file its repository tracks. Both the index (`ls-files -z`) and the last commit's tree (`ls-tree -r -z --name-only --full-tree HEAD`) are listed once per repository and each tracked path's ancestor at the directory's depth is looked up on the volume and compared with the directory by device and inode, so a directory renamed only in case, in Unicode case, or to an ASCII alias the volume folds to (`STRASSE` for `Straße`) is still recognized: Git compares spellings, the volume compares names. Combining both listings keeps a missing, emptied, or partial index (or a staged `git rm --cached`) from hiding committed files; before the first commit (`project::unborn_branch`, requiring symbolic `HEAD`, `refs verify`, empty `for-each-ref`, and a complete commit-free object listing) the index decides alone, and any other failure refuses. Content staged but never committed is unknown once its index is gone, like any untracked file. `artifacts` never offers or applies a tree holding an entry named `*-keypair.json`, matched in any case and with the Kelvin sign and long s that APFS folds onto `k` and `s`, without following links: `cargo build-sbf` writes a Solana program's keypair there once, and no rebuild restores it. Nor does it offer or apply a tree holding a Git metadata name anywhere below its root, which the sink would refuse anyway. These checks run at preview and again at apply, and a query or walk that fails refuses. `artifacts` and `node_modules` preflight every finding before changing anything; a finding the sink then refuses costs only itself.
- Filesystem targets go to Trash unless permanent deletion is explicitly shown; apply derives the mode from that typed preview action.
- Literal and physically resolved parents must agree; symlinked ancestors fail closed. Any ASCII-case variant of a `.git` path component is refused.
- `trash-empty` leaves a direct Trash child named as an ASCII-case variant of `.git` in place with a warning, so the shared metadata denial does not block other exact previewed children. An item the sink refuses at apply — a trashed project that still holds its repository — is recorded and skipped; the purge continues with the other exact items and reports nonzero. `--only-devtrim` narrows the preview to entries whose device, inode, birth time and status-change time match a successful journaled Trash move. An incomplete history read withholds the entire preview. Combining this option with `--apply` is refused.
- System roots and descendants (including ASCII case variants: `/System`, `/usr`,
  `/etc`, `/var`, `/private/var`, `/Applications`, `/Library`, and `/Volumes`, so
  nothing on another mounted volume is ever removed), the user home root and
  every folder above it, Trash root, `.ssh`, `.gnupg`, and wholesale
  `~/Library` are protected. The preview drops a target the sink would refuse
  as protected, built-in or configured, and a scan root inside a protected
  system folder is named in a warning.
  Only named managed Library subpaths are eligible. Single-segment
  `~/Library/Caches` entries live in `safety::MANAGED_LIBRARY_CACHES`, a closed
  list read directly by `caches`; multi-segment carve-outs (such as
  `Caches/Homebrew`, `Caches/pypoetry/cache/repositories`,
  `Caches/pypoetry/artifacts`, and the Xcode/Toolchain subtrees) live in
  `safety::MANAGED_LIBRARY_SUBPATHS`, so sibling subtrees like
  `Caches/pypoetry/virtualenvs` stay protected. Matching is exact or
  `<entry>/`-prefixed, so a neighbour sharing a name prefix stays protected.
- `agents` never treats agent credentials, configuration, memories, skills,
  agent definitions, installed plugins, or `.claude.json` backups as
  candidates. Its regenerable tier is a closed list of exact `$HOME`-relative
  cache paths; its history tier offers only children at exactly the configured
  depth below a configured root, and only once the newest regular file in the
  subtree is older than the retention window (`retain_days`). Apply re-reads that age from disk,
  so a session resumed after preview is refused rather than deleted. Every
  Codex entry, the release authority included, also applies to each folder
  `codex_homes` names, and to no other: an entry must be an absolute, existing,
  real directory inside the home folder reached through no link, neither
  `~/.codex` by spelling or identity nor inside or around it or another entry,
  or commands that load cleanup configuration refuse to run.
  `agents` reads the setting again at scan and
  at apply, and one it cannot read withholds only the homes it adds.
- Codex standalone cleanup considers only installer-shaped direct children of
  `packages/standalone/releases` whose major/minor/patch version is strictly
  below the verified `current` symlink target. The package manifest, expected
  files, and absence of extra package and resource entries are checked against
  the audited 0.156.1 resource names. A voice manifest is mandatory; its
  SHA-256 digests are checked for
  voice files and the main executable. `codex-resources/zsh/bin/zsh` is not in
  that manifest, so it is checked for shape only. Version numbers must be
  canonical, without leading zeros. Vendor files are opened without following
  a symlink or blocking on a FIFO. An installer lock is held during scan and
  apply, and apply rechecks eligibility. Missing or
  ambiguous current/lock state refuses release cleanup. Same-version prereleases,
  newer releases, staging, and other Codex state are not candidates. A release
  one of this user's processes is executing — its program or a library it
  loaded, as the kernel lists the files mapped into each while the lock is held
  — is not offered, and apply asks again before each release and refuses one in
  use. An answer the kernel does not give, or a mapped file on that volume it
  cannot name, refuses release cleanup. Other users' processes are not seen, and
  it is a point-in-time check: a process started from an older release after it
  is not seen. The local manifest is not authenticated: coordinated
  changes to a vendor-named file and its digest cannot be distinguished from a
  vendor package. Trash remains the recoverable default.
- `~/.claude/projects` and `~/.claude/jobs` are not cleanup roots at all, so
  nothing beneath either can become a target. The first holds Claude Code auto
  memory (`<project>/memory/`) keyed by repository root, and transcripts that
  the vendor retains at any age when the session originated in Claude Desktop
  or Cowork — so file age is not evidence there, and telling the retained ones
  apart would mean reading transcript contents. The second is the
  background-session supervisor's live state, with a `pins.json` beside it
  recording which sessions are kept alive while idle. A closed category that
  must consult a liveness signal to stay safe has gone one directory too far.
- Unknown Git activity or toolchain ownership is not deletion authority. A
  Swift toolchain swiftly lists as installed or in use is never a target,
  at scan and again at apply; a swiftly configuration that cannot be read,
  parsed or mapped to toolchain folders refuses the whole category.
- Reading a scanned repository's activity or tracked files runs no program it
  configures. Both queries set fixed `-c` overrides for `core.hooksPath`,
  fsmonitor and `alias.refs`, pass `--no-lazy-fetch` and `--no-pager`, give
  Git only the absolute entries of `PATH` (Git 2.44 and 2.45 run `refs` as
  `git-refs` from `PATH` after `-C` has moved into the repository, so a
  relative or empty entry would name a program the repository holds), and clear repository-selection and
  pathspec variables (Git refuses `--literal-pathspecs` beside an ambient
  pathspec setting); the activity probe also overrides signature display and
  passes `--no-show-signature`. A `git` that cannot honor those refuses the
  repository, and its refusal names Git's own reason. Activity is the newer of
  HEAD's commit date and HEAD's newest reflog entry, so a clone or checkout of
  old history is active. Both dates are rendered in UTC, the clock the
  staleness cutoff counts in; the probe pins `TZ=UTC0` for `git` alone.
- The read-only reports use the same hardened Git builder.
  Queries include `worktree list --porcelain -z`, `rev-parse --path-format=absolute
  --git-common-dir`, `status --porcelain=v1 --branch -z --untracked-files=normal`
  and, for a detached HEAD, `rev-list --count HEAD --not --branches --tags
  --remotes --` for `worktrees` (plus a single read-only active-process CWD probe per run so
  active worktrees show `in-use` and a probe failure never claims `clean`), and
  `check-ignore -q -- .scratch/` for the `.scratch` rows of `clean leftovers`
  (run only when that folder exists; exit 0 is ignored, 1 is not, anything else
  refuses). `worktree_dirty_count` uses `rev-parse` to find the object format,
  index and `info/exclude`. It verifies `has_git_marker`, isolates every
  Git call with `GIT_CONFIG_NOSYSTEM=1` and `GIT_CONFIG_GLOBAL=/dev/null`, and
  pins `--git-dir <worktree>/.git --work-tree <worktree>` so repository
  `core.worktree` cannot redirect it. `git status` hashes a modified file
  through any content filter an attribute selects and the configuration
  defines, and the repository's configuration and `info/attributes` can change
  while devtrim reads them, so no key list read beforehand can neutralize them
  (CORE-GIT-1, found by the 0.17.0 gate). The worktree side of the count
  therefore runs `git status --porcelain=v1 --branch -z --untracked-files=normal
  --ignore-submodules=all` (an answer without its `## ` branch header refuses,
  so silence never reads as clean) through a Git directory devtrim owns
  (`isolated_git_dir`: `$TMPDIR/devtrim-git-probe-<uid>-<format>`, created once
  with mode 0700 and reused). It is refused unless its folder belongs to the
  current user with no group or other write, every folder above that belongs to
  the user or root and is writable by others only when sticky, so no other
  account can create, rename or replace any part of it, and it holds exactly
  `HEAD`, `config`, an empty `objects` and an empty `refs`, each owned by the user
  with no group or other access, `HEAD` naming an unborn branch and `config`
  only the object format, byte for byte as devtrim writes them. Since an ACL
  `allow` entry can let another account write where the mode bits deny it,
  in-process `crates/apfs-size::path_has_acl_allow` opens each path with
  `O_SYMLINK | O_EVTONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC` and inspects it via
  `acl_get_fd_np(3)` (falling back to `acl_get_link_np(3)` verified against the
  entry's `(dev, ino)` before and after on `EINVAL`/`EBADF`, `EOPNOTSUPP`, or
  `EACCES`) and must show no `allow` entry before anything is created, and again
  over that chain and the probe's parts after;
  `deny` entries, such as the home folder's own, only narrow access. A folder
  whose name holds a newline is refused before ACL inspection runs. Ownership
  means nothing on a volume mounted with it
  ignored (`MNT_IGNORE_OWNERSHIP`, as Finder's "Ignore ownership on this
  volume" and `hdiutil attach -owners off` set), where every file reads as the
  current user's, so a chain holding such a volume is refused and the count is
  unavailable (AR-OWN-1, CORE-GIT-ACL-1 and CORE-GIT-ACL-2, 0.17.1). Git reads the
  repository's index through `GIT_INDEX_FILE` and its `info/exclude` through
  `core.excludesFile`, both as data, with `--attr-source=<empty-tree>`,
  `GIT_ATTR_NOSYSTEM=1` and `core.attributesFile=/dev/null`; no configuration
  defines a filter or diff driver there, so none can run. The staged side comes
  from the repository through `diff-index --cached --name-only -z --no-renames
  --no-ext-diff --no-textconv --ignore-submodules=all HEAD^{commit} --`,
  which compares the index with HEAD's tree and converts no
  content; with no commit yet, which `project::unborn_branch` must confirm, every index entry counts as staged, and a HEAD that fails to resolve for any other reason refuses. The two sets
  are counted once per path. A Git directory under another user's control, or
  holding anything devtrim did not write, refuses the count, which reports as
  unavailable rather than clean. The other read-only queries never convert
  file content, so untrusted repositories and their submodules never execute
  content filters or diff drivers or inspect paths outside the validated
  worktree. `clean leftovers` also surfaces Git `.git/objects/tmp_objdir-*`
  folders and the direct `tmp_*` regular files of `.git/objects/pack` (reading `.git`/`commondir` pointers with `O_NOFOLLOW | O_NONBLOCK`
  capped at 4 KiB across `orphaned_worktree`, `leads_back`, and `leftovers`,
  skipping `.scratch` and the object store for any out-of-scope gitfile, verifying
  `gitdir` is symlink-free and inside the repository/scan roots before opening
  `commondir` relative to the open `gitdir` descriptor via `openat`, opening
  `objects` and `pack` via held `O_DIRECTORY | O_NOFOLLOW` descriptors and
  inspecting entries with `statat(..., AT_SYMLINK_NOFOLLOW)`, and rejecting
  symlinked ancestors or out-of-scope targets)
  and local AI model stores (`~/.ollama/models`, `~/.lmstudio/models`) strictly
  as `Action::Info`. A path
  a worktree listing names is repository data: it is measured and inspected by
  `worktree_dirty_count` / `repo_last_activity` only after `leads_back` proves
  it is a real directory inside a scan root whose `.git` file names a real
  `gitdir` in that repository's real (non-symlink) `worktrees` registry and
  whose `commondir` (read via `openat`) resolves back to the same repository
  common dir; Git never runs on an unverified listing path. Neither report
  creates a finding
  with a target action, a deletion-list entry, a command authority or a journal
  record.
- `clean docker` discovers local `docker-container` BuildKit builders via
  `docker --host <host> buildx ls --format '{{json .}}'` and `docker context ls
  --format '{{json .}}'`, deduplicates aliases sharing node IDs, refuses local
  builders with node probe errors rather than silently shrinking the plan, and
  emits `CommandAuthority::DockerBuildxPrune { host, builder, nodes }` only for
  running builders whose every node resolves to an absolute local `unix://`
  socket and whose builder name matches the strict
  `[A-Za-z0-9][A-Za-z0-9_.-]{0,127}` rule. Note that `docker buildx ls` itself
  inspects builders configured in the user's Docker CLI store before devtrim
  filters the returned JSON; devtrim filters out non-local builders before
  running `buildx du` (subject to the same-UID mutable-store window during
  read-only preview) and never plans `buildx prune` for any non-local builder. Apply re-verifies the local host, builder
  name, live local running state, and every previewed node's canonical
  `(name, resolved socket, worker IDs)` fingerprint, then allocates an
  exclusive per-attempt `0700` `DOCKER_CONFIG` directory
  (`buildx-pin/attempt-<pid>-<seq>`) inside devtrim's state directory with
  `O_CREAT | O_EXCL | O_NOFOLLOW` `0600` files containing only `config.json`
  (CLI plugin discovery paths, no credentials) and
  `buildx/instances/<builder>` pinned to `Driver: "docker-container"` and the
  verified local `unix://` node endpoints (with no `contexts/` directory),
  binding `DOCKER_CONFIG` to that attempt directory and `BUILDX_CONFIG` to its
  `buildx` child while clearing `DOCKER_CONTEXT` and `BUILDX_BUILDER` before
  running `docker --host <host> buildx prune --builder <builder> -a -f`. This
  closes inherited `BUILDX_CONFIG`/`BUILDX_BUILDER` overrides, concurrent
  builder/context rebinding to remote endpoints, and cross-apply pin
  collisions; the residual window is the same local same-UID container-name
  lookup (`buildx_buildkit_<node>`) that Docker Buildx's CLI driver performs on
  the verified local Unix socket.
- Every `docker` path devtrim trusts (`DOCKER_CONFIG`, its `contexts` and
  `buildx` state, every CLI plugin directory and plugin, and the scan
  snapshot's parent) is walked component by component, following links, and
  each folder and leaf must be owned by the current user or root, carry no
  ACL `allow` entry granting write, sit on a volume that honours ownership,
  and be writable by no other account. World write refuses unless the sticky
  bit is set where a sticky leaf is allowed; group write is trusted only for
  `wheel` (gid 0) and `admin` (gid 80), whose members can already act as
  root, which is how Homebrew lays out `/opt/homebrew` and macOS lays out
  `/Applications`. A plugin link whose target is missing (an uninstalled
  OrbStack or Docker Desktop) is no plugin only when every existing folder on
  its way passes the same checks and the missing entry is not directly in
  `/Volumes` (judged by device and inode, so `/volumes` and the Data-volume
  firmlink count too), where any local user can mount a disk. The scan snapshot is a
  reused `0700` directory holding only its `config.json`, the verified state
  links, and, where there is no source state to link, the `contexts` or
  `buildx` directory Docker creates there itself, accepted only as a real,
  user-owned directory writable by nobody else by mode or ACL.
- A permanent removal refuses, before removing anything, a tree holding a
  folder without write and search permission, since it would otherwise stop
  part-way. The one exception is a direct Trash child in `trash-empty`, whose
  purge the operator confirmed by its size: the sink adds owner write and search
  permission to such a folder the current user owns, through that folder's open
  handle and just before emptying it, so a Go module cache moved to the Trash can
  be purged; a folder owned by another user still refuses. This is the sink's
  only permission change, and only on a tree it is about to delete. It adds
  owner bits only, to a folder the current user already owns and could change
  itself; a process running as that same user could move a folder out of the
  quarantined tree after its handle is opened and before the change, which the
  handle-based walk cannot rule out, and the impact is limited to those bits.
- Every directory deletion preflights foreign filesystem devices and Git
  repository/worktree markers at any depth before either Trash or permanent
  mutation. Git metadata matching is ASCII-case-insensitive, and permanent
  recursion repeats those checks through open handles. One marker is
  tolerated: the empty `.git` uv writes into its source-distribution bucket so
  that builds there never read an enclosing repository (uv 0.9.24
  `crates/uv-cache/src/lib.rs:439-449`). Git rejects an empty gitfile as an
  invalid format, so it marks no repository. It must be an empty regular file
  spelled exactly `.git`, examined without following links, in a directory
  named `sdists-v<digits>` that is a direct child of the deletion root, the
  root must carry a valid `CACHEDIR.TAG` opened no-follow and non-blocking,
  and the deletion must be granted the exception: by `clean caches` holding
  uv's cache lock on that exact root, or by `trash-empty` for a direct Trash
  child, where no uv uses the tree. A tagged uv cache reached through
  `artifacts` (a repository-local `UV_CACHE_DIR`) keeps the refusal. A tag
  that cannot be read only withholds the exception. A worktree pointer, a case
  variant, a directory, a symlink, a FIFO or other special file, an untagged
  root, a marker at another depth, and one in another bucket all still refuse.
  Each condition is proven by a planted case against the preflight that both
  paths run, and both paths share one reading of the tag. The permanent
  removal walk repeats the same checks through open handles to catch a change
  made after that preflight — a race no deterministic test reaches, so that
  repetition is defense in depth rather than a proven boundary. A real Git
  repository is never removed: a DerivedData folder holding SwiftPM's package
  checkouts, each a Git clone, is cleaned around them instead, and
  `SourcePackages` is refused at apply in any ASCII case.
- The uv cache is removed only while holding uv's own cache lock exclusively.
  A running uv holds a shared `flock` on `<cache>/.lock` where the filesystem
  supports shared locks, as APFS does, and `uv cache clean` expects it;
  devtrim takes the lock without waiting and refuses the cache while any uv
  process holds it, then keeps it until the cache has moved so a new uv
  process cannot start inside the tree. A cache reached through a symlink or a
  symlinked ancestor is refused before anything is created; the lock file is
  otherwise opened without following links or blocking and is created when
  missing, as uv does.
- A repo owning the working directory of a running build/package process is
  refused. devtrim asks the kernel (`libproc`, `sysctl`) which processes this
  user runs, how each was started and which folder it works in, and starts no
  program to find out. The names that count are `BUILD_TOOLS` in
  `src/liveness.rs`, compared whole with the program's own name and with the
  path and the name it was started by: package managers, compilers, the names
  SwiftPM runs under (`swift-package`, `swift-build`, `swift-frontend`), any
  name that starts with `python`, and the coding agents `codex` (native, under
  a `node` wrapper), `claude`, `rust-analyzer` and Claude Code's own process
  name, its version number (`2.1.294`, `2.2.0-beta.1`). The repository
  containing the process's directory is protected, and so is every submodule its
  superproject's index records as a gitlink when the directory lies in that
  superproject outside the repositories nested there (a superproject's build,
  from its top or from a folder such as `tools`, reads its submodules' installs;
  a build in a nested worktree keeps only that worktree), not every repository
  the agent edits by absolute path. A Git query that fails while judging that
  superproject chain makes the repository an error finding, never a busy build
  that would pass silently.
- While Xcode, `xcodebuild`, `SWBBuildService`, or `XCBBuildService` runs, a
  DerivedData folder whose newest regular file changed within the activity
  window, or in which one of those processes holds a file (its working folder,
  an open file or a mapped one), is refused; an older, idle folder may go. The
  age gate is the main guard, because the compilers a build runs are not Xcode
  processes. That refusal, like a folder whose age cannot be read, is an error
  entry that blocks only DerivedData or that folder.
- Gradle's caches are refused while any process of this user was started with an
  argument that holds `org.gradle.`, as its start scripts and daemon pass, or
  that names `gradle-wrapper.jar`, as a Wrapper started without its script does.
  A Wrapper jar under another name is told by the class it holds. When a jar that
  `java` was started with cannot be read, whether Gradle runs is unknown: its
  caches are withheld and the run fails. Not told apart from other programs: such
  a renamed Wrapper started through a Java argument file (`java @file`) or by a
  program not named `java`, and one whose jar's path names another file by now.
- What a process holds and the folder being judged are named by the same kernel
  call, so a link, another case or the `/System/Volumes/Data` firmlink cannot
  hide one inside the other. A folder deleted under a running process keeps its
  old name and still counts. The kernel drops the front of a name too long for
  it, so one of 258 bytes or more counts only when it leads back to the same
  file; a folder or file it cannot name refuses every folder on that volume. A
  deleted file it cannot name lies in no folder and is left out.
- No answer is never "nothing is running". A build moves on while it is read: a
  process starts its next step and exits, or itself becomes another program. So
  the list is read again until a reading finds no program that has not answered
  and no process newly gone. One that does not answer, as while its program is
  being loaded, is waited for up to 30 s and then refuses, and a sandbox that
  forbids the question refuses at once. A process that tells which files it holds but not how it was started,
  as one that is swapped out may, is taken after 1 s for a build tool and for
  Xcode, so what it holds is kept; whether it is Gradle cannot be told, and
  that refuses. A list or command line the kernel cut short is no answer. The
  whole answer must arrive within 60 s, which a folder on a dead
  network mount can prevent. Only the current user's processes are asked about,
  because the kernel describes no others: a build another user runs inside this
  user's repository is not seen. It is a point-in-time check, made for the
  preview, for the plan and again just before each target is removed; a build
  that starts after the last one is not seen. Each program is asked once in a
  check, so one that changes to another folder after that is seen by the next.
- User-configured `protect` paths are refused at the deletion sink (literal and
  resolved, ASCII-case-insensitive and Unicode-normalization-insensitive, so
  NFC config text still protects NFD on-disk names) and filtered from previews;
  `clean simulators` enforces configured `protect` on each simulator device
  folder at scan and fail-closed at apply (revalidating protect symlink aliases
  before issuing `xcrun simctl delete`); malformed entries are a configuration
  error and unresolved entries warn.
- `hardened_git` canonicalizes each repository root and sets
  `GIT_CEILING_DIRECTORIES` to its canonical parent (refusing if the parent
  contains `:` or cannot be determined), so an invalid `.git` marker never lets
  Git walk upward into an ancestor repository (such as a dotfiles repository at
  HOME). `GIT_CEILING_DIRECTORIES` is colon-separated, so a repository whose
  parent path holds `:` (Finder's spelling of a `/` in a folder name) is
  refused with an error naming the colon and is never judged.
- `dirs_home` refuses execution when `euid != ruid`, when `egid != rgid`, or
  when the canonical `$HOME` directory is owned by a different UID than `euid`
  (such as `sudo` preserving `$HOME`). `load_config` requires the config file
  (and any symlink to it) to be a regular file owned by `euid` or by root (root
  can already change anything this user runs; Nix home-manager links it into a
  root-owned `/nix/store`), writable by its owner alone whoever that owner is
  (no group or other write bit, and no extended ACL entry that allows access:
  the config names extra Codex homes, the activity windows and the protected
  paths, and `staff` is every local account's group), bounded to 1 MiB. A
  refusal names the mode or the ACL and the command that removes it. Journal
  directory creation
  verifies parent ownership before `fchmod(0o700)`, and `removable_now` checks
  `accessat(..., AtFlags::EACCESS)`. Planted `safety/exec-context` proves the
  `$HOME` owner check; the ID checks have unit tests; the config owner rule and the journal parent rule have unit
  tests and no planted case; the config write-access rule has the
  `eval_a_config_other_accounts_can_write_is_refused` eval, which runs the real
  binary against group-writable, other-writable and ACL-granted configs and
  their owner-only near misses, and no planted case. With real and effective IDs required equal,
  `EACCESS` behaves as the default does, so `removable_now` has no test that
  could tell them apart.
- The Trash move path in `remove_path` refuses a non-UTF-8 target path, and
  refuses when the target's folder or any folder above it, up to `/`, is on a
  filesystem other than APFS or HFS+, before calling `NSFileManager` (directing
  operators to fd-anchored `--shred`). The first keeps the `trash` crate from
  percent-encoding invalid bytes into another name. The second is about
  Foundation, which resolves the path again in a decomposed spelling: on a
  filesystem that keeps the composed and the decomposed spelling as two names,
  that spelling could address a sibling. The check reads each volume's type
  name, which stands in for "looks a name up whatever its normalization". That
  was observed on macOS 27.3 for case-sensitive APFS and case-sensitive HFS+ (a
  second `mkdir` of the other spelling returns `EEXIST`, and both spellings are
  one file); it is not probed per volume. Through 0.21.0 only the target's own
  folder was checked, so an APFS or HFS+ volume mounted below a foreign
  filesystem passed.
- Every deletion and typed command is journaled write-ahead (attempt
  before, result after) to a mode-0600 file in a mode-0700 state directory,
  with every path component opened without following symlinks. Each complete
  JSONL record is exclusively serialized through `sync_data`; an unwritable
  journal blocks the apply. `history` creates nothing, takes an exclusive
  read-only snapshot lock so guarded work cannot appear interrupted, pairs
  legacy records across generations, reverse-scans only a bounded newest tail,
  caps each line and total scanned bytes, and reports genuinely unmatched
  attempts as interrupted.
  Trash ownership uses a separate complete-history read of all four retained
  generations, not the display tail. It refuses the entire narrowed preview on
  malformed or unreadable input, records over 64 KiB, or a snapshot above
  42,205,188 bytes (about 40.25 MiB). This explicit resource ceiling is not
  permission to return partial ownership evidence. Rotation still discards old
  evidence; items with no successful retained Trash identity remain excluded.
  Rotation is writer-owned, shift-and-rename under an advisory flock that dies
  with its process, re-checks size while holding the lock, and happens only at
  journal-open time — never mid-apply, never by truncation. An apply holds
  rotation coordination from attempt through result, so the pair stays in one
  generation.
- `artifacts` requires both a closed directory-name list with ecosystem
  corroboration (or an exact `CACHEDIR.TAG` signature) and a conclusively stale
  owning Git repo; corroboration, ownership, staleness, liveness, tracked
  files, program keypairs, and Terraform state (`*.tfstate` and `*.tfstate.backup`), which no rebuild
  restores, are all re-verified at apply time: for the whole plan before
  anything changes, and again for each finding just before its own removal.
- A repository at or above the home folder never owns a project: a project
  with no repository of its own under a home folder kept as a repository is
  not judged by `node_modules`, `artifacts` or `purge`.
- Incomplete directory traversal, metadata, or numeric parsing is not size authority for an actionable plan.
- Unknown configuration fields are rejected so a misspelled safety setting cannot appear active.
- Docker volumes and Xcode Archives are never pruned.
- Docker cleanup refuses remote contexts and pins the previewed absolute local
  Unix-socket endpoint into the command authority.
- Simulator cleanup creates one finding and command authority per validated
  UDID — a UUID; `simctl`'s set words such as `all` are refused — then rechecks that exact device is still unavailable before deletion.
  CoreSimulator keeps the devices of the account that asks, whatever `HOME` says,
  so a device whose `dataPath` is not its own folder in this home, or is behind a
  link there, is neither listed nor deleted.
  Working simulators appear only in one report-only finding that carries no
  authority.
- A serialized command action is not execution authority. Only the closed internal `CommandAuthority` capability can authorize a typed Docker, simulator or maintenance operation with validated arguments, and apply must match both representations exactly.
- Mutation flags are capability-scoped and rejected when the selected command cannot honor them; confirmation bypasses never add operations.
- Every human apply displays a data-loss warning. Interactive mutation confirms at every danger level, `trash-empty` included; `-y` skips normal y/N only, `--yolo` skips interactive prompts but not operation-specific acknowledgments. `--json` keeps stdout one document and prints no notice; on a terminal an apply without `-y` or `--yolo` still asks on stderr, so automation passes one of them.
- The TUI accepts no CLI confirmation bypass. It runs scans and applies on a worker thread. During a scan, `q` or Ctrl-C quits. During an apply, only a bare `x` requests a stop between attempts and no key quits. The TUI discards queued input before accepting keys on the result screen, so type-ahead cannot approve an unseen plan. Its internal approval must match the current preview and danger requirement; permanent actions use typed size confirmation, Trash purge uses `PURGE <gb>`, and undersized terminals cannot submit hidden confirmations.
- TUI selection can only narrow a plan. The approved plan is the displayed findings minus those the operator left out; danger and the typed confirmation are computed over that subset, the confirmation states how many findings it covers and how many were left out, and a selection change invalidates an earlier approval. Read-only results and non-actionable rows cannot be selected. Each row shows the action and danger the current Trash or permanent mode gives it, through the same policy the plan uses.
- `purge` adds no deletion authority. It is the `node-modules` and `artifacts` scanners in one plan, and each finding is applied by its own category, which reasserts its exact target shape, staleness and build liveness; a finding routed to the other category is refused.
- Owner-reported cache roots are limited to the reporting program's exact namespace and revalidated at apply time. The Go module cache `go env GOMODCACHE` reports (asked with `GOTOOLCHAIN=local`, so no toolchain is downloaded) must lie inside the home folder and hold Go's `cache/download`, and `go` is asked again at apply. Go keeps the cache read-only, so a permanent removal is refused before anything changes when any folder in it is read-only, and a move to the Trash when the cache folder itself is. Gradle's `caches` and `wrapper/dists` under `GRADLE_USER_HOME` (default `~/.gradle`, resolved through any link), which must be absolute and inside the home folder, are refused at scan and at each apply while a Gradle process runs; not knowing refuses them. No cache target, under any authority, may hold npm's or pnpm's cache folder or lie inside one its own authority does not own, judged at scan and again at apply by device and inode through each folder's real path, at the default folders, npm's reported root and `$XDG_CACHE_HOME/pnpm`; pnpm's `cache-dir` setting is not asked.
- Hugging Face cleanup is limited to `~/.cache/huggingface/hub`. Its parent contains authentication and other state and is never an authorized built-in cache target. A real-binary regression requires model data to be removed while synthetic tokens and settings survive.
- Complete human-facing actions, findings, errors, outcome notes, and command-line parse errors (which quote argv) escape control and bidirectional-control characters before rendering; internal paths remain typed `PathBuf` values and JSON retains its original data.
- Failed or partial work returns nonzero; successful earlier actions remain visible in the summary.

## Defense layers

1. **Preview/apply split** — default invocations are read-only.
2. **Typed actions and command authority** — argv is stored separately from display text; no shell command strings are evaluated, and a private closed capability must match each executable action and its validated arguments before dispatch.
3. **Immutable candidates and category authority** — existing scan roots are
   canonicalized before preview, apply does not rediscover filesystem targets,
   and Xcode, toolchain, and `node_modules` owners reassert each target's exact scanner shape.
   A scan root, including the default project folders used when none is
   configured, only says where to look and grants nothing; a default folder
   linked into another root is scanned once, one linked to the home folder or
   above it — by any spelling, judged by device and inode — is refused so a
   default never becomes the whole home or disk, and
   one that cannot be read is skipped with a warning instead of failing every
   project command. A folder below a root that the walk cannot read is reported
   as an error and never entered, so nothing in it is offered. A repository
   whose checks fail offers nothing — not even a finding judged before the
   failure — and is reported as an error, so the run exits nonzero; one
   repository can no longer empty its whole category. A `node_modules` is an
   install only beside a regular-file `package.json`, at scan and at apply, so
   an app bundle's `assets/node_modules` is never a target.
4. **Typed deletion capability** — display paths are presentation only. The exact internal `PathBuf` must pass validation to become a private `VerifiedTarget`, which alone can reach physical removal.
5. **Physical path validation** — deletion validates literal policy and the canonical existing parent immediately before mutation. Resolution is deny-only and cannot turn a refused spelling into permission; any ASCII-case variant of a `.git` component is refused.
5b. **Anchored identity verification** — the sink re-reads the target's
   preview-time `(device, inode, generation)` on macOS through an open
   parent-directory handle; identity drift refuses the deletion.
   Every directory action first walks the opened tree and refuses device
   crossings and Git markers before a path-based Trash call or permanent
   mutation; in both modes a target on another device than its parent (a
   mount point) is refused. Permanent deletes quarantine the verified leaf under a private
   unpredictable name with an atomic no-replace rename (so a refused target is
   never restored over a file recreated at its name), re-verify, repeat those checks, and drive recursive
   deletion through open handles.
6. **Trash-first recovery** — normal filesystem removal uses macOS Trash.
7. **Risk, danger, and non-TTY gates** — human apply displays the AS-IS/data-loss notice, every interactive mutation confirms, aggregate size can require typed input, and unattended mutation requires explicit consent.
8. **TUI authorization** — Ratatui renders the existing findings; a separate typed approval capability must still match that exact plan before the existing `Op::apply` owner runs.
9. **Truthful automation** — JSON is one document; partial/failed operations
   return nonzero with errors.
10. **Truthful measurement** — traversal, metadata, numeric parsing, and overflow
   errors block actionable plans rather than producing partial estimates.
11. **Terminal-safe presentation** — complete human-facing actions and other untrusted text escape control characters before rendering and are never parsed back into deletion authority.
12. **Liveness guards** — running build processes (by working directory) and
   Xcode or its build services block the affected repo, and DerivedData
   folders changed recently or held open while Xcode runs, failing closed when
   the probe itself fails.
13. **Write-ahead journal** — attempt/result records surround every deletion and
   typed command; symlink-safe parent handles, serialized appends, and
   bounded read-only history preserve a coherent local audit trail.
14. **Regression gates** — CI and the release call one shared workflow,
   `gates.yml`, on the commit being merged or shipped. The Ubuntu `portable checks`
   job runs the release and workflow policy tests, ShellCheck, actionlint,
   format, root and fuzz-lock dependency audits, positive-control
   structural lints for the deletion sink, shell invocation, naming, and
   unbounded subprocesses, the site and video-audit controls, the video
   audit, lint, format check and build, and full-history Gitleaks and
   TruffleHog secret scans. The macOS job runs strict Clippy (which forbids
   `unsafe`, `unwrap`/`expect`, and unreasoned
   lint suppression in the crate), tests, a real PTY menu/help/cancel/quit
   flow with isolated HOME/PATH, explicit dimensions, visible-content checks,
   and terminal restoration checks. Beside it run the MSRV tests, an explicit
   arm64 release build and the planted violations, whose two jobs take one
   `--shard K/2` half of the table each; the workflow policy requires the
   shards to cover the table once. MSRV and the planted
   violations are skipped only for a pull request that changes nothing but
   documentation, site, media or lint rules, never for a push to `main` or a
   release. A non-rendering executable is a negative control.
   The release additionally runs all five bounded fuzz targets, and no job with
   publication authority starts before every gate has passed.

## Supply chain

- `Cargo.lock` is committed and release builds use `--locked`.
- `signal-hook` 0.3 (iterator feature, default features off) runs the interrupt
  handler: it receives SIGINT, SIGTERM and SIGHUP on a thread, so the kill-and-exit
  code is ordinary safe Rust. It adds no crate: crossterm's event support
  already pulls it (and `signal-hook-registry`, `libc`) into `Cargo.lock`, so
  `cargo audit` already covers it, and its minimum Rust version is far below the
  1.88 MSRV. Alternatives rejected: `ctrlc` (a new crate with its own
  dependencies, SIGINT/SIGTERM only through a feature) and rustix, which has no
  safe way to install a handler; installing one by hand needs unsafe, which
  the crate forbids. There is no `deny.toml`; `cargo audit` is the gate.
- `rustix` already supplies the directory-anchored file operations; its `process`
  feature adds the safe `kill_process_group`, which `process::BoundedCommand`
  needs to kill a timed-out command's group. It adds no crate to the lockfile;
  std has no group kill and the crate forbids unsafe code.
- Rust 1.100.1, the current stable release, is pinned in `rust-toolchain.toml` and hosted workflows; `rust-version` records the separate MSRV. An exact pin keeps local and hosted builds on one compiler; it moved past 1.98.0 for the vtable-generation miscompilation documented in the [Rust 1.98.1 advisory](https://blog.rust-lang.org/2026/09/03/Rust-1.98.1/). Fuzzing alone uses the floating nightly (cargo-fuzz needs nightly's sanitizers), so a nightly regression can fail a release's fuzz job but never reaches the shipped binary, which the pinned stable compiler builds.
- GitHub Actions are pinned to immutable commit SHAs.
- Dependabot checks the root and fuzz Cargo graphs, the demo video's npm graph,
  and Actions weekly, with a seven-day cooldown before a new release is proposed.
- Common local environment, private-key, and signing-material files are ignored;
  checksum-pinned full-history Gitleaks and TruffleHog scans run in PR/main CI
  and again during release validation. Both installation paths first prove
  Gitleaks detects a non-allowlisted synthetic PAT assembled at runtime.
  Gitleaks runs with `--redact`; TruffleHog, whose printer writes each raw
  match, runs with its stdout discarded, so a candidate credential never
  reaches an Actions log while `--fail` still fails the step, and
  `scripts/tests/secret-scan-controls.py` proves both with the pinned binary.
- `sha2` (RustCrypto) verifies the SHA-256 digests the Codex voice manifest
  records; no existing dependency provides SHA-256, and running `shasum` once
  per file would add dozens of processes per release.
- Ratatui 0.30.2 and Crossterm 0.29 require Rust 1.88. Default Ratatui features stay disabled, including the optional layout cache; the graph resolves patched `lru 0.18.5` instead of the `0.12.5` affected by RUSTSEC-2026-0002 and RUSTSEC-2026-0253.
- Hosted release builds produce SHA-256 checksums, the full Apache-2.0 license, and signed artifact provenance.
- Hosted repository and dependency code runs only in read-only validation,
  fuzz, and release-preparation jobs. A separate publisher downloads packaged inputs,
  never checks out or compiles the repository, and alone holds release-write
  and OIDC permissions. The packaged inputs are bound by digest to the job
  that produced them, so another job holding a runtime token cannot substitute
  them between upload and attestation, and no downloaded input is ever run.
  The release policy checks permissions on the parsed workflow YAML —
  workflow-level `contents: read`, a `permissions` mapping on every release job,
  and write scopes only on the publisher — so a quoted value, a trailing
  comment, or a flow mapping cannot slip a grant past a line match.
- Every attestation check denies self-hosted runners. Users can verify an
  archive with `gh attestation verify` (see README), which is stronger than the
  checksum shipped beside it.
- GitHub releases and their tags/assets are immutable. Production promotes the exact verified beta archive from the same commit instead of rebuilding it.
- Production closeout independently re-verifies that immutable archive,
  checksum manifest, GitHub asset digest, and attestation before changing the
  Homebrew tap. The helper permits one formula-file commit through a normal
  push, pins local validation to that exact tap commit, scrubs GitHub credential
  variables from Homebrew execution, and requires strict audit, upgrade, test,
  and sole-path/version proof. It does not hide on-disk credentials: `brew`
  and the installed `devtrim` run as the maintainer, whose `gh` keychain token
  and SSH keys stay readable, so the attestation check before it is what
  keeps an unverified binary from running there.
- Release preparation runs both Cargo lockfile audits, all five bounded fuzz
  targets, a strict clean npm install plus audit/lint/format/build gates for
  the demo video (the audit fails on an advisory at any severity unless
  `video/audit-waivers.json` waives it in date), Gitleaks, and TruffleHog; results are recorded in
  the matching changelog section only after they execute.
- Shipped HTML uses a deny-by-default CSP; inline scripts and `<style>` elements are admitted only by exact SHA-256 hashes, never `'unsafe-inline'`, and the pages carry no `style` attributes. `scripts/site/csp.py --check` fails a stale hash; `scripts/verify-live.sh` checks the served pages after each deploy.

## MCP server

`devtrim mcp` speaks JSON-RPC over its own stdin and stdout to the program that
started it. It opens no socket and has no caller identity: whoever holds the
pipe is the caller.

- **Response format.** `--structured-only` removes duplicate success text for
  hosts that read `structuredContent`. The payload still contains the same local
  paths, findings and plan digests. Treat it as private. This flag grants no
  apply permission and leaves error text available.
- **Read-only unless started with `--allow-apply`.** Without the flag every
  live `apply` is refused, whatever the call's arguments say (planted case
  `mcp/read-only-default`). The flag is the one consent input the caller
  cannot supply.
- **`approved_by_user` is the caller's word.** The server cannot tell whether
  a person saw the plan; with `--allow-apply`, that is left to the MCP host
  and its per-call approval. The `apply` arguments name an operation and a
  digest, not the targets, so a host prompt built from the arguments does not
  show what will move.
- **So an MCP apply only moves items to the Trash.** A plan is applied only at
  danger 8 or less and only when every actionable finding is a Trash move.
  Permanent deletion and typed commands (a Docker prune, a simulator delete)
  cannot be undone and are refused here; the refusal names the CLI command,
  where the user confirms on a terminal. The rule is an allow-list over the
  action type (eval `eval_mcp_apply_refuses_a_plan_holding_a_permanent_command`,
  planted case `mcp/trash-only`).
- **The digest binds the plan, not the person.** A live apply must carry the
  SHA-256 digest of the fresh plan and is refused when the plan drifted
  (planted case `mcp/digest-drift`). A refusal for a missing or stale digest
  returns no fresh digest, in the CLI as well, so the caller has to preview again.
- **Tool results carry scanned names.** Paths and labels reach the calling
  model as JSON strings. A file or folder named to read like an instruction is
  untrusted text in that model's context; devtrim cannot prevent a model from
  acting on it. The limits above bound what that can do through this server
  to a Trash move of findings devtrim already offers.

## Desktop companion

`desktop/` is a separate workspace. No release artifact ships it and no hosted
job builds or tests it; a maintainer builds it from source. It reads through
`devtrim::engine` in its own process, which creates no deletion authority, and
it changes nothing itself: every apply starts the `devtrim` binary beside it
with `--apply --expect-digest <sha256> --json`.

- **A review is single-use.** The shortcut offers only a measured Trash-only
  category from a complete current preview. If dispatch fails, the command
  did not start. After successful dispatch the app consumes a queued result
  before handling a disconnect. With no result it reports an unknown outcome,
  releases the quit guard and never resends the command automatically.
- **Its dialog is the only consent for that apply.** The CLI child has no
  terminal, so it asks nothing: the app passes `-y`, or `--yolo` for a plan of
  danger 9 or more, where the dialog's typed-size field stands in for the CLI's
  prompt. The digest binds the apply to the plan the dialog was built from, and
  the CLI refuses a plan that drifted before anything runs.
- **Names are escaped before they are drawn.** The toolkit reorders text after
  a bidirectional override and breaks a line at a newline. Every scanned name,
  journal record, config value and line of CLI output therefore passes through
  the escape the CLI applies at its terminal (`engine::display_text`, or
  `engine::display_block` for multi-line results) on its way
  to a text element, a component or an accessibility label. Through 0.21.0
  they were drawn raw. The digest covered the real targets either way, so a
  misdrawn row could not add or change one; it could show a target under
  another name in the dialog the user approves from. The Desktop crate's test
  `no_screen_draws_a_hostile_name_raw` plants such names on every screen and
  dialog. The root crate's `desktop_views_draw_text_only_through_the_escape`
  reads the views' source, so the hosted test gate fails if a text element
  bypasses the escape (planted cases `desktop/escape-shown` and
  `desktop/escape-text`); it matches the text constructors by their spelling, so it cannot see one
  reached under another name or a component handed a raw string, which only
  the Desktop crate's own test catches.
  Starting in 0.22.0, the confirm dialog renders every target detail through
  `engine`'s injective printable-ASCII formatters (`byte_exact_path`,
  `byte_exact_argv`): filesystem targets are double-quoted with `\n`, `\r`, and
  `\t` using short escapes, every other control or non-ASCII character
  (including RTL letters, invisible joiners, and homoglyphs) escaped as
  `\u{...}`, and every non-UTF-8 byte escaped as `\xNN`; typed commands render
  with explicit argument boundaries as `argv: ["program", "arg1", ...]`. Every
  confirm row's target detail is therefore byte-exact and strictly
  left-to-right printable ASCII (property-tested in
  `byte_exact_confirm_renderers_are_injective_and_ascii_safe`), while labels
  pass `byte_exact_label` (printable ASCII, truncated in layout when long).
  Non-UTF-8 and Hebrew/Arabic paths can therefore be reviewed directly in the
  window; only a synthetic finding lacking `exact_target` with
  `path_exact == false` is refused.
- **The CLI it starts is trusted by ownership, not by code identity.**
  `engine::verify_trusted_executable` requires the sibling `devtrim` to be a
  real file owned by the user or root, on volumes that enforce ownership, with
  no folder from `/` down that another account can write by mode or ACL. It
  checks no signature, and the path is resolved again when the process starts:
  a process running as the same user can replace the file in between, as it
  could replace the app itself.
- **One dialog at a time.** A review does not open over an apply in flight,
  and a free plan arriving from the worker opens only when no dialog is open
  (test `nothing_opens_over_an_apply_or_another_dialog`).
- **Quitting does not stop an apply.** The menu bar's Quit is refused while an
  apply runs. Ending the app another way leaves the CLI running in its own
  process group; the journal records what it did.
- **Its dependencies are outside the hosted audit.** `cargo audit` and
  Dependabot read the root and fuzz lockfiles, not `desktop/Cargo.lock`. The
  toolkit is pinned to one Git revision.

## Known limitations

- System tools other than Git (`ps`, `plutil`, `xcrun`, `open`) are found by
  name on the caller's own `PATH`, which devtrim trusts as it trusts the caller.
  Which processes run is asked of the kernel, never of a program found there.
  Feature evals use that lookup for stand-ins. The code names
  `/usr/sbin/diskutil`, `/usr/bin/tmutil`, `/usr/bin/defaults` and
  `lsregister` by absolute path. Git alone gets only `PATH`'s absolute entries, because it runs
  inside the scanned repository; an absolute entry that itself names a folder
  inside a scanned repository is still searched, the same trust in the
  caller's `PATH`. With no absolute entry left Git gets no `PATH` at all,
  never an empty one: Git puts its exec path in front of an empty `PATH`, and
  the empty entry left at the end is the repository again (git v2.45.0
  `exec-cmd.c` `setup_path`), while an unset one becomes the system default.
  `GIT_EXEC_PATH` is removed for the same reason: Git makes a relative one
  absolute against the repository `-C` moved into, in every version. A
  relative or empty `HOME` or `XDG_CONFIG_HOME` is removed, since it would
  name a configuration file inside the repository; `GIT_CONFIG_GLOBAL` and
  `GIT_CONFIG_SYSTEM` are pointed at `/dev/null` instead, because removing an
  empty or relative one would make Git fall back to the caller's default
  global or system configuration rather than disabling it. An absolute value
  is the caller's own and is read. Every variable `git rev-parse
  --local-env-vars` reports is removed as well, along with `GIT_ATTR_SOURCE`,
  and `--no-replace-objects` is passed explicitly, so `GIT_SHALLOW_FILE`,
  `GIT_GRAFT_FILE`, `GIT_REPLACE_REF_BASE` and `GIT_IMPLICIT_WORK_TREE` in the
  caller's environment cannot change what Git reports for a scanned
  repository.

- Feature evals use disposable homes and controlled external-tool output.
  Named mutation controls prove individual assertions, not every feature or
  race. The shared removal-root device check has a same-device control and a
  foreign-parent-device refusal using injected observed metadata; that test
  does not mount a volume or perform a real Trash move.

- On macOS, directory size walks batch `lstat` metadata and APFS private sizes
  (`ATTR_CMNEXT_PRIVATESIZE`) per directory through `getattrlistbulk(2)`
  (since 0.19.0 a walk first asks for APFS's `EF_MAY_SHARE_BLOCKS` flag and the
  data fork's allocation instead, which equal the private size of a file that
  shares no block, and sends a folder holding a possible clone, and the rest of
  that walk, through the private-size request;
  falling back to `walkdir` plus per-file `getattrlist(2)` if the filesystem
  returns `ENOTSUP`/`EINVAL`/`ENOSYS`, and failing closed on real I/O or
  per-entry kernel errors); single-file measurements also use `getattrlist(2)`.
  Cleanup categories pair private sizes with one `statfs` per device and one
  `diskutil apfs listSnapshots -plist` per device per minute for the lower
  bound beside the size; report-only views skip the snapshot check and ignore
  the private-size field. The only `unsafe` code is in two small
  workspace crates of read-only macOS calls, `crates/apfs-size` for these two and
  `crates/processes` for what running processes hold (`#![deny(unsafe_code)]`,
  reasoned `allow`s, every kernel reply checked for its size). The `devtrim`
  crate, which deletes files, keeps `unsafe_code = "forbid"`.

- Sizes are estimated allocated bytes (the blocks each file holds, each
  hard-linked file counted once), not guaranteed immediately reclaimable space,
  and every total, danger level and confirmation reads them. An APFS clone counts
  in full: no attribute reveals the blocks a clone edited after `cp -c` still
  shares, so anything smaller could let a confirmation acknowledge less than the
  plan removes. Beside the size a finding may report a lower bound,
  `frees_at_least_bytes`: the sum of each file's private size
  (`ATTR_CMNEXT_PRIVATESIZE`, blocks no other file references; a file with
  further hard links adds nothing), only on an APFS
  volume that `diskutil` shows holds no snapshot (a snapshot keeps blocks the
  private size leaves out); any `diskutil` failure, timeout or unexpected answer
  reports none. Blocks clones share never join it, since an edited clone outside
  the target can still hold them. It grants and gates nothing. Clones, links
  outside the target, snapshots, Trash, and container VM compaction differ from
  both; the apply summary reports the measured change in free space beside the
  estimate. The allocated size is complete for the traversed tree: an unreadable
  entry or overflow is an error, not a partial result; an overflowing lower
  bound is simply not reported.
- The typed target prevents unvalidated and lossy-display paths from reaching
  removal. Since 0.6.0 every finding records its target's `(device, inode)`
  identity at preview (including file generation on macOS), and the sink
  re-reads that identity through an open parent-directory handle (cap-std's
  dirfd-anchored implementation — the shape Rust std adopted after
  CVE-2022-21658) immediately before mutation. Permanent deletion continues
  through that handle; a target renamed or swapped before final verification is
  refused, not followed. What remains path-based, stated plainly: resolving the
  parent directory itself, and the Trash call (macOS offers no fd-anchored
  Trash API). Identity is re-verified immediately before the call, but removal
  is not atomic against a concurrent rename in that final window. Directory
  targets are fully preflighted for foreign devices and nested Git markers
  before the Trash call, but that preflight cannot make the path-based
  `NSFileManager` move atomic. Since 0.18.0 the Trash move walks from `/` down
  to the target's parent via `openat(..., O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)`
  and refuses unless every opened directory descriptor belongs to the current
  user or root, carries no non-`deny` extended ACL (`acl_get_fd_np`, checked
  before modes on the same descriptor), lies on an ownership-enforcing volume
  (`fstatfs`), and is writable by others only when sticky and above the parent
  (in the parent a `delete` grant on the target outranks the sticky bit),
  re-verifying each step's binding in its already-validated parent via
  `statat(..., SYMLINK_NOFOLLOW)` and confirming that the terminal descriptor
  matches the open parent holding the verified leaf. The window therefore remains only for processes of the same user
  (or root), which could already remove the target themselves. devtrim is a single-user local tool; when identity cannot be proven
  it refuses. Permanent non-directory targets are finally unlinked by their
  private unpredictable quarantine name because macOS has no general
  remove-by-open-file API. Recursive deletion rechecks each entry, device, Git
  marker, and open directory identity, but a concurrent post-preflight change
  can still stop a partially completed tree; there is no rollback after
  deletion begins.
- The `trash` crate depends on macOS permissions and volume support. devtrim
  moves items with `NSFileManager.trashItemAtURL` (`DeleteMethod::NsFileManager`),
  never through Finder's AppleScript, which needed Automation permission for
  the calling process and failed without it (2026-10-02). The crate documents
  one cost: Finder's "Put Back" may not remember where an item came from, so
  restoring means dragging it out of the Trash. Files & Folders, App
  Management, or Full Disk Access authorization is a manual user decision in
  System Settings; devtrim does not bypass it. Trash purge is permanent once
  explicitly applied.
- External commands can change behavior across installed tool versions, and on
  a machine running dozens of agent worktrees (load average 300 to 950) they
  can stall. Every scan and apply subprocess therefore runs
  through `process::BoundedCommand::output_within`, enforced by the
  `no-unbounded-subprocess` ast-grep rule: standard input is null, both output
  streams are drained while it runs, and past its limit the child is killed and
  reaped and the call fails with `TimedOut`, naming the program and the limit.
  Limits: two minutes for Git, `simctl`, `docker`, `npm`, `brew` and `go` queries,
  and fifteen for the typed Docker, simulator and maintenance commands an apply
  runs, which do real work and are only backstopped. A timeout is never an absent program and
  never an empty probe: it fails the repository, category or safety check that
  asked, and the other categories still complete. Each command leads a
  process group of its own and a timeout kills the whole group before reaping
  the leader (while it is unreaped its id cannot be reused), so a helper the
  tool spawned, such as `docker`'s buildx plugin, does not outlive the
  reported failure. A descendant still holding the output after the command
  exited cleanly is abandoned, not killed. Because a group of its own never
  receives the terminal's Ctrl-C, commands that load the cleanup context
  outside a full-screen view install a handler
  (`process::exit_on_interrupt`) for SIGINT, SIGTERM and SIGHUP; a hangup
  reaches devtrim only, so without it closing the terminal left them running.
  The handler replaces a SIGHUP ignored at startup, so a `nohup` run stops when
  its terminal closes: there is no safe way to read the earlier disposition,
  and stopping journals the attempt in flight as interrupted. Live groups are kept
  in one registry in `src/process.rs`. The lock is not held across a spawn: a
  counter of spawns in flight covers the gap until the new group is
  registered, and an interrupt waits for that counter (at most two seconds)
  before it kills. A group is removed in the same critical section that reaps
  its leader, so the handler never signals a group whose leader was reaped (its
  id could then name an unrelated process). On a signal the handler refuses
  later spawns, kills every registered group while holding the lock and exits
  130 (SIGINT), 143 (SIGTERM) or 129 (SIGHUP). It writes no message, because a write to a
  full or unread stderr would stall the exit while the run kept deleting, and
  a second signal kills every already-registered group via non-blocking
  `try_lock` if the registry is unlocked (such as during the two-second spawn
  grace) and exits at once without waiting for the first kill or blocking on the
  lock. It cannot reap the leaders, whose handles belong to other threads;
  the kernel reparents and reaps them at exit. An apply attempt in flight
  stays in the journal without a result, and `history` reports it as
  interrupted. The TUI runs in raw mode, where Ctrl-C is a key, and only its
  own thread may restore its terminal, so it installs
  `process::forward_interrupts` instead: the signal is recorded, the TUI's loop
  restores the terminal and then kills and exits the same way, during an apply
  too, and a second signal kills and exits at once without restoring it. `q`
  or Ctrl-C during a TUI scan ends the run the same way (exit 130); during an
  apply the TUI refuses to quit on a key until the apply returns. A devtrim
  killed by SIGKILL cannot run the handler and leaves them running. Installing
  the handler also replaces a SIGINT that was ignored at startup, as in a
  background job of a non-interactive shell: such a run now stops on SIGINT
  where it used to carry on. std and rustix offer no safe way to read the
  earlier disposition, so the handler is not skipped in that case. `status`
  and `uninstall` (report-only, outside scan and apply) are not bounded.
- Liveness probes are point-in-time snapshots. A process can start after the
  final check; apply therefore still relies on immutable targets, identity
  checks, and conservative refusal rather than treating liveness as a lock.
- `installers` judges age by modification time. A copy that preserves it (a
  Finder copy from another disk) is offered immediately; the preview states the
  age it judged, and the action is Trash. Change time is not used because it
  moves on any metadata change and cannot be set by a test fixture.
- Journal files are bounded local audit data, not tamper-evident logs. A user or
  fully compromised host with write access can alter past records.
- `leftovers` is intentionally report-only because worktree or mission
  staleness cannot be proven from names or branch state.
- Release binaries are checksummed and carry an explicit ad-hoc code
  signature, verified in the release workflow (Apple silicon refuses wholly
  unsigned binaries; linker-only signatures have field reports of rejection).
  They are not Developer-ID-signed or notarized. In practice the primary
  install paths never quarantine — Homebrew formulae and `curl` do not set
  the quarantine attribute; only browser-downloaded archives trigger
  Gatekeeper, where right-click-Open or `xattr -d com.apple.quarantine`
  applies. Enabling notarization is a maintainer credential decision with a
  documented path: export the local "Developer ID Application" certificate,
  create `notarytool` credentials, sign with
  `codesign --options runtime --timestamp` and notarize the archive in a
  workflow job that never executes repository code (the signing secret must
  not be exposed to the build job), accepting that a bare Mach-O cannot be
  stapled, so first launch of a quarantined copy performs an online ticket
  check. Until those credentials exist in CI, the machinery is deliberately
  not implemented: an untestable signing path in the release chain is risk,
  not safety.

## Implementation boundaries

Read the relevant rules before changing process or Git probes, path authority, journaling, APFS walks, terminal escaping, or shipped HTML. The root conventions apply throughout.

- Every scan and apply subprocess runs through `process::BoundedCommand::output_within` with one of two limits in `src/process.rs`: `QUERY_TIMEOUT` (120 s: Git, `simctl`, `docker`, `npm`, `brew`, `go`, and `diskutil`) and `MUTATION_TIMEOUT` (900 s: the typed Docker, simulator and maintenance commands an apply runs). Each output stream holds at most `OUTPUT_LIMIT` (256 MiB, where a large repository's object listing takes tens); past it the pipe is closed, which ends the writer through SIGPIPE, and the call fails naming the program and the stream (CORE-BOUND-1). Past the limit the child is killed and reaped and the call fails with `TimedOut` naming the program and the limit; it is never `NotFound` and never an empty probe, so a timed-out query fails the affected repository or category while the others complete. `no-unbounded-subprocess` rejects `.output()`, `.status()` and `.spawn()` in `src/` outside tests, `src/process.rs`, `src/status.rs` and `src/uninstall.rs`. Each command leads a process group of its own and a timeout kills the whole group (`rustix::process::kill_process_group`, before the leader is reaped, so its id cannot be reused); a group of its own never receives the terminal's Ctrl-C, so commands that load the cleanup context outside full-screen views install `process::exit_on_interrupt` (`signal-hook`, SIGINT, SIGTERM and SIGHUP, since closing the terminal signals devtrim and never the groups): live groups sit in one registry in `src/process.rs`, registered when the spawn finishes (a counter of spawns in flight covers the gap, and an interrupt waits for it for at most two seconds) and unregistered under the same lock that reaps the leader (a reaped leader's group is never signalled); a signal kills them all and exits 130, 143 or 129 without writing any message, which could block on a full stderr, and a second signal performs a non-blocking `try_lock` kill of already-registered groups before exiting at once. A SIGINT ignored at startup (a background job of a non-interactive shell) is replaced, since there is no safe way to read the earlier disposition, and so is a SIGHUP ignored by `nohup`: such a run stops when its terminal closes. The full-screen views — the TUI, `analyze` and `status --watch` — install `process::forward_interrupts` instead, before the terminal changes (raw mode, where Ctrl-C is a key, and a terminal only its own thread may restore): each loop restores the terminal through `tui::restore_and_exit`, then calls `kill_and_exit` with the signal, during an apply too, which `scripts/tests/read-only-views.py` proves for `analyze` on SIGTERM and `status --watch` on SIGINT; a second signal kills and exits at once without restoring it. A descendant holding the output after a clean exit is abandoned, not killed. The 900 s limit covers the typed Docker, simulator and maintenance commands.
- Two crates hold devtrim's only `unsafe`, and `devtrim` itself keeps `unsafe_code = "forbid"`. `crates/processes` makes the read-only calls about running processes (`proc_listpids`, `proc_pidinfo`, `proc_pidfdinfo` and `sysctl` with `KERN_PROCARGS2`), reusing a scratch `ArgBuffer` and exposing borrowed `CommandLineRef<'a>` views (skipping `KERN_PROCARGS2` in `mapped_files()` whenever `DEVTRIM_TEST_TOOLS` is unset; `parse_command_line` requires NUL terminators on the path and every counted argument); a process is told from a later one with its id by when it started. `crates/apfs-size` makes read-only `getattrlist(2)` / `getattrlistbulk(2)` calls for APFS sizes and directory walks plus macOS extended ACL reads via `acl_get_fd_np(3)` / `acl_get_link_np(3)` (with `O_SYMLINK | O_EVTONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC` and sign-extended `(dev, ino)` identity verification around path fallback; `#![deny(unsafe_code)]`, reasoned `allow`s), each reply read by a safe, bounds-checked parser; it runs no subprocess. The `diskutil` snapshot query's one dynamic argument is the `statfs` mount point, absolute and bound to the file's device; it is a read-only query, never mutation authority. Private size feeds only the reported lower bound (`Finding.frees_at_least_bytes`): no total, danger level or confirmation reads it. A bulk walk where the private size is true reads it as `BulkMode::Unshared` first, half the kernel's cost of asking for `ATTR_CMNEXT_PRIVATESIZE`: a regular, uncompressed file whose `ATTR_CMNEXT_EXT_FLAGS` came back with `EF_MAY_SHARE_BLOCKS` clear shares no block, so its private size is its data fork's allocation (`ATTR_FILE_DATAALLOCSIZE`, never `ATTR_FILE_ALLOCSIZE`, which also counts a resource fork the private size leaves out); any other such file is `private_unknown`, and its folder is read again in `BulkMode::Full` for those identities only, as is the rest of that walk. The bound is the one `Full` gives, which `unshared_bulk_walk_bound_equals_the_per_file_private_size` and the kernel test `unshared_agrees_with_the_private_size_on_real_files` check (planted `apfs/unshared-data-fork`, `estimate/unshared-deferral`).
- Every directory deletion preflights device boundaries and nested Git repository/worktree markers before either Trash or permanent mutation. Git metadata names are denied ASCII-case-insensitively by scanners, ownership and category checks, target validation, and open-handle preflight. The one tolerated marker is the empty `.git` uv writes into its source-distribution bucket (uv 0.9.24 `crates/uv-cache/src/lib.rs:439-449`), which Git rejects as an invalid gitfile, granted through `safety::MarkerGrant`: an empty regular file spelled exactly `.git`, in a directory named `sdists-v<digits>` that is a direct child of the deletion root, only when that root carries a valid `CACHEDIR.TAG` read no-follow and non-blocking, and only in a target granted the exception by holding uv's lock on that root, or by `trash-empty` for a direct Trash child — a tag that cannot be read withholds the exception and never refuses an ordinary target. The Trash preflight and the permanent path apply the same rule through one `MarkerRules`, which reads the tag once for the preflight and the removal walk; anything else — a worktree pointer, a case variant, a directory, a symlink, a FIFO or other special file, an untagged root, another depth or bucket — still refuses, each proven by a planted case against the shared preflight. The walk's repetition of these checks through open handles guards against a change after preflight that no deterministic test reaches; do not describe it as proven.
- Every deletion and typed command writes a write-ahead journal record (attempt before, result after) via `src/journal.rs`, synced per record (the one exception is the private Docker configuration folder an attempt creates for itself, removed by identity when it drops without a record or `protect` check, since devtrim made it and nothing else is in it); an unwritable journal blocks apply. Opened journal and lock leaves must be regular, owned by the current user and singly linked before chmod, append or locking; unexpected leaves are refused and preserved. Rotation is shift-and-rename when an apply starts (`journal::check_writable`, in the CLI and the TUI), never for a read-only command, never truncation, never mid-apply. `history` is read-only, reads rotated files, and emits its own single JSON document. An append first terminates a tail left without a newline by a short write, so no record fuses with a fragment. A result's failure message is cut to an 8 KiB excerpt (`journal::error_excerpt`), so a command's long stderr never makes the record too large to write and leave the attempt reading as interrupted.
- Findings capture preview-time device/inode identity; the sink refuses actionable filesystem findings whose identity is missing or drifted and verifies it through a cap-std parent-directory handle. Permanent deletion continues through that handle. Trash remains path-based after the identity check (no fd-anchored macOS Trash API) — keep that disclosure accurate.
- Config `protect` entries are deny-only, enforced inside `validate_path_for_deletion`, and fail closed on malformed input. No flag may bypass them. `ops::filter_protected_findings` drops at preview every actionable target `safety::is_protected` (built-in, `/Volumes` included, and every folder at or above the home folder) or a `protect` entry would refuse at the sink, and a scan root inside a built-in protected system folder is named in a warning.
- Whether a folder is in use is judged in `src/liveness.rs` alone, by `inside(held, folder)`: `held` comes from the kernel through `crates/processes`, and an `Err` blocks the affected findings and surfaces as an error, never a silent pass. Never compare a held name with a path spelled any other way than `inside` spells it (`fcntl(F_GETPATH)`). `gather` reads the process list again until a reading finds no process gone (planted `liveness/moving-build`); `settled` waits for a process that does not answer and refuses at the end (planted `liveness/never-answers`). While an Xcode process runs, DerivedData is judged folder by folder (`xcode::derived_data_in_use`): a folder whose newest regular file changed within `active_days` stays, as does one holding a file an Xcode process holds. A folder holding no regular file yet is judged by its own modification time, and an unreadable modification time refuses. A package folder is judged whole before it is split. Apply asks what Xcode holds again for each target. A failed question is one DerivedData error entry (`project::unjudged_finding`) while DeviceSupport is still judged, and a folder whose use cannot be judged blocks only itself.
- `DEVTRIM_TEST_TOOLS` limits a debug build to the processes a test started. It decides nothing in a release build, which does not read it.
- The Git activity probe and the tracked-file check treat a scanned repository as hostile, sharing one builder: fixed `-c` overrides for `core.hooksPath`, fsmonitor and `alias.refs`, `--no-replace-objects`, every name `git rev-parse --local-env-vars` reports plus `GIT_ATTR_SOURCE` cleared, `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_SYSTEM` set to `/dev/null` when they are empty or relative so Git cannot fall back to the caller's default configuration, `--no-lazy-fetch` and `--no-pager`, and only the absolute entries of `PATH` (planted `git/local-env-vars`, `git/config-no-fallback`), since Git 2.44 and 2.45 run `refs` as the program `git-refs` found there after `-C` has moved into the repository (planted `git/absolute-path`). `core.hooksPath` does not reach a configured `hook.<name>.command`; no query devtrim runs fires a hook event, and one that does needs its own override; the activity probe adds the signature-display override and `--no-show-signature`. So preview never runs a program `.git/config` names. The builder also removes ambient `GIT_*_PATHSPECS` settings, so no query's matching depends on the caller's environment. A `git` that cannot honor a flag fails the query, which refuses and names Git's own reason. Activity is the newer of HEAD's commit date, read on its own, and HEAD's newest reflog entry; with reflogs disabled it is the commit date. Both dates render in UTC (`TZ=UTC0` with `--date=format-local:`), the clock `iso_days_ago` counts in; `%cs` and `--date=format:` use each entry's recorded offset, which put an evening west of Greenwich on the previous day.
- Permanent-deletion quarantine and its restore rename with `RENAME_EXCL` (`renameat_with` + `NOREPLACE`), never a check-then-rename that could overwrite a file recreated at the name.
- Typed commands run through `ops::run_command_authority`, which journals them and reports a failure with the command, its exit status and stderr.
- Complete human-facing actions, findings, errors, and notes are terminal-escaped at their final rendering sink, including clap parse errors that quote argv; JSON data remains unmodified. `report::terminal_safe` is `char::escape_debug` except for quotes, which drive nothing and stay unambiguous while every backslash is escaped, and a Latin combining accent (U+0300–U+036F, except the invisible combining grapheme joiner U+034F) right after a base character, at most two in a row, so a name stored decomposed (NFD) reads as written; a leading mark, variation selectors, joiners, controls and bidirectional characters stay escaped.
- Keep CSP metadata intact in shipped HTML. Inline scripts and `<style>` elements are admitted by hash only, never `'unsafe-inline'`, and no page carries a `style` attribute (a terminal frame's width is `data-cols`, whose rule `scripts/site/frames.py` writes into `styles.css`); after editing inline code run `python3 -B scripts/site/csp.py --write index.html MANUAL.html`, and `--check` gates it in `verify.sh` and CI, reading each page with a tokenizer of its own (never the standard library's HTML parser, which reads raw text, title text and comments differently from one Python version to the next) and accepting only a narrow subset of the markup these pages are written in, chosen so that it and a browser read it alike, folding case and splitting tokens in ASCII only as a browser does — the doctype, comments with no `--` inside, plain end tags, start tags with double-quoted attribute values free of `&`, the elements they use (`ELEMENTS` in `csp.py`; a new element is added there deliberately), each closed in order, no `srcdoc` or `on*` attribute, no `<!--` or `</` inside any script or style (escaped script states), each ending with exactly `</script>` or `</style>`, title text with no `<` or `&`, no NUL, one `<meta charset="utf-8">` in the first 1024 bytes and no `http-equiv` Content-Type, since the hashes are of the UTF-8 text before the policy meta, directive names written in lower case and no `script-src-elem`, `script-src-attr`, `style-src-elem` or `style-src-attr`, which a browser applies over the hashes kept in `script-src` and `style-src`, and the policy meta preceded only by the doctype, `<html>`, `<head>`, other metas and HTML whitespace (`PREFIX`), so the browser cannot have closed the head before it; `scripts/tests/csp-controls.py` proves it fails on a stale hash, a style element or attribute in any spelling a browser accepts, an inline script with only `data-src`, a self-closing script or style, a repeated attribute, a script or style once an SVG or MathML element has opened, an element left unclosed, an unlisted element (`iframe`, `template`), `srcdoc`, an event handler, a mis-nested end tag, anything else before the policy meta (a body element, text, an entity, `<body>` before `<head>`), the policy meta outside `<head>`, a comment holding `-- >`, a character reference in an attribute value, title text holding markup, an end tag or `rel` token matched only by non-ASCII case folding or whitespace, an encoding other than one `<meta charset="utf-8">` in the first 1024 bytes before the policy meta or an `http-equiv` Content-Type, a `-elem` directive overriding the hashes, an upper-case directive name, a second policy meta, and `'unsafe-inline'`; it refuses markup outside that subset rather than model every HTML parsing rule, it is a lint for these two pages rather than a proof of browser equivalence, and a real browser load stays the ground truth. `scripts/site/csp.py --write` embeds `styles.css` in `index.html` before computing the style hash. Demo media lives in `media/`.
- `BUILD_TOOLS` (`src/liveness.rs`) holds whole names, so a build tool must be listed by the name its process runs under. `swift build` runs as `swift-package` (observed with Swift 6.4.2, whose `swift-build`, `swift-run` and `swift-test` link to it) and compiles through `swift-frontend`, so those and `swift-build` are listed beside `swift` and `swiftc` (planted `liveness/swift-package`). A process counts by its program's name, by the last part of the path it was started with, since a virtual environment's `python` is a link to `python3.13`, and by the name it was called, since a running `node` can rename itself (planted `liveness/renamed-process`). A Claude Code version is a whole dotted triple of digits with an optional non-empty SemVer pre-release suffix; `codex-code-mode`, `2.1`, `1.2.3-` or `1.2.3.4` is no build process. `started_jar_args` reads `java -jar` only among JVM options before the main class, `--`, or `-m`/`--module` (D-48; known value-taking JVM flags including `--enable-native-access` consume their value, `--disable-@files` is recognized as boolean, unlisted `--long-option` flags without `=` conservatively skip one non-flag token so newly added JDK options do not hide a renamed Wrapper jar, and when an unexpanded `@argfile` appears alone or as an option value before `--disable-@files`, visible `-jar` flags after it are still scanned conservatively). Protection follows the process's own working directory (`project::repo_has_active_build`), so it covers the repository containing that directory, and a submodule — a nested repository its superproject's index records as a gitlink (mode `160000`, `project::records_submodule`) — when the build works anywhere in that superproject outside the repositories nested there (its working directory lies in the superproject with no Git marker between them), since a superproject's build reads its submodules' installs; a nested repository the superproject does not record (a worktree in an ignored `.scratch`) is its own project, not every repository the agent edits by absolute path.
- The kernel describes only the current user's processes, so a build another user runs in this user's repository is not seen. Never turn an unreadable process into an inactive repository.
