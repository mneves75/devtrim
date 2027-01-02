//! Read-only hints for possible agent leftovers.
//! Whole worktree staleness is not decidable, so this category never deletes them.

use anyhow::{Context, Result};

use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use super::project::{self, is_directory_if_present};
use super::{Action, ApplyOutcome, Finding, Op};
use crate::safety::Ctx;
use crate::safety::measure_lenient;

pub(crate) struct Leftovers;

const LOCAL_MODEL_STORES: &[(&str, &str, &str)] = &[
    (
        ".ollama/models",
        "Ollama local models",
        "local AI models (report-only); manage with `ollama rm`",
    ),
    (
        ".lmstudio/models",
        "LM Studio local models",
        "local AI models (report-only); manage in LM Studio",
    ),
];

pub(super) fn is_agent_scratch(name: &str) -> bool {
    let Some((prefix, suffix)) = name.rsplit_once('.') else {
        return false;
    };
    (prefix.starts_with("kimi-") || matches!(prefix, "codex-worktree" | "claude-worktree"))
        && suffix.len() == 6
        && suffix
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
}

impl Op for Leftovers {
    fn name(&self) -> &'static str {
        "leftovers"
    }

    fn scans_roots(&self) -> bool {
        true
    }

    fn scan(
        &self,
        ctx: &Ctx,
        observations: &super::project::ScanObservations,
    ) -> Result<Vec<Finding>> {
        let mut findings = Vec::new();
        let mut unread = Vec::new();
        let mut seen_objects_dirs = HashSet::new();
        let normalized = project::normalized_roots(&ctx.roots);
        let scoped_roots: Vec<(PathBuf, PathBuf)> = normalized
            .iter()
            .filter_map(|root| {
                std::fs::canonicalize(root)
                    .ok()
                    .map(|real| (root.to_path_buf(), real))
            })
            .collect();
        for root in normalized {
            if !is_directory_if_present(root)? {
                continue;
            }
            let scanned_opt;
            let fallback;
            let (repositories, leftovers_scan): (&[PathBuf], Option<&project::ProjectRootScan>) =
                if super::has_node_modules_ancestor(root)
                    || root
                        .components()
                        .any(|component| crate::safety::is_git_metadata_name(component.as_os_str()))
                {
                    fallback = project::repositories_under(root, &mut unread)?;
                    (&fallback, None)
                } else {
                    scanned_opt = observations.project_root(root)?;
                    unread.extend(scanned_opt.repo_unread.iter().cloned());
                    (&scanned_opt.repositories, Some(&*scanned_opt))
                };
            enum RepoLeftoverCheck {
                Skip,
                OutOfScope(anyhow::Error),
                Checked {
                    canonical_repo: Option<PathBuf>,
                    scratch_result: Result<Vec<Finding>>,
                },
            }
            let checked = project::map_indexed_parallel(repositories, |repository| {
                // Git fails every query in a worktree whose repository is
                // gone; there is nothing of its own to judge, as in `worktrees`.
                if observations.orphaned_worktree(repository).unwrap_or(false) {
                    return RepoLeftoverCheck::Skip;
                }
                let canonical_repo = std::fs::canonicalize(repository).ok();
                // Refuse to run Git (`.scratch` check-ignore) or inspect the
                // object store on a `.git` file pointing outside the repository
                // or normalized scan roots, or through a symlinked ancestor.
                match leads_out_of_scope(repository, canonical_repo.as_deref(), &scoped_roots) {
                    Ok(false) => {}
                    Ok(true) => return RepoLeftoverCheck::Skip,
                    Err(error) => return RepoLeftoverCheck::OutOfScope(error),
                }
                let mut local_findings = Vec::new();
                let scratch_result =
                    scratch_findings(repository, observations, &mut local_findings)
                        .map(|()| local_findings);
                RepoLeftoverCheck::Checked {
                    canonical_repo,
                    scratch_result,
                }
            })?;
            for (repository, check) in repositories.iter().zip(checked) {
                let (canonical_repo, scratch_result) = match check {
                    RepoLeftoverCheck::Skip => continue,
                    RepoLeftoverCheck::OutOfScope(error) => {
                        unread_once(&mut unread, &repository.join(".git"), &error);
                        continue;
                    }
                    RepoLeftoverCheck::Checked {
                        canonical_repo,
                        scratch_result,
                    } => (canonical_repo, scratch_result),
                };
                match scratch_result {
                    Ok(mut repo_findings) => findings.append(&mut repo_findings),
                    Err(error) => {
                        findings.push(project::unjudged_finding(".scratch", repository, &error))
                    }
                }
                if let Err(error) = git_temporary_findings(
                    repository,
                    canonical_repo.as_deref(),
                    &scoped_roots,
                    &mut seen_objects_dirs,
                    &mut findings,
                ) {
                    findings.push(project::unjudged_finding(
                        "Git temporary objects",
                        repository,
                        &error,
                    ));
                }
            }
            if let Some(scanned) = leftovers_scan.filter(|scan| scan.leftovers_covered) {
                for folder in &scanned.leftover_unread {
                    if !unread.iter().any(|existing| existing.path == folder.path) {
                        unread.push(folder.clone());
                    }
                }
                for path in &scanned.agent_scratch_dirs {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    push_measured(
                        &mut findings,
                        format!("possible agent scratch `{name}`"),
                        path,
                        "review manually; worktree staleness cannot be proven",
                    );
                }
                for supergoal in &scanned.supergoal_dirs {
                    collect_supergoal_findings(supergoal, &mut unread, &mut findings);
                }
                for pruned_dir in &scanned.depth0_pruned_dirs {
                    walk_supergoal_dirs(pruned_dir, 1, false, &mut unread, &mut findings);
                }
            } else {
                for result in std::fs::read_dir(root)
                    .with_context(|| format!("cannot scan leftovers under {}", root.display()))?
                {
                    let entry = result.with_context(|| {
                        format!("cannot scan leftovers under {}", root.display())
                    })?;
                    let path = entry.path();
                    let file_type = entry.file_type().with_context(|| {
                        format!("cannot inspect leftover candidate {}", path.display())
                    })?;
                    if file_type.is_dir() && is_agent_scratch(&entry.file_name().to_string_lossy())
                    {
                        push_measured(
                            &mut findings,
                            format!(
                                "possible agent scratch `{}`",
                                entry.file_name().to_string_lossy()
                            ),
                            &path,
                            "review manually; worktree staleness cannot be proven",
                        );
                    }
                }
                walk_supergoal_dirs(root, 2, true, &mut unread, &mut findings);
            }
        }
        local_model_store_findings(&ctx.home, &mut findings);
        if !unread.is_empty() {
            findings.push(project::unread_folders_finding("leftovers", &unread));
        }
        Ok(findings)
    }

    fn apply(&self, _findings: &[Finding], _ctx: &Ctx) -> Result<ApplyOutcome> {
        let mut outcome = ApplyOutcome::new(self.name());
        outcome
            .summary
            .notes
            .push("leftovers are report-only; review them manually".into());
        Ok(outcome)
    }
}

fn collect_supergoal_findings(
    supergoal_dir: &Path,
    unread: &mut Vec<project::UnreadFolder>,
    findings: &mut Vec<Finding>,
) {
    for child in ["evidence", "perf"] {
        let path = supergoal_dir.join(child);
        // A `.supergoal` that cannot be searched is named as the
        // folder the walk could not read, once. Use `symlink_metadata`
        // so symlinked `evidence`/`perf` entries are never followed.
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_dir() => push_measured(
                findings,
                format!("supergoal {child} artifacts"),
                &path,
                "review manually; completion cannot be inferred from a path",
            ),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                let error = anyhow::Error::from(error)
                    .context(format!("cannot inspect {}", path.display()));
                unread_once(unread, supergoal_dir, &error);
                break;
            }
        }
    }
}

fn walk_supergoal_dirs(
    root: &Path,
    max_depth: usize,
    follow_root_links: bool,
    unread: &mut Vec<project::UnreadFolder>,
    findings: &mut Vec<Finding>,
) {
    for entry in walkdir::WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .follow_root_links(follow_root_links)
        .into_iter()
    {
        // A folder the walk cannot read is named once, beside the
        // repositories walk's own unread folders (S8).
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                let path = error.path().unwrap_or(root).to_path_buf();
                unread_once(unread, &path, &anyhow::Error::from(error));
                continue;
            }
        };
        if entry.file_name() == ".supergoal" && entry.file_type().is_dir() {
            collect_supergoal_findings(entry.path(), unread, findings);
        }
    }
}

/// The direct real-directory children of a repository's top-level `.scratch`,
/// when Git ignores that folder and tracks nothing in it. Git runs only when
/// the folder exists; anything that is not ignored, holds a tracked file or is
/// a link is somebody's working data and is not listed.
fn scratch_findings(
    repository: &Path,
    observations: &super::project::ScanObservations,
    findings: &mut Vec<Finding>,
) -> Result<()> {
    let scratch = repository.join(".scratch");
    match std::fs::symlink_metadata(&scratch) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", scratch.display()));
        }
    }
    if !project::ignores_path(repository, ".scratch/")?
        || observations.holds_tracked_files(repository, &scratch)?
    {
        return Ok(());
    }
    let mut children = Vec::new();
    for entry in
        std::fs::read_dir(&scratch).with_context(|| format!("cannot read {}", scratch.display()))?
    {
        let entry = entry.with_context(|| format!("cannot read {}", scratch.display()))?;
        let file_type = entry
            .file_type()
            .with_context(|| format!("cannot inspect {}", entry.path().display()))?;
        if file_type.is_dir() {
            children.push(entry.path());
        }
    }
    children.sort();
    for child in children {
        let name = child.file_name().unwrap_or_default().to_string_lossy();
        let linked =
            std::fs::symlink_metadata(child.join(".git")).is_ok_and(|metadata| metadata.is_file());
        let label = if linked {
            format!("linked worktree in .scratch `{name}`")
        } else {
            format!("repository scratch `{name}`")
        };
        push_measured(
            findings,
            label,
            &child,
            "review manually; ignored files are still your data",
        );
    }
    Ok(())
}

/// Returns `true` iff `path` resolves without traversing symlinks below
/// `repository` or any normalized scan root and stays inside `canonical_repo`
/// or `scoped_roots`.
fn in_scope_without_symlinks(
    path: &Path,
    repository: &Path,
    canonical_repo: Option<&Path>,
    scoped_roots: &[(PathBuf, PathBuf)],
) -> bool {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return false;
    };
    let lexical_matches = canonical == crate::safety::clean(path)
        || canonical_repo.is_some_and(|repo_real| {
            path.strip_prefix(repository)
                .ok()
                .map(|relative| crate::safety::clean(&repo_real.join(relative)))
                .as_ref()
                == Some(&canonical)
        })
        || scoped_roots.iter().any(|(root, root_real)| {
            path.strip_prefix(root)
                .ok()
                .map(|relative| crate::safety::clean(&root_real.join(relative)))
                .as_ref()
                == Some(&canonical)
        });
    if !lexical_matches {
        return false;
    }
    canonical_repo.is_some_and(|repo_real| canonical.starts_with(repo_real))
        || scoped_roots
            .iter()
            .any(|(_, root_real)| canonical.starts_with(root_real))
}

/// Rejects paths ending in `/` or `/.` so `symlink_metadata` and
/// `open(..., O_NOFOLLOW)` inspect the leaf entry itself instead of forcing
/// POSIX trailing-slash symlink traversal.
fn has_trailing_slash_or_dot(path: &Path) -> bool {
    let bytes = path.as_os_str().as_bytes();
    bytes.ends_with(b"/") || bytes.ends_with(b"/.")
}

enum CommondirState {
    Absent,
    Empty,
    Path(PathBuf),
}

fn read_commondir_target(gitdir_file: &std::fs::File, gitdir: &Path) -> Result<CommondirState> {
    let commondir_path = gitdir.join("commondir");
    let Some(common_bytes) =
        project::read_bounded_pointer_at(gitdir_file, "commondir", &commondir_path)?
    else {
        return Ok(CommondirState::Absent);
    };
    let mut common_target = common_bytes.as_slice();
    while let [rest @ .., b'\n' | b'\r'] = common_target {
        common_target = rest;
    }
    if common_target.is_empty() {
        return Ok(CommondirState::Empty);
    }
    Ok(CommondirState::Path(
        gitdir.join(OsStr::from_bytes(common_target)),
    ))
}

/// Whether `path` is a real folder; an error when nobody could look.
fn is_real_folder(path: &Path) -> Result<bool> {
    use std::io::ErrorKind::{NotADirectory, NotFound};

    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if matches!(error.kind(), NotFound | NotADirectory) => Ok(false),
        Err(error) => Err(error).with_context(|| format!("cannot inspect {}", path.display())),
    }
}

/// Whether the scan leaves `repository` alone, so that `.scratch` never runs
/// Git on an untrusted pointer: its `.git` is anything other than a real folder
/// or a bounded gitfile whose `gitdir` (and `commondir`, which Git's `setup.c`
/// resolves for both forms) stays inside `repository` or `scoped_roots`
/// without traversing symlinks. An error when that cannot be read.
fn leads_out_of_scope(
    repository: &Path,
    canonical_repo: Option<&Path>,
    scoped_roots: &[(PathBuf, PathBuf)],
) -> Result<bool> {
    use rustix::fs::{AtFlags, Mode, OFlags, open, statat};

    let in_scope = |folder: &Path| -> Result<bool> {
        Ok(!has_trailing_slash_or_dot(folder)
            && is_real_folder(folder)?
            && in_scope_without_symlinks(folder, repository, canonical_repo, scoped_roots))
    };
    let mut gitdir = repository.join(".git");
    if !is_real_folder(&gitdir)? {
        let pointer = project::read_bounded_pointer(&gitdir)?;
        let Some(target) = pointer.as_deref().and_then(project::gitfile_target) else {
            return Ok(true);
        };
        gitdir = repository.join(target);
    }
    if !in_scope(&gitdir)? {
        return Ok(true);
    }
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let gitdir_file = open(&gitdir, dir_flags, Mode::empty())
        .map(std::fs::File::from)
        .with_context(|| format!("cannot open {}", gitdir.display()))?;
    match statat(&gitdir_file, "commondir", AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => match read_commondir_target(&gitdir_file, &gitdir)? {
            CommondirState::Path(common) => Ok(!in_scope(&common)?),
            CommondirState::Absent | CommondirState::Empty => Ok(true),
        },
        Err(rustix::io::Errno::NOENT) => Ok(false),
        Err(errno) => {
            Err(errno).with_context(|| format!("cannot inspect {}/commondir", gitdir.display()))
        }
    }
}

/// What a Git command leaves in a repository's object store until it finishes:
/// direct `tmp_objdir-*` directories under `<gitdir>/objects`, and temporary
/// files in its `pack` folder ([`temporary_pack_findings`]). A linked worktree's
/// `commondir` names the shared store, deduplicated by `(dev, ino)` so each
/// entry is reported once. Never follows symlinks or modifies `.git`.
fn git_temporary_findings(
    repository: &Path,
    canonical_repo: Option<&Path>,
    scoped_roots: &[(PathBuf, PathBuf)],
    seen_objects_dirs: &mut HashSet<(u64, u64)>,
    findings: &mut Vec<Finding>,
) -> Result<()> {
    use rustix::fs::{AtFlags, FileType, Mode, OFlags, fstat, open, statat};
    use rustix::io::Errno;

    let dot_git = repository.join(".git");
    let metadata = match std::fs::symlink_metadata(&dot_git) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", dot_git.display()));
        }
    };
    let mut objects_dirs: Vec<PathBuf> = Vec::new();
    if metadata.is_dir() {
        objects_dirs.push(dot_git.join("objects"));
    } else if metadata.is_file() {
        let Some(bytes) = project::read_bounded_pointer(&dot_git)? else {
            return Ok(());
        };
        let Some(target) = project::gitfile_target(&bytes) else {
            return Ok(());
        };
        let gitdir = repository.join(target);
        // Open `gitdir` without following a leaf symlink and validate its
        // containment BEFORE opening `commondir` relative to that open handle
        // via `openat`, eliminating ancestor-substitution TOCTOU.
        if has_trailing_slash_or_dot(&gitdir)
            || !in_scope_without_symlinks(&gitdir, repository, canonical_repo, scoped_roots)
        {
            return Ok(());
        }
        let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let Ok(gitdir_fd) = open(&gitdir, dir_flags, Mode::empty()) else {
            return Ok(());
        };
        let gitdir_file = std::fs::File::from(gitdir_fd);
        objects_dirs.push(gitdir.join("objects"));
        if let CommondirState::Path(common_dir) = read_commondir_target(&gitdir_file, &gitdir)? {
            objects_dirs.push(common_dir.join("objects"));
        }
    } else {
        return Ok(());
    }

    for objects_dir in objects_dirs {
        let objects_metadata = match std::fs::symlink_metadata(&objects_dir) {
            Ok(objects_metadata) => objects_metadata,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                continue;
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("cannot inspect {}", objects_dir.display()));
            }
        };
        if !objects_metadata.is_dir() {
            continue;
        }
        if !in_scope_without_symlinks(&objects_dir, repository, canonical_repo, scoped_roots) {
            continue;
        }
        let objects_fd = match open(
            &objects_dir,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => continue,
            Err(errno) => {
                return Err(std::io::Error::from(errno))
                    .with_context(|| format!("cannot read {}", objects_dir.display()));
            }
        };
        let objects_stat = fstat(&objects_fd)
            .map_err(std::io::Error::from)
            .with_context(|| format!("cannot inspect {}", objects_dir.display()))?;
        let objects_dev = objects_stat.st_dev as u64;
        if (objects_dev, objects_stat.st_ino) != (objects_metadata.dev(), objects_metadata.ino()) {
            continue;
        }
        if !seen_objects_dirs.insert((objects_dev, objects_stat.st_ino)) {
            continue;
        }
        let objects_handle = cap_std::fs::Dir::from_std_file(std::fs::File::from(objects_fd));
        let mut debris = Vec::new();
        for entry in objects_handle
            .entries()
            .with_context(|| format!("cannot read {}", objects_dir.display()))?
        {
            let entry = entry.with_context(|| format!("cannot read {}", objects_dir.display()))?;
            let name = entry.file_name();
            if !name.as_bytes().starts_with(b"tmp_objdir-") {
                continue;
            }
            let stat = match statat(&objects_handle, &name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) => stat,
                Err(Errno::NOENT) => continue,
                Err(errno) => {
                    return Err(std::io::Error::from(errno)).with_context(|| {
                        format!("cannot inspect {}", objects_dir.join(&name).display())
                    });
                }
            };
            if FileType::from_raw_mode(stat.st_mode) == FileType::Directory
                && (stat.st_dev as u64) == objects_dev
            {
                debris.push(objects_dir.join(name));
            }
        }
        debris.sort();
        for path in debris {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            push_measured(
                findings,
                format!("Git tmp_objdir `{name}`"),
                &path,
                "review manually; interrupted Git operations can leave tmp_objdir-* — devtrim never modifies .git",
            );
        }
        temporary_pack_findings(&objects_handle, &objects_dir.join("pack"), findings)?;
    }
    Ok(())
}

/// Direct `tmp_*` regular files in an object store's `pack` folder, the names
/// Git gives a pack, index or reverse index until it is complete and the ones
/// its own cleanup removes (git v2.51.0 `builtin/prune.c`
/// `remove_temporary_files`). An interrupted fetch or repack leaves them, at up
/// to the size of the whole pack, and a running one writes the same names, so
/// each row names one file and its last write and never calls it abandoned. A
/// file that Git finishes during the scan is gone, not an error.
fn temporary_pack_findings(
    objects_dir: &cap_std::fs::Dir,
    pack_dir: &Path,
    findings: &mut Vec<Finding>,
) -> Result<()> {
    use rustix::fs::{AtFlags, FileType, Mode, OFlags, fstat, openat, statat};
    use rustix::io::Errno;

    let unread = || format!("cannot read {}", pack_dir.display());
    let pack_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let pack_fd = match openat(objects_dir, "pack", pack_flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(()),
        Err(errno @ (Errno::LOOP | Errno::NOTDIR)) => {
            match statat(objects_dir, "pack", AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::Symlink => {
                    return Ok(());
                }
                Err(Errno::NOENT) => return Ok(()),
                _ => return Err(std::io::Error::from(errno)).with_context(unread),
            }
        }
        Err(errno) => return Err(std::io::Error::from(errno)).with_context(unread),
    };
    let pack_dev = fstat(&pack_fd)
        .map_err(std::io::Error::from)
        .with_context(unread)?
        .st_dev as u64;
    let pack_handle = cap_std::fs::Dir::from_std_file(std::fs::File::from(pack_fd));
    let mut names = Vec::new();
    for entry in pack_handle.entries().with_context(unread)? {
        let name = entry.with_context(unread)?.file_name();
        if name.as_bytes().starts_with(b"tmp_") {
            names.push(name);
        }
    }
    names.sort();
    for name in names {
        let path = pack_dir.join(&name);
        let stat = match statat(&pack_handle, &name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => stat,
            Err(Errno::NOENT) => continue,
            Err(errno) => {
                return Err(std::io::Error::from(errno))
                    .with_context(|| format!("cannot inspect {}", path.display()));
            }
        };
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
            || (stat.st_dev as u64) != pack_dev
        {
            continue;
        }
        let written = u64::try_from(stat.st_mtime).unwrap_or(0) / 86_400;
        let note = format!(
            "last written {} UTC; review manually: a running Git command may still be writing it. \
             In a repository you trust, `git gc` deletes ones older than two weeks by default — \
             devtrim never modifies .git",
            project::iso_from_epoch_days(written)
        );
        findings.push(Finding::new(
            format!("Git temporary pack `{}`", name.to_string_lossy()),
            Some(path.clone()),
            crate::safety::allocated_bytes_from_stat(&stat, &path)?,
            &note,
            1,
            Action::Info,
        ));
    }
    Ok(())
}

/// Report-only visibility for local AI model stores under `home`.
fn local_model_store_findings(home: &Path, findings: &mut Vec<Finding>) {
    for (relative, label, note) in LOCAL_MODEL_STORES {
        let path = home.join(relative);
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                continue;
            }
            Err(error) => {
                findings.push(project::unjudged_finding(
                    label,
                    &path,
                    &anyhow::Error::from(error),
                ));
                continue;
            }
        };
        if !metadata.is_dir() {
            continue;
        }
        push_measured_row(findings, (*label).to_owned(), &path, note, EmptyRow::Skip);
    }
}

#[derive(Clone, Copy)]
enum EmptyRow {
    Keep,
    Skip,
}

/// One report-only row for `path`, measured leniently: a folder read only in
/// part keeps its row as a disclosed lower bound and adds one error, so the
/// run exits nonzero.
fn push_measured(findings: &mut Vec<Finding>, label: String, path: &Path, note: &str) {
    push_measured_row(findings, label, path, note, EmptyRow::Keep);
}

fn push_measured_row(
    findings: &mut Vec<Finding>,
    label: String,
    path: &Path,
    note: &str,
    empty_row: EmptyRow,
) {
    let measured = measure_lenient(path, &Default::default());
    if matches!(empty_row, EmptyRow::Skip) && measured.bytes == 0 && measured.unread == 0 {
        return;
    }
    let mut note = note.to_owned();
    if let Some(lower_bound) = measured.lower_bound_note() {
        note.push_str(&format!("; {lower_bound}"));
    }
    let error = measured.partial_read_error(path);
    findings.push(Finding::new(
        label.clone(),
        Some(path.to_path_buf()),
        measured.bytes,
        &note,
        1,
        Action::Info,
    ));
    if let Some(error) = error {
        findings.push(project::error_finding(
            format!("{label}: partial size"),
            error,
        ));
    }
}

/// Records a folder this scan could not read, once however many walks reach it.
fn unread_once(unread: &mut Vec<project::UnreadFolder>, path: &Path, error: &anyhow::Error) {
    if !unread.iter().any(|folder| folder.path == path) {
        unread.push(project::UnreadFolder::new(path, error));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `.supergoal` that cannot be searched is where the scan could not
    /// look: it is named once beside the other unread folders, and the
    /// readable `.supergoal` in another project is still reported.
    #[test]
    fn an_unreadable_supergoal_withholds_only_itself() {
        let fixture = crate::ops::TestFixture::new("devtrim-leftovers-supergoal");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let root = home.join("dev");
        let evidence = root.join("readable/.supergoal/evidence");
        std::fs::create_dir_all(&evidence).unwrap();
        std::fs::write(evidence.join("run.log"), "log").unwrap();
        let blocked = root.join("blocked/.supergoal");
        std::fs::create_dir_all(blocked.join("evidence")).unwrap();
        let sealed = crate::ops::Unreadable::new(&blocked, 0o000);
        let ctx = Ctx {
            roots: vec![root.clone()],
            roots_origin: crate::safety::RootsOrigin::Flag,
            ..Ctx::for_test(home.clone())
        };

        let findings = Leftovers.scan(&ctx, &Default::default());

        drop(sealed);
        let findings = findings.unwrap();
        let reported = findings
            .iter()
            .filter_map(Finding::target)
            .collect::<Vec<_>>();
        assert_eq!(reported, vec![evidence.as_path()], "{findings:?}");
        let errors = findings
            .iter()
            .filter_map(Finding::scan_error)
            .collect::<Vec<_>>();
        assert_eq!(errors.len(), 1, "{findings:?}");
        assert_eq!(
            errors[0].matches(&*blocked.to_string_lossy()).count(),
            1,
            "{errors:?}"
        );
    }

    #[test]
    fn git_temporary_findings_deduplicate_shared_objects_and_skip_symlinks() {
        let fixture = crate::ops::TestFixture::new("devtrim-leftovers-tmp-objdir");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let root = home.join("dev");
        let main_repo = root.join("app");
        let objects = main_repo.join(".git/objects");
        let debris = objects.join("tmp_objdir-incoming-123456");
        std::fs::create_dir_all(&debris).unwrap();
        std::fs::write(debris.join("pack"), "abandoned pack bytes").unwrap();
        std::fs::create_dir_all(objects.join("pack")).unwrap();
        let outside = home.join("outside-dir");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, objects.join("tmp_objdir-symlink")).unwrap();

        // A linked worktree pointing back to the same repository's objects store
        // must not report the shared `tmp_objdir-*` a second time.
        let worktree_gitdir = main_repo.join(".git/worktrees/feature");
        std::fs::create_dir_all(&worktree_gitdir).unwrap();
        std::fs::write(worktree_gitdir.join("commondir"), "../..\n").unwrap();
        let linked = root.join("app-feature");
        std::fs::create_dir_all(&linked).unwrap();
        std::fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", worktree_gitdir.display()),
        )
        .unwrap();

        let ctx = Ctx {
            roots: vec![root],
            roots_origin: crate::safety::RootsOrigin::Flag,
            ..Ctx::for_test(home)
        };
        let findings = Leftovers.scan(&ctx, &Default::default()).unwrap();
        let reported: Vec<_> = findings.iter().filter_map(Finding::target).collect();
        assert_eq!(reported, vec![debris.as_path()], "{findings:?}");
        assert_eq!(findings[0].action, Action::Info);
        assert!(findings[0].size_bytes > 0);
    }

    #[test]
    fn local_model_stores_report_non_empty_real_directories_only() {
        let fixture = crate::ops::TestFixture::new("devtrim-leftovers-models");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();

        let ollama = home.join(".ollama/models");
        std::fs::create_dir_all(&ollama).unwrap();
        std::fs::write(ollama.join("weights.bin"), "weights").unwrap();

        // Symlinked LM Studio store must be ignored.
        let external = home.join("external-models");
        std::fs::create_dir_all(&external).unwrap();
        std::fs::write(external.join("weights.bin"), "weights").unwrap();
        std::fs::create_dir_all(home.join(".lmstudio")).unwrap();
        std::os::unix::fs::symlink(&external, home.join(".lmstudio/models")).unwrap();

        let ctx = Ctx {
            roots: vec![home.join("empty-root")],
            roots_origin: crate::safety::RootsOrigin::Flag,
            ..Ctx::for_test(home)
        };
        let findings = Leftovers.scan(&ctx, &Default::default()).unwrap();
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].target(), Some(ollama.as_path()));
        assert_eq!(findings[0].label, "Ollama local models");
        assert_eq!(findings[0].action, Action::Info);
        assert!(findings[0].size_bytes > 0);
    }

    #[test]
    fn supergoal_skips_symlinks_and_gitdir_rejects_trailing_slash_or_dot() {
        let fixture = crate::ops::TestFixture::new("devtrim-leftovers-hardening");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let root = home.join("dev");

        // Symlinked `.supergoal/evidence` and `.supergoal/perf` must never be followed.
        let outside = home.join("outside-secret");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("data.bin"), "secret").unwrap();
        let supergoal = root.join("proj/.supergoal");
        std::fs::create_dir_all(&supergoal).unwrap();
        std::os::unix::fs::symlink(&outside, supergoal.join("evidence")).unwrap();
        std::os::unix::fs::symlink(&outside, supergoal.join("perf")).unwrap();

        // `.git` gitfile ending with `/` or `/.` must be rejected by
        // `leads_out_of_scope` even when pointing inside `scoped_roots`.
        let real_gitdir = root.join("real-gitdir");
        std::fs::create_dir_all(real_gitdir.join("objects/tmp_objdir-a")).unwrap();
        std::fs::write(real_gitdir.join("objects/tmp_objdir-a/pack"), "bytes").unwrap();
        let scoped_roots = vec![(root.clone(), root.clone())];
        for (name, suffix) in [("slash-repo", "/"), ("dot-repo", "/.")] {
            let repo = root.join(name);
            std::fs::create_dir_all(&repo).unwrap();
            std::fs::write(
                repo.join(".git"),
                format!("gitdir: {}{suffix}\n", real_gitdir.display()),
            )
            .unwrap();
            assert!(
                leads_out_of_scope(&repo, Some(&repo), &scoped_roots).unwrap(),
                "gitdir ending in `{suffix}` must be rejected"
            );
        }

        // Positive controls: a real `.supergoal/evidence` directory and a valid
        // gitfile without trailing `/` or `/.` must still be reported by scan.
        let valid_evidence = root.join("clean-proj/.supergoal/evidence");
        std::fs::create_dir_all(&valid_evidence).unwrap();
        std::fs::write(valid_evidence.join("run.log"), "ok").unwrap();
        let valid_repo = root.join("valid-repo");
        std::fs::create_dir_all(&valid_repo).unwrap();
        std::fs::write(
            valid_repo.join(".git"),
            format!("gitdir: {}\n", real_gitdir.display()),
        )
        .unwrap();
        assert!(
            !leads_out_of_scope(&valid_repo, Some(&valid_repo), &scoped_roots).unwrap(),
            "positive control: valid in-scope gitfile without trailing slash/dot must be accepted"
        );

        let ctx = Ctx {
            roots: vec![root],
            roots_origin: crate::safety::RootsOrigin::Flag,
            ..Ctx::for_test(home)
        };
        let findings = Leftovers.scan(&ctx, &Default::default()).unwrap();
        let mut reported: Vec<_> = findings.iter().filter_map(Finding::target).collect();
        reported.sort();
        let valid_debris = real_gitdir.join("objects/tmp_objdir-a");
        let mut expected = vec![valid_evidence.as_path(), valid_debris.as_path()];
        expected.sort();
        assert_eq!(
            reported, expected,
            "only real .supergoal children and valid in-scope gitdirs may be reported: {findings:?}"
        );
    }

    #[test]
    fn supplemental_walk_never_follows_symlinked_child_and_reports_unreadable_direct_git() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let fixture = crate::ops::TestFixture::new("devtrim-leftovers-supplemental-edges");
        let home = fixture.path().to_path_buf();
        let root = home.join("dev");
        let outside = home.join("outside-secret");
        let outside_evidence = outside.join(".supergoal/evidence");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside_evidence).unwrap();
        std::fs::write(outside_evidence.join("leak.txt"), "secret").unwrap();

        // If a discovered child turns into a symlink before the supplemental
        // walk runs, `follow_root_links(false)` must never traverse outside.
        let link = root.join("node_modules");
        symlink(&outside, &link).unwrap();
        let mut unread = Vec::new();
        let mut findings = Vec::new();
        walk_supergoal_dirs(&link, 1, false, &mut unread, &mut findings);
        assert!(
            findings.is_empty(),
            "symlinked supplemental child must not be traversed outside root: {findings:?}"
        );
        std::fs::remove_file(&link).unwrap();

        // An unreadable direct `.git` directory under a project root must still
        // surface as a named `leftovers` unread-folder finding even when reusing
        // the bulk `ProjectRootScan`.
        let direct_git = root.join(".git");
        std::fs::create_dir_all(&direct_git).unwrap();
        std::fs::set_permissions(&direct_git, std::fs::Permissions::from_mode(0o000)).unwrap();

        let ctx = Ctx {
            roots: vec![root.clone()],
            roots_origin: crate::safety::RootsOrigin::Flag,
            ..Ctx::for_test(home)
        };
        let findings = Leftovers.scan(&ctx, &Default::default()).unwrap();
        std::fs::set_permissions(&direct_git, std::fs::Permissions::from_mode(0o755)).unwrap();

        let has_unread_git = findings.iter().any(|finding| {
            matches!(finding.action, Action::Info)
                && finding.scan_error().is_some()
                && finding.label.contains("leftovers")
                && finding.note.contains(".git")
        });
        assert!(
            has_unread_git,
            "unreadable direct .git must be named as an unread leftovers folder: {findings:?}"
        );
    }

    #[test]
    fn temporary_pack_handle_fails_on_regular_file_and_skips_symlink_or_missing() {
        let fixture = crate::ops::TestFixture::new("devtrim-leftovers-pack-fd");
        let home = fixture.path().to_path_buf();
        let dev = home.join("dev");
        let outside = home.join("outside-pack");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("tmp_pack_escape"), "escape").unwrap();

        let regular = dev.join("regular-pack");
        std::fs::create_dir_all(regular.join(".git/objects")).unwrap();
        std::fs::write(regular.join(".git/objects/pack"), "not-a-dir").unwrap();

        let linked = dev.join("symlink-pack");
        std::fs::create_dir_all(linked.join(".git/objects")).unwrap();
        std::os::unix::fs::symlink(&outside, linked.join(".git/objects/pack")).unwrap();

        let missing = dev.join("missing-pack");
        std::fs::create_dir_all(missing.join(".git/objects")).unwrap();

        let scoped_roots = vec![(dev.clone(), dev.canonicalize().unwrap())];
        let mut seen = HashSet::new();
        let mut findings = Vec::new();

        let error = git_temporary_findings(
            &regular,
            regular.canonicalize().ok().as_deref(),
            &scoped_roots,
            &mut seen,
            &mut findings,
        )
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("Not a directory"),
            "regular file at .git/objects/pack must fail closed with ENOTDIR: {error:#}"
        );

        git_temporary_findings(
            &linked,
            linked.canonicalize().ok().as_deref(),
            &scoped_roots,
            &mut seen,
            &mut findings,
        )
        .unwrap();
        git_temporary_findings(
            &missing,
            missing.canonicalize().ok().as_deref(),
            &scoped_roots,
            &mut seen,
            &mut findings,
        )
        .unwrap();
        assert!(
            findings.is_empty(),
            "symlinked or missing pack dir must produce no findings: {findings:?}"
        );
    }
}
