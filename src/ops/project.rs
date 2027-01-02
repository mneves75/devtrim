//! Shared Git-project activity and ownership checks for project cleanup ops.

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

use crate::liveness::{Held, inside};
use crate::process::{BoundedCommand as _, QUERY_TIMEOUT};
use crate::report::{Action, Finding};
use crate::safety::is_git_metadata_name;

#[derive(Clone)]
enum CachedActivity {
    /// HEAD's commit date alone already exceeded `cutoff`; reflog was not needed.
    CommitOnly(String),
    /// Exact `commit.max(reflog)` date.
    Exact(String),
}

type ActivityObservation = Arc<OnceLock<std::result::Result<CachedActivity, String>>>;
type ProjectRootObservation = Arc<OnceLock<std::result::Result<Arc<ProjectRootScan>, String>>>;
type TrackedObservation = Arc<OnceLock<std::result::Result<Arc<Mutex<TrackedIndex>>, String>>>;
type DirOwnerObservation = Arc<OnceLock<std::result::Result<Option<PathBuf>, String>>>;
type BoolObservation = Arc<OnceLock<std::result::Result<bool, String>>>;

#[derive(Default)]
pub(crate) struct ProjectRootScan {
    pub(crate) node_modules: Vec<PathBuf>,
    pub(super) artifacts: Vec<super::artifacts::ArtifactCandidate>,
    pub(crate) repositories: Vec<PathBuf>,
    pub(crate) unread: Vec<UnreadFolder>,
    pub(crate) repo_unread: Vec<UnreadFolder>,
    pub(crate) agent_scratch_dirs: Vec<PathBuf>,
    pub(crate) supergoal_dirs: Vec<PathBuf>,
    pub(crate) depth0_pruned_dirs: Vec<PathBuf>,
    pub(crate) leftover_unread: Vec<UnreadFolder>,
    pub(crate) leftovers_covered: bool,
    pub(super) artifacts_stopped: bool,
    pub(super) artifact_root_error: Option<String>,
}

impl ProjectRootScan {
    pub(super) fn merge(&mut self, other: Self) {
        self.node_modules.extend(other.node_modules);
        self.artifacts.extend(other.artifacts);
        self.repositories.extend(other.repositories);
        self.unread.extend(other.unread);
        self.repo_unread.extend(other.repo_unread);
        self.agent_scratch_dirs.extend(other.agent_scratch_dirs);
        self.supergoal_dirs.extend(other.supergoal_dirs);
        self.depth0_pruned_dirs.extend(other.depth0_pruned_dirs);
        self.leftover_unread.extend(other.leftover_unread);
    }

    pub(super) fn sort(&mut self) {
        self.node_modules.sort();
        self.artifacts
            .sort_by(|left, right| left.path.cmp(&right.path));
        self.repositories.sort();
        self.unread
            .sort_by(|left, right| left.path.cmp(&right.path));
        self.unread.dedup_by(|left, right| left.path == right.path);
        self.repo_unread
            .sort_by(|left, right| left.path.cmp(&right.path));
        self.repo_unread
            .dedup_by(|left, right| left.path == right.path);
        self.agent_scratch_dirs.sort();
        self.supergoal_dirs.sort();
        self.depth0_pruned_dirs.sort();
        self.leftover_unread
            .sort_by(|left, right| left.path.cmp(&right.path));
        self.leftover_unread
            .dedup_by(|left, right| left.path == right.path);
    }
}

fn observation_slot<T>(
    observations: &Mutex<HashMap<PathBuf, Arc<OnceLock<T>>>>,
    key: &Path,
) -> Arc<OnceLock<T>> {
    let mut map = observations
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Arc::clone(
        map.entry(key.to_path_buf())
            .or_insert_with(|| Arc::new(OnceLock::new())),
    )
}

/// Observations belong to one preview only; apply always probes again.
#[derive(Default)]
pub(crate) struct ScanObservations {
    process_cwds: OnceLock<std::result::Result<Vec<Held>, String>>,
    commits: Mutex<HashMap<PathBuf, ActivityObservation>>,
    project_roots: Mutex<HashMap<PathBuf, ProjectRootObservation>>,
    tracked: Mutex<HashMap<PathBuf, TrackedObservation>>,
    nearest_repos: Mutex<HashMap<PathBuf, DirOwnerObservation>>,
    orphaned: Mutex<HashMap<PathBuf, BoolObservation>>,
    active_builds: Mutex<HashMap<PathBuf, BoolObservation>>,
    keep_markers: Mutex<HashMap<PathBuf, DirOwnerObservation>>,
}

impl ScanObservations {
    pub(crate) fn process_cwds(&self) -> Result<&[Held]> {
        self.process_cwds
            .get_or_init(|| {
                crate::liveness::build_folders()
                    .context("cannot verify build-process liveness")
                    .map_err(|error| format!("{error:#}"))
            })
            .as_ref()
            .map(Vec::as_slice)
            .map_err(|error| anyhow::anyhow!("{error}"))
    }

    /// Returns `Ok(None)` when HEAD's commit or reflog activity is newer than
    /// `cutoff`, or `Ok(Some(last_activity))` when stale. Skips the reflog
    /// `git log -g` spawn whenever HEAD's commit date alone proves `> cutoff`.
    pub(crate) fn activity_if_stale(&self, root: &Path, cutoff: &str) -> Result<Option<String>> {
        let slot = observation_slot(&self.commits, root);
        let cached = slot.get_or_init(|| {
            repo_activity_for_cutoff(root, cutoff).map_err(|error| format!("{error:#}"))
        });
        match cached {
            Ok(CachedActivity::Exact(date)) => Ok((date.as_str() <= cutoff).then(|| date.clone())),
            Ok(CachedActivity::CommitOnly(commit)) => {
                if commit.as_str() > cutoff {
                    Ok(None)
                } else {
                    let exact = repo_last_activity(root)?;
                    Ok((exact.as_str() <= cutoff).then_some(exact))
                }
            }
            Err(error) => Err(anyhow::anyhow!("{error}")),
        }
    }

    pub(crate) fn project_root(&self, root: &Path) -> Result<Arc<ProjectRootScan>> {
        let slot = observation_slot(&self.project_roots, root);
        match slot.get_or_init(|| {
            super::node_modules::scan_project_root(root)
                .map(Arc::new)
                .map_err(|error| format!("{error:#}"))
        }) {
            Ok(scanned) => Ok(Arc::clone(scanned)),
            Err(error) => Err(anyhow::anyhow!("{error}")),
        }
    }

    pub(crate) fn holds_tracked_files(&self, root: &Path, target: &Path) -> Result<bool> {
        let slot = observation_slot(&self.tracked, root);
        let index = match slot.get_or_init(|| {
            TrackedIndex::list(root)
                .map(|index| Arc::new(Mutex::new(index)))
                .map_err(|error| format!("{error:#}"))
        }) {
            Ok(index) => Arc::clone(index),
            Err(error) => return Err(anyhow::anyhow!("{error}")),
        };
        let mut index = index
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        index.holds_tracked_files(target)
    }

    pub(crate) fn nearest_repo(&self, path: &Path) -> Result<Option<PathBuf>> {
        let Some(parent) = path.parent() else {
            return Ok(None);
        };
        let slot = observation_slot(&self.nearest_repos, parent);
        match slot
            .get_or_init(|| nearest_repo_including(parent).map_err(|error| format!("{error:#}")))
        {
            Ok(owner) => Ok(owner.clone()),
            Err(error) => Err(anyhow::anyhow!("{error}")),
        }
    }

    pub(crate) fn owning_repo(&self, path: &Path, home: &Path) -> Result<Option<PathBuf>> {
        Ok(filter_owning_repo(self.nearest_repo(path)?, home))
    }

    pub(crate) fn orphaned_worktree(&self, owner: &Path) -> Result<bool> {
        let slot = observation_slot(&self.orphaned, owner);
        match slot.get_or_init(|| orphaned_worktree(owner).map_err(|error| format!("{error:#}"))) {
            Ok(value) => Ok(*value),
            Err(error) => Err(anyhow::anyhow!("{error}")),
        }
    }

    pub(crate) fn repo_has_active_build(&self, owner: &Path, home: &Path) -> Result<bool> {
        let cwds = self.process_cwds()?;
        let slot = observation_slot(&self.active_builds, owner);
        match slot.get_or_init(|| {
            repo_has_active_build(owner, cwds, home).map_err(|error| format!("{error:#}"))
        }) {
            Ok(value) => Ok(*value),
            Err(error) => Err(anyhow::anyhow!("{error}")),
        }
    }

    /// Preview-only cache of `keep_marker(owner)`. Apply-time `refuse_kept`
    /// always calls `keep_marker` directly so a marker added after preview is
    /// still respected.
    pub(crate) fn keep_marker(&self, owner: &Path) -> Result<Option<PathBuf>> {
        let slot = observation_slot(&self.keep_markers, owner);
        match slot.get_or_init(|| keep_marker(owner).map_err(|error| format!("{error:#}"))) {
            Ok(marker) => Ok(marker.clone()),
            Err(error) => Err(anyhow::anyhow!("{error}")),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_process_cwds(process_cwds: Vec<Held>) -> Self {
        Self {
            process_cwds: OnceLock::from(Ok(process_cwds)),
            ..Self::default()
        }
    }
}

fn filter_owning_repo(nearest: Option<PathBuf>, home: &Path) -> Option<PathBuf> {
    nearest.filter(|repo| !crate::safety::holds_home(repo, home))
}

/// An entry with this name at a checkout root pauses cleanup of its output and
/// of the submodules it records.
const KEEP_MARKER: &str = "DISK_SPACE_KEEP";

/// The marker that pauses `owner`: its own, or one of a superproject that records
/// it, directly or through another submodule. A nested repository that no paused
/// checkout records is its own project. Git is asked only once a marker is found
/// above, and a failure to answer is an error.
pub(super) fn keep_marker(owner: &Path) -> Result<Option<PathBuf>> {
    if let Some(marker) = marker_at(owner)? {
        return Ok(Some(marker));
    }
    let mut pausing = vec![owner];
    let above = repositories_up_to_marker(owner)?;
    for &root in &above {
        let recorded = pausing.iter().map(|below| records_submodule(root, below));
        if recorded.collect::<Result<Vec<_>>>()?.contains(&true) {
            pausing.push(root);
        }
    }
    // Git takes time to answer: a marker created farther up meanwhile was not
    // asked about, and one on a checkout that was is read here.
    anyhow::ensure!(
        above == repositories_up_to_marker(owner)?,
        "the checkouts above {} changed while they were checked for {KEEP_MARKER}",
        owner.display()
    );
    let markers = pausing.into_iter().map(marker_at);
    Ok(markers
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .next())
}

/// The repositories above `owner`, nearest first, up to the farthest that holds a
/// marker. With no marker above there are none, and no `.git` is looked at: one
/// that cannot be read says nothing about a project nobody paused.
fn repositories_up_to_marker(owner: &Path) -> Result<Vec<&Path>> {
    let mut above: Vec<&Path> = owner.ancestors().skip(1).collect();
    while let Some(top) = above.last() {
        if marker_at(top)?.is_some() && has_git_marker(top)? {
            break;
        }
        above.pop();
    }
    let repository = |folder| Ok(has_git_marker(folder)?.then_some(folder));
    let found = above.into_iter().map(repository);
    Ok(found
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect())
}

/// Only the entry's presence matters. Even a dangling link means keep.
fn marker_at(root: &Path) -> Result<Option<PathBuf>> {
    let marker = root.join(KEEP_MARKER);
    match std::fs::symlink_metadata(&marker) {
        Ok(_) => Ok(Some(marker)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("cannot check {}", marker.display())),
    }
}

pub(super) fn note_kept(ctx: &crate::safety::Ctx, category: &str, owner: &Path, marker: &Path) {
    if !ctx.json {
        ctx.diagnostic(
            "info",
            format!(
                "skipping {category} in {} because of {}",
                owner.display(),
                marker.display()
            ),
        );
    }
}

/// The last check before a removal. The Git queries that judged `owner`, and those
/// that ask what a paused superproject records, take time, so a repository created
/// above the target since then is looked for again, and the owner's marker last.
pub(super) fn refuse_kept(target: &Path, owner: &Path, home: &Path) -> Result<()> {
    let kept = keep_marker(owner)?;
    if owning_repo(target, home)?.as_deref() != Some(owner) {
        anyhow::bail!(
            "refusing {}: its repository changed while it was checked",
            target.display()
        );
    }
    if let Some(marker) = kept.or(marker_at(owner)?) {
        anyhow::bail!(
            "refusing {}: its project is kept by {}",
            target.display(),
            marker.display()
        );
    }
    Ok(())
}

/// The marker that pauses the checkout `path` is or lies in, which a superproject
/// may hold, never following a link at `path` itself. A folder that cannot be read
/// may hide one, so that goes to `errors` and the rest of the explanation still
/// stands.
pub(crate) fn explaining_keep_marker(
    path: &Path,
    home: &Path,
    errors: &mut Vec<String>,
) -> Option<String> {
    let marker = nearest_folder(path)
        .and_then(nearest_repo_including)
        .and_then(|nearest| {
            filter_owning_repo(nearest, home).map_or(Ok(None), |owner| keep_marker(&owner))
        });
    match marker {
        Ok(marker) => marker.map(|marker| marker.display().to_string()),
        Err(error) => {
            errors.push(format!(
                "cannot tell whether {KEEP_MARKER} pauses {}: {error:#}",
                path.display()
            ));
            None
        }
    }
}

/// `path` itself, or the first folder above it when it is missing, a link or a
/// file. One that cannot be inspected is an error: it may be a checkout.
fn nearest_folder(path: &Path) -> Result<&Path> {
    for folder in path.ancestors() {
        let entry = if folder == path {
            folder.symlink_metadata()
        } else {
            folder.metadata()
        };
        match entry {
            Ok(entry) if entry.is_dir() => return Ok(folder),
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => {
                return Err(error).with_context(|| format!("cannot inspect {}", folder.display()));
            }
        }
    }
    Ok(path)
}

/// The nearest repository above `path` that can speak for it. A repository
/// at or above the home folder — dotfiles kept as a repository at `~` — is
/// never an owner: its last commit says nothing about a project below it
/// that has no repository of its own, so such a project is not judged at
/// all, at scan or at apply (`safety::holds_home` decides, failing closed).
pub(crate) fn owning_repo(path: &Path, home: &Path) -> Result<Option<PathBuf>> {
    Ok(filter_owning_repo(nearest_repo(path)?, home))
}

/// The nearest folder above `path` holding a Git marker, whatever it is: a
/// scan uses it to name what `owning_repo` declined.
pub(crate) fn nearest_repo(path: &Path) -> Result<Option<PathBuf>> {
    let Some(parent) = path.parent() else {
        return Ok(None);
    };
    nearest_repo_including(parent)
}

fn nearest_repo_including(start: &Path) -> Result<Option<PathBuf>> {
    let mut current = start.to_path_buf();
    loop {
        if has_git_marker(&current)? {
            return Ok(Some(current));
        }
        if !current.pop() {
            return Ok(None);
        }
    }
}

pub(crate) fn has_git_marker(path: &Path) -> Result<bool> {
    // Open `path` once with `O_RDONLY | O_DIRECTORY` and perform both
    // `fstatat(dirfd, ".git", AT_SYMLINK_NOFOLLOW)` and `fgetattrlist(dirfd,
    // ATTR_VOL_CAPABILITIES)` on the exact same open directory vnode. On a
    // confirmed case-insensitive volume, `ENOENT` for `.git` proves no
    // ASCII-case variant (`.GIT`, `.Git`, etc.) exists in that directory
    // without any path-replacement TOCTOU window or `read_dir` scan.
    // Unreadable (`0o111`), non-directory, or case-sensitive directories return
    // `None` and fall through to `symlink_metadata` + `read_dir` to preserve
    // exact permission and type diagnostics.
    if let Some(found) = apfs_size::dir_entry_present_or_case_insensitive_absent(path, ".git") {
        return Ok(found);
    }
    match std::fs::symlink_metadata(path.join(".git")) {
        Ok(_) => return Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot inspect Git marker under {}", path.display()));
        }
    }
    match std::fs::read_dir(path) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry
                    .with_context(|| format!("cannot read Git marker under {}", path.display()))?;
                if is_git_metadata_name(&entry.file_name()) {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error)
            .with_context(|| format!("cannot inspect Git marker under {}", path.display())),
    }
}

/// Every directory under `root` holding a Git marker — a repository or a
/// linked worktree — not entered further. Folders the walk cannot read are
/// recorded in `unread`; only the root itself failing fails it.
pub(crate) fn repositories_under(
    root: &Path,
    unread: &mut Vec<UnreadFolder>,
) -> Result<Vec<PathBuf>> {
    let root_dev = match std::fs::symlink_metadata(root) {
        // `walkdir` follows a symlink at the root itself while refusing links
        // below it; delegate symlink roots there for exact parity.
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return repositories_under_walkdir(root, unread);
        }
        Ok(metadata) if !metadata.file_type().is_dir() => return Ok(Vec::new()),
        Ok(metadata) => {
            use std::os::unix::fs::MetadataExt as _;
            metadata.dev()
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot look for repositories under {}", root.display()));
        }
    };
    if root
        .file_name()
        .is_some_and(|name| is_git_metadata_name(name) || super::is_node_modules_name(name))
    {
        return Ok(Vec::new());
    }
    repositories_under_bulk(root, root_dev, unread)
}

/// Batched parallel `getattrlistbulk(2)` repository discovery, falling back to
/// `walkdir` on volumes that do not support it.
fn repositories_under_bulk(
    root: &Path,
    root_dev: u64,
    unread: &mut Vec<UnreadFolder>,
) -> Result<Vec<PathBuf>> {
    let unread_start = unread.len();
    let max_workers = crate::safety::fs_walk_worker_limit();
    if max_workers <= 1 {
        let mut found = Vec::new();
        let supported = crate::safety::with_bulk_buffer(|buffer| {
            collect_repositories_in_subtrees(
                vec![(root.to_path_buf(), 0usize, root_dev)],
                buffer,
                &mut found,
                unread,
            )
        })
        .with_context(|| format!("cannot look for repositories under {}", root.display()))?;
        if !supported {
            unread.truncate(unread_start);
            return repositories_under_walkdir(root, unread);
        }
        found.sort();
        return Ok(found);
    }

    // Visit the root once on the caller thread so a root-level I/O error or
    // `Unsupported` returns directly with exact error context.
    let mut initial_children = Vec::new();
    let mut root_found = Vec::new();
    let root_supported = crate::safety::with_bulk_buffer(|buffer| -> Result<bool> {
        let mut saw_git_marker = false;
        let visit = apfs_size::visit_dir_names(root, buffer, |entry| {
            if is_git_metadata_name(entry.name) {
                saw_git_marker = true;
                return;
            }
            if entry.kind == apfs_size::EntryKind::Directory
                && !super::is_node_modules_name(entry.name)
                && !(entry.can_skip_empty && entry.dev == root_dev)
            {
                initial_children.push((root.join(entry.name), 1usize, entry.dev));
            }
        });
        match visit {
            Ok(()) => {}
            Err(apfs_size::BulkError::Unsupported) => return Ok(false),
            Err(apfs_size::BulkError::Io(error)) => return Err(error.into()),
        }
        if saw_git_marker {
            match std::fs::symlink_metadata(root.join(".git")) {
                Ok(_) => {
                    root_found.push(root.to_path_buf());
                    initial_children.clear();
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    unread.push(UnreadFolder::new(root, &error.into()));
                    initial_children.clear();
                }
            }
        }
        Ok(true)
    })
    .with_context(|| format!("cannot look for repositories under {}", root.display()))?;

    if !root_supported {
        unread.truncate(unread_start);
        return repositories_under_walkdir(root, unread);
    }
    if initial_children.is_empty() {
        return Ok(root_found);
    }

    let queue = crate::safety::WorkQueue::new(initial_children, max_workers);
    let unsupported = std::sync::atomic::AtomicBool::new(false);
    let mut registered: Vec<_> = (0..max_workers).map(|_| queue.register_worker()).collect();
    let first_worker = registered.pop();

    let run_worker = |mut worker: crate::safety::WorkQueueWorker<'_, (PathBuf, usize, u64)>| -> (Vec<PathBuf>, Vec<UnreadFolder>) {
        let mut local_found = Vec::new();
        let mut local_unread = Vec::new();
        let mut local_pending = Vec::new();
        let mut subdirs: Vec<(std::ffi::OsString, u64)> = Vec::new();
        crate::safety::with_bulk_buffer(|buffer| {
            while let Some(initial) = worker.pop() {
                local_pending.push(initial);
                while let Some((directory, depth, directory_dev)) = local_pending.pop() {
                    if queue.is_stopped() {
                        return;
                    }
                    subdirs.clear();
                    let mut saw_git_marker = false;
                    let visit = apfs_size::visit_dir_names(&directory, buffer, |entry| {
                        if is_git_metadata_name(entry.name) {
                            saw_git_marker = true;
                            return;
                        }
                        if entry.kind == apfs_size::EntryKind::Directory
                            && !super::is_node_modules_name(entry.name)
                            && !(entry.can_skip_empty && entry.dev == directory_dev)
                        {
                            subdirs.push((entry.name.to_os_string(), entry.dev));
                        }
                    });
                    match visit {
                        Ok(()) => {}
                        Err(apfs_size::BulkError::Unsupported) => {
                            unsupported.store(true, std::sync::atomic::Ordering::Release);
                            queue.signal_stop();
                            return;
                        }
                        Err(apfs_size::BulkError::Io(error)) => {
                            local_unread
                                .push(UnreadFolder::new(&directory, &anyhow::Error::from(error)));
                            continue;
                        }
                    }
                    if saw_git_marker {
                        match std::fs::symlink_metadata(directory.join(".git")) {
                            Ok(_) => {
                                local_found.push(directory);
                                continue;
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                            Err(error) => {
                                local_unread.push(UnreadFolder::new(&directory, &error.into()));
                                continue;
                            }
                        }
                    }
                    for (child, child_dev) in subdirs.drain(..) {
                        local_pending.push((directory.join(child), depth + 1, child_dev));
                    }
                    queue.push_excess(&mut local_pending);
                }
            }
        });
        (local_found, local_unread)
    };

    let (first_pair, spawned_pairs) = std::thread::scope(|scope| {
        let handles: Vec<_> = registered
            .into_iter()
            .map(|worker| scope.spawn(move || run_worker(worker)))
            .collect();
        let first_pair = first_worker.map_or_else(|| (Vec::new(), Vec::new()), run_worker);
        let mut spawned_pairs = Vec::with_capacity(handles.len());
        for handle in handles {
            spawned_pairs.push(
                handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("repository discovery worker thread panicked")),
            );
        }
        (first_pair, spawned_pairs)
    });
    // Propagate worker panics before checking for unsupported-filesystem
    // fallback so a panic never silently retries via walkdir.
    let mut joined_pairs = Vec::with_capacity(spawned_pairs.len());
    for pair in spawned_pairs {
        joined_pairs.push(pair?);
    }
    if unsupported.load(std::sync::atomic::Ordering::Acquire) {
        unread.truncate(unread_start);
        return repositories_under_walkdir(root, unread);
    }
    root_found.extend(first_pair.0);
    let mut new_unread = first_pair.1;
    for (worker_found, worker_unread) in joined_pairs {
        root_found.extend(worker_found);
        new_unread.extend(worker_unread);
    }
    new_unread.sort_by(|left, right| left.path.cmp(&right.path));
    new_unread.dedup_by(|left, right| left.path == right.path);
    unread.extend(new_unread);
    root_found.sort();
    Ok(root_found)
}

/// Walks `pending` `(directory, depth, directory_dev)` roots for repositories
/// and worktrees using `buffer`, returning `false` if any directory lacks bulk
/// support.
pub(super) fn collect_repositories_in_subtrees(
    mut pending: Vec<(PathBuf, usize, u64)>,
    buffer: &mut apfs_size::BulkBuffer,
    found: &mut Vec<PathBuf>,
    unread: &mut Vec<UnreadFolder>,
) -> Result<bool> {
    let mut subdirs: Vec<(std::ffi::OsString, u64)> = Vec::new();
    while let Some((directory, depth, directory_dev)) = pending.pop() {
        subdirs.clear();
        let mut saw_git_marker = false;
        let visit = apfs_size::visit_dir_names(&directory, buffer, |entry| {
            if is_git_metadata_name(entry.name) {
                saw_git_marker = true;
                return;
            }
            if entry.kind == apfs_size::EntryKind::Directory
                && !super::is_node_modules_name(entry.name)
                && !(entry.can_skip_empty && entry.dev == directory_dev)
            {
                subdirs.push((entry.name.to_os_string(), entry.dev));
            }
        });
        match visit {
            Ok(()) => {}
            Err(apfs_size::BulkError::Unsupported) => return Ok(false),
            Err(apfs_size::BulkError::Io(error)) if depth > 0 => {
                unread.push(UnreadFolder::new(&directory, &anyhow::Error::from(error)));
                continue;
            }
            Err(apfs_size::BulkError::Io(error)) => {
                return Err(error.into());
            }
        }
        if saw_git_marker {
            // Confirm exact `.git` visibility via `symlink_metadata` so
            // case-sensitive volumes still ignore non-lowercase markers.
            match std::fs::symlink_metadata(directory.join(".git")) {
                Ok(_) => {
                    found.push(directory);
                    continue;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    unread.push(UnreadFolder::new(&directory, &error.into()));
                    continue;
                }
            }
        }
        for (child, child_dev) in subdirs.drain(..) {
            pending.push((directory.join(child), depth + 1, child_dev));
        }
    }
    Ok(true)
}

/// Fallback repository discovery for symlink roots and volumes without bulk
/// directory support.
pub(super) fn repositories_under_walkdir(
    root: &Path,
    unread: &mut Vec<UnreadFolder>,
) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut entries = walkdir::WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter();
    while let Some(result) = entries.next() {
        let entry = match result {
            Ok(entry) => entry,
            Err(error) if error.depth() > 0 => {
                unread.push(UnreadFolder::from_walk(&error));
                continue;
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("cannot look for repositories under {}", root.display())
                });
            }
        };
        if !entry.file_type().is_dir() {
            continue;
        }
        if is_git_metadata_name(entry.file_name()) || super::is_node_modules_name(entry.file_name())
        {
            entries.skip_current_dir();
            continue;
        }
        match std::fs::symlink_metadata(entry.path().join(".git")) {
            Ok(_) => {
                found.push(entry.path().to_path_buf());
                entries.skip_current_dir();
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                unread.push(UnreadFolder::new(entry.path(), &error.into()));
                entries.skip_current_dir();
            }
        }
    }
    Ok(found)
}

pub(crate) fn normalized_roots(roots: &[PathBuf]) -> Vec<&Path> {
    let mut roots = roots.iter().map(PathBuf::as_path).collect::<Vec<_>>();
    roots.sort_unstable();
    // Path orders by component. A root and all its descendants are contiguous,
    // so only the last retained root can cover the next entry.
    roots.dedup_by(|next, parent| next.starts_with(*parent));
    roots
}

fn take_next_item<'a, T>(
    items: &'a [T],
    next_index: &std::sync::atomic::AtomicUsize,
) -> Option<(usize, &'a T)> {
    let index = next_index.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    items.get(index).map(|item| (index, item))
}

/// Evaluates `items` across up to `available_parallelism` scoped worker
/// threads and returns results in exact slice order.
pub(crate) fn map_indexed_parallel<T, U>(
    items: &[T],
    evaluate: impl Fn(&T) -> U + Sync,
) -> Result<Vec<U>>
where
    T: Sync,
    U: Send,
{
    let budget = crate::safety::WorkerBudget::new(crate::safety::worker_limit().saturating_sub(1));
    map_indexed_with_budget(items, &budget, evaluate)
}

/// Evaluates `items` using at most `items.len() - 1` helper permits drawn from
/// `budget` (falling back to inline execution when permits are exhausted),
/// returning results in exact slice order.
pub(crate) fn map_indexed_with_budget<T, U>(
    items: &[T],
    budget: &crate::safety::WorkerBudget,
    evaluate: impl Fn(&T) -> U + Sync,
) -> Result<Vec<U>>
where
    T: Sync,
    U: Send,
{
    if items.len() <= 1 {
        return Ok(items.iter().map(evaluate).collect());
    }
    let permits = budget.acquire(items.len().saturating_sub(1));
    let helpers = permits.count();
    if helpers == 0 {
        return Ok(items.iter().map(evaluate).collect());
    }
    let next_index = std::sync::atomic::AtomicUsize::new(0);
    let run_worker = || -> Vec<(usize, U)> {
        let mut results = Vec::new();
        while let Some((index, item)) = take_next_item(items, &next_index) {
            results.push((index, evaluate(item)));
        }
        results
    };
    let mut indexed = std::thread::scope(|scope| -> Result<Vec<(usize, U)>> {
        let handles: Vec<_> = (0..helpers).map(|_| scope.spawn(run_worker)).collect();
        let mut combined = run_worker();
        for handle in handles {
            let worker_results = handle
                .join()
                .map_err(|_| anyhow::anyhow!("parallel worker thread panicked"))?;
            combined.extend(worker_results);
        }
        Ok(combined)
    })?;
    drop(permits);
    indexed.sort_by_key(|(index, _)| *index);
    Ok(indexed.into_iter().map(|(_, value)| value).collect())
}

pub(crate) fn is_directory_if_present(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => std::fs::metadata(path)
            .map(|target| target.is_dir())
            .with_context(|| format!("cannot resolve scan root symlink {}", path.display())),
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => {
            Err(error).with_context(|| format!("cannot inspect scan root {}", path.display()))
        }
    }
}

pub(crate) fn repo_last_activity(root: &Path) -> Result<String> {
    repo_last_activity_with_budget_and_git(root, "git", None)
}

pub(crate) fn repo_last_activity_with_budget(
    root: &Path,
    budget: &crate::safety::WorkerBudget,
) -> Result<String> {
    repo_last_activity_with_budget_and_git(root, "git", Some(budget))
}

#[cfg(test)]
pub(crate) fn init_old_git_repo(repo: &Path) -> Result<()> {
    std::fs::create_dir_all(repo)
        .with_context(|| format!("cannot create old Git fixture {}", repo.display()))?;
    let initialized = Command::new("git")
        .args(["init", "-q"])
        .current_dir(repo)
        .status()
        .with_context(|| format!("cannot initialize old Git fixture {}", repo.display()))?;
    if !initialized.success() {
        anyhow::bail!("git init failed for old fixture {}", repo.display());
    }
    commit_old_git_fixture(repo, &[])
}

/// Commits `tracked` (paths relative to `repo`) into an old fixture, dated like
/// its first commit so the repository stays stale while tracking them. Ignore
/// rules and the developer's own Git configuration play no part.
#[cfg(test)]
pub(crate) fn commit_old_git_fixture(repo: &Path, tracked: &[&str]) -> Result<()> {
    let git = |arguments: &[&str]| -> Result<()> {
        let status = Command::new("git")
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
            .current_dir(repo)
            .status()
            .with_context(|| format!("cannot run git in old fixture {}", repo.display()))?;
        if !status.success() {
            anyhow::bail!(
                "git {arguments:?} failed for old fixture {}",
                repo.display()
            );
        }
        Ok(())
    };
    if !tracked.is_empty() {
        git(&[&["add", "-f", "--"], tracked].concat())?;
    }
    git(&[
        "-c",
        "user.name=devtrim-test",
        "-c",
        "user.email=devtrim@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "core.hooksPath=/dev/null",
        "commit",
        "--allow-empty",
        "-q",
        "-m",
        "old fixture",
    ])
}

/// The newest of HEAD's commit date and HEAD's newest reflog entry.
///
/// A commit date alone reads a repository as stale the moment an old project
/// is cloned or an old tag checked out — exactly when its dependencies were
/// just installed. Both of those write the HEAD reflog, so its newest entry is
/// the activity signal; a repository with reflogs disabled falls back to the
/// commit date, which is what it would have been judged by anyway.
///
/// HEAD is read on its own rather than through the reflog walk: the commit a
/// newest reflog entry names need not be HEAD once an entry is deleted or HEAD
/// moves without logging, and the walk would then answer for an older commit.
fn parse_reflog_date(reflog: &str, root: &Path) -> Result<Option<String>> {
    if reflog.is_empty() {
        return Ok(None);
    }
    let entry = reflog
        .strip_prefix("HEAD@{")
        .and_then(|selector| selector.strip_suffix('}'))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "Git returned an invalid reflog entry for {}",
                root.display()
            )
        })?;
    Ok(Some(iso_date(entry, root)?))
}

fn repo_activity_for_cutoff(root: &Path, cutoff: &str) -> Result<CachedActivity> {
    repo_activity_for_cutoff_with(root, cutoff, "git")
}

fn repo_activity_for_cutoff_with(root: &Path, cutoff: &str, git: &str) -> Result<CachedActivity> {
    if !has_git_marker(root)? {
        anyhow::bail!("not a Git repository: {}", root.display());
    }
    let commit_raw =
        hardened_git_log(root, git, &["--date=format-local:%Y-%m-%d", "--format=%cd"])?;
    let commit = iso_date(&commit_raw, root)?;
    if commit.as_str() > cutoff {
        return Ok(CachedActivity::CommitOnly(commit));
    }
    let reflog_raw = hardened_git_log(
        root,
        git,
        &["-g", "--date=format-local:%Y-%m-%d", "--format=%gd"],
    )?;
    let exact = match parse_reflog_date(&reflog_raw, root)? {
        Some(reflog) => commit.max(reflog),
        None => commit,
    };
    Ok(CachedActivity::Exact(exact))
}

#[cfg(test)]
fn repo_last_activity_with(root: &Path, git: &str) -> Result<String> {
    repo_last_activity_with_budget_and_git(root, git, None)
}

fn repo_last_activity_with_budget_and_git(
    root: &Path,
    git: &str,
    budget: Option<&crate::safety::WorkerBudget>,
) -> Result<String> {
    if !has_git_marker(root)? {
        anyhow::bail!("not a Git repository: {}", root.display());
    }
    // Both dates are rendered in UTC, the clock `iso_days_ago` counts in.
    // `%cs` and `--date=format:` use each entry's recorded offset instead, so
    // west of Greenwich an evening's activity read as the previous day.
    let run_reflog = || {
        hardened_git_log(
            root,
            git,
            &["-g", "--date=format-local:%Y-%m-%d", "--format=%gd"],
        )
    };
    let run_commit =
        || hardened_git_log(root, git, &["--date=format-local:%Y-%m-%d", "--format=%cd"]);
    let permit = budget.map(|b| b.acquire(1));
    let spawn_parallel = permit.as_ref().is_none_or(|p| p.count() > 0);
    let (commit_raw, reflog_raw) = if spawn_parallel {
        std::thread::scope(|scope| {
            let reflog_handle = scope.spawn(run_reflog);
            let commit = run_commit();
            let reflog = match reflog_handle.join() {
                Ok(result) => result,
                Err(_) => Err(anyhow::anyhow!(
                    "Git reflog thread panicked for {}",
                    root.display()
                )),
            };
            (commit, reflog)
        })
    } else {
        drop(permit);
        (run_commit(), run_reflog())
    };
    let commit = iso_date(&commit_raw?, root)?;
    let reflog = reflog_raw?;
    Ok(match parse_reflog_date(&reflog, root)? {
        Some(entry) => commit.max(entry),
        None => commit,
    })
}

/// Gives Git only the absolute entries of the caller's `path`, and no `PATH`
/// at all when none is absolute. Git 2.44 and 2.45 run a command they lack as
/// a builtin (`refs`) as the program `git-<name>` on `PATH`, after `-C` has
/// moved into the scanned repository (git v2.45.0 `git.c` `run_argv`), so a
/// relative entry, or an empty one, which means `.`, would name a program the
/// repository holds. An empty `PATH` is no answer: Git puts its exec path in
/// front of it, `<exec-path>:`, whose empty last entry is `.` again (git
/// v2.45.0 `exec-cmd.c` `setup_path`), while an unset one becomes the
/// system's default search path, every entry absolute.
pub(crate) fn confine_git_path(
    command: &mut Command,
    path: Option<&std::ffi::OsStr>,
) -> Result<()> {
    let Some(path) = path else {
        return Ok(());
    };
    let absolute: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|entry| entry.is_absolute())
        .collect();
    if absolute.is_empty() {
        command.env_remove("PATH");
    } else {
        command.env(
            "PATH",
            std::env::join_paths(absolute).context("cannot pass PATH to Git")?,
        );
    }
    Ok(())
}

/// Neutralizes each caller setting naming a configuration file that Git would
/// read as relative: Git opens it after `-C` has moved into the scanned
/// repository, so the repository would supply the configuration.
///
/// `HOME` and `XDG_CONFIG_HOME` are removed; `GIT_CONFIG_GLOBAL` and
/// `GIT_CONFIG_SYSTEM` are pointed at `/dev/null` rather than removed, because
/// removing an empty or relative value would make Git fall back to the
/// caller's default global or system configuration instead of disabling it.
/// An absolute value is the caller's own and stays.
fn confine_git_config(command: &mut Command, var: impl Fn(&str) -> Option<std::ffi::OsString>) {
    let rules: [(&str, Option<&str>); 4] = [
        ("HOME", None),
        ("XDG_CONFIG_HOME", None),
        ("GIT_CONFIG_GLOBAL", Some("/dev/null")),
        ("GIT_CONFIG_SYSTEM", Some("/dev/null")),
    ];
    for (name, neutralize) in rules {
        if var(name).is_some_and(|value| !Path::new(&value).is_absolute()) {
            match neutralize {
                Some(path) => command.env(name, path),
                None => command.env_remove(name),
            };
        }
    }
}

/// Every repository-local variable Git lists in `git rev-parse --local-env-vars`.
/// Clearing the full set prevents caller-inherited overrides (such as
/// `GIT_SHALLOW_FILE`, `GIT_GRAFT_FILE`, `GIT_REPLACE_REF_BASE`, or
/// `GIT_IMPLICIT_WORK_TREE`) from changing what Git reports for a scanned repo.
const LOCAL_GIT_ENV_VARS: &[&str] = &[
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

/// `git -C <root>` against a repository that may be hostile, ready for its
/// subcommand, and confined to `root` via `GIT_CEILING_DIRECTORIES`.
///
/// Neutralizes repository-controlled config while inspecting an untrusted
/// clone, and ambient repository-selection variables that would make git
/// answer for a different repo than the one that owns the deletion target.
/// Canonicalizing `root` and setting `GIT_CEILING_DIRECTORIES` to its parent
/// stops Git from walking upward past an invalid `.git` marker (an empty
/// directory or dangling symlink) into an ancestor repository such as HOME.
/// Git cannot ignore repository config wholesale, so every path by which these
/// read-only queries could spawn a configured program is closed explicitly:
/// hooks and fsmonitor here, plus a promisor remote that would lazily fetch a
/// missing object through its configured `uploadpack`; `log` closes signature
/// display (`gpg.program`) itself. A git too old to know `--no-lazy-fetch`
/// fails, which refuses rather than trusts. Ambient pathspec settings are
/// dropped too, so no query's matching depends on the caller's environment.
fn hardened_git(root: &Path, git: &str) -> Result<Command> {
    hardened_git_resolved(root, git).map(|(command, _)| command)
}

fn hardened_git_resolved(root: &Path, git: &str) -> Result<(Command, PathBuf)> {
    let canonical = std::fs::canonicalize(root)
        .with_context(|| format!("cannot resolve Git root {}", root.display()))?;
    let ceiling = canonical
        .parent()
        .filter(|parent| parent.is_absolute())
        .ok_or_else(|| anyhow::anyhow!("cannot confine Git to {}", canonical.display()))?;
    // GIT_CEILING_DIRECTORIES is colon-separated, so a parent whose name holds
    // `:` (how Finder stores a `/` typed in a folder name) cannot be named.
    if ceiling.as_os_str().as_encoded_bytes().contains(&b':') {
        anyhow::bail!(
            "cannot confine Git to {}: its parent folder's path contains ':', which \
             GIT_CEILING_DIRECTORIES cannot express (rename the folder to judge it)",
            canonical.display()
        );
    }
    let mut command = Command::new(git);
    confine_git_path(&mut command, std::env::var_os("PATH").as_deref())?;
    confine_git_config(&mut command, |name| std::env::var_os(name));
    for var in LOCAL_GIT_ENV_VARS {
        command.env_remove(var);
    }
    command
        // A relative `GIT_EXEC_PATH` is made absolute against the folder `-C`
        // moved into (git v2.45.0 `git.c` runs `handle_options` before
        // `setup_path`), so it would name a `git-<name>` the repository holds.
        .env_remove("GIT_EXEC_PATH")
        .env("GIT_CEILING_DIRECTORIES", ceiling)
        .env_remove("GIT_DISCOVERY_ACROSS_FILESYSTEM")
        .env_remove("GIT_ATTR_SOURCE")
        .env_remove("GIT_LITERAL_PATHSPECS")
        .env_remove("GIT_GLOB_PATHSPECS")
        .env_remove("GIT_NOGLOB_PATHSPECS")
        .env_remove("GIT_ICASE_PATHSPECS")
        .arg("-C")
        .arg(&canonical)
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            // Git before 2.46 has no `refs` builtin, so `refs verify` would
            // expand the repository's own `alias.refs`, and a `!` alias runs a
            // shell. Command-line config is read last and the last value wins
            // (git v2.45.0 `alias.c`); an empty alias dies instead
            // (`handle_alias`). Where `refs` is a builtin, aliases never apply.
            "-c",
            "alias.refs=",
            "--no-replace-objects",
            "--no-optional-locks",
            "--no-lazy-fetch",
            "--no-pager",
        ]);
    Ok((command, canonical))
}

/// Pins `--git-dir <canonical>/.git --work-tree <canonical>` onto a hardened
/// Git command so repository-controlled `core.worktree` in `.git/config`
/// cannot redirect the working-tree root (for example to `../..` or `/`) and
/// induce a non-empty CWD prefix that hides tracked paths or recorded
/// submodules. Accepts both regular `.git` directories and `.git` gitfiles
/// (linked worktrees and submodules), refusing symlinks and other non-regular
/// markers.
fn pin_repo_worktree(command: &mut Command, canonical: PathBuf) -> Result<()> {
    let dot_git = canonical.join(".git");
    let metadata = std::fs::symlink_metadata(&dot_git)
        .with_context(|| format!("cannot inspect Git marker {}", dot_git.display()))?;
    if !metadata.is_dir() && !metadata.is_file() {
        anyhow::bail!("refusing non-regular Git marker {}", dot_git.display());
    }
    command
        .arg("--git-dir")
        .arg(&dot_git)
        .arg("--work-tree")
        .arg(&canonical);
    Ok(())
}

/// [`hardened_git`] pinned to `<canonical>/.git` and `<canonical>` via
/// [`pin_repo_worktree`]. Use for every repository query that does not supply
/// its own isolated `--git-dir`.
fn hardened_git_pinned(root: &Path, git: &str) -> Result<Command> {
    let (mut command, canonical) = hardened_git_resolved(root, git)?;
    pin_repo_worktree(&mut command, canonical)?;
    Ok(command)
}

/// Whether the repository at `root` tracks any file under `target`, which lies
/// inside it: one directory, checked against a fresh listing.
pub(crate) fn tracks_files_under(root: &Path, target: &Path) -> Result<bool> {
    TrackedIndex::list(root)?.holds_tracked_files(target)
}

/// What one repository tracks, in its index or its last commit, listed once and
/// resolved through the volume to the directories that hold it.
///
/// A directory holding tracked files is part of the repository, not build
/// output — CocoaPods recommends committing `Pods`, and Mole V1.56.0 protects
/// such a directory for the same reason (`lib/clean/project.sh`) — so it is
/// never offered or removed. Git cannot say which tracked path names a given
/// directory: it compares spellings, while the volume compares names
/// case-insensitively, normalization-insensitively and with full Unicode case
/// folding (`STRASSE` names a directory created as `Straße`, and `kit` one
/// spelled with a Kelvin sign). So each tracked path's ancestor at the
/// directory's depth is looked up on the volume and compared with the
/// directory by device and inode; a case-sensitive volume keeps different
/// spellings apart. A listing that fails refuses rather than trusts.
///
/// The index alone does not prove what is untracked: Git exits 0 without a word
/// when the index file is missing, and lists only the new file once one is
/// staged after that, so a committed folder read as build output. What the last
/// commit holds is therefore tracked too, also while its removal is only staged.
pub(crate) struct TrackedIndex {
    root: PathBuf,
    listed: Vec<u8>,
    /// The tracked ancestors at each depth asked about, by device and inode.
    resolved: std::collections::HashMap<usize, std::collections::HashSet<(u64, u64)>>,
}

/// State of a repository's `HEAD` tree listing while building [`TrackedIndex`].
enum HeadTreeState {
    Committed(Vec<u8>),
    Unborn,
}

impl TrackedIndex {
    pub(crate) fn list(root: &Path) -> Result<Self> {
        let query = |arguments: &[&str]| {
            let mut command = hardened_git_pinned(root, "git")?;
            command.args(arguments);
            hardened_output(command, || {
                format!("Git tracked-file check failed for {}", root.display())
            })
        };
        // Run both read-only listings side by side so verifying HEAD does not
        // double per-repository Git latency on large workspaces. The single
        // `ls-files --with-tree=HEAD` can store trees in a sparse repository.
        let (index_result, head_result) = std::thread::scope(|scope| {
            let head_handle = scope
                .spawn(|| query(&["ls-tree", "-r", "-z", "--name-only", "--full-tree", "HEAD"]));
            let index_result = query(&["ls-files", "-z"]);
            let head_result = head_handle
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Git HEAD listing thread panicked")));
            (index_result, head_result)
        });
        // Both listings end every path with a NUL, so one can follow the other.
        let mut listed = index_result?;
        let mut head_state = HeadTreeState::Unborn;
        match head_result {
            Ok(committed) => head_state = HeadTreeState::Committed(committed),
            // Before the first commit the index is all there is.
            Err(_) if unborn_branch(root) => {}
            Err(error) => return Err(error),
        }
        if let HeadTreeState::Committed(committed) = head_state {
            listed.extend(committed);
        }
        Ok(Self {
            root: root.to_path_buf(),
            listed,
            resolved: std::collections::HashMap::new(),
        })
    }

    /// Whether any tracked path lies inside `target`, a directory inside the
    /// repository.
    pub(crate) fn holds_tracked_files(&mut self, target: &Path) -> Result<bool> {
        use std::os::unix::fs::MetadataExt;

        let relative = target.strip_prefix(&self.root).with_context(|| {
            format!(
                "{} is not inside its repository {}",
                target.display(),
                self.root.display()
            )
        })?;
        let depth = relative.components().count();
        let wanted = std::fs::symlink_metadata(target)
            .with_context(|| format!("cannot inspect {}", target.display()))?;
        if !self.resolved.contains_key(&depth) {
            let identities = self.resolve(depth)?;
            self.resolved.insert(depth, identities);
        }
        Ok(self
            .resolved
            .get(&depth)
            .is_some_and(|identities| identities.contains(&(wanted.dev(), wanted.ino()))))
    }

    /// The device and inode of every tracked path's ancestor `depth`
    /// components below the root, as the volume resolves its spelling.
    fn resolve(&self, depth: usize) -> Result<std::collections::HashSet<(u64, u64)>> {
        use std::os::unix::fs::MetadataExt;

        let ancestors = tracked_ancestors_at_depth(&self.listed, depth);
        let mut identities = std::collections::HashSet::new();
        for ancestor in ancestors {
            let path = self.root.join(&ancestor);
            match std::fs::symlink_metadata(&path) {
                Ok(metadata) => {
                    identities.insert((metadata.dev(), metadata.ino()));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("cannot inspect tracked path {}", path.display())
                    });
                }
            }
        }
        Ok(identities)
    }
}

/// Unique relative ancestor paths `depth` components below a repository root,
/// drawn from NUL-delimited `ls-files -z` / `ls-tree -z` bytes. Uses a fast
/// zero-allocation byte-prefix path for normal relative paths (deduplicating
/// repeated prefixes in large monorepos) and falls back to `Path::components()`
/// if an entry is absolute or contains empty, `.`, or `..` segments.
pub(crate) fn tracked_ancestors_at_depth(
    listed: &[u8],
    depth: usize,
) -> std::collections::HashSet<PathBuf> {
    use std::os::unix::ffi::OsStrExt;

    let mut prefixes: std::collections::HashSet<&[u8]> = std::collections::HashSet::new();
    let mut ancestors = std::collections::HashSet::new();
    for entry in listed.split(|byte| *byte == 0) {
        if entry.is_empty() || depth == 0 {
            continue;
        }
        if let Some(prefix) = normal_ancestor_prefix(entry, depth) {
            if prefixes.insert(prefix) {
                ancestors.insert(PathBuf::from(std::ffi::OsStr::from_bytes(prefix)));
            }
        } else {
            let path = Path::new(std::ffi::OsStr::from_bytes(entry));
            if path.components().count() > depth {
                ancestors.insert(path.components().take(depth).collect::<PathBuf>());
            }
        }
    }
    ancestors
}

/// Returns the byte prefix of the first `depth` normal segments when `entry`
/// is strictly relative, has more than `depth` segments, and contains no empty,
/// `.`, or `..` segments.
fn normal_ancestor_prefix(entry: &[u8], depth: usize) -> Option<&[u8]> {
    if entry.starts_with(b"/") {
        return None;
    }
    let mut seen = 0usize;
    let mut start = 0usize;
    let mut cut = None;
    for (index, &byte) in entry.iter().enumerate() {
        if byte == b'/' {
            let segment = &entry[start..index];
            if segment.is_empty() || segment == b"." || segment == b".." {
                return None;
            }
            seen += 1;
            if seen == depth {
                cut = Some(index);
            }
            start = index + 1;
        }
    }
    let last = &entry[start..];
    if last.is_empty() || last == b"." || last == b".." {
        return None;
    }
    seen += 1;
    if seen > depth {
        cut.map(|end| &entry[..end])
    } else {
        None
    }
}

/// One `git log -1` against a repository that may be hostile.
fn hardened_git_log(root: &Path, git: &str, format: &[&str]) -> Result<String> {
    let mut command = hardened_git_pinned(root, git)?;
    command
        .env("TZ", "UTC0")
        // Signature display runs the repository's `gpg.program`.
        .args([
            "-c",
            "log.showSignature=false",
            "log",
            "--no-show-signature",
            "-1",
        ])
        .args(format);
    let dates = hardened_output(command, || {
        format!("Git activity check failed for {}", root.display())
    })?;
    let text = String::from_utf8(dates).context("Git returned a non-UTF-8 date")?;
    Ok(text.trim().to_string())
}

/// The stdout of a hardened query. A failure names what failed and Git's own
/// first line of explanation, so a refusal it causes can be diagnosed.
fn hardened_output(mut command: Command, failure: impl Fn() -> String) -> Result<Vec<u8>> {
    let output = command
        .output_within(QUERY_TIMEOUT)
        .with_context(|| format!("{}: cannot run Git", failure()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        match stderr.lines().map(str::trim).find(|line| !line.is_empty()) {
            Some(reason) => anyhow::bail!("{}: {reason}", failure()),
            None => anyhow::bail!("{}", failure()),
        }
    }
    Ok(output.stdout)
}

/// `git worktree list --porcelain -z` for the repository holding `repo`,
/// through the hardened invocation. Every path it lists is the repository's
/// own data, not a fact about the disk.
pub(crate) fn worktree_listing(repo: &Path) -> Result<Vec<u8>> {
    let mut command = hardened_git_pinned(repo, "git")?;
    command.args(["worktree", "list", "--porcelain", "-z"]);
    hardened_output(command, || {
        format!("cannot list the worktrees of {}", repo.display())
    })
}

/// How many commits `worktree`'s HEAD reaches that no branch, tag or
/// remote-tracking branch does. Removing a detached worktree drops its HEAD
/// and reflog, leaving those commits unreferenced unless another worktree or
/// custom ref holds them, and Git does not warn. References kept per worktree
/// (`refs/bisect`, `refs/worktree`) go with it too, so they do not count as a
/// holder.
pub(crate) fn commits_on_no_branch(worktree: &Path) -> Result<u64> {
    let failure = || {
        format!(
            "cannot tell whether a branch holds the commits of {}",
            worktree.display()
        )
    };
    let mut command = hardened_git_pinned(worktree, "git")?;
    // The final `--` keeps a file named `HEAD` from reading as the revision.
    command.args([
        "rev-list",
        "--count",
        "HEAD",
        "--not",
        "--branches",
        "--tags",
        "--remotes",
        "--",
    ]);
    let counted = hardened_output(command, failure)?;
    std::str::from_utf8(&counted)
        .ok()
        .and_then(|count| count.trim_end().parse().ok())
        .with_context(failure)
}

/// Number of dirty paths (staged, unstaged, or untracked) in `worktree`.
///
/// `git status` hashes a modified file through any content filter an
/// attribute selects and the configuration defines, and the repository's
/// configuration and `info/attributes` can change while devtrim reads them, so
/// no list of keys read beforehand can neutralize them all. The worktree side
/// therefore runs through [`isolated_git_dir`], a Git directory devtrim owns
/// whose only configuration is the one it wrote: Git reads the repository's
/// index (`GIT_INDEX_FILE`) and its `info/exclude` as data, never its config or
/// attributes, so no filter or driver a repository names can be selected. That
/// directory's HEAD is unborn, so the staged side comes from the repository
/// itself through `diff-index --cached`, which compares the index with HEAD's
/// tree and never converts file content. Both run with `--no-optional-locks`
/// through `hardened_git`, so the index on disk is never refreshed, and skip
/// submodules.
#[cfg(test)]
pub(crate) fn worktree_dirty_count(worktree: &Path) -> Result<usize> {
    worktree_dirty_count_with_budget(worktree, None)
}

pub(crate) fn worktree_dirty_count_with_budget(
    worktree: &Path,
    budget: Option<&crate::safety::WorkerBudget>,
) -> Result<usize> {
    use std::ffi::{OsStr, OsString};

    if !has_git_marker(worktree)? {
        anyhow::bail!("not a Git worktree: {}", worktree.display());
    }
    let dot_git = worktree.join(".git");
    let dot_git_metadata = std::fs::symlink_metadata(&dot_git)
        .with_context(|| format!("cannot inspect Git marker {}", dot_git.display()))?;
    if !dot_git_metadata.is_dir() && !dot_git_metadata.is_file() {
        anyhow::bail!("refusing non-regular Git marker {}", dot_git.display());
    }
    let pinned = |command: &mut Command| {
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .arg("--git-dir")
            .arg(&dot_git)
            .arg("--work-tree")
            .arg(worktree);
    };
    // Paths and the object format only: `rev-parse` converts no content.
    let mut locate = hardened_git(worktree, "git")?;
    pinned(&mut locate);
    locate.args([
        "rev-parse",
        "--path-format=absolute",
        "--show-object-format",
        "--git-path",
        "index",
        "--git-path",
        "info/exclude",
    ]);
    let located = hardened_output(locate, || {
        format!("cannot locate the Git index of {}", worktree.display())
    })?;
    let located = located.strip_suffix(b"\n").unwrap_or(&located);
    let [format, index, exclude] = located.split(|byte| *byte == b'\n').collect::<Vec<_>>()[..]
    else {
        anyhow::bail!("unexpected Git paths for {}", worktree.display());
    };
    let sha256 = match format {
        b"sha1" => false,
        b"sha256" => true,
        _ => anyhow::bail!("unknown Git object format for {}", worktree.display()),
    };
    let (index, exclude) = (
        Path::new(OsStr::from_bytes(index)),
        Path::new(OsStr::from_bytes(exclude)),
    );
    if !index.is_absolute() || !exclude.is_absolute() {
        anyhow::bail!("Git named a relative index for {}", worktree.display());
    }
    let empty_tree = if sha256 {
        "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321"
    } else {
        "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
    };

    // Snapshot the index file identity before and after running `status` and
    // `diff-index --cached` concurrently so a concurrent `git add` or
    // `git reset` cannot split a dirty file across the two probes and report
    // zero changes.
    #[derive(PartialEq, Eq)]
    struct IndexStamp {
        dev: u64,
        ino: u64,
        len: u64,
        mtime: i64,
        mtime_nsec: i64,
        ctime: i64,
        ctime_nsec: i64,
    }
    let index_stamp = |path: &Path| -> Result<Option<IndexStamp>> {
        use std::os::unix::fs::MetadataExt as _;

        match std::fs::symlink_metadata(path) {
            Ok(metadata) => Ok(Some(IndexStamp {
                dev: metadata.dev(),
                ino: metadata.ino(),
                len: metadata.len(),
                mtime: metadata.mtime(),
                mtime_nsec: metadata.mtime_nsec(),
                ctime: metadata.ctime(),
                ctime_nsec: metadata.ctime_nsec(),
            })),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => {
                Err(error).with_context(|| format!("cannot inspect Git index {}", path.display()))
            }
        }
    };
    let stamp_before = index_stamp(index)?;

    let run_diff_index = || -> Result<std::process::Output> {
        let mut diff_index = hardened_git(worktree, "git")?;
        pinned(&mut diff_index);
        diff_index.env("GIT_INDEX_FILE", index);
        diff_index.args([
            "diff-index",
            "--cached",
            "--name-only",
            "-z",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "HEAD^{commit}",
            "--",
        ]);
        diff_index
            .output_within(QUERY_TIMEOUT)
            .with_context(|| format!("cannot compare the index of {}", worktree.display()))
    };
    let run_status = || -> Result<Vec<u8>> {
        let mut status = hardened_git(worktree, "git")?;
        status
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_INDEX_FILE", index)
            .arg("--git-dir")
            .arg(isolated_git_dir(&std::env::temp_dir(), sha256)?)
            .arg("--work-tree")
            .arg(worktree)
            .arg("--attr-source")
            .arg(empty_tree)
            .arg("-c")
            .arg("core.attributesFile=/dev/null")
            .arg("-c")
            .arg({
                let mut setting = OsString::from("core.excludesFile=");
                setting.push(exclude);
                setting
            })
            .args([
                "status",
                "--porcelain=v1",
                "--branch",
                "-z",
                "--untracked-files=normal",
                "--ignore-submodules=all",
            ]);
        hardened_output(status, || {
            format!("cannot check working-tree status of {}", worktree.display())
        })
    };

    let permit = budget.map(|b| b.acquire(1));
    let spawn_parallel = permit.as_ref().is_none_or(|p| p.count() > 0);
    let (listed_result, staged_result) = if spawn_parallel {
        std::thread::scope(|scope| {
            let staged_handle = scope.spawn(run_diff_index);
            let listed_result = run_status();
            let staged_result = staged_handle
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Git diff-index thread panicked")));
            (listed_result, staged_result)
        })
    } else {
        drop(permit);
        (run_status(), run_diff_index())
    };

    let stamp_after = index_stamp(index)?;
    let listed = listed_result?;
    let entries = parse_porcelain_status(&listed)
        .with_context(|| format!("invalid Git status output for {}", worktree.display()))?;

    // Against the isolated directory's unborn HEAD every tracked path reads
    // staged, so only the worktree column and untracked paths count from it.
    let mut dirty: std::collections::BTreeSet<&[u8]> = entries
        .iter()
        .filter(|entry| entry.worktree != b' ')
        .map(|entry| entry.path)
        .collect();
    let staged = staged_result?;
    if staged.status.success() {
        dirty.extend(
            staged
                .stdout
                .split(|byte| *byte == 0)
                .filter(|path| !path.is_empty()),
        );
    } else if unborn_branch(worktree) {
        // No commit yet: everything the index holds is staged. A HEAD that
        // fails to resolve for any other reason (a branch naming a missing
        // commit or non-commit object) is damage, and the count refuses.
        dirty.extend(
            entries
                .iter()
                .filter(|entry| entry.index != b' ' && entry.index != b'?')
                .map(|entry| entry.path),
        );
    } else {
        let stderr = String::from_utf8_lossy(&staged.stderr);
        match stderr.lines().map(str::trim).find(|line| !line.is_empty()) {
            Some(reason) => {
                anyhow::bail!(
                    "cannot compare the index of {}: {reason}",
                    worktree.display()
                );
            }
            None => anyhow::bail!("cannot read HEAD of {}", worktree.display()),
        }
    }
    if stamp_before != stamp_after {
        anyhow::bail!(
            "Git index changed while checking worktree status of {}",
            worktree.display()
        );
    }
    Ok(dirty.len())
}

/// A Git directory devtrim owns, holding only the configuration it writes
/// here, an unborn HEAD, and empty `refs` and `objects`: `git status` run
/// through it reads no repository's config, hooks or attributes. It lives in
/// the per-user temporary folder, is created once per object format and kept,
/// and is refused unless every part of it belongs to the current user, no one
/// else may write to it, and it holds exactly those four entries. Its folder
/// must belong to the current user with no group or other write, and every
/// folder above it to that user or root, writable by others only when sticky,
/// so no other account can create, rename or replace any part of it, and no
/// ACL may grant access there either. That folder chain is judged in full
/// before anything is created, and the probe's own parts again after. Every
/// folder must also be on a volume that enforces ownership: on one mounted
/// with ownership ignored every file reads as the current user's, and none of
/// those checks says anything.
fn isolated_git_dir(base: &Path, sha256: bool) -> Result<PathBuf> {
    use std::io::Write as _;
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};

    let uid = rustix::process::getuid().as_raw();
    let base = base
        .canonicalize()
        .with_context(|| format!("cannot resolve {}", base.display()))?;
    // Keep probe parent paths free of newlines so diagnostics stay unambiguous
    // and consistent across ACL inspection paths.
    if base.as_os_str().as_bytes().contains(&b'\n') {
        anyhow::bail!(
            "refusing Git probe parent {}: its name holds a newline",
            base.display()
        );
    }
    for (depth, folder) in base.ancestors().enumerate() {
        if ignores_ownership(folder)? {
            anyhow::bail!(
                "refusing Git probe parent {}: its volume ignores ownership",
                folder.display()
            );
        }
        let metadata = std::fs::symlink_metadata(folder)
            .with_context(|| format!("cannot inspect {}", folder.display()))?;
        let others_write = metadata.mode() & 0o022 != 0;
        let trusted = if depth == 0 {
            metadata.is_dir() && metadata.uid() == uid && !others_write
        } else {
            metadata.is_dir()
                && (metadata.uid() == uid || metadata.uid() == 0)
                && (!others_write || metadata.mode() & 0o1000 != 0)
        };
        if !trusted {
            anyhow::bail!(
                "refusing Git probe parent {}: another account could change it",
                folder.display()
            );
        }
    }
    refuse_acl_grants(base.ancestors(), &base)?;
    // Serialize creation/reuse across parallel worktree workers so one thread
    // never observes HEAD/config created before the writer finishes write_all.
    static ISOLATED_GIT_DIR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = ISOLATED_GIT_DIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let format = if sha256 { "sha256" } else { "sha1" };
    let dir = base.join(format!("devtrim-git-probe-{uid}-{format}"));
    let config: &[u8] = if sha256 {
        b"[core]\n\trepositoryformatversion = 1\n\tbare = false\n[extensions]\n\tobjectformat = sha256\n"
    } else {
        b"[core]\n\trepositoryformatversion = 0\n\tbare = false\n"
    };
    let owned = |path: &Path, directory: bool| -> Result<()> {
        let metadata = std::fs::symlink_metadata(path)
            .with_context(|| format!("cannot inspect {}", path.display()))?;
        let kind = if directory {
            metadata.is_dir()
        } else {
            metadata.is_file()
        };
        if !kind || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
            anyhow::bail!("refusing Git probe directory part {}", path.display());
        }
        Ok(())
    };
    for part in [dir.clone(), dir.join("refs"), dir.join("objects")] {
        match std::fs::DirBuilder::new().mode(0o700).create(&part) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(error).with_context(|| format!("cannot create {}", part.display()));
            }
        }
        owned(&part, true)?;
        // A probe left by an earlier run is reused, so its own ACL is read
        // before anything is created inside it.
        refuse_acl_grants([part.as_path()], &dir)?;
    }
    for (leaf, expected) in [
        ("HEAD", &b"ref: refs/heads/devtrim-unborn\n"[..]),
        ("config", config),
    ] {
        let path = dir.join(leaf);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc_nofollow())
            .open(&path)
        {
            Ok(mut file) => file
                .write_all(expected)
                .with_context(|| format!("cannot write {}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(error).with_context(|| format!("cannot create {}", path.display()));
            }
        }
        owned(&path, false)?;
        refuse_acl_grants([path.as_path()], &dir)?;
        let found =
            std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
        if found != expected {
            anyhow::bail!(
                "refusing Git probe file {} with unexpected content",
                path.display()
            );
        }
    }
    // Git would read attributes and excludes from `info`, packed references
    // and alternates from their own files: anything devtrim did not write.
    let entries = |folder: &Path| -> Result<Vec<std::ffi::OsString>> {
        let mut names = std::fs::read_dir(folder)
            .with_context(|| format!("cannot list {}", folder.display()))?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<std::io::Result<Vec<_>>>()
            .with_context(|| format!("cannot list {}", folder.display()))?;
        names.sort();
        Ok(names)
    };
    if entries(&dir)? != ["HEAD", "config", "objects", "refs"]
        || !entries(&dir.join("objects"))?.is_empty()
        || !entries(&dir.join("refs"))?.is_empty()
    {
        anyhow::bail!(
            "refusing Git probe directory {} holding entries devtrim did not write",
            dir.display()
        );
    }
    // The chain is read again with the probe's own parts, in case it changed
    // while they were created.
    let parts = ["HEAD", "config", "objects", "refs"].map(|part| dir.join(part));
    let probe_parts = parts.iter().map(PathBuf::as_path).chain([dir.as_path()]);
    refuse_acl_grants(probe_parts.chain(base.ancestors()), &dir)?;
    Ok(dir)
}

/// Refuses when an ACL on any of `paths` grants access. Mode bits are not the
/// whole story on macOS: an ACL `allow` entry can let another account write to
/// or replace a folder its mode denies. Inspection runs in-process via
/// `crates/apfs-size::path_has_acl_allow` (`acl_get_fd_np` with identity-checked
/// `acl_get_link_np` fallback); a `deny` entry, such as the home folder's own
/// `group:everyone deny delete`, only narrows access and is accepted.
fn refuse_acl_grants<'a>(paths: impl IntoIterator<Item = &'a Path>, probe: &Path) -> Result<()> {
    refuse_path_acl_grants(paths, probe, "Git probe directory")
}

/// Refuses when an ACL on the open descriptor `fd` grants access (`allow` entry).
pub(super) fn refuse_fd_acl_grants<Fd: std::os::fd::AsFd>(
    fd: Fd,
    subject: &Path,
    label: &str,
) -> Result<()> {
    if apfs_size::fd_has_acl_allow(fd)
        .with_context(|| format!("cannot read the ACLs of {}", subject.display()))?
    {
        anyhow::bail!(
            "refusing {label} {}: an ACL lets another account change it",
            subject.display()
        );
    }
    Ok(())
}

/// Refuses when an ACL on any of `paths` grants access (`allow` entry).
/// Inspects each path in-process without following a final symlink.
pub(super) fn refuse_path_acl_grants<'a>(
    paths: impl IntoIterator<Item = &'a Path>,
    subject: &Path,
    label: &str,
) -> Result<()> {
    for path in paths {
        if apfs_size::path_has_acl_allow(path)
            .with_context(|| format!("cannot read the ACLs of {}", subject.display()))?
        {
            anyhow::bail!(
                "refusing {label} {}: an ACL lets another account change it",
                subject.display()
            );
        }
    }
    Ok(())
}

/// Whether the volume holding `path` was mounted with ownership ignored
/// (`MNT_IGNORE_OWNERSHIP`, `0x00200000` in macOS `<sys/mount.h>`, which
/// Finder's "Ignore ownership on this volume" and `hdiutil attach -owners off`
/// set): there every file reads as owned by the current user.
pub(super) fn ignores_ownership(path: &Path) -> Result<bool> {
    const MNT_IGNORE_OWNERSHIP: u32 = 0x0020_0000;
    let stats = rustix::fs::statfs(path)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot read the volume of {}", path.display()))?;
    Ok(stats.f_flags & MNT_IGNORE_OWNERSHIP != 0)
}

pub(super) fn fd_ignores_ownership<Fd: rustix::fd::AsFd>(fd: Fd, label: &str) -> Result<bool> {
    const MNT_IGNORE_OWNERSHIP: u32 = 0x0020_0000;
    let stats = rustix::fs::fstatfs(fd)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot read the volume of {label}"))?;
    Ok(stats.f_flags & MNT_IGNORE_OWNERSHIP != 0)
}

/// `O_NOFOLLOW` for [`std::os::unix::fs::OpenOptionsExt::custom_flags`].
fn libc_nofollow() -> i32 {
    rustix::fs::OFlags::NOFOLLOW.bits() as i32
}

/// One `git status --porcelain=v1 -z` record: its two status columns and path.
struct StatusEntry<'a> {
    index: u8,
    worktree: u8,
    path: &'a [u8],
}

/// Parses NUL-delimited `git status --porcelain=v1 --branch -z` records; a
/// rename or copy carries its original path as a second field, which is
/// consumed. Git opens the listing with `## <branch>` whatever the worktree
/// holds, so an answer without it is a failed probe, never a clean worktree.
fn parse_porcelain_status(output: &[u8]) -> Result<Vec<StatusEntry<'_>>> {
    let Some(records) = output.strip_suffix(b"\0") else {
        anyhow::bail!("porcelain status output did not end with a NUL");
    };
    let mut entries = Vec::new();
    let mut fields = records.split(|byte| *byte == 0);
    if !fields.next().is_some_and(|header| {
        header
            .strip_prefix(b"## ")
            .is_some_and(|branch| !branch.is_empty())
    }) {
        anyhow::bail!("porcelain status output did not start with its branch header");
    }
    while let Some(entry) = fields.next() {
        if entry.len() < 4 || entry[2] != b' ' {
            anyhow::bail!("malformed porcelain status entry");
        }
        entries.push(StatusEntry {
            index: entry[0],
            worktree: entry[1],
            path: &entry[3..],
        });
        if matches!(entry[0], b'R' | b'C') || matches!(entry[1], b'R' | b'C') {
            let Some(original) = fields.next() else {
                anyhow::bail!("truncated rename or copy entry in porcelain status");
            };
            if original.is_empty() {
                anyhow::bail!("empty original path in porcelain status");
            }
        }
    }
    Ok(entries)
}

#[cfg(any(fuzzing, test))]
pub(crate) fn parse_porcelain_status_count(output: &[u8]) -> Result<usize> {
    parse_porcelain_status(output).map(|entries| entries.len())
}

/// The absolute common directory (`.git` of the main worktree) of the
/// repository holding `repo`.
pub(crate) fn git_common_dir(repo: &Path) -> Result<PathBuf> {
    let mut command = hardened_git_pinned(repo, "git")?;
    command.args(["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    let mut listed = hardened_output(command, || {
        format!("cannot find the Git directory of {}", repo.display())
    })?;
    if listed.last() == Some(&b'\n') {
        listed.pop();
    }
    if !listed.starts_with(b"/") {
        anyhow::bail!(
            "Git named no absolute common directory for {}",
            repo.display()
        );
    }
    Ok(PathBuf::from(std::ffi::OsString::from_vec(listed)))
}

/// Whether Git ignores `relative` in the repository at `repo`
/// (`check-ignore` exits 0 for ignored, 1 for not ignored; anything else is a
/// failure, never an answer).
pub(crate) fn ignores_path(repo: &Path, relative: &str) -> Result<bool> {
    let mut command = hardened_git_pinned(repo, "git")?;
    command.args(["check-ignore", "-q", "--", relative]);
    let output = command
        .output_within(QUERY_TIMEOUT)
        .with_context(|| format!("cannot run Git in {}", repo.display()))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let reason = stderr.lines().map(str::trim).find(|line| !line.is_empty());
            anyhow::bail!(
                "cannot tell whether Git ignores {relative} in {}{}",
                repo.display(),
                reason
                    .map(|reason| format!(": {reason}"))
                    .unwrap_or_default()
            )
        }
    }
}

fn iso_date(date: &str, root: &Path) -> Result<String> {
    if date.len() != 10
        || !date.chars().enumerate().all(|(index, character)| {
            if index == 4 || index == 7 {
                character == '-'
            } else {
                character.is_ascii_digit()
            }
        })
    {
        anyhow::bail!(
            "Git returned an invalid activity date for {}",
            root.display()
        );
    }
    Ok(date.to_string())
}

pub(crate) fn iso_days_ago(days: u32) -> String {
    iso_from_epoch_days(unix_secs().saturating_sub(u64::from(days) * 86_400) / 86_400)
}

pub(crate) fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub(crate) fn iso_from_epoch_days(days: u64) -> String {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

/// "the last N days", as the activity window reads in skip notes, with where
/// to change it: a window nobody can see reads as an arbitrary refusal.
pub(crate) fn activity_window(days: u32) -> String {
    let window = if days == 1 {
        "the last day".to_owned()
    } else {
        format!("the last {days} days")
    };
    format!(
        "{window} (active_days in {})",
        crate::safety::CONFIG_DISPLAY_PATH
    )
}

/// Repositories named in a skip note, so the operator knows where to act: the
/// first three by path, then how many more.
pub(crate) fn listed_repositories(repos: &[PathBuf]) -> String {
    let mut named = repos
        .iter()
        .take(3)
        .map(|repo| repo.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    if repos.len() > 3 {
        named.push_str(&format!(" and {} more", repos.len() - 3));
    }
    named
}

pub(crate) const MAX_GIT_POINTER_BYTES: u64 = 4096;

/// Reads a Git pointer file (`.git` or `commondir`) without following symlinks
/// or blocking on non-regular files, checking the already-open descriptor and
/// refusing files larger than `MAX_GIT_POINTER_BYTES`. Returns `Ok(None)` when
/// the path is absent, a symlink, or not a regular file.
pub(crate) fn read_bounded_pointer(path: &Path) -> Result<Option<Vec<u8>>> {
    use rustix::fs::{Mode, OFlags, open};

    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let descriptor = match open(path, flags, Mode::empty()) {
        Ok(descriptor) => descriptor,
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR | rustix::io::Errno::LOOP) => {
            return Ok(None);
        }
        Err(errno) => {
            return Err(std::io::Error::from(errno))
                .with_context(|| format!("cannot read {}", path.display()));
        }
    };
    read_bounded_pointer_file(std::fs::File::from(descriptor), path)
}

/// Same as `read_bounded_pointer`, opened relative to an already-open directory
/// descriptor via `openat` so ancestor components cannot be swapped between
/// containment validation and the read.
pub(crate) fn read_bounded_pointer_at(
    directory: &std::fs::File,
    name: &str,
    display_path: &Path,
) -> Result<Option<Vec<u8>>> {
    use rustix::fs::{Mode, OFlags, openat};

    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let descriptor = match openat(directory, name, flags, Mode::empty()) {
        Ok(descriptor) => descriptor,
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR | rustix::io::Errno::LOOP) => {
            return Ok(None);
        }
        Err(errno) => {
            return Err(std::io::Error::from(errno))
                .with_context(|| format!("cannot read {}", display_path.display()));
        }
    };
    read_bounded_pointer_file(std::fs::File::from(descriptor), display_path)
}

fn read_bounded_pointer_file(file: std::fs::File, display_path: &Path) -> Result<Option<Vec<u8>>> {
    use std::io::Read as _;

    let metadata = file
        .metadata()
        .with_context(|| format!("cannot inspect {}", display_path.display()))?;
    if !metadata.is_file() {
        return Ok(None);
    }
    let mut buffer = Vec::new();
    file.take(MAX_GIT_POINTER_BYTES + 1)
        .read_to_end(&mut buffer)
        .with_context(|| format!("cannot read {}", display_path.display()))?;
    if buffer.len() as u64 > MAX_GIT_POINTER_BYTES {
        anyhow::bail!(
            "Git pointer {} exceeds {MAX_GIT_POINTER_BYTES} bytes",
            display_path.display()
        );
    }
    Ok(Some(buffer))
}

/// Whether `repo` is a linked worktree whose repository is gone: its `.git` is
/// a regular file naming a `gitdir` that no longer exists. Git fails every
/// query there, so the scanners leave such a worktree out and name it, rather
/// than let one orphan — common under `~/.codex/worktrees` once a repository
/// is deleted — fail the whole category. Nothing in it is offered; apply would
/// refuse it anyway, because its activity cannot be read. Any other shape is
/// not an orphan and goes to Git as before.
pub(crate) fn orphaned_worktree(repo: &Path) -> Result<bool> {
    let marker = repo.join(".git");
    // Anything Git would reject is not an orphan: it goes to Git, which
    // refuses it.
    let Some(bytes) = read_bounded_pointer(&marker)? else {
        return Ok(false);
    };
    let Some(target) = gitfile_target(&bytes) else {
        return Ok(false);
    };
    match std::fs::symlink_metadata(repo.join(target)) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error)
            .with_context(|| format!("cannot inspect the gitdir named by {}", marker.display())),
    }
}

/// The path a `.git` file names, read as Git reads it (git v2.51.0
/// `setup.c` `read_gitfile_gently`): the exact prefix `gitdir: `, then every
/// byte but trailing CR and LF, so a path holding a newline or ending in a
/// space is read whole. `None` when the prefix is missing or nothing follows.
/// A relative path is relative to the folder holding the `.git` file.
pub(crate) fn gitfile_target(bytes: &[u8]) -> Option<&std::ffi::OsStr> {
    let mut target = bytes.strip_prefix(b"gitdir: ")?;
    while let [rest @ .., b'\n' | b'\r'] = target {
        target = rest;
    }
    (!target.is_empty()).then(|| std::ffi::OsStr::from_bytes(target))
}

/// Whether `repo` is a new repository: on an unborn branch (Git glossary:
/// HEAD names a branch that has no commit yet) and holding no commit object
/// — `git init` before the first commit. The activity query fails there, so
/// the scanners leave such a repository out and name it instead of failing
/// the category; they ask only after that query has failed, so no repository
/// pays for it.
///
/// No commit object may exist (`cat-file --batch-all-objects`, which also
/// lists alternate stores): a repository without one has no history to
/// judge, whatever its references say, while files staged with `git add`
/// before the first commit are only blobs. The listing must also finish
/// without a complaint: Git skips an object folder or pack it cannot read,
/// says so on stderr, and still exits 0, so a silent omission would read as
/// no history. A branch turned into a dangling symbolic reference, a file
/// holding an object ID where the loose-ref folder was, and an orphan
/// checkout beside other branches all keep their commits and their error. Three more answers keep a damaged repository an error
/// rather than a new one. HEAD is symbolic (`symbolic-ref -q HEAD`), so a
/// detached HEAD naming a missing commit is not new. Git finds the reference
/// storage sound (`refs verify`, Git 2.47 and later): a loose-ref folder that
/// became a junk file is damage, although Git's own `log` calls it "no
/// commits yet". And no references exist (`for-each-ref` succeeds with empty
/// output; with `--count` it looks up only the ones it prints, and any
/// existing reference means the repository is not new). Any other answer, or a
/// Git that cannot run or lacks `refs verify`, is not new: the original failure
/// then stands.
pub(crate) fn unborn_branch(repo: &Path) -> bool {
    let git_output = |arguments: &[&str]| {
        let mut command = hardened_git_pinned(repo, "git").ok()?;
        command.args(arguments);
        command.output_within(QUERY_TIMEOUT).ok()
    };
    git_output(&["symbolic-ref", "-q", "HEAD"]).is_some_and(|symbolic| symbolic.status.success())
        && git_output(&["refs", "verify"]).is_some_and(|verified| verified.status.success())
        && git_output(&["for-each-ref"])
            .is_some_and(|references| references.status.success() && references.stdout.is_empty())
        && git_output(&[
            "cat-file",
            "--batch-all-objects",
            "--unordered",
            "--batch-check=%(objecttype)",
        ])
        .is_some_and(|listed| {
            listed.status.success() && listed.stderr.is_empty() && holds_no_commit(&listed.stdout)
        })
}

/// Whether a `cat-file --batch-all-objects --batch-check=%(objecttype)`
/// listing holds no commit: every line names an object type, none of them
/// `commit`. Git prints types untranslated; anything else proves nothing.
fn holds_no_commit(listing: &[u8]) -> bool {
    let Ok(listing) = std::str::from_utf8(listing) else {
        return false;
    };
    listing
        .lines()
        .all(|kind| matches!(kind, "blob" | "tree" | "tag"))
}

/// A folder a project walk could not read, and why. Like a scan root that
/// cannot be read, it bounds where the scan looked, never what may go: nothing
/// in it is offered, and the scan says so.
#[derive(Clone)]
pub(crate) struct UnreadFolder {
    pub(crate) path: PathBuf,
    pub(crate) reason: String,
}

impl UnreadFolder {
    pub(crate) fn new(path: &Path, error: &anyhow::Error) -> Self {
        Self {
            path: path.to_path_buf(),
            reason: error.root_cause().to_string(),
        }
    }

    pub(crate) fn from_walk(error: &walkdir::Error) -> Self {
        let reason = error
            .io_error()
            .map_or_else(|| error.to_string(), ToString::to_string);
        Self {
            path: error.path().map(Path::to_path_buf).unwrap_or_default(),
            reason,
        }
    }
}

/// The error finding for folders a project walk could not read: the scan did
/// not look inside them, so nothing in them is offered, and the run reports
/// it (`CODING_STANDARDS.md` S8) rather than present a shorter plan as a clean
/// one. It names the first three with their reasons, then how many more.
pub(crate) fn unread_folders_finding(subject: &str, folders: &[UnreadFolder]) -> Finding {
    let mut named = folders
        .iter()
        .take(3)
        .map(|folder| format!("{} ({})", folder.path.display(), folder.reason))
        .collect::<Vec<_>>()
        .join(", ");
    if folders.len() > 3 {
        named.push_str(&format!(" and {} more", folders.len() - 3));
    }
    error_finding(
        format!("{subject}: unreadable folders"),
        format!(
            "{} folder(s) could not be read while looking for {subject}, so nothing in them is offered: {named}",
            folders.len()
        ),
    )
}

/// The error finding for something a scan found but could not judge: the
/// repository or candidate at `path` offers nothing, while the rest of the
/// category is judged as usual.
pub(crate) fn unjudged_finding(subject: &str, path: &Path, error: &anyhow::Error) -> Finding {
    error_finding(
        format!("{subject} not judged"),
        format!("cannot judge {subject} in {}: {error:#}", path.display()),
    )
}

/// A finding that offers nothing and carries no target; its `scan_error`
/// makes the run report failure.
pub(crate) fn error_finding(label: String, message: String) -> Finding {
    Finding::new(label, None, 0, &message, 5, Action::Info).with_scan_error(message)
}

/// Whether a build process works in `repo`: its working directory is `repo` or
/// lies below it, or `repo` is a submodule and the build works anywhere in its
/// superproject outside the repositories nested there, since the
/// superproject's build reads the installs of the submodules it records. With
/// no build process there is nothing to ask; a repository or superproject that
/// cannot be read is an error for that repository, never a busy build.
pub(crate) fn repo_has_active_build(
    repo: &Path,
    process_cwds: &[Held],
    home: &Path,
) -> Result<bool> {
    if process_cwds.is_empty() {
        return Ok(false);
    }
    if !inside(process_cwds, repo)?.is_empty() {
        return Ok(true);
    }
    // Up through each superproject that records the repository below it as a
    // submodule, to the first that does not; a build working on any of them
    // reads what that superproject records.
    let mut submodule = repo.to_path_buf();
    while let Some(superproject) = owning_repo(&submodule, home)? {
        if !records_submodule(&superproject, &submodule)? {
            break;
        }
        // A worktree kept in an ignored folder is its own project. A folder
        // whose Git marker cannot be read counts as no repository, so the
        // build still counts.
        let nested = |place: &Path| {
            let below = place
                .ancestors()
                .filter(|folder| !folder.as_os_str().is_empty());
            let mut below = below.map(|folder| superproject.join(folder));
            below.any(|folder| matches!(has_git_marker(&folder), Ok(true)))
        };
        let places = inside(process_cwds, &superproject)?;
        if !places.into_iter().all(nested) {
            return Ok(true);
        }
        submodule = superproject;
    }
    Ok(false)
}

/// Whether `superproject`'s index records `submodule`, a folder inside it, as
/// a submodule: a gitlink (mode `160000`) whose path on the volume resolves to
/// `submodule`'s `(dev, ino)` identity. Matching by identity handles case- and
/// Unicode-folded APFS spellings without letting a nested gitlink under
/// `submodule` match `submodule` itself. A nested repository it does not record
/// — a worktree kept in an ignored folder, a clone inside a checkout — is its
/// own project, which a build in the outer one does not read.
fn records_submodule(superproject: &Path, submodule: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt as _;

    let wanted = std::fs::symlink_metadata(submodule)
        .with_context(|| format!("cannot inspect submodule {}", submodule.display()))?;
    let wanted_identity = (wanted.dev(), wanted.ino());
    let mut command = hardened_git_pinned(superproject, "git")?;
    command.args(["ls-files", "--stage", "-z"]);
    let listed = hardened_output(command, || {
        format!("Git submodule check failed for {}", superproject.display())
    })?;
    for entry in listed.split(|byte| *byte == 0) {
        let Some(rest) = entry.strip_prefix(b"160000 ") else {
            continue;
        };
        let Some(tab) = rest.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let entry_path = Path::new(std::ffi::OsStr::from_bytes(&rest[tab + 1..]));
        let candidate = superproject.join(entry_path);
        match std::fs::symlink_metadata(&candidate) {
            Ok(metadata) if (metadata.dev(), metadata.ino()) == wanted_identity => {
                return Ok(true);
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("cannot inspect recorded submodule {}", candidate.display())
                });
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_never_gets_a_path_entry_naming_the_scanned_repository() {
        let path_of = |path: &str| {
            let mut command = Command::new("git");
            confine_git_path(&mut command, Some(std::ffi::OsStr::new(path))).unwrap();
            command
                .get_envs()
                .find(|(key, _)| *key == "PATH")
                .map(|(_, value)| value.map(std::ffi::OsStr::to_owned))
        };
        assert_eq!(
            path_of("/usr/bin:node_modules/.bin::/bin"),
            Some(Some("/usr/bin:/bin".into()))
        );
        // Removed, never empty: Git would make an empty one `<exec-path>:`,
        // whose last entry is the scanned repository.
        for relative in ["", ":", "node_modules/.bin", ".:bin"] {
            assert_eq!(
                path_of(relative),
                Some(None),
                "PV git/no-absolute-path: PATH={relative:?} reached Git"
            );
        }
        let mut inherited = Command::new("git");
        confine_git_path(&mut inherited, None).unwrap();
        assert_eq!(inherited.get_envs().count(), 0, "an unset PATH stays unset");
    }

    #[test]
    fn git_never_reads_configuration_a_relative_setting_names() {
        let envs = |value: &str| {
            let mut command = Command::new("git");
            confine_git_config(&mut command, |_| Some(value.into()));
            let mut pairs: Vec<(String, Option<String>)> = command
                .get_envs()
                .map(|(key, entry)| {
                    (
                        key.to_string_lossy().into_owned(),
                        entry.map(|value| value.to_string_lossy().into_owned()),
                    )
                })
                .collect();
            pairs.sort();
            pairs
        };
        for relative in ["evil.cfg", "", "./xdg"] {
            assert_eq!(
                envs(relative),
                [
                    (
                        "GIT_CONFIG_GLOBAL".to_string(),
                        Some("/dev/null".to_string())
                    ),
                    (
                        "GIT_CONFIG_SYSTEM".to_string(),
                        Some("/dev/null".to_string())
                    ),
                    ("HOME".to_string(), None),
                    ("XDG_CONFIG_HOME".to_string(), None),
                ],
                "PV git/relative-config: {relative:?} reached Git or fell back to caller config"
            );
        }
        assert!(envs("/Users/me").is_empty(), "an absolute setting stays");
        let mut unset = Command::new("git");
        confine_git_config(&mut unset, |_| None);
        assert_eq!(unset.get_envs().count(), 0, "an unset setting stays unset");
    }

    #[test]
    fn hardened_git_removes_every_git_local_env_var() {
        let output = Command::new("git")
            .args(["rev-parse", "--local-env-vars"])
            .output()
            .expect("git rev-parse --local-env-vars must run");
        assert!(
            output.status.success(),
            "git rev-parse --local-env-vars failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let local_vars: Vec<String> = String::from_utf8(output.stdout)
            .expect("local env var names are UTF-8")
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        assert!(
            local_vars.iter().any(|name| name == "GIT_SHALLOW_FILE"),
            "control: git reports GIT_SHALLOW_FILE among --local-env-vars: {local_vars:?}"
        );

        let repo = temp("git-local-env-vars");
        let command = hardened_git(&repo, "git").unwrap();
        let removed: std::collections::BTreeSet<String> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.to_string_lossy().into_owned())
            .collect();
        let missing: Vec<&str> = local_vars
            .iter()
            .filter(|name| !removed.contains(name.as_str()))
            .map(String::as_str)
            .collect();
        crate::ops::remove_test_path(&repo);
        assert!(
            missing.is_empty(),
            "PV git/local-env-vars: hardened_git left Git local env vars inherited: {missing:?}"
        );
        assert!(
            command
                .get_args()
                .any(|argument| argument == "--no-replace-objects"),
            "hardened_git must pass --no-replace-objects explicitly after clearing GIT_NO_REPLACE_OBJECTS"
        );
    }

    #[test]
    fn git_never_inherits_an_exec_path_the_scanned_repository_could_hold() {
        let repo = temp("git-exec-path");
        let command = hardened_git(&repo, "git").unwrap();
        let exec_path = command
            .get_envs()
            .find(|(key, _)| *key == "GIT_EXEC_PATH")
            .map(|(_, value)| value.map(std::ffi::OsStr::to_owned));
        assert_eq!(
            exec_path,
            Some(None),
            "PV git/exec-path: a caller's GIT_EXEC_PATH reached Git"
        );
        crate::ops::remove_test_path(&repo);
    }

    fn temp(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("devtrim-{name}-{}", std::process::id()));
        crate::ops::remove_test_path(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    /// Removes every loose object, as a damaged or emptied store would be.
    fn empty_object_store(repo: &Path) {
        for entry in std::fs::read_dir(repo.join(".git/objects")).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name().len() == 2 {
                std::fs::remove_dir_all(entry.path()).unwrap();
            }
        }
    }

    /// A new repository (Git glossary: HEAD names a branch that has no commit
    /// yet — `git init` before the first commit) is a state Git defines, and
    /// the activity query fails there. Only that state is recognized: an
    /// orphan checkout beside other branches, a HEAD naming a commit whose
    /// object is gone and a detached HEAD all stay what they are, so their
    /// failures still refuse.
    #[test]
    fn an_unborn_branch_is_recognized_and_a_dangling_head_is_not() {
        let base = temp("unborn");
        let git = |repo: &Path, arguments: &[&str]| {
            let status = Command::new("git")
                .args(arguments)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .current_dir(repo)
                .status()
                .unwrap();
            assert!(status.success(), "git {arguments:?}");
        };
        let fresh = base.join("fresh");
        std::fs::create_dir_all(&fresh).unwrap();
        git(&fresh, &["init", "-q"]);
        assert!(repo_last_activity(&fresh).is_err());
        assert!(
            unborn_branch(&fresh),
            "PV project/unborn-branch: a repository without commits was not recognized"
        );

        // `git add` before the first commit stores blobs, not commits.
        let staged = base.join("staged");
        std::fs::create_dir_all(&staged).unwrap();
        git(&staged, &["init", "-q"]);
        std::fs::write(staged.join("README.md"), "draft\n").unwrap();
        git(&staged, &["add", "README.md"]);
        assert!(repo_last_activity(&staged).is_err());
        assert!(
            unborn_branch(&staged),
            "PV project/unborn-no-commit: staged files made a new repository read as having history"
        );

        // An orphan checkout beside other branches is not a new repository:
        // its references show history exists, so its failure stands.
        let orphan = base.join("orphan");
        init_old_git_repo(&orphan).unwrap();
        git(&orphan, &["checkout", "-q", "--orphan", "fresh-root"]);
        assert!(repo_last_activity(&orphan).is_err());
        assert!(
            !unborn_branch(&orphan),
            "PV project/unborn-no-commit: an orphan checkout beside other branches read as new"
        );

        // The same orphan checkout with no references left and its commit's
        // loose-object folder searchable but not listable: `for-each-ref` finds
        // nothing, and only `cat-file`'s stderr catches the unreadable folder.
        let unlisted = base.join("unlisted");
        init_old_git_repo(&unlisted).unwrap();
        git(&unlisted, &["checkout", "-q", "--orphan", "fresh-root"]);
        let ref_entry = String::from_utf8(
            Command::new("git")
                .args([
                    "for-each-ref",
                    "--count=1",
                    "--format=%(objectname) %(refname)",
                    "refs/heads",
                ])
                .current_dir(&unlisted)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let (commit, branch_ref) = ref_entry.trim().split_once(' ').unwrap();
        let fanout = unlisted.join(".git/objects").join(&commit[..2]);
        assert!(
            fanout.is_dir(),
            "the commit must be a loose object: {}",
            fanout.display()
        );
        git(&unlisted, &["update-ref", "-d", branch_ref]);
        let _fanout = crate::ops::Unreadable::new(&fanout, 0o100);
        assert!(repo_last_activity(&unlisted).is_err());
        assert!(
            !unborn_branch(&unlisted),
            "PV project/unborn-complete-listing: an incomplete object listing read as no history"
        );
        drop(_fanout);

        let dangling = base.join("dangling");
        init_old_git_repo(&dangling).unwrap();
        empty_object_store(&dangling);
        assert!(repo_last_activity(&dangling).is_err());
        assert!(
            !unborn_branch(&dangling),
            "PV project/unborn-dangling: a HEAD naming a missing commit read as unborn"
        );

        // Git itself reads a repository whose loose-ref folder became a file
        // as unborn (`log` says "no commits yet"); with its objects gone too,
        // only `refs verify` sees that its reference storage is broken.
        let broken = base.join("broken-refs");
        init_old_git_repo(&broken).unwrap();
        empty_object_store(&broken);
        std::fs::remove_dir_all(broken.join(".git/refs/heads")).unwrap();
        std::fs::write(broken.join(".git/refs/heads"), "junk\n").unwrap();
        std::fs::remove_file(broken.join(".git/packed-refs")).ok();
        assert!(repo_last_activity(&broken).is_err());
        assert!(
            !unborn_branch(&broken),
            "PV project/unborn-broken-refs: broken reference storage read as unborn"
        );

        // The same folder replaced by a file holding a valid object ID passes
        // `refs verify` (it is a well-formed reference named `refs/heads`),
        // but it is a reference, so the repository is not new.
        let collided = base.join("collided-refs");
        init_old_git_repo(&collided).unwrap();
        let head = std::fs::read_to_string(collided.join(".git/refs/heads/master"))
            .or_else(|_| std::fs::read_to_string(collided.join(".git/refs/heads/main")))
            .unwrap();
        std::fs::remove_dir_all(collided.join(".git/refs/heads")).unwrap();
        std::fs::write(collided.join(".git/refs/heads"), head).unwrap();
        std::fs::remove_file(collided.join(".git/packed-refs")).ok();
        assert!(repo_last_activity(&collided).is_err());
        assert!(
            !unborn_branch(&collided),
            "PV project/unborn-no-commit: an obstructed branch path read as new"
        );

        // The only branch turned into a symbolic reference to a missing one:
        // HEAD stays symbolic, `refs verify` accepts it, and `for-each-ref`
        // leaves a dangling symbolic reference out. The commits it held are
        // still in the object store, so the repository is not new.
        let dangling_symbolic = base.join("dangling-symbolic");
        init_old_git_repo(&dangling_symbolic).unwrap();
        let branch = ["master", "main"]
            .into_iter()
            .map(|name| dangling_symbolic.join(".git/refs/heads").join(name))
            .find(|path| path.exists())
            .unwrap();
        std::fs::write(&branch, "ref: refs/heads/missing\n").unwrap();
        std::fs::remove_file(dangling_symbolic.join(".git/packed-refs")).ok();
        assert!(repo_last_activity(&dangling_symbolic).is_err());
        assert!(
            !unborn_branch(&dangling_symbolic),
            "PV project/unborn-no-commit: a repository holding commits read as new"
        );

        // The branch's commit is gone, but a reference sorted before it names
        // a blob that is still there. Every reference has to resolve.
        let first_resolves = base.join("first-resolves");
        init_old_git_repo(&first_resolves).unwrap();
        empty_object_store(&first_resolves);
        let git_stdout = |repo: &Path, arguments: &[&str]| {
            let output = Command::new("git")
                .args(arguments)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .current_dir(repo)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {arguments:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        std::fs::write(first_resolves.join("note"), "a note\n").unwrap();
        let note = git_stdout(&first_resolves, &["hash-object", "-w", "note"]);
        git(&first_resolves, &["update-ref", "refs/aaa/note", &note]);
        assert!(repo_last_activity(&first_resolves).is_err());
        assert!(
            !unborn_branch(&first_resolves),
            "PV project/unborn-every-ref: one sound reference hid a branch whose commit is gone"
        );

        let blob_ref_only = base.join("blob-ref-only");
        std::fs::create_dir_all(&blob_ref_only).unwrap();
        git(&blob_ref_only, &["init", "-q"]);
        std::fs::write(blob_ref_only.join("note"), "a note\n").unwrap();
        let blob_note = git_stdout(&blob_ref_only, &["hash-object", "-w", "note"]);
        git(&blob_ref_only, &["update-ref", "refs/aaa/note", &blob_note]);
        assert!(repo_last_activity(&blob_ref_only).is_err());
        assert!(
            !unborn_branch(&blob_ref_only),
            "a repository holding a non-commit reference is not unborn"
        );

        let born = base.join("born");
        init_old_git_repo(&born).unwrap();
        assert!(!unborn_branch(&born), "a repository with a commit is born");

        let detached = base.join("detached");
        init_old_git_repo(&detached).unwrap();
        git(&detached, &["checkout", "-q", "--detach"]);
        assert!(!unborn_branch(&detached), "a detached HEAD is not unborn");
        crate::ops::remove_test_path(base);
    }

    #[test]
    fn iso_dates_are_correct_and_ordered() {
        assert_eq!(iso_from_epoch_days(0), "1970-01-01");
        assert_eq!(iso_from_epoch_days(19_723), "2024-01-01");
        assert!(iso_days_ago(30) < iso_days_ago(1));
    }

    #[test]
    fn normalizes_duplicate_and_descendant_roots() {
        let roots = vec![
            PathBuf::from("/tmp/work/project"),
            PathBuf::from("/tmp/work"),
            PathBuf::from("/tmp/work"),
            PathBuf::from("/tmp/other"),
        ];

        assert_eq!(
            normalized_roots(&roots),
            vec![Path::new("/tmp/other"), Path::new("/tmp/work")]
        );
    }

    /// A Git query that never answers fails that repository, naming the
    /// program and the limit, instead of hanging the scan that asked.
    #[test]
    fn a_hung_git_query_fails_closed_naming_the_command_and_limit() {
        use std::os::unix::fs::PermissionsExt;

        let base = temp("git-hang");
        std::fs::create_dir_all(base.join(".git")).unwrap();
        let hung = base.join("hung-git");
        // Only the commit query runs on the thread with LimitCap. Return an
        // empty reflog so joining its worker doesn't wait out the full sleep.
        std::fs::write(
            &hung,
            "#!/bin/sh\nfor arg do [ \"$arg\" = -g ] && exit 0; done\nexec sleep 30\n",
        )
        .unwrap();
        std::fs::set_permissions(&hung, std::fs::Permissions::from_mode(0o755)).unwrap();

        let _cap = crate::process::LimitCap::new(std::time::Duration::from_millis(400));
        let error = repo_last_activity_with(&base, hung.to_str().unwrap()).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("hung-git timed out after 400ms"),
            "{message}"
        );
        assert!(message.contains("Git activity check failed"), "{message}");
        crate::ops::remove_test_path(base);
    }

    #[test]
    fn git_failure_is_not_stale() {
        let base = temp("git-fail");
        std::fs::create_dir_all(base.join(".git")).unwrap();
        assert!(repo_last_activity_with(&base, "/usr/bin/false").is_err());
        crate::ops::remove_test_path(base);
    }

    fn git_in(repo: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?} failed: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    }

    /// A program the hostile config names; it proves execution by leaving a
    /// marker beside itself.
    fn planted_program(base: &Path) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let marker = base.join("executed");
        let program = base.join("planted");
        std::fs::write(
            &program,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        (program, marker)
    }

    /// Plain `git log`, as a caller without the hardening would run it. Used
    /// as the positive control that each fixture really is armed.
    fn unhardened_log(repo: &Path) {
        Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["log", "-1", "--format=%cs"])
            .output()
            .unwrap();
    }

    #[test]
    fn activity_probe_never_runs_a_repository_configured_signature_program() {
        let base = temp("git-signature-program");
        let repo = base.join("repo");
        init_old_git_repo(&repo).unwrap();
        let (program, marker) = planted_program(&base);
        let tree = git_in(&repo, &["rev-parse", "HEAD^{tree}"]);
        let signed = format!(
            "tree {tree}\nauthor a <a@example.invalid> 946684800 +0000\ncommitter a <a@example.invalid> 946684800 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n -----END PGP SIGNATURE-----\n\nsigned\n"
        );
        std::fs::write(base.join("commit"), signed).unwrap();
        let commit = git_in(
            &repo,
            &[
                "hash-object",
                "-t",
                "commit",
                "-w",
                base.join("commit").to_str().unwrap(),
            ],
        );
        git_in(&repo, &["update-ref", "HEAD", &commit]);
        git_in(&repo, &["config", "log.showSignature", "true"]);
        git_in(&repo, &["config", "gpg.program", program.to_str().unwrap()]);

        unhardened_log(&repo);
        assert!(marker.exists(), "fixture must arm the signature program");
        std::fs::remove_file(&marker).unwrap();

        let date = repo_last_activity(&repo);
        assert!(
            !marker.exists(),
            "PV git/signature-program: the activity probe ran a repository-configured program"
        );
        // `update-ref` wrote today's reflog entry; the probe still answers.
        assert_eq!(date.unwrap(), iso_days_ago(0));
        crate::ops::remove_test_path(base);
    }

    #[test]
    fn activity_probe_never_lazily_fetches_through_a_repository_configured_transport() {
        let base = temp("git-lazy-fetch");
        let repo = base.join("repo");
        init_old_git_repo(&repo).unwrap();
        let (program, marker) = planted_program(&base);
        git_in(&repo, &["config", "core.repositoryformatversion", "1"]);
        git_in(&repo, &["config", "extensions.partialClone", "origin"]);
        git_in(
            &repo,
            &["config", "remote.origin.url", base.to_str().unwrap()],
        );
        git_in(&repo, &["config", "remote.origin.promisor", "true"]);
        git_in(
            &repo,
            &[
                "config",
                "remote.origin.uploadpack",
                program.to_str().unwrap(),
            ],
        );
        let missing = "0123456789abcdef0123456789abcdef01234567";
        std::fs::write(repo.join(".git/HEAD"), format!("{missing}\n")).unwrap();

        unhardened_log(&repo);
        assert!(marker.exists(), "fixture must arm the promisor transport");
        std::fs::remove_file(&marker).unwrap();

        let date = repo_last_activity(&repo);
        assert!(
            !marker.exists(),
            "PV git/lazy-fetch-transport: the activity probe ran a repository-configured transport"
        );
        assert!(
            date.is_err(),
            "a missing commit is unknown activity, not staleness"
        );
        crate::ops::remove_test_path(base);
    }

    #[test]
    fn a_fresh_checkout_of_an_old_commit_is_active_not_stale() {
        let base = temp("git-reflog-activity");
        let repo = base.join("repo");
        init_old_git_repo(&repo).unwrap();
        assert_eq!(repo_last_activity(&repo).unwrap(), "2000-01-01");

        // Checking out writes the HEAD reflog now, as a clone or a switch to
        // an old tag does; the commit it lands on is still from 2000.
        git_in(&repo, &["checkout", "-q", "-b", "fresh"]);
        assert_eq!(
            repo_last_activity(&repo).unwrap(),
            iso_days_ago(0),
            "PV git/reflog-activity: a just-checked-out old commit was judged stale"
        );
        crate::ops::remove_test_path(base);
    }

    #[test]
    fn a_recent_head_commit_counts_even_when_the_reflog_does_not_name_it() {
        let base = temp("git-head-beyond-reflog");
        let repo = base.join("repo");
        init_old_git_repo(&repo).unwrap();
        git_in(
            &repo,
            &[
                "-c",
                "user.name=devtrim-test",
                "-c",
                "user.email=devtrim@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "fresh",
            ],
        );
        // Deleting the newest entry leaves HEAD fresh while the reflog's newest
        // surviving entry names the 2000 commit.
        git_in(&repo, &["reflog", "delete", "HEAD@{0}"]);
        assert_eq!(
            git_in(&repo, &["log", "-g", "-1", "--format=%cs"]),
            "2000-01-01",
            "fixture: the newest reflog entry must name the old commit"
        );
        assert_eq!(
            repo_last_activity(&repo).unwrap(),
            iso_days_ago(0),
            "PV git/head-commit: a fresh HEAD was judged by an older reflog entry"
        );
        crate::ops::remove_test_path(base);
    }

    #[test]
    fn activity_if_stale_skips_reflog_for_recent_commit_and_reads_reflog_for_old_commit() {
        let base = temp("git-cutoff-fastpath");
        let recent = base.join("recent");
        std::fs::create_dir_all(&recent).unwrap();
        git_in(&recent, &["init", "-q"]);
        git_in(
            &recent,
            &[
                "-c",
                "user.name=devtrim-test",
                "-c",
                "user.email=devtrim@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "recent",
            ],
        );
        // A wrapper that fails on `-g` proves `repo_activity_for_cutoff_with`
        // never spawns the reflog query when the commit date alone exceeds cutoff.
        use std::os::unix::fs::PermissionsExt as _;
        let wrapper = base.join("git-no-reflog.sh");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\ncase \"$*\" in\n  *' -g '*) echo 'unexpected reflog spawn' >&2; exit 1 ;;\n  *) printf '%s\\n' '{}' ;;\nesac\n",
                iso_days_ago(0)
            ),
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(repo_last_activity_with(&recent, wrapper.to_str().unwrap()).is_err());
        assert!(matches!(
            repo_activity_for_cutoff_with(&recent, &iso_days_ago(30), wrapper.to_str().unwrap())
                .unwrap(),
            CachedActivity::CommitOnly(_)
        ));
        let observations = ScanObservations::default();
        assert_eq!(
            observations
                .activity_if_stale(&recent, &iso_days_ago(30))
                .unwrap(),
            None
        );

        let old_checked_out = base.join("old-checked-out");
        init_old_git_repo(&old_checked_out).unwrap();
        git_in(&old_checked_out, &["checkout", "-q", "-b", "fresh-branch"]);
        assert_eq!(
            observations
                .activity_if_stale(&old_checked_out, &iso_days_ago(30))
                .unwrap(),
            None
        );

        let truly_stale = base.join("truly-stale");
        init_old_git_repo(&truly_stale).unwrap();
        std::fs::remove_dir_all(truly_stale.join(".git/logs")).unwrap();
        assert_eq!(
            observations
                .activity_if_stale(&truly_stale, &iso_days_ago(30))
                .unwrap(),
            Some("2000-01-01".to_string())
        );
        crate::ops::remove_test_path(base);
    }

    /// The cutoff counts UTC days. Read in the commit's own zone, a commit made
    /// at 23:30 at -03:00 — already the next day in UTC — landed a day early,
    /// and the probe tests failed every evening west of Greenwich.
    #[test]
    fn activity_dates_are_read_in_utc_like_the_cutoff() {
        use std::os::unix::fs::PermissionsExt;

        let base = temp("git-utc-dates");
        let repo = base.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git_in(&repo, &["init", "-q"]);
        let committed = Command::new("git")
            .args([
                "-c",
                "user.name=devtrim-test",
                "-c",
                "user.email=devtrim@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "late evening",
            ])
            .env("GIT_AUTHOR_DATE", "2020-01-01T23:30:00-0300")
            .env("GIT_COMMITTER_DATE", "2020-01-01T23:30:00-0300")
            .current_dir(&repo)
            .status()
            .unwrap();
        assert!(committed.success());
        crate::ops::remove_test_path(repo.join(".git/logs"));
        // Stands in for a machine west of Greenwich whatever zone this one is
        // in; only a probe that pins UTC itself escapes it.
        let wrapper = base.join("git");
        std::fs::write(
            &wrapper,
            "#!/bin/sh\n[ \"$TZ\" = UTC0 ] || TZ=America/Sao_Paulo\nexport TZ\nexec git \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(
            repo_last_activity_with(&repo, wrapper.to_str().unwrap()).unwrap(),
            "2020-01-02",
            "PV git/utc-dates: activity was read in a local zone, not the cutoff's UTC"
        );
        crate::ops::remove_test_path(base);
    }

    /// What the last commit tracks stays tracked whatever the index lists:
    /// nothing, or only a file staged after it was lost. Without a commit the
    /// index decides alone, and a last commit Git cannot read refuses.
    #[test]
    fn the_last_commit_tracks_what_the_index_no_longer_lists() {
        let fixture = crate::ops::TestFixture::new("index-and-last-commit");
        let base = fixture.path().to_path_buf();
        std::fs::create_dir_all(&base).unwrap();
        let base = base.canonicalize().unwrap();
        let run = |repo: &Path, args: &[&str]| {
            let status = Command::new("git")
                .arg("-C")
                .arg(repo)
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        let vendor = |repo: &Path| {
            std::fs::create_dir_all(repo.join("vendor")).unwrap();
            std::fs::write(repo.join("vendor/a"), "a").unwrap();
        };

        let emptied = base.join("emptied");
        init_old_git_repo(&emptied).unwrap();
        vendor(&emptied);
        std::fs::create_dir_all(emptied.join("built")).unwrap();
        commit_old_git_fixture(&emptied, &["vendor"]).unwrap();
        run(&emptied, &["rm", "-r", "-q", "--cached", "."]);
        assert!(
            tracks_files_under(&emptied, &emptied.join("vendor")).unwrap(),
            "PV project/empty-index: an emptied index hid what the last commit tracks"
        );
        assert!(!tracks_files_under(&emptied, &emptied.join("built")).unwrap());

        let staged = emptied.join("staged");
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(staged.join("new"), "new").unwrap();
        run(&emptied, &["add", "staged/new"]);
        assert!(
            tracks_files_under(&emptied, &emptied.join("vendor")).unwrap(),
            "PV project/partial-index: one staged file hid what the last commit tracks"
        );
        assert!(
            tracks_files_under(&emptied, &staged).unwrap(),
            "a file staged since the last commit is tracked"
        );
        assert!(!tracks_files_under(&emptied, &emptied.join("built")).unwrap());

        let unborn = base.join("unborn");
        vendor(&unborn);
        run(&unborn, &["init", "-q"]);
        assert!(
            !tracks_files_under(&unborn, &unborn.join("vendor")).unwrap(),
            "a repository with no commit and no index tracks nothing"
        );
        run(&unborn, &["add", "vendor"]);
        assert!(
            tracks_files_under(&unborn, &unborn.join("vendor")).unwrap(),
            "a file staged before the first commit is tracked"
        );

        let nothing = base.join("nothing");
        init_old_git_repo(&nothing).unwrap();
        vendor(&nothing);
        assert!(!tracks_files_under(&nothing, &nothing.join("vendor")).unwrap());

        let damaged = base.join("damaged");
        init_old_git_repo(&damaged).unwrap();
        vendor(&damaged);
        commit_old_git_fixture(&damaged, &["vendor"]).unwrap();
        let subtree = Command::new("git")
            .arg("-C")
            .arg(&damaged)
            .args(["rev-parse", "HEAD:vendor"])
            .output()
            .unwrap();
        let subtree = String::from_utf8(subtree.stdout).unwrap();
        let (folder, name) = subtree.trim().split_at(2);
        std::fs::remove_file(damaged.join(".git/objects").join(folder).join(name)).unwrap();
        assert!(
            tracks_files_under(&damaged, &damaged.join("vendor")).is_err(),
            "PV project/unreadable-last-commit: a last commit missing one folder read as whole"
        );

        let missing = "0123456789abcdef0123456789abcdef01234567\n";
        std::fs::write(emptied.join(".git/HEAD"), missing).unwrap();
        assert!(
            tracks_files_under(&emptied, &emptied.join("vendor")).is_err(),
            "PV project/unreadable-last-commit: an unreadable last commit read as tracking nothing"
        );
        crate::ops::remove_test_path(base);
    }

    #[test]
    fn porcelain_status_counts_renames_and_copies_once_and_refuses_truncation() {
        assert!(
            parse_porcelain_status(b"## No commits yet on main\0")
                .unwrap()
                .is_empty()
        );
        let entries = parse_porcelain_status(
            b"## main\0 M src/lib.rs\0?? notes.txt\0R  new name.rs\0old name.rs\0CM copy\nfile.rs\0orig\nfile.rs\0",
        )
        .unwrap();
        let read: Vec<_> = entries
            .iter()
            .map(|entry| (entry.index, entry.worktree, entry.path))
            .collect();
        assert_eq!(
            read,
            [
                (b' ', b'M', &b"src/lib.rs"[..]),
                (b'?', b'?', &b"notes.txt"[..]),
                (b'R', b' ', &b"new name.rs"[..]),
                (b'C', b'M', &b"copy\nfile.rs"[..]),
            ]
        );
        for malformed in [
            &b"## main\0 M missing-nul.rs"[..],
            &b"## main\0M\0"[..],
            &b"## main\0MMno-space.rs\0"[..],
            &b"## main\0R  only-destination.rs\0"[..],
            &b"## main\0C  copy.rs\0\0"[..],
        ] {
            assert!(
                parse_porcelain_status(malformed).is_err(),
                "accepted malformed status: {malformed:?}"
            );
        }
        // Git opens every listing with the branch, so an answer without it
        // came from something that never read the worktree.
        for headerless in [&b""[..], &b"\0"[..], &b"## \0"[..], &b" M src/lib.rs\0"[..]] {
            assert!(
                parse_porcelain_status(headerless).is_err(),
                "PV git/status-header: accepted {headerless:?}"
            );
        }
    }

    #[test]
    fn the_isolated_git_dir_refuses_anything_it_did_not_write_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let fixture = crate::ops::TestFixture::new("isolated-git-dir");
        let base = fixture.path();
        std::fs::create_dir_all(base).unwrap();
        std::fs::set_permissions(base, std::fs::Permissions::from_mode(0o700)).unwrap();
        let dir = isolated_git_dir(base, false).unwrap();
        assert_eq!(
            isolated_git_dir(base, false).unwrap(),
            dir,
            "reused as written"
        );
        assert_ne!(
            isolated_git_dir(base, true).unwrap(),
            dir,
            "one per object format"
        );

        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o770)).unwrap();
        assert!(isolated_git_dir(base, false).is_err(), "group-writable");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();

        std::fs::create_dir(dir.join("info")).unwrap();
        assert!(isolated_git_dir(base, false).is_err(), "an info folder");
        crate::ops::remove_test_path(dir.join("info"));
        std::fs::write(dir.join("packed-refs"), "").unwrap();
        assert!(isolated_git_dir(base, false).is_err(), "a packed-refs file");
        crate::ops::remove_test_path(dir.join("packed-refs"));
        std::fs::create_dir(dir.join("objects/info")).unwrap();
        assert!(
            isolated_git_dir(base, false).is_err(),
            "an objects/info folder"
        );
        crate::ops::remove_test_path(dir.join("objects/info"));
        assert_eq!(isolated_git_dir(base, false).unwrap(), dir, "restored");

        std::fs::set_permissions(base, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(
            isolated_git_dir(base, false).is_err(),
            "PV git/probe-parent: a world-writable parent"
        );
        std::fs::set_permissions(base, std::fs::Permissions::from_mode(0o1777)).unwrap();
        assert!(
            isolated_git_dir(base, false).is_err(),
            "a sticky parent is still shared: the probe's own folder must be private"
        );
        std::fs::set_permissions(base, std::fs::Permissions::from_mode(0o700)).unwrap();
        let shared = base.join("shared");
        let private = shared.join("private");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::set_permissions(&private, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(
            isolated_git_dir(&private, false).is_err(),
            "a folder above it others may rename entries in"
        );
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o1777)).unwrap();
        assert!(
            isolated_git_dir(&private, false).is_ok(),
            "a sticky folder above it"
        );
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o700)).unwrap();

        let chmod = |entry: &str, path: &Path| {
            let status = Command::new("/bin/chmod")
                .arg(entry)
                .arg(path)
                .status()
                .unwrap();
            assert!(status.success(), "chmod {entry} failed");
        };
        let acl = |entry: &str, path: &Path| {
            let status = Command::new("/bin/chmod")
                .args(["+a", entry])
                .arg(path)
                .status()
                .unwrap();
            assert!(status.success(), "chmod +a {entry} failed");
        };
        // A `deny delete` entry left behind by a failing assertion would make
        // the fixture undeletable, so the entries are cleared as it unwinds.
        struct ClearAcls(Vec<PathBuf>);
        impl Drop for ClearAcls {
            fn drop(&mut self) {
                for path in &self.0 {
                    let _ = Command::new("/bin/chmod").arg("-N").arg(path).status();
                }
            }
        }
        let _clear = ClearAcls(vec![shared.clone()]);
        acl("group:everyone deny delete", &shared);
        assert!(
            isolated_git_dir(&private, false).is_ok(),
            "a deny entry only narrows access"
        );
        acl(
            "group:everyone allow add_file,add_subdirectory,delete_child",
            &shared,
        );
        assert!(
            isolated_git_dir(&private, false).is_err(),
            "PV git/probe-acl: an ACL above it lets another account change it"
        );
        let fresh = shared.join("fresh");
        std::fs::create_dir(&fresh).unwrap();
        std::fs::set_permissions(&fresh, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(isolated_git_dir(&fresh, false).is_err());
        assert!(
            std::fs::read_dir(&fresh).unwrap().next().is_none(),
            "PV git/acl-before-create: the probe was created under a folder an ACL shares"
        );
        chmod("-N", &shared);
        let probe = isolated_git_dir(&private, false).unwrap();
        acl("group:everyone allow write", &probe.join("config"));
        assert!(
            isolated_git_dir(&private, false).is_err(),
            "an ACL on a part of the probe itself"
        );
        chmod("-N", &probe.join("config"));
        assert!(isolated_git_dir(&private, false).is_ok(), "ACLs removed");
        let _clear_probe = ClearAcls(vec![probe.clone()]);
        acl("group:everyone allow add_subdirectory", &probe);
        std::fs::remove_dir(probe.join("refs")).unwrap();
        assert!(isolated_git_dir(&private, false).is_err());
        assert!(
            !probe.join("refs").exists(),
            "PV git/reused-acl-before-write: a part was created inside a reused probe an ACL shares"
        );
        chmod("-N", &probe);
        assert!(
            isolated_git_dir(&private, false).is_ok(),
            "the reused probe repaired"
        );

        let newline = base.join("line\n1: user:x allow");
        std::fs::create_dir(&newline).unwrap();
        std::fs::set_permissions(&newline, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(
            isolated_git_dir(&newline, false)
                .is_err_and(|error| error.to_string().contains("holds a newline")),
            "a folder whose name could forge an ACL line"
        );

        std::fs::write(dir.join("config"), "[filter \"x\"]\n\tclean = touch\n").unwrap();
        assert!(
            isolated_git_dir(base, false).is_err(),
            "a config it did not write"
        );
    }

    /// On a volume mounted with ownership ignored every file reads as the
    /// current user's, so the probe's ownership and mode checks prove nothing
    /// there and its folder is refused; the same image mounted with ownership
    /// enforced is the positive control. Each mount is detached as the test
    /// unwinds, before the fixture is removed.
    #[test]
    fn the_isolated_git_dir_refuses_a_volume_that_ignores_ownership() {
        use std::os::unix::fs::PermissionsExt as _;
        // A wedged disk-image service fails the test instead of hanging it.
        const HDIUTIL_LIMIT: std::time::Duration = std::time::Duration::from_secs(60);
        let fixture = crate::ops::TestFixture::new("isolated-git-dir-owners");
        let base = fixture.path();
        std::fs::create_dir_all(base).unwrap();
        let image = base.join("probe.dmg");
        let created = Command::new("/usr/bin/hdiutil")
            .args([
                "create", "-quiet", "-size", "16m", "-fs", "HFS+", "-volname", "probe",
            ])
            .arg(&image)
            .output_within(HDIUTIL_LIMIT)
            .unwrap();
        assert!(created.status.success(), "hdiutil create failed");
        struct Detach(PathBuf);
        impl Drop for Detach {
            fn drop(&mut self) {
                let _ = Command::new("/usr/bin/hdiutil")
                    .args(["detach", "-quiet", "-force"])
                    .arg(&self.0)
                    .output_within(HDIUTIL_LIMIT);
            }
        }
        let probe_on = |owners: &str| {
            let mount = base.join(format!("owners-{owners}"));
            std::fs::create_dir_all(&mount).unwrap();
            let attached = Command::new("/usr/bin/hdiutil")
                .args([
                    "attach",
                    "-quiet",
                    "-nobrowse",
                    "-noautoopen",
                    "-owners",
                    owners,
                ])
                .arg("-mountpoint")
                .arg(&mount)
                .arg(&image)
                .output_within(HDIUTIL_LIMIT)
                .unwrap();
            assert!(
                attached.status.success(),
                "hdiutil attach -owners {owners} failed"
            );
            let _detach = Detach(mount.clone());
            let probe_base = mount.join("tmp");
            std::fs::create_dir_all(&probe_base).unwrap();
            std::fs::set_permissions(&probe_base, std::fs::Permissions::from_mode(0o700)).unwrap();
            isolated_git_dir(&probe_base, false)
        };

        assert!(
            probe_on("on").is_ok(),
            "a volume that enforces ownership must be accepted"
        );
        let refused = probe_on("off");
        assert!(
            refused
                .as_ref()
                .is_err_and(|error| error.to_string().contains("ignores ownership")),
            "PV git/probe-ownership: a volume that ignores ownership was trusted: {refused:?}"
        );
    }

    #[test]
    fn worktree_dirty_count_counts_each_path_once_and_refuses_a_damaged_head() {
        let fixture = crate::ops::TestFixture::new("dirty-count-heads");
        let repo = fixture.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com")
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("staged.txt"), "staged\n").unwrap();
        git(&["add", "staged.txt"]);
        std::fs::write(repo.join("untracked.txt"), "new\n").unwrap();
        assert_eq!(
            worktree_dirty_count(&repo).unwrap(),
            2,
            "no commit yet: the staged file and the untracked one"
        );

        git(&["commit", "-q", "-m", "initial"]);
        std::fs::write(repo.join("staged.txt"), "changed\n").unwrap();
        git(&["add", "staged.txt"]);
        std::fs::write(repo.join("staged.txt"), "changed again\n").unwrap();
        assert_eq!(
            worktree_dirty_count(&repo).unwrap(),
            2,
            "a path staged and changed again counts once, beside the untracked one"
        );

        let missing = "0123456789abcdef0123456789abcdef01234567\n";
        std::fs::write(repo.join(".git/refs/heads/main"), missing).unwrap();
        assert!(
            worktree_dirty_count(&repo).is_err(),
            "PV git/damaged-head: a branch naming a missing commit is damage, not a repository with no commit"
        );
    }

    #[test]
    fn worktree_dirty_count_never_runs_repository_configured_clean_filters() {
        let fixture = crate::ops::TestFixture::new("dirty-clean-filter");
        let base = fixture.path();
        let repo = base.join("repo");
        let marker = base.join("filter-ran");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| {
            let status = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com")
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "-q"]);
        std::fs::write(repo.join(".gitattributes"), "* filter=hostile=eq\n").unwrap();
        std::fs::write(repo.join("tracked.txt"), "before\n").unwrap();
        git(&["add", ".gitattributes", "tracked.txt"]);
        git(&["commit", "-q", "-m", "initial"]);
        let filter_cmd = format!("touch '{}' && cat", marker.display());
        git(&["config", "filter.hostile=eq.clean", &filter_cmd]);
        git(&["config", "filter.hostile=eq.required", "true"]);
        std::fs::write(repo.join("tracked.txt"), "after\n").unwrap();

        let dirty = worktree_dirty_count(&repo).unwrap();
        assert_eq!(dirty, 1);
        assert!(
            !marker.exists(),
            "worktree_dirty_count executed repository-configured filter.clean"
        );

        // A hostile core.worktree pointing to a dirty external folder must be
        // ignored so status stays bound to the validated worktree directory.
        let outside = base.join("outside-dirty");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("extra1.txt"), "1").unwrap();
        std::fs::write(outside.join("extra2.txt"), "2").unwrap();
        std::fs::write(repo.join("tracked.txt"), "before\n").unwrap();
        git(&["config", "core.worktree", outside.to_str().unwrap()]);
        assert_eq!(
            worktree_dirty_count(&repo).unwrap(),
            0,
            "worktree_dirty_count followed hostile core.worktree outside validated directory"
        );
    }

    #[test]
    fn a_parent_holding_a_colon_names_why_git_cannot_be_confined() {
        let fixture = crate::ops::TestFixture::new("git-ceiling-colon");
        let repo = fixture.path().join("Clients:Acme/repo");
        std::fs::create_dir_all(&repo).unwrap();
        let error = hardened_git(&repo, "git").unwrap_err().to_string();
        assert!(
            error.contains("contains ':'"),
            "the refusal names the colon: {error}"
        );
        let plain = fixture.path().join("Clients/repo");
        std::fs::create_dir_all(&plain).unwrap();
        assert!(
            hardened_git(&plain, "git").is_ok(),
            "positive control: a plain parent is confined"
        );
    }

    #[test]
    fn invalid_git_marker_never_escapes_to_ancestor_repo() {
        let fixture = crate::ops::TestFixture::new("git-discovery-ceiling");
        let home = fixture.path().join("home");
        init_old_git_repo(&home).unwrap();
        let _ = std::fs::remove_dir_all(home.join(".git/logs"));

        // Empty .git directory and dangling .git symlink must fail closed rather
        // than escaping upward to the stale ancestor repository at `home`.
        let empty_marker = home.join("dev/empty-marker");
        std::fs::create_dir_all(empty_marker.join(".git")).unwrap();
        let dangling_marker = home.join("dev/dangling-marker");
        std::fs::create_dir_all(&dangling_marker).unwrap();
        std::os::unix::fs::symlink(home.join("does-not-exist"), dangling_marker.join(".git"))
            .unwrap();

        for broken in [&empty_marker, &dangling_marker] {
            let mut probe = hardened_git(broken, "git").unwrap();
            probe.args(["rev-parse", "--git-dir"]);
            let output = probe.output_within(QUERY_TIMEOUT).unwrap();
            assert!(
                !output.status.success(),
                "PV git/discovery-ceiling: hardened_git in {} escaped to ancestor repo {:?}",
                broken.display(),
                String::from_utf8_lossy(&output.stdout)
            );
            let activity = repo_last_activity(broken);
            assert!(
                activity.is_err(),
                "PV git/discovery-ceiling: {} borrowed ancestor activity {:?}",
                broken.display(),
                activity
            );
            let tracked = TrackedIndex::list(broken);
            assert!(
                tracked.is_err(),
                "PV git/discovery-ceiling: {} borrowed ancestor tracked index",
                broken.display()
            );
        }

        // Positive control: a valid child repository inside the stale ancestor
        // still reports its own date.
        let valid_child = home.join("dev/valid-child");
        init_old_git_repo(&valid_child).unwrap();
        let _ = std::fs::remove_dir_all(valid_child.join(".git/logs"));
        let child_date = repo_last_activity(&valid_child).unwrap();
        assert_eq!(
            child_date, "2000-01-01",
            "valid child repo must still report its own date"
        );
    }

    #[test]
    fn hostile_core_worktree_cannot_bypass_tracked_index_or_submodule_checks() {
        let fixture = crate::ops::TestFixture::new("hostile-core-worktree");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let base = fixture.path().canonicalize().unwrap();
        let repo = base.join("repo");
        init_old_git_repo(&repo).unwrap();

        let git = |cwd: &Path, args: &[&str]| {
            let output = Command::new("git")
                .arg("-C")
                .arg(cwd)
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_AUTHOR_DATE", "2000-01-01T00:00:00Z")
                .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git -C {} {:?} failed: {}",
                cwd.display(),
                args,
                String::from_utf8_lossy(&output.stderr)
            );
        };

        std::fs::create_dir_all(repo.join("Pods")).unwrap();
        std::fs::write(repo.join("Pods/Session.swift"), "let x = 1\n").unwrap();
        std::fs::create_dir_all(repo.join("target")).unwrap();
        std::fs::write(repo.join("target/tracked.txt"), "tracked\n").unwrap();
        std::fs::create_dir_all(repo.join("node_modules/pkg")).unwrap();
        std::fs::write(
            repo.join("node_modules/pkg/index.js"),
            "module.exports = 1;\n",
        )
        .unwrap();
        std::fs::write(repo.join(".gitignore"), ".scratch/\n").unwrap();

        let submod = repo.join("submod");
        init_old_git_repo(&submod).unwrap();
        git(
            &repo,
            &[
                "add",
                "-f",
                "Pods/Session.swift",
                "target/tracked.txt",
                "node_modules/pkg/index.js",
                ".gitignore",
                "submod",
            ],
        );
        commit_old_git_fixture(&repo, &[]).unwrap();

        let worktree = base.join("linked-wt");
        git(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "wt-branch",
                worktree.to_str().unwrap(),
            ],
        );
        assert!(
            std::fs::symlink_metadata(worktree.join(".git"))
                .unwrap()
                .is_file(),
            "linked worktree must use a .git gitfile"
        );

        let config_file = repo.join(".git/config");
        for hostile_worktree in ["../..", "/"] {
            let status = Command::new("git")
                .args(["config", "--file"])
                .arg(&config_file)
                .args(["core.worktree", hostile_worktree])
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .status()
                .unwrap();
            assert!(status.success());

            for target_repo in [&repo, &worktree] {
                let mut index = TrackedIndex::list(target_repo).unwrap();
                for dir in ["Pods", "target", "node_modules"] {
                    assert!(
                        index.holds_tracked_files(&target_repo.join(dir)).unwrap(),
                        "PV git/core-worktree-pin: core.worktree={hostile_worktree} bypassed TrackedIndex for {dir} in {}",
                        target_repo.display()
                    );
                }
                assert!(
                    records_submodule(target_repo, &target_repo.join("submod")).unwrap(),
                    "PV git/core-worktree-pin: core.worktree={hostile_worktree} bypassed records_submodule in {}",
                    target_repo.display()
                );
                assert!(
                    ignores_path(target_repo, ".scratch/").unwrap(),
                    "core.worktree={hostile_worktree} bypassed ignores_path in {}",
                    target_repo.display()
                );
                assert!(
                    worktree_listing(target_repo).is_ok(),
                    "core.worktree={hostile_worktree} broke worktree_listing in {}",
                    target_repo.display()
                );
                assert_eq!(
                    git_common_dir(target_repo).unwrap(),
                    repo.join(".git"),
                    "core.worktree={hostile_worktree} broke git_common_dir in {}",
                    target_repo.display()
                );
            }
        }

        // A symlinked `.git` marker must be refused by `hardened_git_pinned`.
        let symlink_repo = base.join("symlink-git");
        std::fs::create_dir_all(&symlink_repo).unwrap();
        std::os::unix::fs::symlink(repo.join(".git"), symlink_repo.join(".git")).unwrap();
        assert!(
            hardened_git_pinned(&symlink_repo, "git").is_err(),
            "symlinked .git marker must be refused"
        );
    }

    #[test]
    fn repo_has_active_build_matches_apfs_casefolded_submodule_and_ignores_unrecorded_sibling() {
        let fixture = crate::ops::TestFixture::new("records-submodule-identity");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let base = fixture.path().canonicalize().unwrap();
        let superproject = base.join("super");
        init_old_git_repo(&superproject).unwrap();

        let submod = superproject.join("vendor/submod");
        init_old_git_repo(&submod).unwrap();
        let unrecorded = superproject.join("vendor/unrecorded");
        init_old_git_repo(&unrecorded).unwrap();
        let status = Command::new("git")
            .arg("-C")
            .arg(&superproject)
            .args(["add", "vendor/submod"])
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .status()
            .unwrap();
        assert!(status.success());
        commit_old_git_fixture(&superproject, &[]).unwrap();

        // Rename `vendor/submod` only in case: on case-insensitive APFS, Git's
        // index still records `vendor/submod` while the disk spelling is
        // `vendor/SubMod`. Identity matching must still keep the submodule live
        // when the superproject has an active build.
        std::fs::rename(&submod, superproject.join("vendor/renaming")).unwrap();
        let renamed = superproject.join("vendor/SubMod");
        std::fs::rename(superproject.join("vendor/renaming"), &renamed).unwrap();

        let active_super = [crate::liveness::held(&superproject)];
        assert!(
            repo_has_active_build(&renamed, &active_super, &base).unwrap(),
            "case-folded submodule spelling must stay active via superproject (dev, ino) match"
        );
        // Positive controls: a parent directory holding a nested gitlink and an
        // unrecorded sibling repo must NOT be treated as active submodules.
        assert!(
            !repo_has_active_build(&superproject.join("vendor"), &active_super, &base).unwrap(),
            "directory containing a nested gitlink must not match as a submodule itself"
        );
        assert!(
            !repo_has_active_build(&unrecorded, &active_super, &base).unwrap(),
            "unrecorded nested repository must not match as a submodule"
        );
    }

    /// A deleted folder has no name, so a build working in one may have worked
    /// anywhere on its volume, this repository included.
    #[test]
    fn a_build_in_an_unnamed_folder_refuses_its_whole_volume() {
        use std::os::unix::fs::MetadataExt as _;

        let fixture = crate::ops::TestFixture::new("build-cwd-unnamed");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let repo = home.join("app");
        init_old_git_repo(&repo).unwrap();
        let device = std::fs::metadata(&repo).unwrap().dev();
        let unnamed = |device| repo_has_active_build(&repo, &[Held::Unnamed { device }], &home);

        assert!(!unnamed(device + 1).unwrap(), "control: another volume");
        let error = unnamed(device).expect_err("PV liveness/unnamed-folder");
        assert!(
            format!("{error:#}").contains("has no name"),
            "PV liveness/unnamed-folder: {error:#}"
        );
    }
}
