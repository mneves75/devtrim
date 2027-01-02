//! Read-only report of each repository's linked worktrees and their sizes; never deletion authority.
//!
//! Whether a worktree is finished with is not decidable from the disk: it can
//! hold uncommitted or ignored work and leave no date behind. So this report
//! measures and names, and never says safe, stale or removable.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::ops::project;
use crate::report::{Action, Finding};
use crate::safety::{Ctx, measure_lenient};

/// What the report cannot see, stated once with every run.
pub(crate) const NOT_ASSESSED: &str = "not assessed: ignored files, submodule changes, open files \
     by other users, or whether work is still wanted. `git worktree remove <path>` runs the \
     repository's configured programs: use it only in a repository you trust, after your own \
     review";

pub(crate) struct WorktreesReport {
    pub(crate) findings: Vec<Finding>,
    pub(crate) errors: Vec<String>,
    pub(crate) notes: Vec<String>,
}

pub(crate) fn report(ctx: &Ctx) -> WorktreesReport {
    let roots = project::normalized_roots(&ctx.roots);
    let mut report = WorktreesReport {
        findings: Vec::new(),
        errors: Vec::new(),
        notes: Vec::new(),
    };
    let process_cwds = match crate::liveness::build_folders() {
        Ok(cwds) => Some(cwds),
        Err(error) => {
            report
                .errors
                .push(format!("cannot verify active processes: {error:#}"));
            None
        }
    };
    let mut scan_roots = Vec::with_capacity(roots.len());
    for root in &roots {
        match std::fs::canonicalize(root) {
            Ok(resolved) => scan_roots.push(resolved),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => report.errors.push(format!(
                "cannot resolve scan root {}: {error}",
                root.display()
            )),
        }
    }
    let mut unread = Vec::new();
    let mut orphans = Vec::new();
    let mut main_candidates = Vec::new();
    let mut linked_candidates = Vec::new();
    // Every directory already listed, by identity: a linked worktree found
    // by the walk after its repository was listed costs no second query.
    let mut listed = HashSet::new();
    let mut order = 0usize;
    for root in roots {
        let repositories = match project::is_directory_if_present(root).and_then(|present| {
            present
                .then(|| project::repositories_under(root, &mut unread))
                .transpose()
        }) {
            Ok(repositories) => repositories.unwrap_or_default(),
            Err(error) => {
                report.errors.push(format!("{error:#}"));
                continue;
            }
        };
        for repository in repositories {
            if has_no_linked_worktrees_fast(&repository) {
                listed.extend(identity(&repository));
                continue;
            }
            let is_main_dir = std::fs::symlink_metadata(repository.join(".git"))
                .is_ok_and(|metadata| metadata.file_type().is_dir());
            if is_main_dir {
                main_candidates.push((order, repository));
            } else {
                linked_candidates.push((order, repository));
            }
            order += 1;
        }
    }
    struct RepoEvaluation {
        id: Option<(u64, u64)>,
        outcome: Result<Option<Vec<Finding>>>,
        listed: Vec<(u64, u64)>,
        errors: Vec<String>,
    }
    let process_budget =
        crate::safety::WorkerBudget::new(crate::safety::worker_limit().saturating_sub(1));
    let evaluate_repo = |repository: &Path| {
        let id = identity(repository);
        match project::orphaned_worktree(repository) {
            Ok(true) => RepoEvaluation {
                id,
                outcome: Ok(None),
                listed: Vec::new(),
                errors: Vec::new(),
            },
            Ok(false) => {
                let mut local_listed = HashSet::new();
                let mut local_errors = Vec::new();
                let rows = list_repository(
                    repository,
                    &scan_roots,
                    process_cwds.as_deref(),
                    &ctx.home,
                    &process_budget,
                    &mut local_listed,
                    &mut local_errors,
                );
                RepoEvaluation {
                    id,
                    outcome: rows.map(Some),
                    listed: local_listed.into_iter().collect(),
                    errors: local_errors,
                }
            }
            Err(error) => RepoEvaluation {
                id,
                outcome: Err(error),
                listed: Vec::new(),
                errors: Vec::new(),
            },
        }
    };
    let mut ordered_findings: Vec<(usize, Vec<Finding>)> = Vec::new();
    let mut ordered_orphans: Vec<(usize, PathBuf)> = Vec::new();
    let mut ordered_errors: Vec<(usize, Vec<String>)> = Vec::new();
    let mut first_order: std::collections::HashMap<(u64, u64), usize> =
        std::collections::HashMap::new();
    for &(index, ref repository) in main_candidates.iter().chain(linked_candidates.iter()) {
        if let Some(id) = identity(repository) {
            first_order
                .entry(id)
                .and_modify(|seen| *seen = (*seen).min(index))
                .or_insert(index);
        }
    }
    let mut run_phase = |phase: Vec<(usize, PathBuf)>, listed: &mut HashSet<(u64, u64)>| {
        let phase: Vec<(usize, PathBuf)> = phase
            .into_iter()
            .filter(|(_, repository)| {
                !identity(repository).is_some_and(|found| listed.contains(&found))
            })
            .collect();
        if phase.is_empty() {
            return;
        }
        match project::map_indexed_with_budget(&phase, &process_budget, |(_, repository)| {
            evaluate_repo(repository)
        }) {
            Ok(results) => {
                for ((index, repository), evaluation) in phase.into_iter().zip(results) {
                    if evaluation.id.is_some_and(|found| listed.contains(&found)) {
                        continue;
                    }
                    let slot = evaluation
                        .listed
                        .iter()
                        .filter_map(|id| first_order.get(id).copied())
                        .min()
                        .unwrap_or(index);
                    listed.extend(evaluation.listed);
                    match evaluation.outcome {
                        Ok(None) => ordered_orphans.push((index, repository)),
                        Ok(Some(rows)) => {
                            if !evaluation.errors.is_empty() {
                                ordered_errors.push((slot, evaluation.errors));
                            }
                            ordered_findings.push((slot, rows));
                        }
                        Err(error) => ordered_errors.push((index, vec![format!("{error:#}")])),
                    }
                }
            }
            Err(error) => report.errors.push(format!("{error:#}")),
        }
    };
    run_phase(main_candidates, &mut listed);
    let linked_candidates: Vec<(usize, PathBuf)> = linked_candidates
        .into_iter()
        .filter(|(_, repository)| {
            !identity(repository).is_some_and(|found| listed.contains(&found))
        })
        .collect();
    if linked_candidates.len() > 1 {
        let mut groups: Vec<std::collections::VecDeque<(usize, PathBuf)>> = Vec::new();
        let mut group_index: std::collections::HashMap<(u64, u64), usize> =
            std::collections::HashMap::new();
        match project::map_indexed_parallel(&linked_candidates, |(_, repository)| {
            project::git_common_dir(repository)
                .ok()
                .and_then(|common| identity(&common))
        }) {
            Ok(common_ids) => {
                for (entry, common_id) in linked_candidates.into_iter().zip(common_ids) {
                    match common_id {
                        Some(id) => {
                            if let Some(&slot) = group_index.get(&id) {
                                groups[slot].push_back(entry);
                            } else {
                                group_index.insert(id, groups.len());
                                groups.push(std::collections::VecDeque::from([entry]));
                            }
                        }
                        None => groups.push(std::collections::VecDeque::from([entry])),
                    }
                }
            }
            Err(_) => {
                groups.push(std::collections::VecDeque::from(linked_candidates));
            }
        }
        while !groups.is_empty() {
            let mut wave = Vec::with_capacity(groups.len());
            for group in &mut groups {
                if let Some(entry) = group.pop_front() {
                    wave.push(entry);
                }
            }
            run_phase(wave, &mut listed);
            for group in &mut groups {
                group.retain(|(_, repository)| {
                    !identity(repository).is_some_and(|found| listed.contains(&found))
                });
            }
            groups.retain(|group| !group.is_empty());
        }
    } else {
        run_phase(linked_candidates, &mut listed);
    }
    ordered_findings.sort_by_key(|(index, _)| *index);
    ordered_orphans.sort_by_key(|(index, _)| *index);
    ordered_errors.sort_by_key(|(index, _)| *index);
    for (_, rows) in ordered_findings {
        report.findings.extend(rows);
    }
    for (_, repository) in ordered_orphans {
        orphans.push(repository);
    }
    for (_, errors) in ordered_errors {
        report.errors.extend(errors);
    }
    if !orphans.is_empty() {
        report.notes.push(format!(
            "skipping {} worktree(s) whose repository is gone: {}",
            orphans.len(),
            project::listed_repositories(&orphans)
        ));
    }
    if !unread.is_empty() {
        let finding = project::unread_folders_finding("repositories", &unread);
        report
            .errors
            .extend(finding.scan_error().map(str::to_owned));
    }
    report
}

/// Validates `repository/.git/HEAD` without following symlinks or blocking on
/// FIFOs: must be a regular file <= 1024 bytes whose trimmed first line is
/// either `ref: refs/...` or a 40- or 64-character ASCII hex object ID.
fn has_valid_regular_head(dot_git: &Path) -> bool {
    use rustix::fs::{Mode, OFlags};
    use std::io::Read as _;

    const MAX_HEAD_BYTES: u64 = 1024;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let Ok(fd) = rustix::fs::open(dot_git.join("HEAD"), flags, Mode::empty()) else {
        return false;
    };
    let file = std::fs::File::from(fd);
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if !meta.file_type().is_file() {
        return false;
    }
    let mut bytes = Vec::new();
    if file
        .take(MAX_HEAD_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_HEAD_BYTES
    {
        return false;
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return false;
    };
    let line = text.trim_end_matches(['\r', '\n']);
    if let Some(reference) = line.strip_prefix("ref:") {
        let target = reference.trim_start_matches([' ', '\t']);
        target.starts_with("refs/")
            && !target.ends_with('/')
            && !target.ends_with(".lock")
            && !target.contains("..")
            && !target.contains("@{")
            && target.bytes().all(|byte| {
                byte > 0x20
                    && byte < 0x7f
                    && !matches!(byte, b'~' | b'^' | b':' | b'?' | b'*' | b'[' | b'\\')
            })
            && target
                .split('/')
                .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with('.'))
    } else {
        matches!(line.len(), 40 | 64) && line.bytes().all(|byte| byte.is_ascii_hexdigit())
    }
}

/// True only when `repository/.git` is a real directory with real `objects` and
/// `refs` directories, a valid regular non-symlink `HEAD`, and neither
/// `commondir` nor `worktrees` exists inside it, so Git can only report the
/// main worktree (`records.len() == 1`) and has no linked worktrees. Any linked
/// worktree (`.git` file), symlink, malformed/directory `HEAD`, `commondir`,
/// existing `worktrees` directory, or I/O error returns `false` and falls
/// through to `git worktree list --porcelain -z`.
fn has_no_linked_worktrees_fast(repository: &Path) -> bool {
    let dot_git = repository.join(".git");
    let Ok(meta) = std::fs::symlink_metadata(&dot_git) else {
        return false;
    };
    if !meta.file_type().is_dir() {
        return false;
    }
    let objects_ok = std::fs::symlink_metadata(dot_git.join("objects"))
        .is_ok_and(|metadata| metadata.file_type().is_dir());
    let refs_ok = std::fs::symlink_metadata(dot_git.join("refs"))
        .is_ok_and(|metadata| metadata.file_type().is_dir());
    if !objects_ok || !refs_ok || !has_valid_regular_head(&dot_git) {
        return false;
    }
    let commondir_absent = matches!(
        std::fs::symlink_metadata(dot_git.join("commondir")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound
    );
    let worktrees_absent = matches!(
        std::fs::symlink_metadata(dot_git.join("worktrees")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound
    );
    commondir_absent && worktrees_absent
}

fn measure_linked_worktree(
    record: &Record,
    paths: &HashSet<PathBuf>,
    process_cwds: Option<&[crate::liveness::Held]>,
    home: &Path,
    budget: &crate::safety::WorkerBudget,
    note: &mut String,
    errors: &mut Vec<String>,
) -> u64 {
    let active = process_cwds.and_then(|cwds| {
        project::repo_has_active_build(&record.path, cwds, home)
            .map_err(|error| errors.push(format!("{error:#}")))
            .ok()
    });
    let nested: HashSet<PathBuf> = paths
        .iter()
        .filter(|path| *path != &record.path)
        .cloned()
        .collect();
    let probe_activity = || match project::repo_last_activity_with_budget(&record.path, budget) {
        Ok(date) => Ok(format!("last active {date} UTC")),
        Err(error) => {
            if project::unborn_branch(&record.path) {
                Ok("no commits yet".to_owned())
            } else {
                Err(error)
            }
        }
    };
    // Acquire spare worker permits from the shared worktree budget so nested
    // repo x worktree x probe fan-out never oversubscribes logical cores.
    let wanted_helpers = if record.detached { 3 } else { 2 };
    let permits = budget.acquire(wanted_helpers);
    let (own_commits_result, dirty_result, activity_result, measured) = if permits.count()
        >= wanted_helpers
    {
        let result = std::thread::scope(|scope| {
            let commits_handle = record
                .detached
                .then(|| scope.spawn(|| project::commits_on_no_branch(&record.path)));
            let dirty_handle = scope
                .spawn(|| project::worktree_dirty_count_with_budget(&record.path, Some(budget)));
            let activity_handle = scope.spawn(probe_activity);
            let measured = measure_lenient(&record.path, &nested);
            let commits = commits_handle.map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("worktree commits thread panicked")))
            });
            let dirty = dirty_handle
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("worktree status thread panicked")));
            let activity = activity_handle
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("worktree activity thread panicked")));
            (commits, dirty, activity, measured)
        });
        drop(permits);
        result
    } else {
        drop(permits);
        let commits = record
            .detached
            .then(|| project::commits_on_no_branch(&record.path));
        let dirty = project::worktree_dirty_count_with_budget(&record.path, Some(budget));
        let activity = probe_activity();
        let measured = measure_lenient(&record.path, &nested);
        (commits, dirty, activity, measured)
    };
    let own_commits = if record.detached {
        own_commits_result.and_then(|result| {
            result
                .map_err(|error| errors.push(format!("{error:#}")))
                .ok()
        })
    } else {
        Some(0)
    };
    match own_commits {
        None | Some(0) => {}
        Some(1) => note.push_str("; 1 commit on no branch or tag"),
        Some(count) => note.push_str(&format!("; {count} commits on no branch or tag")),
    }
    let dirty = dirty_result
        .map_err(|error| errors.push(format!("{error:#}")))
        .ok();
    let activity = activity_result
        .map_err(|error| errors.push(format!("{error:#}")))
        .ok();
    if let Some(state) = format_worktree_state(active, dirty, own_commits.is_some()) {
        note.push_str(&format!("; {state}"));
    }
    if let Some(activity) = activity {
        note.push_str(&format!("; {activity}"));
    }
    if let Some(lower_bound) = measured.lower_bound_note() {
        note.push_str(&format!("; {lower_bound}"));
    }
    errors.extend(measured.partial_read_error(&record.path));
    measured.bytes
}

/// The rows for one repository: its main worktree and each linked one, or
/// nothing when it has no linked worktree. A worktree read only in part keeps
/// its row and adds one entry to `errors`.
fn list_repository(
    repository: &Path,
    scan_roots: &[PathBuf],
    process_cwds: Option<&[crate::liveness::Held]>,
    home: &Path,
    budget: &crate::safety::WorkerBudget,
    listed: &mut HashSet<(u64, u64)>,
    errors: &mut Vec<String>,
) -> Result<Vec<Finding>> {
    let records = parse_porcelain(&project::worktree_listing(repository)?)
        .with_context(|| format!("cannot read the worktree list of {}", repository.display()))?;
    listed.extend(identity(repository));
    listed.extend(records.first().and_then(|main| identity(&main.path)));
    if records.len() < 2 {
        return Ok(Vec::new());
    }
    let common = project::git_common_dir(repository)?;
    let common = identity(&common)
        .with_context(|| format!("cannot inspect the Git directory {}", common.display()))?;
    let paths: HashSet<PathBuf> = records.iter().map(|record| record.path.clone()).collect();
    let mut rows = Vec::with_capacity(records.len());
    if let Some(main) = records.first() {
        let (label, note) = if main.bare {
            ("bare repository", "the repository itself; not measured")
        } else {
            ("main worktree", "the repository itself; not measured")
        };
        rows.push(Finding::new(
            label,
            Some(main.path.clone()),
            0,
            note,
            1,
            Action::Info,
        ));
    }
    let linked_records = &records[1..];
    let measured = project::map_indexed_with_budget(linked_records, budget, |record| {
        let mut note = record.describe();
        let mut local_errors = Vec::new();
        // Validate ownership and scan-root scope immediately before measuring
        // each worktree so earlier validations cannot go stale while queued.
        let (verified_id, size) = match leads_back(&record.path, scan_roots, common) {
            Ok(()) => {
                let verified_id = identity(&record.path);
                let size = measure_linked_worktree(
                    record,
                    &paths,
                    process_cwds,
                    home,
                    budget,
                    &mut note,
                    &mut local_errors,
                );
                (verified_id, size)
            }
            Err(reason) => {
                note.push_str(&format!("; not measured: {reason}"));
                (None, 0)
            }
        };
        (
            Finding::new(
                "linked worktree",
                Some(record.path.clone()),
                size,
                &note,
                1,
                Action::Info,
            ),
            verified_id,
            local_errors,
        )
    })?;
    for (finding, verified_id, local_errors) in measured {
        if let Some(id) = verified_id {
            listed.insert(id);
        }
        errors.extend(local_errors);
        rows.push(finding);
    }
    Ok(rows)
}

/// Factual worktree state from active-process and `git status` probes.
/// Never emits `clean` unless both probes succeeded, so a failed process check
/// cannot read as an idle worktree, nor when a detached HEAD's own commits could
/// not be counted.
fn format_worktree_state(
    active: Option<bool>,
    dirty: Option<usize>,
    commits_counted: bool,
) -> Option<String> {
    if active == Some(true) {
        return Some("in-use".to_owned());
    }
    match (active, dirty) {
        (_, Some(count)) if count > 0 => Some(if count == 1 {
            "dirty (1 change)".to_owned()
        } else {
            format!("dirty ({count} changes)")
        }),
        (Some(false), Some(0)) if commits_counted => Some("clean".to_owned()),
        _ => None,
    }
}

/// Whether a listed worktree may be measured: a real directory inside a scan
/// root whose `.git` file names a gitdir in this repository's `worktrees`.
/// Anything else is the repository's claim, not something to walk.
fn leads_back(path: &Path, scan_roots: &[PathBuf], common: (u64, u64)) -> Result<(), &'static str> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| "it cannot be inspected")?;
    if !metadata.is_dir() {
        return Err("it is not a directory");
    }
    let canonical = std::fs::canonicalize(path).map_err(|_| "it cannot be resolved")?;
    if !scan_roots.iter().any(|root| canonical.starts_with(root)) {
        return Err("it is outside the scan roots");
    }
    use rustix::fs::{Mode, OFlags, open};

    let marker = path.join(".git");
    let not_ours = "its .git does not lead back to this repository";
    let bytes = project::read_bounded_pointer(&marker)
        .map_err(|_| not_ours)?
        .ok_or(not_ours)?;
    let gitdir = project::gitfile_target(&bytes).ok_or(not_ours)?;
    let gitdir = path.join(gitdir);
    if ends_with_non_normal_component(&gitdir) {
        return Err(not_ours);
    }
    let registry = gitdir.parent().ok_or(not_ours)?;
    if registry.file_name() != Some(OsStr::new("worktrees")) {
        return Err(not_ours);
    }
    if !std::fs::symlink_metadata(registry).is_ok_and(|entry| entry.is_dir()) {
        return Err(not_ours);
    }
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let gitdir_file =
        std::fs::File::from(open(&gitdir, dir_flags, Mode::empty()).map_err(|_| not_ours)?);
    let parent_identity = registry
        .parent()
        .and_then(symlink_dir_identity)
        .ok_or(not_ours)?;
    let commondir_path = gitdir.join("commondir");
    let common_bytes = project::read_bounded_pointer_at(&gitdir_file, "commondir", &commondir_path)
        .map_err(|_| not_ours)?
        .ok_or(not_ours)?;
    let mut common_target = common_bytes.as_slice();
    while let [rest @ .., b'\n' | b'\r'] = common_target {
        common_target = rest;
    }
    if common_target.is_empty() {
        return Err(not_ours);
    }
    // A relative `commondir` such as `../..` legitimately ends in `..`, so only
    // a trailing slash or `/.` is non-normal here; the identity check below
    // then requires the resolved folder to be the registry's parent.
    let resolved_common = gitdir.join(OsStr::from_bytes(common_target));
    if resolved_common.as_os_str().as_bytes().ends_with(b"/.")
        || resolved_common.as_os_str().as_bytes().ends_with(b"/")
    {
        return Err(not_ours);
    }
    if symlink_dir_identity(&resolved_common) != Some(parent_identity) {
        return Err(not_ours);
    }
    match registry.parent().and_then(symlink_dir_identity) {
        Some(found) if found == common => Ok(()),
        _ => Err(not_ours),
    }
}

/// A `gitdir:` or `commondir` pointer must name a directory, so its last
/// component is a normal name: `open(..., O_NOFOLLOW)` follows a trailing
/// slash through the leaf symlink, and `.` or `..` opens the pointer's own
/// folder, which the registry check would still read as `worktrees`.
pub(crate) fn ends_with_non_normal_component(path: &Path) -> bool {
    let bytes = path.as_os_str().as_bytes();
    bytes == b"."
        || bytes == b".."
        || bytes.ends_with(b"/")
        || bytes.ends_with(b"/.")
        || bytes.ends_with(b"/..")
}

fn symlink_dir_identity(path: &Path) -> Option<(u64, u64)> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    metadata
        .is_dir()
        .then_some((metadata.dev(), metadata.ino()))
}

fn identity(path: &Path) -> Option<(u64, u64)> {
    std::fs::metadata(path)
        .ok()
        .map(|metadata| (metadata.dev(), metadata.ino()))
}

/// One record of `git worktree list --porcelain -z`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Record {
    path: PathBuf,
    branch: Option<String>,
    detached: bool,
    bare: bool,
    locked: Option<String>,
    prunable: Option<String>,
}

impl Record {
    /// The fixed-wording note for a linked worktree: what Git reported.
    fn describe(&self) -> String {
        let mut note = match &self.branch {
            Some(branch) => format!("branch {branch}"),
            None if self.detached => "detached HEAD".to_owned(),
            None => "no branch reported".to_owned(),
        };
        for (word, reason) in [("locked", &self.locked), ("prunable", &self.prunable)] {
            match reason.as_deref() {
                Some("") => note.push_str(&format!("; {word}")),
                Some(reason) => note.push_str(&format!("; {word}: {reason}")),
                None => {}
            }
        }
        note
    }
}

/// Parse NUL-delimited porcelain: each attribute ends in NUL and an empty
/// field ends a record. Unknown attributes are ignored; an attribute before
/// any `worktree` line, a record left unterminated, or no record at all is an
/// error.
fn parse_porcelain(output: &[u8]) -> Result<Vec<Record>> {
    // Every field ends in NUL, so the piece after the last one is not a field;
    // without this, a list cut right after a field would read as complete.
    let Some(fields) = output.strip_suffix(b"\0") else {
        bail!("the worktree list did not end with a NUL");
    };
    let mut records = Vec::new();
    let mut current: Option<Record> = None;
    for field in fields.split(|byte| *byte == 0) {
        if field.is_empty() {
            records.extend(current.take());
            continue;
        }
        if let Some(path) = field.strip_prefix(b"worktree ") {
            if current.is_some() {
                bail!("a worktree record did not end before the next one");
            }
            current = Some(Record {
                path: PathBuf::from(OsStr::from_bytes(path)),
                ..Record::default()
            });
            continue;
        }
        let Some(record) = current.as_mut() else {
            bail!("an attribute came before any worktree line");
        };
        let (key, value) = match field.iter().position(|byte| *byte == b' ') {
            Some(space) => (&field[..space], Some(&field[space + 1..])),
            None => (field, None),
        };
        let text =
            |value: Option<&[u8]>| String::from_utf8_lossy(value.unwrap_or_default()).into_owned();
        match key {
            b"branch" => {
                let reference = text(value);
                let short = reference.strip_prefix("refs/heads/").unwrap_or(&reference);
                record.branch = Some(short.to_owned());
            }
            b"detached" => record.detached = true,
            b"bare" => record.bare = true,
            b"locked" => record.locked = Some(text(value)),
            b"prunable" => record.prunable = Some(text(value)),
            _ => {}
        }
    }
    if current.is_some() {
        bail!("the worktree list ended inside a record");
    }
    if records.is_empty() {
        bail!("Git listed no worktree");
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_records_keep_odd_paths_whole_and_refuse_truncation() {
        let listing = b"worktree /w/main\0HEAD 1111\0branch refs/heads/main\0\0\
worktree /w/line\nbreak\0HEAD 2222\0detached\0locked\0future-attribute x\0\0\
worktree /w/\xffraw\0HEAD 3333\0branch refs/heads/topic\0locked on usb\0prunable gitdir file points to non-existent location\0\0";
        let records = parse_porcelain(listing).unwrap();
        assert_eq!(records.len(), 3);
        assert_eq!(records[1].path, PathBuf::from("/w/line\nbreak"));
        assert_eq!(records[1].describe(), "detached HEAD; locked");
        assert_eq!(records[2].path.as_os_str().as_bytes(), b"/w/\xffraw");
        assert_eq!(
            records[2].describe(),
            "branch topic; locked: on usb; prunable: gitdir file points to non-existent location"
        );
        for broken in [&b"worktree /w/main\0HEAD 1111\0"[..], b"HEAD 1111\0\0", b""] {
            assert!(parse_porcelain(broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn leads_back_refuses_trailing_slash_symlink_gitdir_and_symlinked_commondir() {
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!(
            "devtrim-worktrees-leads-back-{}",
            std::process::id()
        ));
        crate::ops::remove_test_path(&root);
        let main_git = root.join("main/.git");
        let worktrees_dir = main_git.join("worktrees");
        let outside = root.join("outside-gitdir");
        let linked = root.join("linked");
        std::fs::create_dir_all(&worktrees_dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::create_dir_all(&linked).unwrap();
        std::fs::write(
            outside.join("commondir"),
            format!("{}\n", main_git.display()),
        )
        .unwrap();
        let symlink_entry = worktrees_dir.join("evil");
        symlink(&outside, &symlink_entry).unwrap();

        let scan_root = std::fs::canonicalize(&root).unwrap();
        let common = identity(&main_git).unwrap();

        // Positive control: a real gitdir entry inside worktrees/ passes.
        let real_entry = worktrees_dir.join("good");
        std::fs::create_dir_all(&real_entry).unwrap();
        std::fs::write(real_entry.join("commondir"), "../..\n").unwrap();
        std::fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", real_entry.display()),
        )
        .unwrap();
        let linked_root = std::fs::canonicalize(&linked).unwrap();
        assert!(
            leads_back(&linked, std::slice::from_ref(&scan_root), common).is_ok(),
            "control: real linked worktree gitdir must pass"
        );
        assert!(
            leads_back(&linked, std::slice::from_ref(&linked_root), common).is_ok(),
            "control: linked worktree must stay measurable when --root targets it directly"
        );

        // Trailing slash on a symlinked gitdir entry must be refused instead of
        // letting POSIX open(..., O_NOFOLLOW) traverse the leaf symlink.
        std::fs::write(
            linked.join(".git"),
            format!("gitdir: {}/\n", symlink_entry.display()),
        )
        .unwrap();
        assert!(
            leads_back(&linked, std::slice::from_ref(&scan_root), common).is_err(),
            "PV worktrees/gitdir-trailing-slash: trailing-slash symlink gitdir was accepted"
        );

        // A final `..` opens the entry's parent (`<repo>/.git`) while the
        // registry check still sees `worktrees` on the path: the pointer must
        // name the worktree directory itself, never its folder.
        std::fs::create_dir_all(main_git.join("refs")).unwrap();
        std::fs::write(main_git.join("commondir"), "refs/..\n").unwrap();
        std::fs::write(
            linked.join(".git"),
            format!("gitdir: {}/..\n", worktrees_dir.display()),
        )
        .unwrap();
        assert!(
            leads_back(&linked, std::slice::from_ref(&scan_root), common).is_err(),
            "PV worktrees/gitdir-trailing-slash: final `..` gitdir was accepted"
        );
        std::fs::remove_file(main_git.join("commondir")).unwrap();

        // A commondir pointing at a symlink to the common .git dir must be refused.
        let symlink_common = root.join("common-link");
        symlink(&main_git, &symlink_common).unwrap();
        std::fs::write(
            real_entry.join("commondir"),
            format!("{}\n", symlink_common.display()),
        )
        .unwrap();
        std::fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", real_entry.display()),
        )
        .unwrap();
        assert!(
            leads_back(&linked, std::slice::from_ref(&scan_root), common).is_err(),
            "PV worktrees/commondir-symlink: symlinked commondir target was accepted"
        );

        crate::ops::remove_test_path(&root);
    }

    #[test]
    fn worktree_fast_path_rejects_malformed_head_and_missing_git_subdirs() {
        let root = std::env::temp_dir().join(format!(
            "devtrim-worktrees-malformed-head-{}",
            std::process::id()
        ));
        crate::ops::remove_test_path(&root);
        let repo = root.join("repo");
        let dot_git = repo.join(".git");
        std::fs::create_dir_all(dot_git.join("objects")).unwrap();
        std::fs::create_dir_all(dot_git.join("refs")).unwrap();

        // Directory named HEAD must fall through to hardened Git.
        std::fs::create_dir_all(dot_git.join("HEAD")).unwrap();
        assert!(!has_no_linked_worktrees_fast(&repo));
        std::fs::remove_dir(dot_git.join("HEAD")).unwrap();

        // Broken symlink named HEAD must fall through to hardened Git.
        std::os::unix::fs::symlink(dot_git.join("missing"), dot_git.join("HEAD")).unwrap();
        assert!(!has_no_linked_worktrees_fast(&repo));
        std::fs::remove_file(dot_git.join("HEAD")).unwrap();

        // Valid regular HEAD file with objects/refs and no commondir/worktrees passes.
        std::fs::write(dot_git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        assert!(has_no_linked_worktrees_fast(&repo));

        // Detached valid 40-hex SHA HEAD passes; garbage or non-refs/ symbolic HEAD falls through.
        std::fs::write(dot_git.join("HEAD"), format!("{}\n", "a".repeat(40))).unwrap();
        assert!(has_no_linked_worktrees_fast(&repo));
        for invalid in [
            "not-a-valid-head\n",
            "ref: HEAD\n",
            "ref: refs/\n",
            "ref: refs/heads/a..b\n",
            "ref: refs/heads/main.lock\n",
        ] {
            std::fs::write(dot_git.join("HEAD"), invalid).unwrap();
            assert!(
                !has_no_linked_worktrees_fast(&repo),
                "invalid HEAD {invalid:?} must fall through to hardened Git"
            );
        }

        crate::ops::remove_test_path(&root);
    }
}
