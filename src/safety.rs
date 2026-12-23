//! Safety core: context, danger gating, protected paths, and size guards.

use anyhow::{Context, Result, bail};
use colored::Colorize;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io::IsTerminal;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::time::Duration;

use crate::cli::Cli;
use crate::ops::Finding;
use crate::process::{BoundedCommand as _, PROBE_TIMEOUT};

pub(crate) const DATA_LOSS_NOTICE: &str = "Applying this plan can delete data. devtrim is provided AS IS, without warranties; you assume the risk for the exact targets shown. Keep backups and grant macOS permissions manually only when you understand the request.";

const PROTECTED: &[&str] = &[
    "/",
    "/System",
    "/bin",
    "/sbin",
    "/usr",
    "/etc",
    "/var",
    "/private/etc",
    "/private/var",
    "/Applications",
    "/Library",
    "/boot",
    "/dev",
    "/Volumes",
];

const PROTECTED_USER: &[&str] = &["Library", ".ssh", ".gnupg"];

pub(crate) fn is_git_metadata_name(name: &OsStr) -> bool {
    name.as_encoded_bytes().eq_ignore_ascii_case(b".git")
}

// `Ctx::protect` predates apply-time alias revalidation and is also built
// directly by tests in other modules. Keep its `Vec<PathBuf>` shape while
// tagging values loaded from config as literal/resolved pairs.
const CONFIG_PROTECT_SNAPSHOT_MARKER: &str = "devtrim:protect-snapshot:v1";

pub(crate) struct Ctx {
    pub yes: bool,
    pub yolo: bool,
    pub json: bool,
    pub roots: Vec<PathBuf>,
    pub roots_origin: RootsOrigin,
    /// Days a repository must be inactive before its regenerable output is
    /// offered (`active_days`).
    pub active_days: u32,
    /// Days irreplaceable files — agent history, installer archives — must be
    /// untouched before they are offered (`retain_days`).
    pub retain_days: u32,
    pub home: PathBuf,
    pub protect: Vec<PathBuf>,
    pub journal_path: PathBuf,
    pub interactive: bool,
    pub(crate) diagnostic_output: DiagnosticOutput,
    pub(crate) diagnostics: Mutex<Vec<String>>,
    /// Journal failures observed after a mutation already succeeded; drained
    /// into the apply outcome so automation sees them with a nonzero status.
    pub(crate) journal_errors: Mutex<Vec<String>>,
    /// Every journaled result of this run, in order, kept even when the
    /// result record itself could not be written: the apply document reports
    /// each finding's outcome from these.
    pub(crate) apply_results: Mutex<Vec<crate::journal::JournalRecord>>,
    /// How far the apply in progress has gone and whether the operator asked
    /// it to stop; set by the TUI for one apply at a time, never by the CLI.
    pub(crate) apply_monitor: Mutex<Option<std::sync::Arc<crate::journal::ApplyMonitor>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiagnosticOutput {
    Stderr,
    Capture,
}

impl Ctx {
    pub(crate) fn from_cli(cli: &Cli) -> Result<Self> {
        let home = dirs_home()?;
        let cfg = home.join(".config/devtrim.toml");
        let file_cfg = load_config(&cfg)?;
        let cfg_roots = file_cfg.roots.unwrap_or_default();
        let (active_days, retain_days) =
            activity_windows(file_cfg.active_days, file_cfg.retain_days);
        let (protect, protect_warnings) =
            configured_protect(file_cfg.protect.unwrap_or_default(), &home)?;
        // Validated now so a malformed setting fails every command loudly, as
        // `protect` does; `agents` reads it again for each scan and apply.
        codex_homes_from(file_cfg.codex_homes.as_deref().unwrap_or_default(), &home)
            .with_context(|| format!("invalid config: {}", cfg.display()))?;
        let ResolvedRoots {
            roots,
            origin: roots_origin,
            warnings: root_warnings,
        } = resolve_roots(&cli.roots, &cfg_roots, &home)?;
        let journal_path = journal_path(&home);
        let ctx = Self {
            yes: cli.yes,
            yolo: cli.yolo,
            json: cli.json,
            roots,
            roots_origin,
            active_days,
            retain_days,
            protect,
            journal_path,
            interactive: std::io::stdin().is_terminal(),
            home,
            diagnostic_output: if matches!(
                cli.command.as_ref(),
                None | Some(
                    crate::cli::Command::Tui
                        | crate::cli::Command::Dashboard { .. }
                        | crate::cli::Command::Mcp { .. }
                )
            ) {
                DiagnosticOutput::Capture
            } else {
                DiagnosticOutput::Stderr
            },
            diagnostics: Mutex::new(Vec::new()),
            journal_errors: Mutex::new(Vec::new()),
            apply_results: Mutex::new(Vec::new()),
            apply_monitor: Mutex::new(None),
        };
        for warning in root_warnings {
            ctx.diagnostic("warn", warning);
        }
        for warning in protect_warnings {
            ctx.diagnostic("warn", warning);
        }
        Ok(ctx)
    }

    /// A context for tests: confirmed (`yes`), non-interactive, default roots
    /// and windows, diagnostics captured, and the journal at
    /// `home/journal.jsonl`. Tests override fields with struct update syntax.
    #[cfg(test)]
    pub(crate) fn for_test(home: PathBuf) -> Self {
        Self {
            yes: true,
            yolo: false,
            json: false,
            roots: Vec::new(),
            roots_origin: RootsOrigin::Default,
            active_days: 30,
            retain_days: 30,
            protect: Vec::new(),
            journal_path: home.join("journal.jsonl"),
            home,
            interactive: false,
            diagnostic_output: DiagnosticOutput::Capture,
            diagnostics: Default::default(),
            journal_errors: Default::default(),
            apply_results: Default::default(),
            apply_monitor: Default::default(),
        }
    }

    pub(crate) fn diagnostic(&self, level: &str, message: impl Into<String>) {
        let message = message.into();
        match self.diagnostic_output {
            DiagnosticOutput::Capture => self
                .diagnostics
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(format!("{level}: {message}")),
            DiagnosticOutput::Stderr => {
                let label = match level {
                    "info" => level.dimmed(),
                    _ => level.yellow(),
                };
                eprintln!("{} {}", label, crate::report::terminal_safe(&message));
            }
        }
    }

    /// The scan roots, their origin, and how to change them, for previews of
    /// the categories that walk project folders.
    pub(crate) fn roots_note(&self) -> String {
        roots_note(&self.roots, self.roots_origin, &self.home)
    }

    pub(crate) fn take_diagnostics(&self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .diagnostics
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    pub(crate) fn record_journal_error(&self, message: String) {
        self.journal_errors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(message);
    }

    pub(crate) fn record_apply_result(&self, record: crate::journal::JournalRecord) {
        self.apply_results
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(record);
    }

    /// The monitor of the apply in progress, if one watches it.
    pub(crate) fn apply_monitor(&self) -> Option<std::sync::Arc<crate::journal::ApplyMonitor>> {
        self.apply_monitor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Watches the applies `apply` runs with `monitor`, and always clears it
    /// afterwards, so a stop asked of one apply can never refuse the next.
    pub(crate) fn with_apply_monitor<T>(
        &self,
        monitor: std::sync::Arc<crate::journal::ApplyMonitor>,
        apply: impl FnOnce() -> T,
    ) -> T {
        struct Clear<'a>(&'a Ctx);
        impl Drop for Clear<'_> {
            fn drop(&mut self) {
                *self
                    .0
                    .apply_monitor
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            }
        }
        *self
            .apply_monitor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(monitor);
        let _clear = Clear(self);
        apply()
    }

    pub(crate) fn take_apply_results(&self) -> Vec<crate::journal::JournalRecord> {
        std::mem::take(
            &mut *self
                .apply_results
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    pub(crate) fn take_journal_errors(&self) -> Vec<String> {
        std::mem::take(
            &mut *self
                .journal_errors
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

/// The configuration file as previews name it.
pub(crate) const CONFIG_DISPLAY_PATH: &str = "~/.config/devtrim.toml";

/// The two windows: `active_days` decides when a repository's regenerable
/// output is offered, `retain_days` when files nothing can regenerate (agent
/// history, installer archives) are. They answer different questions, so
/// lowering the first to free build output sooner must never shorten the
/// second: unset, retention is the project window or 30 days, whichever is
/// longer. Zero means one.
fn activity_windows(active: Option<u32>, retain: Option<u32>) -> (u32, u32) {
    let active = active.unwrap_or(30).max(1);
    let retain = retain.map_or(active.max(30), |days| days.max(1));
    (active, retain)
}

/// Where the project-folder scan roots came from. Previews name the roots and
/// their origin, so an empty result is never mistaken for a clean machine when
/// devtrim looked in only one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RootsOrigin {
    /// Neither `--root` nor a configured `roots`: the conventional folders.
    #[default]
    Default,
    /// `roots` in `~/.config/devtrim.toml`.
    Config,
    /// One or more `--root` flags.
    Flag,
}

/// Home-relative project folders scanned when neither `--root` nor `roots`
/// names any. Mole V1.56.0 searches the same conventional names by default
/// (`MOLE_PURGE_DEFAULT_SEARCH_PATHS` in `lib/clean/purge_shared.sh`); devtrim
/// adds `Developer`, the folder Finder marks with its developer icon. Like Mole
/// it includes `.codex/worktrees`, where Codex creates its managed worktrees
/// under its default `CODEX_HOME` (`$CODEX_HOME/worktrees`,
/// https://github.com/openai/codex/issues/10599; a relocated `CODEX_HOME` needs
/// `roots`), so the dependencies an
/// agent installed there are found; the worktrees themselves are repositories
/// the sink never removes. It leaves out Mole's `Library/CloudStorage`
/// (cloud-backed files inside the protected `~/Library`) and
/// `.claude/worktrees`: Claude Code creates its worktrees inside the repository
/// (`<repo>/.claude/worktrees/`: https://code.claude.com/docs/en/worktrees and
/// https://code.claude.com/docs/en/desktop, read 2026-09-28),
/// which the walk of that repository's root already reaches. A root says only
/// where to look: every finding still needs its category's corroborated name,
/// Git owner, and staleness, so a wider default adds no deletion authority.
const DEFAULT_PROJECT_ROOTS: [&str; 14] = [
    "dev",
    "Developer",
    "Development",
    "Projects",
    "Code",
    "GitHub",
    "Repos",
    "Workspace",
    "www",
    ".codex/worktrees",
    ".t3/worktrees",
    ".local/share/opencode/worktree",
    ".windsurf/worktrees",
    ".cursor/worktrees",
];

struct ResolvedRoots {
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) origin: RootsOrigin,
    pub(crate) warnings: Vec<String>,
}

/// `--root` flags replace configured roots, which replace the defaults.
/// A named root that does not exist is warned about, because a mistyped root
/// would otherwise scan nothing and report a clean machine; an absent default
/// folder is simply not one of this machine's project folders.
fn resolve_roots(flagged: &[String], configured: &[String], home: &Path) -> Result<ResolvedRoots> {
    let (named, origin) = if !flagged.is_empty() {
        (flagged, RootsOrigin::Flag)
    } else if !configured.is_empty() {
        (configured, RootsOrigin::Config)
    } else {
        return Ok(default_roots(home));
    };
    let mut warnings = Vec::new();
    let roots = named
        .iter()
        .map(|root| PathBuf::from(shellexpand(root, home)))
        .map(|root| {
            if root.exists() {
                let resolved = root
                    .canonicalize()
                    .with_context(|| format!("cannot resolve scan root: {}", root.display()))?;
                // Named explicitly, the home folder is honoured, but the
                // defaults refuse it for reasons the operator should see.
                if holds_home(&resolved, home) {
                    warnings.push(format!(
                        "scan root {} is the home folder or contains it; the walk enters every folder under it, which is slow and can trigger macOS privacy prompts for Desktop, Documents and Downloads",
                        resolved.display()
                    ));
                }
                if let Some(protected) = protected_system_root(&resolved) {
                    warnings.push(format!(
                        "scan root {} is inside {protected}, which devtrim never removes from; nothing under it is offered",
                        resolved.display()
                    ));
                }
                Ok(resolved)
            } else {
                warnings.push(format!(
                    "scan root does not exist and was skipped: {}",
                    root.display()
                ));
                Ok(root)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(ResolvedRoots {
        roots,
        origin,
        warnings,
    })
}

/// The conventional project folders that exist as readable directories, each
/// scanned once: a folder linked into another default root is already walked
/// through it. A default folder that cannot be resolved or read is skipped
/// with a warning rather than failing every project command: nobody asked
/// devtrim to look there, and before these defaults existed only `~/dev` could
/// fail a scan that way.
fn default_roots(home: &Path) -> ResolvedRoots {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut warnings = Vec::new();
    for name in DEFAULT_PROJECT_ROOTS {
        let candidate = home.join(name);
        let resolved =
            crate::ops::project::is_directory_if_present(&candidate).and_then(|present| {
                if !present {
                    return Ok(None);
                }
                let root = candidate.canonicalize().with_context(|| {
                    format!("cannot resolve scan root: {}", candidate.display())
                })?;
                // A folder linked to the home folder or above it would turn a
                // default into the whole home or disk, which only an explicit
                // `--root` or `roots` may ask for.
                if holds_home(&root, home) {
                    anyhow::bail!(
                        "{} resolves to {}, which is the home folder or contains it; name it with --root to scan it",
                        candidate.display(),
                        root.display()
                    );
                }
                std::fs::read_dir(&root)
                    .with_context(|| format!("cannot read scan root: {}", candidate.display()))?;
                Ok(Some(root))
            });
        match resolved {
            Ok(Some(root)) => found.push(root),
            Ok(None) => {}
            Err(error) => warnings.push(format!("default project folder skipped: {error:#}")),
        }
    }
    let roots = found
        .iter()
        .filter(|root| {
            !found
                .iter()
                .any(|other| other != *root && root.starts_with(other))
        })
        .fold(Vec::new(), |mut roots, root| {
            if !roots.contains(root) {
                roots.push(root.clone());
            }
            roots
        });
    ResolvedRoots {
        roots,
        origin: RootsOrigin::Default,
        warnings,
    }
}

/// Whether `root` is the home folder or holds it, judged by the volume's
/// identity as well as by spelling. macOS reaches one folder by more than one
/// path — `/Users/<name>` and the data-volume firmlink
/// `/System/Volumes/Data/Users/<name>`, `/var` and `/private/var` — and
/// realpath keeps the spelling it was given, so each tail of the home path is
/// looked for under `root` by device and inode. When home's own identity cannot
/// be read the answer is yes: a default that might be the whole home is refused.
pub(crate) fn holds_home(root: &Path, home: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    if home.starts_with(root) {
        return true;
    }
    let Ok(metadata) = std::fs::metadata(home) else {
        return true;
    };
    let identity = (metadata.dev(), metadata.ino());
    let names = home
        .components()
        .filter_map(|component| match component {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect::<Vec<_>>();
    (0..=names.len()).any(|start| {
        let tail = names[start..].iter().collect::<PathBuf>();
        std::fs::metadata(root.join(tail))
            .is_ok_and(|candidate| (candidate.dev(), candidate.ino()) == identity)
    })
}

/// One line naming the scan roots and how to change them.
pub(crate) fn roots_note(roots: &[PathBuf], origin: RootsOrigin, home: &Path) -> String {
    let shown = |path: &Path| match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    };
    let list = roots
        .iter()
        .map(|root| shown(root))
        .collect::<Vec<_>>()
        .join(", ");
    match origin {
        RootsOrigin::Default if roots.is_empty() => format!(
            "scan roots: none; no default project folder exists (~/{}); pass --root or set `roots` in {CONFIG_DISPLAY_PATH}",
            DEFAULT_PROJECT_ROOTS.join(", ~/")
        ),
        RootsOrigin::Default => format!(
            "scan roots: {list} (default project folders; --root or `roots` in {CONFIG_DISPLAY_PATH} replaces them)"
        ),
        RootsOrigin::Config => format!(
            "scan roots: {list} (from `roots` in {CONFIG_DISPLAY_PATH}; --root replaces them)"
        ),
        RootsOrigin::Flag => format!("scan roots: {list} (from --root)"),
    }
}

fn verify_execution_identity(
    ruid: u32,
    euid: u32,
    rgid: u32,
    egid: u32,
    home_uid: u32,
    canonical_home: &Path,
) -> Result<()> {
    if ruid != euid {
        bail!("refusing to run with effective UID {euid} different from real UID {ruid}");
    }
    if rgid != egid {
        bail!("refusing to run with effective GID {egid} different from real GID {rgid}");
    }
    if home_uid != euid {
        bail!(
            "refusing to run as UID {euid} when $HOME ({}) is owned by UID {home_uid} \
             (do not run devtrim under sudo with a preserved HOME)",
            canonical_home.display()
        );
    }
    Ok(())
}

fn dirs_home() -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;

    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .map_err(|_| anyhow::anyhow!("$HOME not set"))?;
    let canonical = home
        .canonicalize()
        .with_context(|| format!("cannot resolve $HOME: {}", home.display()))?;
    let home_metadata = std::fs::metadata(&canonical)
        .with_context(|| format!("cannot inspect $HOME: {}", canonical.display()))?;
    if !home_metadata.is_dir() {
        bail!("$HOME is not a directory: {}", canonical.display());
    }
    verify_execution_identity(
        rustix::process::getuid().as_raw(),
        rustix::process::geteuid().as_raw(),
        rustix::process::getgid().as_raw(),
        rustix::process::getegid().as_raw(),
        home_metadata.uid(),
        &canonical,
    )?;
    Ok(canonical)
}

/// `~` is the home folder and `~/rest` a path inside it, as a shell reads
/// them; anything else is taken as written.
fn shellexpand(value: &str, home: &Path) -> String {
    if value == "~" {
        return home.display().to_string();
    }
    value.strip_prefix("~/").map_or_else(
        || value.to_string(),
        |rest| home.join(rest).display().to_string(),
    )
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileCfg {
    roots: Option<Vec<String>>,
    active_days: Option<u32>,
    retain_days: Option<u32>,
    protect: Option<Vec<String>>,
    codex_homes: Option<Vec<String>>,
}

const CONFIG_MAX_BYTES: u64 = 1024 * 1024;

/// A config owned by the current user or by root: root can already change
/// anything this user runs, and Nix home-manager links `~/.config/devtrim.toml`
/// to a root-owned file in `/nix/store`. Any other owner could steer cleanup.
pub(crate) fn config_owner_trusted(owner: u32, euid: u32) -> bool {
    owner == euid || owner == 0
}

/// How often a permission check starts over when its object changed under it.
const PERMISSION_READS: usize = 100;

/// Runs `check` on an open config file or folder until nothing changed meanwhile.
///
/// The mode and the ACL are read by separate calls, and an account the ACL lets
/// change permissions could swap one grant for the other between them, so both
/// must describe one state: any such change moves ctime. So does creating or
/// removing an entry in a folder, which a home folder in use sees all the time,
/// so a moved ctime starts the whole check over instead of refusing.
fn check_settled(
    fd: &impl rustix::fd::AsFd,
    what: &str,
    path: &Path,
    check: impl Fn(&rustix::fs::Stat) -> Result<()>,
) -> Result<()> {
    let read = || {
        rustix::fs::fstat(fd)
            .map_err(std::io::Error::from)
            .with_context(|| format!("cannot inspect {what}: {}", path.display()))
    };
    let mut before = read()?;
    for _ in 0..PERMISSION_READS {
        check(&before)?;
        let after = read()?;
        if (
            after.st_mode,
            after.st_uid,
            after.st_ctime,
            after.st_ctime_nsec,
        ) == (
            before.st_mode,
            before.st_uid,
            before.st_ctime,
            before.st_ctime_nsec,
        ) {
            return Ok(());
        }
        before = after;
    }
    bail!(
        "refusing {what} whose permissions kept changing while they were checked: {}",
        path.display()
    );
}

/// Refuses an open config file, or a folder on the way to one, that an account
/// other than `euid` or root could change. The config steers cleanup
/// (`codex_homes`, the windows, `protect`): `staff` is every local account's
/// group, and an ACL can grant what the mode bits withhold. `sticky_allowed`
/// admits a shared folder such as `/private/tmp`, never the immediate parent.
fn verify_config_permissions(
    fd: &impl rustix::fd::AsFd,
    what: &str,
    sticky_allowed: bool,
    euid: u32,
    path: &Path,
) -> Result<()> {
    // On a volume mounted to ignore ownership every account is each file's
    // owner, so the owner and mode read below would prove nothing.
    const MNT_IGNORE_OWNERSHIP: u32 = 0x0020_0000;
    let volume = rustix::fs::fstatfs(fd)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot read the volume of {what}: {}", path.display()))?;
    if volume.f_flags & MNT_IGNORE_OWNERSHIP != 0 {
        bail!(
            "refusing {what} on a volume that ignores ownership: {}",
            path.display()
        );
    }
    check_settled(fd, what, path, |stat| {
        if !config_owner_trusted(stat.st_uid, euid) {
            bail!(
                "refusing {what} owned by UID {} (expected {euid} or root): {}",
                stat.st_uid,
                path.display()
            );
        }
        let mode = u32::from(stat.st_mode) & 0o7777;
        let sticky = mode & 0o1000 != 0;
        if mode & 0o022 != 0 && !(sticky_allowed && sticky) {
            bail!(
                "refusing {what} that its group or others can write (mode {mode:o}; check its contents, then chmod go-w): {}",
                path.display()
            );
        }
        if apfs_size::fd_has_acl_allow(fd)
            .with_context(|| format!("cannot inspect ACLs of {what}: {}", path.display()))?
        {
            bail!(
                "refusing {what}: an extended ACL grants access to another account (check its contents, list entries with ls -le, remove the granting one with chmod -a# <index>): {}",
                path.display()
            );
        }
        Ok(())
    })
}

/// Maximum symlink hops followed while resolving `~/.config/devtrim.toml`
/// (matches macOS `MAXSYMLINKS` / POSIX `_POSIX_SYMLINK_MAX`).
const MAX_CONFIG_SYMLINK_HOPS: usize = 32;

fn requires_directory_target(bytes: &[u8]) -> bool {
    bytes.ends_with(b"/")
        || bytes == b"."
        || bytes.ends_with(b"/.")
        || bytes == b".."
        || bytes.ends_with(b"/..")
}

/// The segments a link's target adds to the walk.
fn link_segments(target: &Path) -> Result<Vec<std::ffi::OsString>> {
    let mut segments = Vec::new();
    for component in target.components() {
        match component {
            std::path::Component::RootDir | std::path::Component::CurDir => {}
            std::path::Component::ParentDir => segments.push("..".into()),
            std::path::Component::Normal(part) => segments.push(part.to_os_string()),
            std::path::Component::Prefix(_) => bail!(
                "refusing non-normal config symlink target: {}",
                target.display()
            ),
        }
    }
    Ok(segments)
}

/// Walks and verifies every ancestor directory and every intermediate symlink
/// hop from `/` down to the final regular config file, returning `Ok(None)`
/// only when no config file or symlink exists before observation.
///
/// Security invariants (D-20 / A-1):
/// - Every directory opened along the walk (including every intermediate
///   directory reached across any symlink target, such as `/var -> private/var`
///   or Nix home-manager `~/.config/devtrim.toml -> /nix/store/...`) is opened
///   with `O_NOFOLLOW | O_DIRECTORY` and verified by [`verify_config_permissions`].
/// - Every symlink encountered is verified via `statat(SYMLINK_NOFOLLOW)` to be
///   owned by `euid` or root before `readlinkat` expands its target into the
///   remaining path queue, so no untrusted intermediate directory can ever be
///   traversed by the kernel.
/// - The final regular file is opened via `openat(..., O_NOFOLLOW)` from its
///   verified destination parent descriptor (single resolution, no TOCTOU).
/// - Once the config leaf itself has been observed (e.g., as a symlink), any
///   subsequent `ENOENT` refuses fail-closed instead of silently falling back
///   to default config and dropping `protect`.
fn open_verified_config_file(path: &Path, euid: u32) -> Result<Option<rustix::fd::OwnedFd>> {
    use rustix::fs::{AtFlags, Mode, OFlags, open, openat, readlinkat, statat};
    use std::collections::VecDeque;
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};

    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let file_flags =
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;

    let absolute = abs(path);
    if requires_directory_target(path.as_os_str().as_bytes()) {
        bail!(
            "refusing config path requiring a directory target: {}",
            path.display()
        );
    }
    let mut pending: VecDeque<OsString> = VecDeque::new();
    for component in absolute.components() {
        match component {
            std::path::Component::RootDir => {}
            std::path::Component::Normal(seg) => pending.push_back(seg.to_os_string()),
            _ => bail!(
                "refusing non-normal path component in config path: {}",
                path.display()
            ),
        }
    }
    if pending.is_empty() {
        bail!("config path has no filename: {}", path.display());
    }

    let open_verified_root = || -> Result<std::fs::File> {
        let root_fd = std::fs::File::from(
            open(Path::new("/"), dir_flags, Mode::empty())
                .map_err(std::io::Error::from)
                .context("cannot open root directory while verifying config")?,
        );
        verify_config_permissions(&root_fd, "config ancestor", true, euid, Path::new("/"))?;
        Ok(root_fd)
    };

    let mut current = open_verified_root()?;
    let mut stack: Vec<(std::fs::File, PathBuf)> = Vec::new();
    let mut walked = PathBuf::from("/");
    let mut hops = 0usize;
    let mut observed_config = false;

    while let Some(segment) = pending.pop_front() {
        let is_leaf = pending.is_empty();
        let next_walked = walked.join(&segment);

        if is_leaf {
            match openat(&current, segment.as_os_str(), file_flags, Mode::empty()) {
                Ok(fd) => {
                    verify_config_permissions(&current, "config ancestor", false, euid, &walked)?;
                    return Ok(Some(fd));
                }
                Err(rustix::io::Errno::NOENT) if !observed_config => return Ok(None),
                Err(rustix::io::Errno::NOENT) => {
                    bail!(
                        "refusing config that disappeared during symlink resolution: {}",
                        path.display()
                    );
                }
                Err(rustix::io::Errno::LOOP) => {
                    verify_config_permissions(&current, "config ancestor", false, euid, &walked)?;
                    observed_config = true;
                    hops += 1;
                    if hops > MAX_CONFIG_SYMLINK_HOPS {
                        bail!(
                            "refusing config with too many symlink hops: {}",
                            path.display()
                        );
                    }
                    let link_stat =
                        statat(&current, segment.as_os_str(), AtFlags::SYMLINK_NOFOLLOW)
                            .map_err(std::io::Error::from)
                            .with_context(|| {
                                format!("cannot inspect config symlink: {}", next_walked.display())
                            })?;
                    if !config_owner_trusted(link_stat.st_uid, euid) {
                        bail!(
                            "refusing config symlink owned by UID {} (expected {euid} or root): {}",
                            link_stat.st_uid,
                            next_walked.display()
                        );
                    }
                    let target_raw = readlinkat(&current, segment.as_os_str(), Vec::new())
                        .map_err(std::io::Error::from)
                        .with_context(|| {
                            format!("cannot read config symlink: {}", next_walked.display())
                        })?;
                    let target_bytes = target_raw.into_bytes();
                    if requires_directory_target(&target_bytes) {
                        bail!(
                            "refusing config symlink requiring a directory target: {}",
                            next_walked.display()
                        );
                    }
                    let target_path = PathBuf::from(OsString::from_vec(target_bytes));
                    let is_abs = target_path.is_absolute();
                    let expanded = link_segments(&target_path)?;
                    if expanded.is_empty() {
                        bail!(
                            "refusing empty config symlink target at {}",
                            next_walked.display()
                        );
                    }
                    for part in expanded.into_iter().rev() {
                        pending.push_front(part);
                    }
                    if is_abs {
                        current = open_verified_root()?;
                        stack.clear();
                        walked = PathBuf::from("/");
                    }
                }
                Err(error) => {
                    return Err(std::io::Error::from(error))
                        .with_context(|| format!("cannot read config: {}", path.display()));
                }
            }
            continue;
        }

        if segment == ".." {
            if let Some((parent_fd, parent_path)) = stack.pop() {
                current = parent_fd;
                walked = parent_path;
            }
            continue;
        }
        let is_immediate_parent = pending.len() == 1 && pending[0] != "..";
        match openat(&current, segment.as_os_str(), dir_flags, Mode::empty()) {
            Ok(fd) => {
                let next_fd = std::fs::File::from(fd);
                verify_config_permissions(
                    &next_fd,
                    "config ancestor",
                    !is_immediate_parent,
                    euid,
                    &next_walked,
                )?;
                stack.push((current, walked));
                current = next_fd;
                walked = next_walked;
            }
            Err(rustix::io::Errno::NOENT) if !observed_config => return Ok(None),
            Err(rustix::io::Errno::NOENT) => {
                bail!(
                    "refusing config whose symlink target ancestor disappeared: {}",
                    next_walked.display()
                );
            }
            Err(rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR) => {
                let link_stat =
                    match statat(&current, segment.as_os_str(), AtFlags::SYMLINK_NOFOLLOW) {
                        Ok(stat) => stat,
                        Err(rustix::io::Errno::NOENT) if !observed_config => return Ok(None),
                        Err(error) => {
                            return Err(std::io::Error::from(error)).with_context(|| {
                                format!("cannot inspect config ancestor: {}", next_walked.display())
                            });
                        }
                    };
                if rustix::fs::FileType::from_raw_mode(link_stat.st_mode)
                    != rustix::fs::FileType::Symlink
                {
                    bail!(
                        "refusing non-directory config ancestor: {}",
                        next_walked.display()
                    );
                }
                if !config_owner_trusted(link_stat.st_uid, euid) {
                    bail!(
                        "refusing symlinked config ancestor owned by UID {} (expected {euid} or root): {}",
                        link_stat.st_uid,
                        next_walked.display()
                    );
                }
                hops += 1;
                if hops > MAX_CONFIG_SYMLINK_HOPS {
                    bail!(
                        "refusing config with too many symlink hops at {}",
                        next_walked.display()
                    );
                }
                let target_raw = readlinkat(&current, segment.as_os_str(), Vec::new())
                    .map_err(std::io::Error::from)
                    .with_context(|| {
                        format!(
                            "cannot read config ancestor symlink: {}",
                            next_walked.display()
                        )
                    })?;
                let target_path = PathBuf::from(OsString::from_vec(target_raw.into_bytes()));
                let is_abs = target_path.is_absolute();
                let expanded = link_segments(&target_path)?;
                for part in expanded.into_iter().rev() {
                    pending.push_front(part);
                }
                if is_abs {
                    current = open_verified_root()?;
                    stack.clear();
                    walked = PathBuf::from("/");
                }
            }
            Err(error) => {
                return Err(std::io::Error::from(error)).with_context(|| {
                    format!("cannot open config ancestor: {}", next_walked.display())
                });
            }
        }
    }
    Ok(None)
}

fn load_config(path: &Path) -> Result<FileCfg> {
    use std::io::Read;

    let euid = rustix::process::geteuid().as_raw();
    let Some(descriptor) = open_verified_config_file(path, euid)? else {
        return Ok(FileCfg::default());
    };
    let stat = rustix::fs::fstat(&descriptor)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot inspect config: {}", path.display()))?;
    if rustix::fs::FileType::from_raw_mode(stat.st_mode) != rustix::fs::FileType::RegularFile {
        bail!("refusing non-regular config: {}", path.display());
    }
    verify_config_permissions(&descriptor, "config", false, euid, path)?;
    let mut file = std::fs::File::from(descriptor);
    let mut bytes = Vec::new();
    file.by_ref()
        .take(CONFIG_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("cannot read config: {}", path.display()))?;
    if bytes.len() as u64 > CONFIG_MAX_BYTES {
        bail!(
            "config exceeds {CONFIG_MAX_BYTES} bytes: {}",
            path.display()
        );
    }
    let contents = String::from_utf8(bytes)
        .with_context(|| format!("config is not valid UTF-8: {}", path.display()))?;
    parse_config_str(&contents).with_context(|| format!("invalid config: {}", path.display()))
}

pub(crate) fn parse_config_str(contents: &str) -> Result<FileCfg> {
    toml::from_str(contents).map_err(Into::into)
}

/// The additional Codex homes `codex_homes` names, which `agents` judges
/// exactly as it judges `~/.codex`, read from the configuration in `home`.
/// Read again by each `agents` scan and apply rather than kept from startup.
pub(crate) fn configured_codex_homes(home: &Path) -> Result<Vec<PathBuf>> {
    let path = home.join(".config/devtrim.toml");
    let config = load_config(&path)?;
    codex_homes_from(config.codex_homes.as_deref().unwrap_or_default(), home)
        .with_context(|| format!("invalid config: {}", path.display()))
}

/// Validates `codex_homes`. Each entry expands `~/`, must be absolute and made
/// only of normal components, and must name a real directory inside the home
/// folder reached through no link (Codex requires a configured `CODEX_HOME` to
/// exist already). It must be neither `~/.codex` itself, by spelling or by
/// device and inode, nor inside or around `~/.codex` or another entry, so no
/// folder is judged twice. Any entry that fails refuses the whole setting.
fn codex_homes_from(entries: &[String], home: &Path) -> Result<Vec<PathBuf>> {
    use std::os::unix::fs::MetadataExt;

    let default = home.join(".codex");
    let default_identity = match std::fs::metadata(&default) {
        Ok(metadata) => Some((metadata.dev(), metadata.ino())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", default.display()));
        }
    };
    let mut homes: Vec<PathBuf> = Vec::with_capacity(entries.len());
    for entry in entries {
        let candidate = PathBuf::from(shellexpand(entry, home));
        if !candidate.is_absolute() {
            bail!("codex_homes entry `{entry}` must expand to an absolute candidate");
        }
        if candidate.components().any(|component| {
            matches!(
                component,
                std::path::Component::CurDir | std::path::Component::ParentDir
            )
        }) {
            bail!("codex_homes entry `{entry}` must not contain `.` or `..`");
        }
        if !candidate.starts_with(home) || candidate == home {
            bail!("codex_homes entry `{entry}` must be a folder inside the home folder");
        }
        let metadata = std::fs::symlink_metadata(&candidate).with_context(|| {
            format!(
                "codex_homes entry `{entry}` is not an existing directory: {}",
                candidate.display()
            )
        })?;
        if !metadata.file_type().is_dir() {
            bail!(
                "codex_homes entry `{entry}` is not a real directory: {}",
                candidate.display()
            );
        }
        let resolved = candidate
            .canonicalize()
            .with_context(|| format!("cannot resolve codex_homes entry `{entry}`"))?;
        if resolved != candidate {
            bail!(
                "codex_homes entry `{entry}` is reached through a link or another spelling: {} -> {}",
                candidate.display(),
                resolved.display()
            );
        }
        if candidate == default || default_identity == Some((metadata.dev(), metadata.ino())) {
            bail!("codex_homes entry `{entry}` is `~/.codex`, which is always judged");
        }
        if let Some(other) = std::iter::once(&default)
            .chain(&homes)
            .find(|other| candidate.starts_with(other) || other.starts_with(&candidate))
        {
            bail!(
                "codex_homes entry `{entry}` overlaps {}, so one folder would be judged twice",
                other.display()
            );
        }
        homes.push(candidate);
    }
    Ok(homes)
}

fn configured_protect(entries: Vec<String>, home: &Path) -> Result<(Vec<PathBuf>, Vec<String>)> {
    let mut protect = Vec::with_capacity(entries.len().saturating_mul(2).saturating_add(1));
    let mut warnings = Vec::new();
    if !entries.is_empty() {
        protect.push(PathBuf::from(CONFIG_PROTECT_SNAPSHOT_MARKER));
    }
    for entry in entries {
        let expanded = PathBuf::from(shellexpand(&entry, home));
        if !expanded.is_absolute() {
            bail!("protect entry `{entry}` must expand to an absolute path");
        }
        let cleaned = clean(&expanded);
        let mut resolved_snapshot = cleaned.clone();
        // A protect entry that resolves to nothing usually means a typo, and a
        // typo in a safety valve must be loud, not silent.
        if cleaned.exists() {
            // Scanners report canonical paths, so a symlinked entry must also
            // match its resolved form; keep the literal spelling as well.
            let resolved = cleaned.canonicalize().with_context(|| {
                format!(
                    "cannot resolve protect entry `{entry}`: {}",
                    cleaned.display()
                )
            })?;
            resolved_snapshot = clean(&resolved);
        } else {
            // Resolve the longest existing ancestor so an unresolved protected
            // descendant still protects an existing symlinked or Unicode-spelled
            // ancestor against cleanup.
            if let Some(prefix_resolved) = resolve_existing_prefix(&cleaned) {
                resolved_snapshot = prefix_resolved;
            }
            warnings.push(format!(
                "protect entry `{entry}` does not currently resolve to an existing path"
            ));
        }
        protect.push(cleaned);
        protect.push(resolved_snapshot);
    }
    Ok((protect, warnings))
}

/// Journal location without loading cleanup configuration: recovery commands
/// must work even when `devtrim.toml` is malformed.
pub(crate) fn default_journal_path() -> Result<PathBuf> {
    Ok(journal_path(&dirs_home()?))
}

pub(crate) fn state_file_path(home: &Path, filename: &str) -> PathBuf {
    let state_home = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".local/state"));
    clean(&state_home.join("devtrim").join(filename))
}

fn journal_path(home: &Path) -> PathBuf {
    state_file_path(home, "journal.jsonl")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    pub(crate) dev: u64,
    pub(crate) ino: u64,
    #[cfg(target_os = "macos")]
    pub(crate) generation: u32,
}

impl FileIdentity {
    pub(crate) fn from_std_metadata(metadata: &std::fs::Metadata) -> Self {
        #[cfg(target_os = "macos")]
        use std::os::macos::fs::MetadataExt as _;
        use std::os::unix::fs::MetadataExt as _;

        Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
            #[cfg(target_os = "macos")]
            generation: metadata.st_gen(),
        }
    }

    pub(crate) fn from_rustix_stat(metadata: &rustix::fs::Stat) -> Self {
        Self {
            dev: metadata.st_dev as u64,
            ino: metadata.st_ino,
            #[cfg(target_os = "macos")]
            generation: metadata.st_gen,
        }
    }
}

/// A pathname that passed the deletion boundary's current safety checks.
///
/// Validation resolves the parent before the sink opens its directory handle;
/// target identity is rechecked through that handle before deletion.
#[derive(Debug)]
pub(crate) struct VerifiedTarget {
    path: PathBuf,
    markers: MarkerGrant,
    /// A Trash entry time the sink must still find on the target, or it
    /// refuses: [`VerifiedTarget::require_trash_entry`].
    trash_entry: Option<crate::journal::EntryChanged>,
}

/// The nested Git markers the sink may tolerate inside one target. Validation
/// grants none; each is granted only with proof of what makes it safe, so a
/// target reached any other way keeps the refusal. The sink still checks
/// every marker's exact shape.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MarkerGrant {
    /// uv's empty `.git` in `sdists-v<N>`: granted while uv's cache lock on
    /// this exact root is held, or to a tree in the Trash, where no uv uses it.
    uv: bool,
    /// Owner write and search permission added, through each folder's open
    /// handle, to a read-only folder the current user owns, so a permanent
    /// removal can delete its entries: granted only to a direct Trash child,
    /// whose purge the operator confirmed by its size. Go leaves its module
    /// cache read-only, and `clean caches` moves it to the Trash.
    owned_permissions: bool,
}

impl MarkerGrant {
    pub(crate) fn uv(&self) -> bool {
        self.uv
    }

    pub(crate) fn owned_permissions(&self) -> bool {
        self.owned_permissions
    }
}

impl VerifiedTarget {
    pub(crate) fn into_parts(self) -> (PathBuf, MarkerGrant) {
        (self.path, self.markers)
    }

    /// The Trash entry time the sink must still find, if one is required.
    pub(crate) fn required_trash_entry(&self) -> Option<crate::journal::EntryChanged> {
        self.trash_entry
    }

    /// Narrows the target to the Trash entry a narrowed purge matched: the
    /// sink refuses it once its status time differs, as it does after any
    /// rename, so an entry restored and trashed again after the preview is
    /// never removed for devtrim's earlier move.
    pub(crate) fn require_trash_entry(
        mut self,
        entry: Option<crate::journal::EntryChanged>,
    ) -> Self {
        self.trash_entry = entry;
        self
    }

    /// Lets the sink tolerate uv's source-distribution marker in this target,
    /// on proof that uv's cache lock on this exact root is held.
    pub(crate) fn grant_uv_marker(mut self, lock: &UvCacheLock) -> Result<Self> {
        if lock.root != self.path {
            bail!(
                "refusing uv marker grant: the held lock covers {}, not {}",
                lock.root.display(),
                self.path.display()
            );
        }
        self.markers.uv = true;
        Ok(self)
    }

    /// Lets the sink tolerate uv's marker in a tree directly in the Trash:
    /// `clean caches` moves the uv cache there, and no uv uses a cache that has
    /// moved away, so the lock guarded only its live location. The marker's
    /// exact shape and the tree's tag are still checked.
    pub(crate) fn grant_trashed_markers(mut self, trash: &Path) -> Result<Self> {
        if self.path.parent() != Some(trash) {
            bail!(
                "refusing Trash marker grant: {} is not directly in {}",
                self.path.display(),
                trash.display()
            );
        }
        self.markers.uv = true;
        self.markers.owned_permissions = true;
        Ok(self)
    }
}

/// An advisory `flock(2)` guard that explicitly calls `flock(Unlock)` in `Drop`.
///
/// On macOS, `flock(2)` locks belong to the open file description rather than
/// the descriptor. If another thread forks a child process in the window before
/// `O_CLOEXEC` closes duplicated descriptors at `exec`, simply dropping `File`
/// (`close`) can leave the lock held until the child finishes `exec`. Unlocking
/// explicitly before closing releases the lock immediately for all holders of
/// that open file description.
#[derive(Debug)]
pub(crate) struct FlockGuard {
    file: std::fs::File,
}

impl FlockGuard {
    pub(crate) fn lock_exclusive(file: std::fs::File) -> std::io::Result<Self> {
        rustix::fs::flock(&file, rustix::fs::FlockOperation::LockExclusive)
            .map_err(std::io::Error::from)?;
        Ok(Self { file })
    }

    pub(crate) fn lock_shared(file: std::fs::File) -> std::io::Result<Self> {
        rustix::fs::flock(&file, rustix::fs::FlockOperation::LockShared)
            .map_err(std::io::Error::from)?;
        Ok(Self { file })
    }

    pub(crate) fn try_lock_exclusive(file: std::fs::File) -> std::io::Result<Option<Self>> {
        match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(Self { file })),
            Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
            Err(error) => Err(std::io::Error::from(error)),
        }
    }

    pub(crate) fn file(&self) -> &std::fs::File {
        &self.file
    }

    pub(crate) fn file_mut(&mut self) -> &mut std::fs::File {
        &mut self.file
    }
}

impl Drop for FlockGuard {
    fn drop(&mut self) {
        let _ = rustix::fs::flock(&self.file, rustix::fs::FlockOperation::Unlock);
    }
}

/// uv's cache lock, held exclusively for as long as this value lives. Its only
/// constructor takes the lock, so holding one proves no uv process is using
/// that cache — the condition for tolerating uv's marker there.
#[derive(Debug)]
pub(crate) struct UvCacheLock {
    root: PathBuf,
    _guard: FlockGuard,
}

/// A uv process holds a shared `flock` on `<cache>/.lock` while it uses the
/// cache (where the filesystem supports shared locks, as APFS does), and
/// `uv cache clean` takes it exclusively (uv 0.9.24
/// `crates/uv-cache/src/lib.rs:205-263,460`; `crates/uv-fs/src/locked_file.rs`
/// locks through std `File::lock`, which is `flock(2)` on macOS). Taking the
/// same lock without waiting refuses removal while uv runs, and holding it
/// until the removal completes keeps a new uv process from starting in the
/// tree. Like uv, this creates the lock file when it is missing.
pub(crate) fn lock_uv_cache(root: &Path) -> Result<UvCacheLock> {
    use rustix::fs::{Mode, OFlags};

    // The lock is taken before the sink validates the target, so it must not
    // reach through a symlink and create a file in the directory behind it.
    let resolved = root
        .canonicalize()
        .with_context(|| format!("cannot resolve uv cache {}", root.display()))?;
    if resolved != root {
        bail!(
            "refusing uv cache through a symlink or symlinked ancestor: {} resolves to {}",
            root.display(),
            resolved.display()
        );
    }
    let lock = root.join(".lock");
    let directory = rustix::fs::open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .with_context(|| format!("cannot open uv cache {}", root.display()))?;
    let descriptor = rustix::fs::openat(
        &directory,
        ".lock",
        OFlags::RDONLY | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o644),
    )
    .with_context(|| format!("cannot open uv's cache lock {}", lock.display()))?;
    let file = std::fs::File::from(descriptor);
    if !file
        .metadata()
        .with_context(|| format!("cannot inspect uv's cache lock {}", lock.display()))?
        .file_type()
        .is_file()
    {
        bail!("uv's cache lock is not a regular file: {}", lock.display());
    }
    match FlockGuard::try_lock_exclusive(file) {
        Ok(Some(guard)) => Ok(UvCacheLock {
            root: root.to_path_buf(),
            _guard: guard,
        }),
        Ok(None) => bail!(
            "uv is using its cache (a uv process holds {}); retry after it exits",
            lock.display()
        ),
        Err(error) => Err(error).with_context(|| format!("cannot lock {}", lock.display())),
    }
}

pub(crate) fn validate_path_for_deletion(
    path: &Path,
    home: &Path,
    protect: &[PathBuf],
) -> Result<VerifiedTarget> {
    revalidate_configured_protect_aliases(protect)?;
    let literal = abs(path);
    if path_contains_git_metadata_component(&literal) {
        bail!("refusing path inside Git metadata: {}", literal.display());
    }
    if is_protected(&literal, home) {
        bail!("refusing protected path: {}", literal.display());
    }
    if is_config_protected_abs(&literal, protect) {
        bail!("refusing configured protected path: {}", literal.display());
    }
    let parent = literal
        .parent()
        .ok_or_else(|| anyhow::anyhow!("refusing path without parent: {}", literal.display()))?;
    let leaf = literal
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("refusing path without leaf: {}", literal.display()))?;
    let resolved_parent = parent
        .canonicalize()
        .with_context(|| format!("cannot verify parent: {}", parent.display()))?;
    let resolved = clean(&resolved_parent.join(leaf));
    if is_config_protected_abs(&resolved, protect) {
        bail!(
            "refusing configured protected resolved path: {}",
            resolved.display()
        );
    }
    if resolved != literal {
        bail!(
            "refusing path through symlinked ancestor: {} -> {}",
            literal.display(),
            resolved.display()
        );
    }
    if is_protected_abs(&resolved, home) {
        bail!("refusing protected resolved path: {}", resolved.display());
    }
    refuse_git_repository_root(&resolved)?;
    Ok(VerifiedTarget {
        path: literal,
        markers: MarkerGrant::default(),
        trash_entry: None,
    })
}

/// Fail-closed configured `protect` check for typed command authorities (such as
/// `clean simulators`) whose underlying data folder lies under a built-in
/// protected root like `~/Library` and therefore does not pass through
/// [`validate_path_for_deletion`].
pub(crate) fn validate_config_protect_for_command(path: &Path, protect: &[PathBuf]) -> Result<()> {
    if configured_protect_values(protect).is_empty() {
        return Ok(());
    }
    revalidate_configured_protect_aliases(protect)?;
    let literal = abs(path);
    if is_config_protected_abs(&literal, protect) {
        bail!("refusing configured protected path: {}", literal.display());
    }
    let parent = literal
        .parent()
        .ok_or_else(|| anyhow::anyhow!("refusing path without parent: {}", literal.display()))?;
    let leaf = literal
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("refusing path without leaf: {}", literal.display()))?;
    let resolved_parent = parent
        .canonicalize()
        .with_context(|| format!("cannot verify parent: {}", parent.display()))?;
    let resolved = clean(&resolved_parent.join(leaf));
    if is_config_protected_abs(&resolved, protect) {
        bail!(
            "refusing configured protected resolved path: {}",
            resolved.display()
        );
    }
    match resolved.canonicalize() {
        Ok(canonical_leaf) => {
            let canonical_leaf = clean(&canonical_leaf);
            if is_config_protected_abs(&canonical_leaf, protect) {
                bail!(
                    "refusing configured protected resolved path: {}",
                    canonical_leaf.display()
                );
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot verify target: {}", resolved.display()));
        }
    }
    Ok(())
}

fn revalidate_configured_protect_aliases(protect: &[PathBuf]) -> Result<()> {
    if protect.first().map(PathBuf::as_path) != Some(Path::new(CONFIG_PROTECT_SNAPSHOT_MARKER)) {
        return Ok(());
    }
    let snapshots = &protect[1..];
    let (pairs, remainder) = snapshots.as_chunks::<2>();
    if !remainder.is_empty() {
        bail!("invalid configured protect snapshot; refusing deletion");
    }
    for pair in pairs {
        let literal = &pair[0];
        let expected = &pair[1];
        let resolved = match literal.canonicalize() {
            Ok(resolved) => clean(&resolved),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if literal == expected
                    || resolve_existing_prefix(literal).as_ref() == Some(expected)
                {
                    continue;
                }
                return Err(error).with_context(|| {
                    format!(
                        "cannot re-resolve protect symlink alias: {}",
                        literal.display()
                    )
                });
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "cannot re-resolve protect symlink alias: {}",
                        literal.display()
                    )
                });
            }
        };
        if &resolved != expected {
            bail!(
                "protect symlink alias changed: {} resolved to {}, expected {}; refusing deletion",
                literal.display(),
                resolved.display(),
                expected.display()
            );
        }
    }
    Ok(())
}

fn configured_protect_values(protect: &[PathBuf]) -> &[PathBuf] {
    if protect.first().map(PathBuf::as_path) == Some(Path::new(CONFIG_PROTECT_SNAPSHOT_MARKER)) {
        &protect[1..]
    } else {
        protect
    }
}

fn path_contains_git_metadata_component(path: &Path) -> bool {
    path.components().any(|component| {
        matches!(component, std::path::Component::Normal(name) if is_git_metadata_name(name))
    })
}

fn refuse_git_repository_root(path: &Path) -> Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("cannot inspect deletion target: {}", path.display()));
        }
    };
    if !metadata.is_dir() {
        return Ok(());
    }
    if directory_contains_git_metadata_entry(path)? {
        bail!("refusing Git repository/worktree root: {}", path.display());
    }
    Ok(())
}

fn directory_contains_git_metadata_entry(path: &Path) -> Result<bool> {
    for entry in std::fs::read_dir(path).with_context(|| {
        format!(
            "cannot read directory for Git marker check: {}",
            path.display()
        )
    })? {
        let entry = entry
            .with_context(|| format!("cannot read directory entry under {}", path.display()))?;
        if is_git_metadata_name(&entry.file_name()) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn is_config_protected(path: &Path, protect: &[PathBuf]) -> bool {
    config_protect_entry(path, protect).is_some()
}

/// The configured `protect` entry that refuses `path`, as configured (`~`
/// expanded), for `explain`; `None` exactly when [`is_config_protected`] is
/// false.
pub(crate) fn config_protect_entry<'a>(path: &Path, protect: &'a [PathBuf]) -> Option<&'a Path> {
    // No entries protect nothing; skip the parent resolution each finding
    // would otherwise pay for.
    if configured_protect_values(protect).is_empty() {
        return None;
    }
    let literal = abs(path);
    if let Some(entry) = config_protect_entry_abs(&literal, protect) {
        return Some(entry);
    }
    let parent = literal.parent()?;
    let leaf = literal.file_name()?;
    let resolved = clean(&parent.canonicalize().ok()?.join(leaf));
    config_protect_entry_abs(&resolved, protect)
}

fn is_config_protected_abs(path: &Path, protect: &[PathBuf]) -> bool {
    config_protect_entry_abs(path, protect).is_some()
}

fn config_protect_entry_abs<'a>(path: &Path, protect: &'a [PathBuf]) -> Option<&'a Path> {
    let values = configured_protect_values(protect);
    // Values loaded from configuration are literal/resolved pairs naming one
    // entry, reported by its literal spelling.
    let entry_width = if values.len() == protect.len() { 1 } else { 2 };
    values
        .chunks(entry_width)
        .find(|entry| {
            // Intersection in either direction is refused: deleting an ancestor
            // of a protected entry would remove the protected descendant with it.
            entry.iter().any(|protected| {
                path_is_or_under_protect_entry(path, protected)
                    || path_is_or_under_protect_entry(protected, path)
            })
        })
        .and_then(<[PathBuf]>::first)
        .map(PathBuf::as_path)
}

// Config strings are typically NFC while macOS directory entries are often NFD,
// so protect matching must be Unicode-normalization-insensitive: raw byte
// comparison silently fails to protect `café`. Deny-only, so a wider match can
// only refuse more, never authorize more.
fn path_is_or_under_protect_entry(path: &Path, entry: &Path) -> bool {
    let mut path_components = path.components();
    for expected in entry.components() {
        let Some(actual) = path_components.next() else {
            return false;
        };
        if !protect_component_matches(actual.as_os_str(), expected.as_os_str()) {
            return false;
        }
    }
    true
}

fn resolve_existing_prefix(path: &Path) -> Option<PathBuf> {
    let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
    let mut cursor = path;
    while let Some(parent) = cursor.parent() {
        if let Some(name) = cursor.file_name() {
            tail.push(name);
        }
        if parent.exists() {
            let mut resolved = parent.canonicalize().ok()?;
            for part in tail.into_iter().rev() {
                resolved.push(part);
            }
            return Some(clean(&resolved));
        }
        cursor = parent;
    }
    None
}

fn fold_protect_component(input: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let mut folded = String::with_capacity(input.len());
    for ch in input.nfd() {
        match ch {
            '\u{00b5}' => folded.push('\u{03bc}'),
            '\u{00df}' | '\u{1e9e}' => folded.push_str("ss"),
            '\u{0130}' => folded.push_str("i\u{0307}"),
            '\u{017f}' => folded.push('s'),
            '\u{0345}' | '\u{1fbe}' => folded.push('\u{03b9}'),
            '\u{03c2}' => folded.push('\u{03c3}'),
            '\u{03d0}' => folded.push('\u{03b2}'),
            '\u{03d1}' => folded.push('\u{03b8}'),
            '\u{03d5}' => folded.push('\u{03c6}'),
            '\u{03d6}' => folded.push('\u{03c0}'),
            '\u{03f0}' => folded.push('\u{03ba}'),
            '\u{03f1}' => folded.push('\u{03c1}'),
            '\u{03f5}' => folded.push('\u{03b5}'),
            '\u{1e9b}' => folded.push_str("s\u{0307}"),
            '\u{2126}' => folded.push('\u{03c9}'),
            '\u{212a}' => folded.push('k'),
            '\u{212b}' => folded.push_str("a\u{030a}"),
            '\u{fb00}' => folded.push_str("ff"),
            '\u{fb01}' => folded.push_str("fi"),
            '\u{fb02}' => folded.push_str("fl"),
            '\u{fb03}' => folded.push_str("ffi"),
            '\u{fb04}' => folded.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => folded.push_str("st"),
            other => {
                for lower in other.to_lowercase() {
                    folded.push(lower);
                }
            }
        }
    }
    folded.nfc().collect()
}

fn protect_component_matches(actual: &std::ffi::OsStr, expected: &std::ffi::OsStr) -> bool {
    match (actual.to_str(), expected.to_str()) {
        (Some(actual), Some(expected)) => {
            fold_protect_component(actual) == fold_protect_component(expected)
        }
        _ => actual
            .as_encoded_bytes()
            .eq_ignore_ascii_case(expected.as_encoded_bytes()),
    }
}

pub(crate) fn validate_trash_root(home: &Path) -> Result<PathBuf> {
    let dir = clean(&home.join(".Trash"));
    let metadata = std::fs::symlink_metadata(&dir)
        .with_context(|| format!("cannot inspect Trash: {}", dir.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        bail!("refusing unverified Trash directory: {}", dir.display());
    }
    let resolved = dir
        .canonicalize()
        .with_context(|| format!("cannot resolve Trash: {}", dir.display()))?;
    if resolved != dir {
        bail!(
            "refusing Trash through symlinked ancestor: {} -> {}",
            dir.display(),
            resolved.display()
        );
    }
    Ok(dir)
}

/// The built-in protected system folder `path` lies in, if any (`/` aside,
/// which protects only itself).
fn protected_system_root(path: &Path) -> Option<&'static str> {
    PROTECTED.iter().copied().find(|protected| {
        *protected != "/" && path_starts_with_ignore_ascii_case(path, Path::new(protected))
    })
}

pub(crate) fn is_protected(path: &Path, home: &Path) -> bool {
    is_protected_abs(&abs(path), home)
}

/// Why built-in protection refuses `path`, for `explain`; `None` exactly
/// when [`is_protected`] is false, since that is this answer's presence.
pub(crate) fn protection_reason(path: &Path, home: &Path) -> Option<String> {
    protection_reason_abs(&abs(path), home)
}

fn is_protected_abs(path: &Path, home: &Path) -> bool {
    protection_reason_abs(path, home).is_some()
}

fn protection_reason_abs(path: &Path, home: &Path) -> Option<String> {
    // The home folder and every folder above it: removing one removes the
    // home folder, its Trash and every protected folder inside it.
    if path_starts_with_ignore_ascii_case(home, path)
        || path_eq_ignore_ascii_case(path, &home.join(".Trash"))
    {
        return Some(if path_starts_with_ignore_ascii_case(home, path) {
            "the home folder and every folder above it are protected".to_owned()
        } else {
            "the Trash folder itself is protected".to_owned()
        });
    }
    if let Some(root) = protected_system_root(path) {
        return Some(format!("{root} is a protected system folder"));
    }
    let relative = path_relative_to_ignore_ascii_case(path, home)?;
    let first = relative.iter().next()?;
    let protected = PROTECTED_USER.iter().find(|protected| {
        first
            .as_encoded_bytes()
            .eq_ignore_ascii_case(protected.as_bytes())
    })?;
    if *protected == "Library" {
        return (!is_managed_library_subpath(&relative))
            .then(|| "~/Library is protected outside the caches devtrim manages".to_owned());
    }
    Some(format!("~/{protected} is protected"))
}

fn path_eq_ignore_ascii_case(left: &Path, right: &Path) -> bool {
    path_relative_to_ignore_ascii_case(left, right)
        .is_some_and(|relative| relative.as_os_str().is_empty())
}

fn path_starts_with_ignore_ascii_case(path: &Path, base: &Path) -> bool {
    path_relative_to_ignore_ascii_case(path, base).is_some()
}

fn path_relative_to_ignore_ascii_case(path: &Path, base: &Path) -> Option<PathBuf> {
    let mut path_components = path.components();
    for expected in base.components() {
        let actual = path_components.next()?;
        if !actual
            .as_os_str()
            .as_encoded_bytes()
            .eq_ignore_ascii_case(expected.as_os_str().as_encoded_bytes())
        {
            return None;
        }
    }
    Some(
        path_components
            .map(|component| component.as_os_str())
            .collect(),
    )
}

/// One path a category may delete, and the evidence that says it may.
///
/// `evidence` is a required field, so a new entry cannot be added without one:
/// omission is a compile error rather than something review has to notice. Six
/// entries reached a release justified only by a directory *name* that looked
/// like a cache — `~/.claude/projects`, `~/.claude/jobs`, `Caches/JetBrains`,
/// `Caches/deno`, `Caches/claude-cli-nodejs`, `~/.claude/downloads` — and every
/// one of them turned out to hold something the owner does not regenerate.
///
/// What the field can and cannot do is worth stating plainly: the compiler
/// forces evidence to exist, and [`evidence_is_present`] forces it to say
/// something. Neither can judge whether the cited source actually supports
/// deleting that path. That remains a review requirement, per
/// `AGENTS.md § Conventions`.
pub(crate) struct DeletionEntry {
    pub(crate) label: &'static str,
    /// Path relative to the list's own root — `$HOME` for the category lists,
    /// `~/Library/Caches` for [`MANAGED_LIBRARY_CACHES`].
    pub(crate) relative: &'static str,
    /// What the directory holds, why removal is appropriate, and the source
    /// that establishes it. Where no vendor documentation exists, say so and
    /// name what was observed instead.
    pub(crate) evidence: &'static str,
}

/// Whether every entry carries non-empty, non-whitespace evidence.
///
/// `const` so each list is checked while compiling. It sees ASCII whitespace
/// only: the owning modules' tests cover a non-ASCII blank such as U+00A0,
/// which `str::trim` strips and a `const fn` cannot.
pub(crate) const fn evidence_is_present(entries: &[DeletionEntry]) -> bool {
    let mut index = 0;
    while index < entries.len() {
        if !evidence_is_meaningful(entries[index].evidence) {
            return false;
        }
        index += 1;
    }
    true
}

/// Whether one evidence string says anything at all. Whitespace does not count,
/// so `" "` fails the same way `""` does: the point is to make a missing
/// justification impossible to ship, and a space is a missing justification.
pub(crate) const fn evidence_is_meaningful(evidence: &str) -> bool {
    let bytes = evidence.as_bytes();
    let mut byte = 0;
    while byte < bytes.len() {
        if !bytes[byte].is_ascii_whitespace() {
            return true;
        }
        byte += 1;
    }
    false
}

const _: () = assert!(
    evidence_is_present(MANAGED_LIBRARY_CACHES),
    "every managed Library cache needs evidence for why it may be deleted"
);

/// pnpm's `cacheDir` below `~/Library/Caches`, offered only as its metadata.
pub(crate) const PNPM_CACHE: &str = "pnpm";

/// Exact `~/Library/Caches` subdirectories devtrim manages, each a
/// [`DeletionEntry`] whose `relative` is the directory name.
///
/// `~/Library` is protected wholesale; this is the closed carve-out, and it is
/// the single source of truth for both the protection boundary below and the
/// cache category that acts on it, so the two cannot drift into a state where a
/// path is previewed but refused (or worse, the reverse). Every entry is one
/// directory owned by exactly one developer tool that rebuilds it on demand. A
/// name shared by several producers, or one whose contents a tool cannot
/// re-fetch, does not belong here.
///
/// The pnpm entry is the metadata cache under a cache root, never the
/// content-addressable store (`~/Library/pnpm/store`): every installed
/// `node_modules` hard-links into that store, so removing it would break
/// projects rather than free regenerable bytes.
pub(crate) const MANAGED_LIBRARY_CACHES: &[DeletionEntry] = &[
    DeletionEntry {
        label: "Playwright browser cache",
        relative: "ms-playwright",
        evidence: "Playwright's own docs describe this as the downloaded browser \
                   location, re-created by `npx playwright install`.",
    },
    DeletionEntry {
        label: "VS Code update staging cache",
        relative: "com.microsoft.VSCode.ShipIt",
        evidence: "Squirrel.Mac update staging. Regenerated on the next update \
                   check; removing it mid-update interrupts that update.",
    },
    DeletionEntry {
        label: "VS Code cache",
        relative: "com.microsoft.VSCode",
        evidence: "Electron/Chromium HTTP cache. VS Code keeps user data and \
                   state under `~/Library/Application Support/Code`, not here.",
    },
    DeletionEntry {
        label: "SwiftPM cache",
        relative: "org.swift.swiftpm",
        evidence: "Shared manifest/repository cache and the package-collection \
                   index. Authoritative configuration lives outside Caches, in \
                   `~/Library/org.swift.swiftpm/configuration`.",
    },
    // `Caches/JetBrains` is deliberately absent. On macOS that is the IDE
    // *system directory*, not a cache: each `<Product><Version>` subdirectory
    // holds `LocalHistory`, the per-file change history the IDE keeps for files
    // Git never saw. Nothing regenerates it, and JetBrains stopped clearing it
    // on "Invalidate Caches" for that reason. Carving out only the `caches` and
    // `index` subdirectories would need a per-product depth rule, which this
    // exact-name list cannot express.
    // `Caches/claude-cli-nodejs` is deliberately absent. Despite living under
    // `Caches` it holds per-project `mcp-logs-<server>/` diagnostic logs, which
    // nothing regenerates — deleting them loses MCP debugging history rather
    // than costing a re-fetch. Undocumented by the vendor, so its contents
    // cannot be characterised with confidence either.
    DeletionEntry {
        label: "pip package cache",
        relative: "pip",
        evidence: "pip's caching documentation describes the HTTP and wheel \
                   cache here, cleared by `pip cache purge`.",
    },
    DeletionEntry {
        label: "pnpm metadata cache",
        relative: PNPM_CACHE,
        evidence: "pnpm's `cacheDir`. Carved out of protection whole, so \
                   `caches` alone keeps it to its metadata folders, at scan \
                   and at apply (`ops::caches`): pnpm \
                   11.27.0 names them `v11/metadata`, `v11/metadata-full` and \
                   `v11/metadata-full-filtered` (`metadata-v1.3`, \
                   `metadata-full-v1.3`, `metadata-ff-v1.3` before), and its own \
                   `pnpm cache delete` removes only metadata. Its `dlx` installs, \
                   which a running `pnpm dlx` command loads, stay. Deliberately \
                   NOT the content-addressable store at `~/Library/pnpm/store`, \
                   which every installed `node_modules` hard-links into.",
    },
    // `Caches/gh` is deliberately absent, and it is the reason this field
    // exists. It shipped in 0.9.1 and 0.9.2 on the strength of its name: go-gh
    // resolves the CLI's cache to `$XDG_CACHE_HOME/gh` or `~/.cache/gh` and
    // never to `~/Library/Caches` by default, so the directory devtrim was
    // authorizing belongs to an unidentified owner unless `XDG_CACHE_HOME`
    // happens to point here. gh's real cache is listed in `caches::CACHES`.
    // `Caches/deno` is deliberately absent. On macOS it is `DENO_DIR`, not a
    // module cache alone: `location_data/<hash>/kv.sqlite3` is where every
    // `Deno.openKv()` opened without an explicit path stores its database, and
    // the sibling `local_storage` file backs `localStorage`. Both are documented
    // as persistent across runs and nothing rebuilds them. An exact-name list
    // cannot express a `location_data` exclusion.
    DeletionEntry {
        label: "Go build cache",
        relative: "go-build",
        evidence: "`go help cache`: clearing it should not be necessary in \
                   typical use, i.e. it rebuilds. The fuzz corpus kept beneath \
                   it is the one part that returns only by fuzzing again.",
    },
    DeletionEntry {
        label: "CocoaPods download cache",
        relative: "CocoaPods",
        evidence: "CocoaPods 1.17.0 `lib/cocoapods/config.rb`: `cache_root` \
                   defaults to `~/Library/Caches/CocoaPods` (moved by \
                   `CP_CACHE_DIR` or `CP_HOME_DIR`), and `pod cache clean \
                   --all` removes every cached pod. `download_pod` in \
                   `lib/cocoapods/downloader/cache.rb` downloads a pod the \
                   cache lacks, and `copy_and_clean` copies a cached pod into \
                   the project with `rsync -a`, so an installed `Pods` folder \
                   never points into this cache.",
    },
    DeletionEntry {
        label: "TypeScript server cache",
        relative: "typescript",
        evidence: "Automatic type-acquisition cache (`<version>/node_modules/\
                   @types`). Clearing it is the vendor's documented fix for a \
                   corrupt acquisition.",
    },
    DeletionEntry {
        label: "mise download cache",
        relative: "mise",
        evidence: "mise directories documentation (mise.jdx.dev/directories.html): \
                   `~/Library/Caches/mise` on macOS holds transient HTTP and \
                   download caches cleared by `mise cache clear`; installed tool \
                   versions and shims live separately under `~/.local/share/mise`.",
    },
    DeletionEntry {
        label: "Yarn Classic cache",
        relative: "Yarn",
        evidence: "Yarn Classic documentation (classic.yarnpkg.com/en/docs/cli/cache): \
                   `~/Library/Caches/Yarn` on macOS holds downloaded package \
                   tarballs cleared by `yarn cache clean`; Yarn Berry global \
                   state lives separately under `~/.yarn/berry`.",
    },
];

/// Managed caches their owner does not rebuild on next use, with the command
/// that brings each back, so a finding can say what removing it costs. Every
/// name is a [`MANAGED_LIBRARY_CACHES`] entry.
pub(crate) const REBUILT_BY_COMMAND: &[(&str, &str)] = &[
    ("ms-playwright", "npx playwright install"),
    ("CocoaPods", "pod install"),
];

/// `~/Library` subtrees outside `Caches` (plus exact multi-segment cache
/// subtrees) that categories manage.
pub(crate) const MANAGED_LIBRARY_SUBPATHS: &[&str] = &[
    "Developer/Toolchains",
    "Developer/Xcode/iOS DeviceSupport",
    "Developer/Xcode/watchOS DeviceSupport",
    "Developer/Xcode/tvOS DeviceSupport",
    "Developer/Xcode/visionOS DeviceSupport",
    "Developer/Xcode/DerivedData",
    "Caches/Homebrew",
    "Caches/pypoetry/cache/repositories",
    "Caches/pypoetry/artifacts",
];

fn is_managed_library_subpath(relative: &Path) -> bool {
    let mut components = relative.iter();
    if components
        .next()
        .map(|part| part != "Library")
        .unwrap_or(true)
    {
        return false;
    }
    let owned = components.collect::<PathBuf>();
    let owned = owned.to_string_lossy();
    let covered = |managed: &str| owned == managed || owned.starts_with(&format!("{managed}/"));
    MANAGED_LIBRARY_SUBPATHS.iter().copied().any(covered)
        || MANAGED_LIBRARY_CACHES
            .iter()
            .any(|entry| covered(&format!("Caches/{}", entry.relative)))
}

fn abs(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return clean(path);
    }
    std::env::current_dir()
        .map(|cwd| clean(&cwd.join(path)))
        .unwrap_or_else(|_| path.to_path_buf())
}

pub(crate) fn clean(path: &Path) -> PathBuf {
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                output.pop();
            }
            other => output.push(other.as_os_str()),
        }
    }
    output
}

pub(crate) fn escalate(danger: u8, total_bytes: u64) -> u8 {
    const GB: u64 = 1024 * 1024 * 1024;
    let danger = if total_bytes > 50 * GB {
        danger.max(8)
    } else if total_bytes > 10 * GB {
        danger.max(7)
    } else if total_bytes > GB {
        danger.max(5)
    } else {
        danger
    };
    danger.min(10)
}

pub(crate) fn plan_danger(findings: &[Finding]) -> u8 {
    let base = findings
        .iter()
        .filter(|finding| finding.action.is_actionable())
        .map(|finding| finding.danger)
        .max()
        .unwrap_or(1);
    escalate(base, crate::report::actionable_bytes(findings))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfirmationRequirement {
    YesNo { danger: u8 },
    TypedGigabytes { danger: u8, expected: u64 },
}

pub(crate) fn confirmation_requirement(
    danger: u8,
    findings: &[Finding],
) -> ConfirmationRequirement {
    if danger >= 9 {
        ConfirmationRequirement::TypedGigabytes {
            danger,
            expected: crate::report::actionable_bytes(findings) / (1024 * 1024 * 1024),
        }
    } else {
        ConfirmationRequirement::YesNo { danger }
    }
}

pub(crate) fn gate(max_danger: u8, ctx: &Ctx, findings: &[Finding]) -> Result<()> {
    let requirement = confirmation_requirement(max_danger, findings);
    if !ctx.interactive && !ctx.yolo {
        match requirement {
            // -y cannot answer a typed size, so naming it would send the
            // operator round a second refusal.
            ConfirmationRequirement::TypedGigabytes { danger, .. } => bail!(
                "non-interactive run: danger-{danger} operation requires interactive typed confirmation or --yolo"
            ),
            ConfirmationRequirement::YesNo { .. } if !ctx.yes => {
                bail!(
                    "non-interactive run: re-run with -y to confirm danger-{max_danger} operations"
                )
            }
            ConfirmationRequirement::YesNo { .. } => {}
        }
    }
    warn_data_loss(ctx);
    if ctx.yolo {
        return Ok(());
    }
    match requirement {
        ConfirmationRequirement::TypedGigabytes { expected, .. } => {
            eprintln!(
                "{} about to irreversibly remove ~{expected} GB. Type the number to continue:",
                "CRITICAL".red().bold()
            );
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            if line.trim() != expected.to_string() {
                bail!("confirmation mismatch — aborted");
            }
        }
        ConfirmationRequirement::YesNo { danger } if !ctx.yes => {
            eprintln!(
                "{} danger-{danger}: proceed? [y/N]",
                "confirm".yellow().bold()
            );
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            if !line.trim().eq_ignore_ascii_case("y") {
                bail!("aborted by user");
            }
        }
        ConfirmationRequirement::YesNo { .. } => {}
    }
    Ok(())
}

fn warn_data_loss(ctx: &Ctx) {
    if !ctx.json {
        eprintln!("{} {DATA_LOSS_NOTICE}", "DATA-LOSS WARNING:".red().bold(),);
    }
}

/// The acknowledgment is measured over the exact findings a purge would remove,
/// the same basis the preview suggests. Measuring the whole Trash instead makes
/// the acknowledgment unsatisfiable once a large item is excluded from the plan.
pub(crate) fn trash_gate(findings: &[Finding], confirm_gb: Option<u64>) -> Result<()> {
    let Some(want) = confirm_gb else {
        bail!("Trash purge requires --confirm=<gb> matching the previewed items' size");
    };
    let actual_gb = crate::report::actionable_bytes(findings) / (1024 * 1024 * 1024);
    let low = actual_gb.saturating_sub(2);
    let high = actual_gb.saturating_add(2);
    if !(low..=high).contains(&want) {
        bail!(
            "--confirm={want} but the previewed items total ~{actual_gb} GB; pass --confirm={actual_gb} to acknowledge"
        );
    }
    Ok(())
}

/// Bytes a file holds on disk: its allocated 512-byte blocks, not its length.
/// Removing a sparse file frees only its allocated blocks, and a small file
/// holds a whole filesystem block, so this is what removal gives back; the
/// length overstated a sparse Xcode index and understated a cache of many
/// small files. Blocks a file shares with its APFS clones count here in full,
/// since no attribute shows which of them deleting it would still leave.
pub(crate) fn allocated_bytes(metadata: &std::fs::Metadata, path: &Path) -> Result<u64> {
    use std::os::unix::fs::MetadataExt;

    metadata
        .blocks()
        .checked_mul(512)
        .ok_or_else(|| anyhow::anyhow!("allocated size overflow for {}", path.display()))
}

pub(crate) fn allocated_bytes_from_stat(stat: &rustix::fs::Stat, path: &Path) -> Result<u64> {
    u64::try_from(stat.st_blocks)
        .ok()
        .and_then(|blocks| blocks.checked_mul(512))
        .ok_or_else(|| anyhow::anyhow!("allocated size overflow for {}", path.display()))
}

/// How long a device's private-size verdict stands before it is asked again,
/// so a long session notices a snapshot taken after its first scan while one
/// scan asks once per device rather than once per finding.
const PRIVATE_SIZE_VERDICT_TTL: Duration = Duration::from_secs(60);

/// Per device: probe/cached private-size verdict so concurrent scanners do
/// not stampede `diskutil` on cold start.
enum VerdictState {
    Probing,
    Ready(std::time::Instant, bool),
}

struct VerdictCache {
    entries: Mutex<std::collections::BTreeMap<u64, VerdictState>>,
    ready: std::sync::Condvar,
}

struct ProbeGuard<'a> {
    cache: &'a VerdictCache,
    dev: u64,
    completed: bool,
}

impl VerdictCache {
    const fn new() -> Self {
        Self {
            entries: Mutex::new(std::collections::BTreeMap::new()),
            ready: std::sync::Condvar::new(),
        }
    }

    fn resolve(&self, dev: u64, probe: impl FnOnce() -> Option<bool>) -> bool {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            match entries.get(&dev) {
                Some(&VerdictState::Ready(reached, trusted))
                    if reached.elapsed() < PRIVATE_SIZE_VERDICT_TTL =>
                {
                    return trusted;
                }
                Some(&VerdictState::Probing) => {
                    entries = self
                        .ready
                        .wait(entries)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                }
                _ => {
                    entries.insert(dev, VerdictState::Probing);
                    drop(entries);
                    let guard = ProbeGuard {
                        cache: self,
                        dev,
                        completed: false,
                    };
                    let Some(trusted) = probe() else {
                        return false;
                    };
                    guard.finish(trusted);
                    return trusted;
                }
            }
        }
    }
}

impl ProbeGuard<'_> {
    fn finish(mut self, trusted: bool) {
        let mut entries = self
            .cache
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.insert(
            self.dev,
            VerdictState::Ready(std::time::Instant::now(), trusted),
        );
        self.completed = true;
        drop(entries);
        self.cache.ready.notify_all();
    }
}

impl Drop for ProbeGuard<'_> {
    fn drop(&mut self) {
        if !self.completed {
            let mut entries = self
                .cache
                .entries
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if matches!(entries.get(&self.dev), Some(VerdictState::Probing)) {
                entries.remove(&self.dev);
            }
            drop(entries);
            self.cache.ready.notify_all();
        }
    }
}

static PRIVATE_SIZE_VERDICTS: VerdictCache = VerdictCache::new();

#[cfg(test)]
thread_local! {
    static PRIVATE_SIZE_OVERRIDE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// While alive, this thread's sizing takes every APFS volume as snapshot-free
/// (`true`) or every volume as holding a snapshot (`false`), instead of asking
/// `diskutil`, so a test does not depend on the snapshots of the machine it
/// runs on.
#[cfg(test)]
pub(crate) struct AssumeSnapshotFree(Option<bool>);

#[cfg(test)]
impl AssumeSnapshotFree {
    pub(crate) fn new(free: bool) -> Self {
        Self(PRIVATE_SIZE_OVERRIDE.replace(Some(free)))
    }
}

#[cfg(test)]
impl Drop for AssumeSnapshotFree {
    fn drop(&mut self) {
        PRIVATE_SIZE_OVERRIDE.set(self.0);
    }
}

/// Whether the APFS private size tells what deleting a file on `dev` frees:
/// only on an APFS volume (HFS+ marks it returned yet answers 0) that holds no
/// snapshot. A snapshot keeps the blocks of every file older than it, which
/// the private size leaves out, so with a Time Machine local snapshot every
/// such file would read as nearly free. Anything else, an unidentified volume
/// or a `diskutil` answer that cannot be read, keeps `st_blocks`: the fallback
/// is the larger size, never the smaller.
pub(crate) fn private_size_trusted(path: &Path, dev: u64) -> bool {
    #[cfg(test)]
    if let Some(free) = PRIVATE_SIZE_OVERRIDE.get() {
        return free && apfs_size::volume(path, dev).is_some_and(|volume| volume.apfs);
    }
    PRIVATE_SIZE_VERDICTS.resolve(dev, || {
        let volume = apfs_size::volume(path, dev)?;
        Some(volume.apfs && volume_lists_no_snapshot(&volume.mount))
    })
}

/// Asks `diskutil apfs listSnapshots -plist <mount>`, which needs no root.
/// `mount` comes from `statfs`; it must be absolute.
fn volume_lists_no_snapshot(mount: &Path) -> bool {
    if !mount.is_absolute() {
        return false;
    }
    match list_snapshots(mount) {
        Ok(output) => lists_no_snapshot(output.status.success(), &output.stdout),
        Err(_) => false,
    }
}

/// The one `diskutil apfs listSnapshots -plist <mount>` query, shared by the
/// private-size verdict and the TUI's snapshot count.
fn list_snapshots(mount: &Path) -> std::io::Result<std::process::Output> {
    Command::new("/usr/sbin/diskutil")
        .args(["apfs", "listSnapshots", "-plist"])
        .arg(mount)
        .output_within(crate::process::QUERY_TIMEOUT)
}

/// How many local APFS snapshots the volume holding `path` keeps: space no
/// scan can see, since a snapshot holds blocks no file names any more.
/// Display only; [`private_size_trusted`] keeps its own stricter reading.
pub(crate) fn local_snapshot_count(path: &Path) -> Result<usize> {
    use std::os::unix::fs::MetadataExt;
    let dev = std::fs::metadata(path)
        .with_context(|| format!("cannot inspect {}", path.display()))?
        .dev();
    let volume = apfs_size::volume(path, dev)
        .with_context(|| format!("cannot identify the volume holding {}", path.display()))?;
    if !volume.apfs {
        bail!("not an APFS volume");
    }
    if !volume.mount.is_absolute() {
        bail!("the volume's mount point is not absolute");
    }
    let output = list_snapshots(&volume.mount).context("diskutil did not answer")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr.lines().next().unwrap_or("").trim();
        bail!(
            "diskutil exited {}{}",
            output.status,
            if reason.is_empty() {
                String::new()
            } else {
                format!(": {}", truncate_chars(reason, 120))
            }
        );
    }
    snapshot_count(&output.stdout)
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut kept: String = text.chars().take(limit).collect();
    kept.push('…');
    kept
}

/// The entries of the one `Snapshots` array in a `listSnapshots -plist`
/// answer: each snapshot is a `<dict>` directly inside it. Anything else —
/// no key or two, a value that is not an array, an array left open, a tag
/// that does not close — is an error, never a count.
fn snapshot_count(stdout: &[u8]) -> Result<usize> {
    const KEY: &str = "<key>Snapshots</key>";
    let text = std::str::from_utf8(stdout).context("diskutil answered in something not UTF-8")?;
    let mut keys = text.match_indices(KEY).map(|(at, _)| at);
    let (Some(at), None) = (keys.next(), keys.next()) else {
        bail!("diskutil's answer does not hold exactly one Snapshots list");
    };
    let rest = text[at + KEY.len()..].trim_start();
    if rest.starts_with("<array/>") {
        return Ok(0);
    }
    let Some(mut rest) = rest.strip_prefix("<array>") else {
        bail!("diskutil's Snapshots value is not a list");
    };
    // Depth below the array: 0 between entries, 1 inside a snapshot's dict.
    let mut depth = 0usize;
    let mut count = 0usize;
    loop {
        let Some(open) = rest.find('<') else {
            bail!("diskutil's Snapshots list does not close");
        };
        let Some(close) = rest[open..].find('>') else {
            bail!("diskutil's answer holds a tag that does not close");
        };
        let tag = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        let self_closing = tag.ends_with('/');
        let name = tag
            .trim_start_matches('/')
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        let container = matches!(name, "dict" | "array");
        if tag.starts_with('/') {
            if !container {
                continue;
            }
            if depth == 0 {
                if name == "array" {
                    return Ok(count);
                }
                bail!("diskutil's Snapshots list is malformed");
            }
            depth -= 1;
        } else if container {
            if depth == 0 {
                if name != "dict" {
                    bail!("diskutil's Snapshots list holds something other than snapshots");
                }
                count += 1;
            }
            if !self_closing {
                depth += 1;
            }
        } else if depth == 0 {
            bail!("diskutil's Snapshots list holds something other than snapshots");
        }
    }
}

/// True only for a successful answer holding exactly one `Snapshots` key
/// followed, after whitespace, by an empty array: the shape `diskutil` prints
/// for a volume without snapshots. Any other answer is a snapshot or unknown.
fn lists_no_snapshot(succeeded: bool, stdout: &[u8]) -> bool {
    const KEY: &str = "<key>Snapshots</key>";
    let Ok(text) = std::str::from_utf8(stdout) else {
        return false;
    };
    let mut keys = text.match_indices(KEY).map(|(at, _)| at);
    let (Some(at), None) = (keys.next(), keys.next()) else {
        return false;
    };
    succeeded
        && text
            .get(at + KEY.len()..)
            .is_some_and(|rest| rest.trim_start().starts_with("<array/>"))
}

/// What removing a target frees. `allocated` is its allocated blocks, each
/// hard-linked file counted once: the size every preview, total, danger
/// level and confirmation uses, because no attribute reveals the blocks an
/// APFS clone written to after `cp -c` still shares, so nothing smaller is
/// known to be freed. `frees_at_least` is the smaller lower bound the APFS
/// private size gives on a snapshot-free APFS volume (`private_size_trusted`),
/// reported beside it and never consulted for consent; `None` when it is not
/// smaller or cannot be read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Size {
    pub(crate) allocated: u64,
    pub(crate) frees_at_least: Option<u64>,
}

impl From<u64> for Size {
    /// A size with no lower bound beside it.
    fn from(allocated: u64) -> Self {
        Self {
            allocated,
            frees_at_least: None,
        }
    }
}

impl Size {
    fn new(allocated: u64, estimate: Option<u64>) -> Self {
        Self {
            allocated,
            frees_at_least: estimate.filter(|&estimate| estimate < allocated),
        }
    }
}

/// One file's `Size`: its allocated blocks, and its APFS private size where
/// that is true. A clone of a file kept elsewhere frees at least its private
/// bytes, which may be almost none.
pub(crate) fn file_size(metadata: &std::fs::Metadata, path: &Path) -> Result<Size> {
    use std::os::unix::fs::MetadataExt;

    let allocated = allocated_bytes(metadata, path)?;
    let private = if !metadata.is_file() || !private_size_trusted(path, metadata.dev()) {
        allocated
    } else if metadata.nlink() > 1 {
        // A further link outside the target keeps every block.
        0
    } else {
        private_or_nothing(metadata, path)
    };
    Ok(Size::new(allocated, Some(private)))
}

/// Allocated bytes of a walked tree, summed one file at a time, each
/// hard-linked file once, as `du` counts it: its links share one set of
/// blocks. An estimating walk (`estimating`) also sums the lower bound
/// `Size::frees_at_least` reports: each file's APFS private size where that
/// is true (nothing where APFS gives none), else its allocated blocks, and nothing for a file with further
/// hard links, which one outside the tree would keep. Private blocks belong
/// to one file alone, so the sum never exceeds what deleting the tree frees. Blocks
/// clones share are left out even when every clone APFS counts is inside the
/// tree: a clone written to after `cp -c` leaves the family's count yet still
/// holds the blocks it did not rewrite, wherever it is.
#[derive(Default)]
pub(crate) struct DiskUsage {
    linked: std::collections::HashSet<(u64, u64)>,
    /// `None` for a report view, which shows allocated blocks and never asks
    /// APFS or `diskutil`.
    estimate: Option<Estimate>,
}

struct Estimate {
    /// `None` once the sum overflows: no estimate is reported.
    bytes: Option<u64>,
    trusted: std::collections::HashMap<u64, bool>,
}

impl DiskUsage {
    /// A walk that also sums the private-size lower bound.
    pub(crate) fn estimating() -> Self {
        Self {
            linked: std::collections::HashSet::new(),
            estimate: Some(Estimate {
                bytes: Some(0),
                trusted: std::collections::HashMap::new(),
            }),
        }
    }

    /// The allocated bytes `metadata`'s file adds to the walk's total, or
    /// nothing for a further link to a file already counted.
    pub(crate) fn add(&mut self, metadata: &std::fs::Metadata, path: &Path) -> Result<u64> {
        use std::os::unix::fs::MetadataExt;

        if metadata.nlink() > 1 && !self.linked.insert((metadata.dev(), metadata.ino())) {
            return Ok(0);
        }
        let allocated = allocated_bytes(metadata, path)?;
        if let Some(estimate) = &mut self.estimate {
            // A further link may lie outside the tree and keep every block.
            let private = if metadata.is_file() && metadata.nlink() > 1 {
                Some(0)
            } else if metadata.is_file() {
                estimate.private_bytes(metadata, path)
            } else {
                None
            };
            let freed = private.unwrap_or(allocated);
            estimate.bytes = estimate.bytes.and_then(|total| total.checked_add(freed));
        }
        Ok(allocated)
    }

    /// The allocated bytes a batched [`apfs_size::BulkEntryRef`] regular file adds
    /// to the walk's total, matching [`Self::add`] for hard links and APFS
    /// private-size lower bounds without a second `lstat` or `getattrlist`.
    /// A file [`apfs_size::BulkMode::Unshared`] could not settle adds nothing
    /// yet and is pushed onto `deferred`, for the caller to read in
    /// [`apfs_size::BulkMode::Full`] and pass to [`Self::add_private`].
    fn add_bulk(
        &mut self,
        entry: apfs_size::BulkEntryRef<'_>,
        directory: &Path,
        bulk_mode: apfs_size::BulkMode,
        deferred: &mut Vec<(u64, u64)>,
    ) -> u64 {
        if entry.nlink > 1 && !self.linked.insert((entry.dev, entry.ino)) {
            return 0;
        }
        let allocated = entry.allocated;
        if let Some(estimate) = &mut self.estimate {
            let freed = if entry.nlink > 1 {
                0
            } else if !estimate.is_trusted_in_dir(directory, entry.name, entry.dev) {
                allocated
            } else if bulk_mode == apfs_size::BulkMode::Unshared && entry.private_unknown {
                deferred.push((entry.dev, entry.ino));
                0
            } else if matches!(
                bulk_mode,
                apfs_size::BulkMode::Full | apfs_size::BulkMode::Unshared
            ) {
                entry.private.unwrap_or(0)
            } else {
                let child = directory.join(entry.name);
                apfs_size::file_blocks(&child, entry.dev, entry.ino)
                    .map_or(0, |blocks| blocks.private)
            };
            estimate.bytes = estimate.bytes.and_then(|total| total.checked_add(freed));
        }
        allocated
    }

    /// Adds a deferred file's private size, read in [`apfs_size::BulkMode::Full`].
    fn add_private(&mut self, private: Option<u64>) {
        if let Some(estimate) = &mut self.estimate {
            let freed = private.unwrap_or(0);
            estimate.bytes = estimate.bytes.and_then(|total| total.checked_add(freed));
        }
    }

    /// Records `(dev, ino)` for a file with multiple links; returns `true` the
    /// first time that identity is seen so callers allocate it once.
    pub(crate) fn record_hard_link(&mut self, dev: u64, ino: u64) -> bool {
        self.linked.insert((dev, ino))
    }

    /// The walk's `Size`, given the allocated bytes `add` returned in total.
    pub(crate) fn size(&self, allocated: u64) -> Size {
        Size::new(
            allocated,
            self.estimate.as_ref().and_then(|estimate| estimate.bytes),
        )
    }
}

impl Estimate {
    fn is_trusted(&mut self, path: &Path, dev: u64) -> bool {
        *self
            .trusted
            .entry(dev)
            .or_insert_with(|| private_size_trusted(path, dev))
    }

    fn is_trusted_in_dir(&mut self, directory: &Path, name: &OsStr, dev: u64) -> bool {
        if let Some(trusted) = self.trusted.get(&dev) {
            return *trusted;
        }
        let child = directory.join(name);
        self.is_trusted(&child, dev)
    }

    /// A file's private bytes where the private size is true; `None` keeps
    /// its allocated blocks, since off APFS or under a snapshot it is unknown.
    fn private_bytes(&mut self, metadata: &std::fs::Metadata, path: &Path) -> Option<u64> {
        use std::os::unix::fs::MetadataExt;

        self.is_trusted(path, metadata.dev())
            .then(|| private_or_nothing(metadata, path))
    }
}

/// A file's APFS private size on a volume where it is true. A file APFS
/// gives none for (a compressed file, or one replaced since its `lstat`)
/// adds nothing: its blocks may be a clone's, and the bound must stay low.
fn private_or_nothing(metadata: &std::fs::Metadata, path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;

    apfs_size::file_blocks(path, metadata.dev(), metadata.ino()).map_or(0, |blocks| blocks.private)
}

/// Bytes under a directory (`DiskUsage`) for a report, and how many entries could
/// not be read. It follows no link below the root, stays on the directory's
/// device, and does not enter `skip` (other worktrees nested inside this one),
/// so a byte is counted once.
pub(crate) struct Measured {
    pub(crate) bytes: u64,
    pub(crate) unread: usize,
}

impl Measured {
    /// The note a report row carries when this measurement is partial: the
    /// row and its lower-bound size stay, never dropped for a partial read.
    pub(crate) fn lower_bound_note(&self) -> Option<String> {
        (self.unread > 0).then(|| {
            format!(
                "size is a lower bound: {} entries could not be read",
                self.unread
            )
        })
    }

    /// The error a partial measurement of `path` adds to its report, so the
    /// run exits nonzero (`SECURITY.md` § Defense layers 9).
    pub(crate) fn partial_read_error(&self, path: &Path) -> Option<String> {
        self.lower_bound_note()
            .map(|note| format!("{}: {note}", path.display()))
    }
}

pub(crate) fn measure_lenient(path: &Path, skip: &BTreeSet<PathBuf>) -> Measured {
    use std::os::unix::fs::MetadataExt;

    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(_) => {
            return Measured {
                bytes: 0,
                unread: 1,
            };
        }
    };
    if metadata.file_type().is_symlink() {
        return measure_lenient_walkdir(path, skip);
    }
    if metadata.file_type().is_file() {
        return match allocated_bytes(&metadata, path) {
            Ok(bytes) => Measured { bytes, unread: 0 },
            Err(_) => Measured {
                bytes: 0,
                unread: 1,
            },
        };
    }
    if !metadata.file_type().is_dir() {
        return Measured {
            bytes: 0,
            unread: 0,
        };
    }
    match measure_lenient_bulk(path, metadata.dev(), skip) {
        Some(measured) => measured,
        None => measure_lenient_walkdir(path, skip),
    }
}

fn measure_lenient_bulk(path: &Path, root_dev: u64, skip: &BTreeSet<PathBuf>) -> Option<Measured> {
    let mut measured = Measured {
        bytes: 0,
        unread: 0,
    };
    let mut hard_links = std::collections::HashSet::new();
    let mut buffer = apfs_size::BulkBuffer::new();
    let mut pending = vec![path.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let visit = apfs_size::visit_dir_bulk(
            &directory,
            apfs_size::BulkMode::SizeOnly,
            &mut buffer,
            |entry| {
                match entry.kind {
                    apfs_size::EntryKind::Directory => {
                        if !entry.mountpoint && entry.dev == root_dev {
                            let child = directory.join(entry.name);
                            if skip.is_empty() || !skip.contains(&child) {
                                pending.push(child);
                            }
                        }
                    }
                    apfs_size::EntryKind::File => {
                        if entry.dev != root_dev {
                            return Ok(());
                        }
                        let bytes = if entry.nlink > 1 && !hard_links.insert((entry.dev, entry.ino))
                        {
                            0
                        } else {
                            entry.allocated
                        };
                        measured.bytes = measured.bytes.saturating_add(bytes);
                    }
                    apfs_size::EntryKind::Other => {}
                }
                Ok::<(), std::convert::Infallible>(())
            },
        );
        match visit {
            Ok(()) => {}
            Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Unsupported)) => {
                return None;
            }
            Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Io(_))) => {
                measured.unread = measured.unread.saturating_add(1);
            }
            Err(apfs_size::BulkVisitError::Visitor(never)) => match never {},
        }
    }
    Some(measured)
}

fn measure_lenient_walkdir(path: &Path, skip: &BTreeSet<PathBuf>) -> Measured {
    let mut measured = Measured {
        bytes: 0,
        unread: 0,
    };
    let mut usage = DiskUsage::default();
    let mut entries = walkdir::WalkDir::new(path)
        .follow_links(false)
        .same_file_system(true)
        .into_iter();
    while let Some(result) = entries.next() {
        let Ok(entry) = result else {
            measured.unread = measured.unread.saturating_add(1);
            continue;
        };
        if entry.depth() > 0 && entry.file_type().is_dir() && skip.contains(entry.path()) {
            entries.skip_current_dir();
            continue;
        }
        if entry.file_type().is_file() {
            match std::fs::symlink_metadata(entry.path())
                .map_err(anyhow::Error::from)
                .and_then(|metadata| usage.add(&metadata, entry.path()))
            {
                Ok(bytes) => measured.bytes = measured.bytes.saturating_add(bytes),
                Err(_) => measured.unread = measured.unread.saturating_add(1),
            }
        }
    }
    measured
}

/// Allocated bytes under `path` (`DiskUsage`), for a caller that reports no
/// lower bound.
pub(crate) fn dir_size(path: &Path) -> Result<u64> {
    Ok(walk_stats(path, DiskUsage::default(), false)?.0.allocated)
}

/// `Size` of the tree at `path`, with the lower bound, for a finding.
pub(crate) fn dir_measure(path: &Path) -> Result<Size> {
    Ok(walk_stats(path, DiskUsage::estimating(), false)?.0)
}

/// `Size` of the tree at `path`, aborting immediately if `inspect` returns
/// `Some` for the root (`depth == 0`) or any descendant entry (`depth >= 1`).
pub(crate) fn dir_measure_while<S>(
    path: &Path,
    inspect: impl FnMut(Option<&Path>, &OsStr, usize) -> Option<S>,
) -> Result<(Option<S>, Size)> {
    let (stopped, size, _) = walk_stats_while(path, DiskUsage::estimating(), false, inspect)?;
    Ok((stopped, size))
}

/// `Size` (`DiskUsage`, estimating) and the newest regular-file modification
/// time under `path`.
///
/// One traversal serves both, so a size and the staleness judged from it always
/// describe the same tree. Only regular files contribute to either: a
/// directory's own mtime moves when the tree is created and whenever an entry is
/// removed, so a store restored from backup would otherwise look permanently
/// active. An addition is still seen, because the added file carries its own
/// fresh timestamp.
///
/// The timestamp is `None` when any file's modification time could not be read.
/// It is deliberately not an error: `dir_size`, which most categories reach
/// for and which needs no timestamp at all, would otherwise
/// start failing on a tree it can measure perfectly well. A caller that judges
/// staleness must treat `None` as a refusal; one that only wants bytes can
/// ignore it.
///
/// A subtree with no regular files reports `UNIX_EPOCH`, which reads as
/// maximally stale; a caller that judges age must handle it, as `xcode` does.
pub(crate) fn dir_stats(path: &Path) -> Result<(Size, Option<std::time::SystemTime>)> {
    walk_stats(path, DiskUsage::estimating(), true)
}

fn walk_stats(
    path: &Path,
    usage: DiskUsage,
    need_modtime: bool,
) -> Result<(Size, Option<std::time::SystemTime>)> {
    let (_, size, newest) = walk_stats_while(path, usage, need_modtime, |_, _, _| {
        None::<std::convert::Infallible>
    })?;
    Ok((size, newest))
}

fn walk_stats_while<S>(
    path: &Path,
    mut usage: DiskUsage,
    need_modtime: bool,
    mut inspect: impl FnMut(Option<&Path>, &OsStr, usize) -> Option<S>,
) -> Result<(Option<S>, Size, Option<std::time::SystemTime>)> {
    use std::os::unix::fs::MetadataExt;

    let root_metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((
                None,
                Size::default(),
                Some(std::time::SystemTime::UNIX_EPOCH),
            ));
        }
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", path.display()));
        }
    };
    if let Some(name) = path.file_name()
        && let Some(stopped) = inspect(path.parent(), name, 0)
    {
        return Ok((Some(stopped), Size::default(), None));
    }
    if root_metadata.file_type().is_file() {
        let newest = if need_modtime {
            root_metadata.modified().ok()
        } else {
            None
        };
        let bytes = usage.add(&root_metadata, path)?;
        return Ok((None, usage.size(bytes), newest));
    }
    if !root_metadata.file_type().is_dir() {
        return Ok((
            None,
            Size::default(),
            Some(std::time::SystemTime::UNIX_EPOCH),
        ));
    }
    // On macOS APFS, batching directory metadata with `getattrlistbulk(2)`
    // replaces per-file `lstat` + `getattrlist` calls with one syscall per
    // 64 KiB batch. An unsupported filesystem falls back to `walkdir`; a real
    // I/O failure propagates fail-closed.
    let estimating = usage.estimate.is_some();
    match walk_stats_bulk(
        path,
        root_metadata.dev(),
        &mut usage,
        need_modtime,
        &mut inspect,
    ) {
        Ok(result) => Ok(result),
        Err(BulkWalkError::Unsupported) => {
            let fallback_usage = if estimating {
                DiskUsage::estimating()
            } else {
                DiskUsage::default()
            };
            walk_stats_walkdir(path, fallback_usage, inspect)
        }
        Err(BulkWalkError::Failed(error)) => Err(error),
    }
}

enum BulkWalkError {
    Unsupported,
    Failed(anyhow::Error),
}

enum BulkVisitStop<S> {
    Stopped(S),
    Failed(anyhow::Error),
}

fn walk_stats_bulk<S>(
    root: &Path,
    root_dev: u64,
    usage: &mut DiskUsage,
    need_modtime: bool,
    mut inspect: impl FnMut(Option<&Path>, &OsStr, usize) -> Option<S>,
) -> std::result::Result<(Option<S>, Size, Option<std::time::SystemTime>), BulkWalkError> {
    let mut bytes = 0u64;
    let mut newest = need_modtime.then_some(std::time::SystemTime::UNIX_EPOCH);
    let mut buffer = apfs_size::BulkBuffer::new();
    let mut pending = vec![(root.to_path_buf(), root_dev, 1usize)];
    // Where the private size is true, `Unshared` settles a file that shares no
    // block for half the kernel's cost of `Full`. A file it cannot settle (a
    // clone, typically one of many, as pnpm installs are) sends its directory
    // through `Full` once more for those files, and the rest of this walk
    // straight to `Full`.
    let mut shares_blocks = false;
    let mut deferred = Vec::new();
    while let Some((directory, directory_dev, depth)) = pending.pop() {
        let bulk_mode = match usage.estimate.as_mut() {
            None => apfs_size::BulkMode::SizeOnly,
            Some(estimate) => {
                if estimate.is_trusted(&directory, directory_dev) {
                    if shares_blocks {
                        apfs_size::BulkMode::Full
                    } else {
                        apfs_size::BulkMode::Unshared
                    }
                } else if need_modtime {
                    apfs_size::BulkMode::StatsNoPrivate
                } else {
                    apfs_size::BulkMode::SizeOnly
                }
            }
        };
        match apfs_size::visit_dir_bulk(&directory, bulk_mode, &mut buffer, |entry| {
            if let Some(stopped) = inspect(Some(&directory), entry.name, depth) {
                return Err(BulkVisitStop::Stopped(stopped));
            }
            match entry.kind {
                apfs_size::EntryKind::Directory => {
                    // Fail-closed measurement always enumerates every child
                    // directory rather than relying on bulk `can_skip_empty`.
                    pending.push((directory.join(entry.name), entry.dev, depth + 1));
                }
                apfs_size::EntryKind::File => {
                    if need_modtime {
                        match entry.modified {
                            Some(modified) => newest = newest.map(|current| current.max(modified)),
                            None => newest = None,
                        }
                    }
                    bytes = bytes
                        .checked_add(usage.add_bulk(entry, &directory, bulk_mode, &mut deferred))
                        .ok_or_else(|| {
                            BulkVisitStop::Failed(anyhow::anyhow!(
                                "size overflow under {}",
                                root.display()
                            ))
                        })?;
                }
                apfs_size::EntryKind::Other => {}
            }
            Ok(())
        }) {
            Ok(()) => {}
            Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Unsupported)) => {
                return Err(BulkWalkError::Unsupported);
            }
            Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Io(error))) => {
                return Err(BulkWalkError::Failed(
                    anyhow::Error::new(error)
                        .context(format!("cannot measure {}", directory.display())),
                ));
            }
            Err(apfs_size::BulkVisitError::Visitor(BulkVisitStop::Stopped(stopped))) => {
                return Ok((Some(stopped), Size::default(), None));
            }
            Err(apfs_size::BulkVisitError::Visitor(BulkVisitStop::Failed(error))) => {
                return Err(BulkWalkError::Failed(error));
            }
        }
        if deferred.is_empty() {
            continue;
        }
        shares_blocks = true;
        // Matched by identity: a file replaced between the two reads is not
        // the one counted and adds nothing, which keeps the bound low.
        let mut owed: std::collections::HashSet<(u64, u64)> = deferred.drain(..).collect();
        let reread = apfs_size::visit_dir_bulk(
            &directory,
            apfs_size::BulkMode::Full,
            &mut buffer,
            |entry| {
                if entry.kind == apfs_size::EntryKind::File && owed.remove(&(entry.dev, entry.ino))
                {
                    usage.add_private(entry.private);
                }
                Ok::<(), std::convert::Infallible>(())
            },
        );
        match reread {
            Ok(()) => {}
            Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Unsupported)) => {
                return Err(BulkWalkError::Unsupported);
            }
            Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Io(error))) => {
                return Err(BulkWalkError::Failed(
                    anyhow::Error::new(error)
                        .context(format!("cannot measure {}", directory.display())),
                ));
            }
            Err(apfs_size::BulkVisitError::Visitor(never)) => match never {},
        }
    }
    Ok((None, usage.size(bytes), newest))
}

fn walk_stats_walkdir<S>(
    path: &Path,
    mut usage: DiskUsage,
    mut inspect: impl FnMut(Option<&Path>, &OsStr, usize) -> Option<S>,
) -> Result<(Option<S>, Size, Option<std::time::SystemTime>)> {
    let mut bytes = 0u64;
    let mut newest = Some(std::time::SystemTime::UNIX_EPOCH);
    for entry in walkdir::WalkDir::new(path)
        .follow_links(false)
        .follow_root_links(false)
    {
        let entry = entry.with_context(|| format!("cannot measure {}", path.display()))?;
        if entry.depth() > 0
            && let Some(stopped) = inspect(entry.path().parent(), entry.file_name(), entry.depth())
        {
            return Ok((Some(stopped), Size::default(), None));
        }
        if entry.file_type().is_file() {
            let metadata = std::fs::symlink_metadata(entry.path())
                .with_context(|| format!("cannot measure {}", entry.path().display()))?;
            // An unreadable timestamp must not abstain: a file that did not
            // vote would let the subtree read older than it is, and an active
            // session would become deletable. Recording the gap rather than
            // erroring leaves that judgement to the caller that makes it.
            match metadata.modified() {
                Ok(modified) => newest = newest.map(|newest| newest.max(modified)),
                Err(_) => newest = None,
            }

            bytes = bytes
                .checked_add(usage.add(&metadata, entry.path())?)
                .ok_or_else(|| anyhow::anyhow!("size overflow under {}", path.display()))?;
        }
    }
    Ok((None, usage.size(bytes), newest))
}

/// Process names that protect the repository holding their working directory, as `pgrep -x` reads
/// them: an anchored extended regex over the exact process name. The coding
/// agents belong here because they build and test in a worktree for hours:
/// Codex runs as `codex` under a `node` wrapper, and Claude Code's process
/// name is its version number (`2.1.294` for `~/.local/share/claude/versions/2.1.294`),
/// matched as a whole dotted triple of digits with an optional SemVer
/// pre-release suffix (`2.2.0-beta.1`). Any process named like that
/// qualifies, which can only protect or refuse more; on the development
/// machine only Claude Code matched.
/// `rust-analyzer` keeps a workspace's `target` busy through its own checks.
const BUILD_PROCESS_PATTERN: &str = "node|npm|pnpm|yarn|bun|deno|cargo|rustc|go|python|python3|Python|gradle|java|xcodebuild|swift|swiftc|swift-package|swift-build|swift-frontend|make|ninja|cmake|codex|claude|rust-analyzer|[0-9]+\\.[0-9]+\\.[0-9]+(-[0-9A-Za-z-]+(\\.[0-9A-Za-z-]+)*)?";

/// `pgrep` matching shared by every liveness probe. `-a` keeps devtrim's own
/// ancestors in the list: pgrep omits them by default, and a `make` or
/// `npm run` that invokes devtrim from inside a build is exactly the process
/// whose repository must not lose its dependencies.
const PGREP_MATCH_ARGS: [&str; 2] = ["-a", "-x"];

/// One probe subprocess under `limit`. A probe that cannot finish is an error
/// that names the program and the limit, so no caller can read it as "nothing
/// is running": every liveness decision goes through here.
fn probe_output(command: &mut Command, limit: Duration, probe: &str) -> Result<Output> {
    command
        .output_within(limit)
        .with_context(|| format!("cannot run {probe}"))
}

/// The processes `pgrep` matched. Exit 1 (no match) is an empty list; a probe
/// that did not finish is an error, never an empty list.
pub(crate) fn pgrep_pids(command: &mut Command, limit: Duration, probe: &str) -> Result<Vec<u32>> {
    let output = probe_output(command, limit, probe)?;
    parse_pgrep_pids(&output.stdout, output.status.code())
}

/// This user's build processes only (`pgrep -U`, the real user ID). `lsof`
/// cannot read another user's working directory, so a root-owned service
/// matching a build name (a `node` daemon) refused every project cleanup on
/// the machine. A build another user runs in this user's repository is not
/// seen, the same limit the executable-mapping probe has.
fn build_process_pids() -> Result<BTreeSet<u32>> {
    let uid = rustix::process::getuid().as_raw().to_string();
    Ok(pgrep_pids(
        Command::new("pgrep")
            .args(PGREP_MATCH_ARGS)
            .args(["-U", &uid])
            .arg(BUILD_PROCESS_PATTERN),
        PROBE_TIMEOUT,
        "build-process pgrep probe",
    )?
    .into_iter()
    .collect())
}

/// A build process's working directory: the device `lsof` reports for the
/// directory itself (when present) and the decoded absolute path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ProcessCwd {
    pub(crate) dev: Option<u64>,
    pub(crate) path: PathBuf,
}

impl ProcessCwd {
    #[cfg(test)]
    pub(crate) fn from_path(path: PathBuf) -> Self {
        Self { dev: None, path }
    }
}

pub(crate) fn build_process_cwds() -> Result<Vec<ProcessCwd>> {
    let pids = build_process_pids()?;
    if pids.is_empty() {
        return Ok(Vec::new());
    }
    let first = lsof_cwds_of(&pids)?;
    resolve_build_process_cwds(&pids, first, build_process_pids, lsof_cwds_of)
}

/// The comma-separated process list `lsof -p` takes.
fn lsof_pid_list<'a>(pids: impl IntoIterator<Item = &'a u32>) -> String {
    pids.into_iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// One `lsof` run for the working directories of exactly these processes.
fn lsof_cwds_of(pids: &BTreeSet<u32>) -> Result<LsofCwds> {
    let pid_list = lsof_pid_list(pids);
    let lsof = probe_output(
        Command::new("lsof").args(["-a", "-p", &pid_list, "-d", "cwd", "-F", "fDn"]),
        PROBE_TIMEOUT,
        "build-process cwd probe",
    )?;
    parse_lsof_cwds(&lsof.stdout, lsof.status.code())
}

/// A file a process has mapped for execution: the device `lsof` reports for
/// the file itself, and the name it gives it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct MappedExecutable {
    pub(crate) dev: u64,
    pub(crate) path: PathBuf,
}

/// The source the volume holding `path` was mounted from — `/dev/disk3s5`
/// for the data volume, `server:/export` for a network share — as `statfs`
/// reports it.
pub(crate) fn volume_mount_source(path: &Path) -> Result<OsString> {
    let stats = rustix::fs::statfs(path)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot read the volume of {}", path.display()))?;
    let source = stats
        .f_mntfromname
        .iter()
        .take_while(|byte| **byte != 0)
        .map(|byte| *byte as u8)
        .collect::<Vec<_>>();
    Ok(OsString::from_vec(source))
}

/// Every file a process has mapped for execution — its program and each library
/// it loaded — across every process `lsof` can read.
///
/// A long-lived agent keeps running the release it started from after an
/// upgrade moves `current`, and spawns helpers from that same directory by path,
/// so a release a process is still executing is not obsolete. `lsof -d txt` over
/// the whole system exits 0 when it lists anything; any other status, a missing
/// device, or a name it escapes ambiguously refuses. Processes of other users
/// are invisible to it, which is the same limit the build-process probe has.
pub(crate) fn executable_mappings() -> Result<Vec<MappedExecutable>> {
    // lsof after 4.93.2 omits `f` unless requested; the parser needs `f` and
    // `D` to reject a mapped file whose name or device is missing.
    let lsof = probe_output(
        Command::new("lsof").args(["-w", "-d", "txt", "-F", "fDn"]),
        PROBE_TIMEOUT,
        "executable-mapping probe",
    )?;
    parse_lsof_mappings(&lsof.stdout, lsof.status.code())
}

pub(crate) fn parse_lsof_mappings(
    output: &[u8],
    exit_code: Option<i32>,
) -> Result<Vec<MappedExecutable>> {
    match exit_code {
        Some(0) => {}
        Some(code) => bail!("lsof executable-mapping probe exited with status {code}"),
        None => bail!("lsof executable-mapping probe terminated without an exit status"),
    }
    // Every mapping is `p` (once per process), then `f`, then `D` (device,
    // hexadecimal), then its `n`. A mapping whose device or name is missing or
    // not an absolute path could be any file, including one inside the release
    // being judged, so it fails the probe.
    let mut in_process = false;
    let mut awaiting_name = false;
    let mut device: Option<&[u8]> = None;
    let mut mappings = Vec::new();
    for line in output.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        match line.first() {
            None => continue,
            Some(b'p') => {
                if awaiting_name {
                    bail!("lsof reported an executable mapping without a name");
                }
                in_process = true;
                device = None;
            }
            Some(b'f') => {
                if !in_process || awaiting_name {
                    bail!("lsof reported an executable mapping without a name or process");
                }
                awaiting_name = true;
                device = None;
            }
            Some(b'D') => {
                if !awaiting_name || device.is_some() {
                    bail!("lsof reported an executable-mapping device outside a mapping");
                }
                device = Some(&line[1..]);
            }
            Some(b'n') => {
                if !awaiting_name {
                    bail!("lsof reported a mapped path outside any mapping");
                }
                let name = &line[1..];
                if !name.starts_with(b"/") {
                    bail!("lsof reported a mapped path that is not absolute");
                }
                let dev = device
                    .take()
                    .and_then(|raw| std::str::from_utf8(raw).ok())
                    .and_then(|raw| raw.strip_prefix("0x"))
                    .and_then(|hex| u64::from_str_radix(hex, 16).ok())
                    .ok_or_else(|| {
                        anyhow::anyhow!("lsof gave no valid device for an executable mapping")
                    })?;
                mappings.push(MappedExecutable {
                    dev,
                    path: PathBuf::from(OsString::from_vec(decode_lsof_name(name)?)),
                });
                awaiting_name = false;
            }
            Some(_) => bail!("lsof returned an unexpected executable-mapping field"),
        }
    }
    if awaiting_name {
        bail!("lsof reported an executable mapping without a name");
    }
    // devtrim itself maps its own binary, so an empty answer is a failed probe.
    if mappings.is_empty() {
        bail!("lsof reported no executable mappings, not even its own");
    }
    mappings.sort();
    mappings.dedup();
    Ok(mappings)
}

/// Working directories `lsof -F fDn` reported, the processes it reported them
/// for, and whether it reported every process it was asked about (exit 0).
#[derive(Debug)]
pub(crate) struct LsofCwds {
    pub(crate) paths: Vec<ProcessCwd>,
    pub(crate) reported: BTreeSet<u32>,
    pub(crate) complete: bool,
}

/// Decide whether one `lsof -p <pids> -d cwd` run proves every build process's
/// working directory.
///
/// `lsof` exits 1 when any listed process is missing by the time it looks, and
/// on a busy machine a short-lived `node` or `python` exits between `pgrep` and
/// `lsof` routinely — 2 of 5 consecutive probes on the development machine,
/// each refusing a whole `artifacts` apply. A process that no longer exists
/// runs no build, so an incomplete run is accepted only when every PID `lsof`
/// did not report is also absent from a fresh `pgrep`. `lsof` exits 1 the same
/// way for a process it cannot read, such as another user's; one still running
/// refuses, because its directory stays unknown.
///
/// The fresh `pgrep` can also show a build process that started after the
/// first one — a build moving to its next step. Its directory was never looked
/// up, so it is looked up, and that answer is judged by the same two rules. On
/// the development machine (about 200 matching processes, load average 60–85)
/// a successor exited before its own lookup in 1 probe of 10, and 40 probes
/// settled within three lookups; a list still changing after
/// `LIVENESS_LOOKUPS` refuses rather than chasing it.
fn resolve_build_process_cwds(
    requested: &BTreeSet<u32>,
    lsof: LsofCwds,
    mut running_now: impl FnMut() -> Result<BTreeSet<u32>>,
    mut cwds_of: impl FnMut(&BTreeSet<u32>) -> Result<LsofCwds>,
) -> Result<Vec<ProcessCwd>> {
    let mut asked = requested.clone();
    let mut answer = lsof;
    let mut reported = BTreeSet::new();
    let mut paths = Vec::new();
    for lookup in 1..=LIVENESS_LOOKUPS {
        if let Some(unexpected) = answer.reported.difference(&asked).next() {
            bail!("lsof reported process {unexpected}, which was not probed");
        }
        paths.append(&mut answer.paths);
        reported.extend(answer.reported.iter().copied());
        // An exit 0 is trusted only when it reported every PID asked about;
        // one it left out is judged like any unreported PID below.
        let unreported: BTreeSet<u32> = asked.difference(&answer.reported).copied().collect();
        if unreported.is_empty() {
            if answer.complete {
                break;
            }
            bail!("lsof cwd probe exited with status 1 after reporting every process");
        }
        answer.complete = false;
        let running = running_now().context("cannot recheck the processes lsof did not report")?;
        if let Some(pid) = unreported.intersection(&running).next() {
            bail!("lsof could not read the working directory of running build process {pid}");
        }
        // A PID that was unreported and gone, then listed again, is a new
        // process that took the number, so it is looked up like any other.
        let successors: BTreeSet<u32> = running.difference(&reported).copied().collect();
        if successors.is_empty() {
            answer.complete = true;
            break;
        }
        if lookup == LIVENESS_LOOKUPS {
            break;
        }
        answer = cwds_of(&successors).context(
            "cannot read the working directories of build processes that started during the probe",
        )?;
        asked = successors;
    }
    if !answer.complete {
        bail!(
            "build processes kept changing while their working directories were read \
             ({LIVENESS_LOOKUPS} lookups)"
        );
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// `lsof` runs one probe may make, the first included, before a process list
/// that keeps changing refuses.
const LIVENESS_LOOKUPS: usize = 5;

/// Processes that write DerivedData: command-line builds, the Swift Build and
/// legacy XCBuild services that Xcode.app builds run through (their parent is
/// the IDE, not `xcodebuild`), and the IDE itself, whose indexer writes there.
const XCODE_BUILD_PATTERN: &str = "xcodebuild|SWBBuildService|XCBBuildService|Xcode";

/// What Xcode-family processes are doing, for DerivedData: none runs, or some
/// do and hold these files open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum XcodeActivity {
    Idle,
    Active { open_files: Vec<OpenFile> },
}

/// A file an Xcode-family process holds open: the device `lsof` reports for
/// the file itself, and the name it gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenFile {
    pub(crate) dev: u64,
    pub(crate) path: PathBuf,
}

/// Whether an Xcode-family process runs and, if so, every file the running
/// ones hold open, from one `lsof` that must report them all.
///
/// This user's processes only (`pgrep -U`, the real user ID), as in
/// [`build_process_pids`]: `lsof` cannot read another logged-in user's Xcode,
/// and its exit 1 refused DerivedData on every run. An Xcode another user runs
/// against this user's DerivedData is not seen, the same accepted limit.
pub(crate) fn xcode_activity() -> Result<XcodeActivity> {
    let user = rustix::process::getuid().as_raw().to_string();
    let pids = pgrep_pids(
        Command::new("pgrep")
            .args(PGREP_MATCH_ARGS)
            .args(["-U", user.as_str()])
            .arg(XCODE_BUILD_PATTERN),
        PROBE_TIMEOUT,
        "Xcode build liveness probe",
    )?;
    if pids.is_empty() {
        return Ok(XcodeActivity::Idle);
    }
    let pid_list = lsof_pid_list(&pids);
    let lsof = probe_output(
        Command::new("lsof").args(["-p", &pid_list, "-F", "tDn"]),
        PROBE_TIMEOUT,
        "the probe of files Xcode holds open",
    )?;
    Ok(XcodeActivity::Active {
        open_files: parse_lsof_open_files(&lsof.stdout, lsof.status.code())?,
    })
}

/// `lsof` file types whose NAME is not a path: sockets (including Skywalk
/// channels, nexus and route sockets), kernel controls and event sources,
/// pipes and queues — every type a system-wide listing on the development
/// machine named without a path. None of them lies under DerivedData. A file
/// whose vnode was revoked is named `(revoked)` and still refuses.
const LSOF_NON_PATH_TYPES: &[&[u8]] = &[
    b"unix", b"IPv4", b"IPv6", b"systm", b"NPOLICY", b"PIPE", b"KQUEUE", b"FSEVENT", b"PSXSEM",
    b"PSXSHM", b"ndrv", b"key", b"ATALK", b"CHAN", b"NEXUS", b"rte",
];

/// Every file in an `lsof -p <pids> -F tDn` listing of what those processes
/// hold open that could lie in a folder: its own device (`D`, hexadecimal)
/// and its name. Unlike the working-directory probe, a process `lsof` could
/// not read (exit 1) is not rechecked: Xcode's processes are long-lived, so a
/// missing one refuses rather than passes. A socket, pipe or other type on
/// [`LSOF_NON_PATH_TYPES`] is skipped whatever its name. Every other file
/// needs its device, which places it on a volume whatever its name says, and
/// a name that is an absolute path: Apple's lsof prints `no more information`
/// or `(revoked)` for a file it could not resolve and still exits 0, so such a
/// file could lie anywhere. A name lsof built from the mount instead is judged
/// against the folder's own volume (`xcode::derived_data_in_use`). An
/// ambiguous escape refuses, as everywhere else.
pub(crate) fn parse_lsof_open_files(
    output: &[u8],
    exit_code: Option<i32>,
) -> Result<Vec<OpenFile>> {
    let refuse_unnamed = |kind: Option<&[u8]>| match kind {
        Some(kind) => Err(anyhow::anyhow!(
            "lsof listed an open {} file without its name, so whether it lies under DerivedData is unknown",
            String::from_utf8_lossy(kind)
        )),
        None => Ok(()),
    };
    match exit_code {
        Some(0) => {}
        Some(code) => bail!("lsof open-file probe exited with status {code}"),
        None => bail!("lsof open-file probe terminated without an exit status"),
    }
    let mut in_process = false;
    let mut file_type: Option<&[u8]> = None;
    let mut device: Option<&[u8]> = None;
    let mut files = Vec::new();
    for line in output.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        match line.first() {
            None => {}
            // Each file set starts with its descriptor (and a process with
            // its id), so a set still holding its type was listed without a
            // name: a file whose path is unknown refuses, and nothing it left
            // carries over to the next set.
            Some(b'p' | b'f') => {
                refuse_unnamed(file_type)?;
                in_process |= line[0] == b'p';
                file_type = None;
                device = None;
            }
            // A second type before a name is a set listed without one.
            Some(b't') => {
                refuse_unnamed(file_type)?;
                file_type = Some(&line[1..]);
            }
            Some(b'D') => device = Some(&line[1..]),
            Some(b'n') => {
                if !in_process {
                    bail!("lsof returned an open file before naming its process");
                }
                let Some(kind) = file_type.take() else {
                    bail!("lsof returned an open file without its type");
                };
                let dev = device.take();
                if LSOF_NON_PATH_TYPES.contains(&kind) {
                    continue;
                }
                let name = &line[1..];
                if !name.starts_with(b"/") {
                    bail!(
                        "lsof could not name an open {} file (`{}`), so whether it lies under DerivedData is unknown",
                        String::from_utf8_lossy(kind),
                        String::from_utf8_lossy(name)
                    );
                }
                let dev = dev
                    .and_then(|dev| std::str::from_utf8(dev).ok())
                    .and_then(|dev| dev.strip_prefix("0x"))
                    .and_then(|dev| u64::from_str_radix(dev, 16).ok())
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "lsof gave no device for the open file {}, so whether it lies under DerivedData is unknown",
                            String::from_utf8_lossy(name)
                        )
                    })?;
                files.push(OpenFile {
                    dev,
                    path: PathBuf::from(OsString::from_vec(decode_lsof_name(name)?)),
                });
            }
            Some(_) => {}
        }
    }
    refuse_unnamed(file_type)?;
    // Every process has its program and working directory open.
    if files.is_empty() {
        bail!("lsof reported no open files for running Xcode processes");
    }
    Ok(files)
}

pub(crate) fn parse_pgrep_pids(output: &[u8], exit_code: Option<i32>) -> Result<Vec<u32>> {
    match exit_code {
        Some(1) => return Ok(Vec::new()),
        Some(0) => {}
        Some(code) => bail!("pgrep liveness probe exited with status {code}"),
        None => bail!("pgrep liveness probe terminated without an exit status"),
    }
    let mut pids = output
        .split(|byte| byte.is_ascii_whitespace())
        .filter(|value| !value.is_empty())
        .map(|value| {
            let value = std::str::from_utf8(value).context("pgrep returned a non-UTF-8 pid")?;
            value
                .parse::<u32>()
                .with_context(|| format!("pgrep returned invalid pid `{value}`"))
        })
        .collect::<Result<Vec<_>>>()?;
    if pids.is_empty() {
        bail!("pgrep reported matches without any pids");
    }
    pids.sort_unstable();
    pids.dedup();
    Ok(pids)
}

/// lsof escapes a name for display, and a build directory whose displayed
/// spelling differs from its real path would never match the repository it
/// runs in — leaving that repository's dependencies deletable mid-build. The
/// unambiguous escapes are decoded; `^X` is refused because lsof renders a
/// control byte and a literal caret identically.
pub(crate) fn decode_lsof_name(name: &[u8]) -> Result<Vec<u8>> {
    let mut decoded = Vec::with_capacity(name.len());
    let mut index = 0;
    while let Some(&byte) = name.get(index) {
        let next = name.get(index + 1).copied();
        match (byte, next) {
            (b'\\', Some(b'x')) => {
                let value = name
                    .get(index + 2..index + 4)
                    .and_then(|hex| std::str::from_utf8(hex).ok())
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                    .ok_or_else(|| anyhow::anyhow!("lsof returned an invalid name escape"))?;
                decoded.push(value);
                index += 4;
                continue;
            }
            (b'\\', Some(escape)) => decoded.push(match escape {
                b'\\' => b'\\',
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                b'b' => 0x08,
                b'f' => 0x0c,
                _ => bail!("lsof returned an unknown name escape"),
            }),
            (b'\\', None) => bail!("lsof returned a truncated name escape"),
            (b'^', Some(b'@'..=b'_' | b'?')) => {
                bail!("lsof name is ambiguous: `^X` may stand for a control byte")
            }
            (other, _) => {
                decoded.push(other);
                index += 1;
                continue;
            }
        }
        index += 2;
    }
    Ok(decoded)
}

pub(crate) fn parse_lsof_cwds(output: &[u8], exit_code: Option<i32>) -> Result<LsofCwds> {
    let complete = match exit_code {
        Some(0) => true,
        // Exit 1 still carries every process lsof could read; whether the
        // missing ones matter is `resolve_build_process_cwds`'s decision.
        Some(1) => false,
        Some(code) => bail!("lsof cwd probe exited with status {code}"),
        None => bail!("lsof cwd probe terminated without an exit status"),
    };
    let mut paths = Vec::new();
    let mut reported = BTreeSet::new();
    // The process whose fields follow, and whether it has named a cwd yet.
    let mut current: Option<(u32, bool)> = None;
    let mut awaiting_name = false;
    let mut device: Option<&[u8]> = None;
    for line in output.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        match line.first() {
            None => continue,
            Some(b'p') => {
                if awaiting_name {
                    bail!("lsof reported a cwd entry without a name");
                }
                if let Some((previous, false)) = current {
                    bail!("lsof reported process {previous} without a cwd");
                }
                let pid = &line[1..];
                let pid = std::str::from_utf8(pid)
                    .ok()
                    .and_then(|pid| pid.parse::<u32>().ok())
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "lsof returned invalid pid `{}`",
                            String::from_utf8_lossy(pid)
                        )
                    })?;
                if !reported.insert(pid) {
                    bail!("lsof reported process {pid} twice");
                }
                current = Some((pid, false));
                awaiting_name = false;
                device = None;
            }
            Some(b'f') => {
                if current.is_none() || awaiting_name {
                    bail!("lsof reported a cwd descriptor without a process or name");
                }
                awaiting_name = true;
                device = None;
            }
            Some(b'D') => {
                if current.is_none() || device.is_some() {
                    bail!("lsof reported a cwd device outside a cwd entry");
                }
                device = Some(&line[1..]);
            }
            Some(b'n') => {
                let Some((pid, _)) = current else {
                    bail!("lsof returned a cwd before naming its process");
                };
                let path = &line[1..];
                if path.is_empty() {
                    bail!("lsof returned an empty cwd path");
                }
                let dev = match device.take() {
                    Some(raw) => Some(
                        std::str::from_utf8(raw)
                            .ok()
                            .and_then(|raw| raw.strip_prefix("0x"))
                            .and_then(|hex| u64::from_str_radix(hex, 16).ok())
                            .ok_or_else(|| {
                                anyhow::anyhow!(
                                    "lsof gave no valid device for build process {pid} cwd"
                                )
                            })?,
                    ),
                    None => None,
                };
                let path = PathBuf::from(OsString::from_vec(decode_lsof_name(path)?));
                if !path.is_absolute() {
                    bail!("lsof could not name an absolute cwd for build process {pid}");
                }
                paths.push(ProcessCwd { dev, path });
                current = Some((pid, true));
                awaiting_name = false;
            }
            Some(_) => bail!("lsof returned an unexpected cwd field"),
        }
    }
    if awaiting_name {
        bail!("lsof reported a cwd entry without a name");
    }
    if let Some((pid, false)) = current {
        bail!("lsof reported process {pid} without a cwd");
    }
    if complete && paths.is_empty() {
        bail!("lsof reported success without any cwd paths");
    }
    paths.sort();
    paths.dedup();
    Ok(LsofCwds {
        paths,
        reported,
        complete,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config as ProptestConfig, RngSeed};

    /// What `du -sk` says the tree holds, in bytes: the oracle the size basis
    /// must agree with, computed by another program.
    fn du_bytes(path: &Path) -> u64 {
        let output = std::process::Command::new("du")
            .args(["-sk"])
            .arg(path)
            .output()
            .unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        text.split_whitespace()
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap()
            * 1024
    }

    /// Removal frees allocated blocks, not lengths: a sparse file (an Xcode
    /// index) holds far less than its length, a small file a whole block, and
    /// a hard-linked file one set of blocks however many links point at it.
    #[test]
    fn sizes_are_allocated_bytes_like_du() {
        use std::io::Write as _;

        let root = tempfile::Builder::new()
            .prefix("devtrim-allocated")
            .tempdir()
            .unwrap();
        let sparse = root.path().join("sparse");
        std::fs::create_dir(&sparse).unwrap();
        let file = std::fs::File::create(sparse.join("index.db")).unwrap();
        file.set_len(1024 * 1024 * 1024).unwrap();
        file.sync_all().unwrap();
        let sparse_size = dir_size(&sparse).unwrap();
        assert!(
            sparse_size < 1024 * 1024,
            "a 1 GiB hole measured {sparse_size} bytes"
        );
        assert_eq!(sparse_size, du_bytes(&sparse));

        let small = root.path().join("small");
        std::fs::create_dir(&small).unwrap();
        for index in 0..8 {
            std::fs::write(small.join(index.to_string()), "x").unwrap();
        }
        let small_size = dir_size(&small).unwrap();
        assert!(
            small_size >= 8 * 512,
            "eight one-byte files measured {small_size} bytes"
        );
        assert_eq!(small_size, du_bytes(&small));

        let linked = root.path().join("linked");
        std::fs::create_dir(&linked).unwrap();
        let mut original = std::fs::File::create(linked.join("a")).unwrap();
        original.write_all(&vec![7u8; 1024 * 1024]).unwrap();
        original.sync_all().unwrap();
        std::fs::hard_link(linked.join("a"), linked.join("b")).unwrap();
        let linked_size = dir_size(&linked).unwrap();
        assert!(
            (1024 * 1024..2 * 1024 * 1024).contains(&linked_size),
            "two links to 1 MiB measured {linked_size} bytes"
        );
        assert_eq!(linked_size, du_bytes(&linked));
        assert_eq!(
            measure_lenient(&linked, &BTreeSet::new()).bytes,
            linked_size
        );
    }

    use crate::ops::{CLONED_FILE, clone_file, write_incompressible};

    /// Within a tenth of `copies` whole copies of `CLONED_FILE`.
    fn about(copies: u64) -> std::ops::Range<u64> {
        CLONED_FILE * copies * 9 / 10..CLONED_FILE * copies * 11 / 10
    }

    /// pnpm installs clones of its store: the install holds every block in
    /// its allocation, the size consent reads, while deleting it frees at
    /// least what the clones do not share with the store outside it, which
    /// may be almost nothing.
    #[test]
    fn a_clone_of_a_file_outside_the_tree_frees_at_least_its_private_bytes() {
        let fixture = crate::ops::TestFixture::new("devtrim-clone-private");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        let source = fixture.path().join("store-file");
        write_incompressible(&source);
        clone_file(&source, &tree.join("installed"));

        let _trust = AssumeSnapshotFree::new(true);
        let size = dir_measure(&tree).unwrap();
        assert!(
            about(1).contains(&size.allocated),
            "a clone of a file outside the tree allocates {} bytes",
            size.allocated
        );
        assert!(
            size.frees_at_least
                .is_some_and(|bytes| bytes < CLONED_FILE / 10),
            "PV size/clone-private: a clone of a file outside the tree frees at least {:?} bytes",
            size.frees_at_least
        );
        assert_eq!(dir_size(&tree).unwrap(), size.allocated);
        assert_eq!(
            measure_lenient(&tree, &BTreeSet::new()).bytes,
            size.allocated
        );
        let installed = tree.join("installed");
        let file = file_size(&std::fs::symlink_metadata(&installed).unwrap(), &installed).unwrap();
        assert_eq!(file, size, "one file measures as the tree holding it");
    }

    /// A single file with a link elsewhere (an installer hard-linked into
    /// another folder) frees nothing for certain: the other link keeps it.
    #[test]
    fn a_hard_linked_file_frees_at_least_nothing() {
        let fixture = crate::ops::TestFixture::new("devtrim-file-link");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let file = fixture.path().join("installer.dmg");
        write_incompressible(&file);
        std::fs::hard_link(&file, fixture.path().join("elsewhere.dmg")).unwrap();

        let _trust = AssumeSnapshotFree::new(true);
        let size = file_size(&std::fs::symlink_metadata(&file).unwrap(), &file).unwrap();
        assert!(about(1).contains(&size.allocated));
        assert_eq!(size.frees_at_least, Some(0), "{size:?}");
    }

    #[test]
    fn measure_lenient_respects_skip_counts_unread_and_deduplicates_hard_links() {
        let fixture = crate::ops::TestFixture::new("devtrim-measure-lenient");
        let root = fixture.path().join("tree");
        let skipped = root.join("nested-worktree");
        std::fs::create_dir_all(root.join("keep")).unwrap();
        std::fs::create_dir_all(&skipped).unwrap();
        let kept_file = root.join("keep/data.bin");
        std::fs::write(&kept_file, vec![b'k'; 64 * 1024]).unwrap();
        std::fs::hard_link(&kept_file, root.join("keep/alias.bin")).unwrap();
        std::fs::write(skipped.join("ignored.bin"), vec![b's'; 256 * 1024]).unwrap();
        let _sealed = crate::ops::Unreadable::new(&root.join("locked"), 0o000);

        let mut skip = BTreeSet::new();
        skip.insert(skipped);
        let measured = measure_lenient(&root, &skip);
        let expected_bytes =
            allocated_bytes(&std::fs::symlink_metadata(&kept_file).unwrap(), &kept_file).unwrap();
        assert_eq!(measured.bytes, expected_bytes);
        assert_eq!(measured.unread, 1);

        let link = fixture.path().join("tree-link");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        let mut skip_via_link = BTreeSet::new();
        skip_via_link.insert(link.join("nested-worktree"));
        assert_eq!(measure_lenient(&link, &skip_via_link).bytes, expected_bytes);
    }

    /// A tree holding a file and its clone allocates two copies, a further
    /// hard link to the clone adding nothing. The lower bound counts private
    /// blocks only, so it leaves out the copy they share: no attribute says no
    /// edited clone elsewhere still holds it. Plain copies report no lower
    /// bound beside their size.
    #[test]
    fn a_file_and_its_clone_inside_the_tree_allocate_two_copies() {
        let fixture = crate::ops::TestFixture::new("devtrim-clone-family");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(tree.join("a")).unwrap();
        std::fs::create_dir_all(tree.join("b")).unwrap();
        write_incompressible(&tree.join("a/source"));
        clone_file(&tree.join("a/source"), &tree.join("b/clone"));
        std::fs::hard_link(tree.join("b/clone"), tree.join("b/link")).unwrap();

        let _trust = AssumeSnapshotFree::new(true);
        let size = dir_measure(&tree).unwrap();
        assert!(
            about(2).contains(&size.allocated),
            "file and clone allocate {} bytes",
            size.allocated
        );
        assert_eq!(size.allocated, du_bytes(&tree));
        assert!(
            size.frees_at_least
                .is_some_and(|bytes| bytes < CLONED_FILE / 10),
            "file and clone free at least {:?} bytes",
            size.frees_at_least
        );

        let copy = fixture.path().join("copy");
        std::fs::create_dir_all(&copy).unwrap();
        write_incompressible(&copy.join("a"));
        write_incompressible(&copy.join("b"));
        let copies = dir_measure(&copy).unwrap();
        assert!(
            about(2).contains(&copies.allocated),
            "two plain copies allocate {} bytes",
            copies.allocated
        );
        assert_eq!(copies.frees_at_least, None);
    }

    /// A file and its clone in a tree are the whole family APFS counts, yet a
    /// clone written to outside the tree left that count and still holds the
    /// blocks they share: deleting the tree frees almost nothing, so the lower
    /// bound must not credit the family's shared blocks.
    #[test]
    fn a_family_found_whole_may_share_its_blocks_with_an_edited_clone() {
        use std::io::{Seek as _, Write as _};

        let fixture = crate::ops::TestFixture::new("devtrim-clone-whole");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        write_incompressible(&tree.join("a"));
        clone_file(&tree.join("a"), &tree.join("b"));
        let outside = fixture.path().join("c");
        clone_file(&tree.join("a"), &outside);
        let mut edited = std::fs::OpenOptions::new()
            .write(true)
            .open(&outside)
            .unwrap();
        edited.seek(std::io::SeekFrom::Start(4096)).unwrap();
        edited.write_all(b"edit").unwrap();
        edited.sync_all().unwrap();

        let _trust = AssumeSnapshotFree::new(true);
        let size = dir_measure(&tree).unwrap();
        assert!(about(2).contains(&size.allocated), "{size:?}");
        assert!(
            size.frees_at_least
                .is_some_and(|bytes| bytes < CLONED_FILE / 10),
            "a family sharing its blocks with an edited clone outside frees at least {:?} bytes",
            size.frees_at_least
        );
    }

    /// A file hard-linked to a name outside the tree frees nothing when the
    /// tree goes, so it adds nothing to the lower bound; its allocated blocks
    /// still count once in the size.
    #[test]
    fn a_hard_linked_file_adds_nothing_to_the_lower_bound() {
        let fixture = crate::ops::TestFixture::new("devtrim-linked-lower-bound");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        write_incompressible(&tree.join("linked"));
        std::fs::hard_link(tree.join("linked"), fixture.path().join("outside")).unwrap();
        write_incompressible(&tree.join("own"));

        let _trust = AssumeSnapshotFree::new(true);
        let size = dir_measure(&tree).unwrap();
        assert!(about(2).contains(&size.allocated), "{size:?}");
        assert!(
            size.frees_at_least
                .is_some_and(|bytes| about(1).contains(&bytes)),
            "a tree holding one file of its own and one linked outside frees at least {:?} bytes",
            size.frees_at_least
        );
    }

    /// Two trees each holding one clone of a family both allocate a copy, so
    /// a plan removing both counts both; neither frees the shared blocks alone.
    #[test]
    fn a_family_split_between_two_trees_frees_little_in_either() {
        let fixture = crate::ops::TestFixture::new("devtrim-clone-split");
        let root = fixture.path();
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::create_dir_all(root.join("b")).unwrap();
        write_incompressible(&root.join("a/source"));
        clone_file(&root.join("a/source"), &root.join("b/clone"));

        let _trust = AssumeSnapshotFree::new(true);
        for name in ["a", "b"] {
            let size = dir_measure(&root.join(name)).unwrap();
            assert!(about(1).contains(&size.allocated), "{name}: {size:?}");
            assert!(
                size.frees_at_least
                    .is_some_and(|bytes| bytes < CLONED_FILE / 10),
                "{name} frees at least {:?} bytes",
                size.frees_at_least
            );
        }
    }

    /// A snapshot keeps every block older than it, so on a volume holding one
    /// the private size promises nothing: sizes are allocated blocks, as `du`
    /// counts them, and no lower bound is reported.
    #[test]
    fn a_volume_with_a_snapshot_counts_allocated_blocks() {
        let fixture = crate::ops::TestFixture::new("devtrim-clone-snapshot");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        write_incompressible(&tree.join("source"));
        clone_file(&tree.join("source"), &tree.join("clone"));
        clone_file(&tree.join("source"), &fixture.path().join("outside"));

        let _snapshot = AssumeSnapshotFree::new(false);
        let size = dir_measure(&tree).unwrap();
        assert_eq!(size.allocated, du_bytes(&tree));
        assert_eq!(
            size.frees_at_least, None,
            "PV size/snapshot-fallback: a tree on a volume with a snapshot reported a lower bound {:?}",
            size.frees_at_least
        );
        let installed = tree.join("clone");
        let metadata = std::fs::symlink_metadata(&installed).unwrap();
        assert_eq!(
            file_size(&metadata, &installed).unwrap(),
            Size::from(allocated_bytes(&metadata, &installed).unwrap())
        );
    }

    /// A clone written to after `cp -c` leaves its family yet still shares
    /// every block it did not rewrite; no attribute says so, so the size
    /// consent reads must count each file's allocated blocks.
    #[test]
    fn an_edited_clone_counts_its_allocated_blocks() {
        use std::io::{Seek as _, Write as _};

        let fixture = crate::ops::TestFixture::new("devtrim-clone-edited");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        write_incompressible(&tree.join("source"));
        clone_file(&tree.join("source"), &tree.join("edited"));
        let mut edited = std::fs::OpenOptions::new()
            .write(true)
            .open(tree.join("edited"))
            .unwrap();
        edited.seek(std::io::SeekFrom::Start(4096)).unwrap();
        edited.write_all(b"edit").unwrap();
        edited.sync_all().unwrap();

        let _trust = AssumeSnapshotFree::new(true);
        let size = dir_measure(&tree).unwrap();
        assert!(
            size.allocated >= CLONED_FILE,
            "a file and its edited clone measured {} bytes",
            size.allocated
        );
        assert_eq!(dir_size(&tree).unwrap(), size.allocated);
    }

    /// The typed confirmation a danger-9 plan asks for is taken from the
    /// allocated size, so clones the tree holds cannot shrink it to zero.
    #[test]
    fn a_typed_confirmation_counts_every_clone_it_removes() {
        let fixture = crate::ops::TestFixture::new("devtrim-clone-typed");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        write_incompressible(&tree.join("source"));
        for index in 0..140 {
            clone_file(&tree.join("source"), &tree.join(format!("clone-{index}")));
        }

        let _trust = AssumeSnapshotFree::new(true);
        let size = dir_measure(&tree).unwrap();
        assert!(size.frees_at_least.is_some(), "{size:?}");
        let finding = Finding::sized(
            "clones",
            Some(tree),
            size,
            "",
            9,
            crate::report::Action::Shred,
        );
        let ConfirmationRequirement::TypedGigabytes { expected, .. } =
            confirmation_requirement(9, std::slice::from_ref(&finding))
        else {
            panic!("a danger-9 plan asked for no typed size");
        };
        assert!(
            expected >= 1,
            "141 copies of {CLONED_FILE} bytes asked for {expected} GB"
        );
        assert_eq!(expected, size.allocated / (1024 * 1024 * 1024));
    }

    #[test]
    fn only_an_empty_snapshot_list_trusts_the_private_size() {
        let empty = b"<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>Snapshots</key>\n\t<array/>\n</dict>\n</plist>\n";
        assert!(lists_no_snapshot(true, empty));
        assert!(!lists_no_snapshot(false, empty), "a failed diskutil");
        let one = b"<plist><dict><key>Snapshots</key><array><dict><key>SnapshotName</key><string>com.apple.TimeMachine.2026-11-16-120000.local</string></dict></array></dict></plist>";
        assert!(!lists_no_snapshot(true, one));
        assert!(
            !lists_no_snapshot(true, b"<plist><dict></dict></plist>"),
            "missing key"
        );
        assert!(
            !lists_no_snapshot(
                true,
                b"<key>Snapshots</key><array/><key>Snapshots</key><array/>"
            ),
            "two keys"
        );
        assert!(!lists_no_snapshot(true, b"<key>Snapshots</key><string/>"));
        assert!(
            !lists_no_snapshot(true, b"<key>Snapshots</key>"),
            "truncated"
        );
        assert!(
            !lists_no_snapshot(true, b"\xff<key>Snapshots</key><array/>"),
            "not UTF-8"
        );
        assert!(!lists_no_snapshot(true, b""));
    }

    #[test]
    fn snapshot_count_reads_the_entries_of_the_one_snapshots_list() {
        let empty = b"<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>Snapshots</key>\n\t<array/>\n</dict>\n</plist>\n";
        assert_eq!(snapshot_count(empty).unwrap(), 0);
        assert_eq!(
            snapshot_count(b"<dict><key>Snapshots</key><array></array></dict>").unwrap(),
            0
        );
        let two = b"<plist><dict><key>Snapshots</key><array>\n\
            <dict><key>SnapshotName</key><string>com.apple.TimeMachine.2026-11-16-120000.local</string>\
            <key>Purgeable</key><true/></dict>\n\
            <dict><key>SnapshotName</key><string>b</string><key>Nested</key><dict><key>x</key><array><dict/></array></dict></dict>\n\
            </array></dict></plist>";
        assert_eq!(snapshot_count(two).unwrap(), 2);
        for malformed in [
            b"<plist><dict></dict></plist>".as_slice(),
            b"<key>Snapshots</key><array/><key>Snapshots</key><array/>",
            b"<key>Snapshots</key><string/>",
            b"<key>Snapshots</key>",
            b"<key>Snapshots</key><array><dict>",
            b"<key>Snapshots</key><array><dict></dict>",
            b"<key>Snapshots</key><array><string>x</string></array>",
            b"<key>Snapshots</key><array><true/></array>",
            b"<key>Snapshots</key><array><dict></array>",
            b"<key>Snapshots</key><array><dict",
            b"\xff<key>Snapshots</key><array/>",
            b"",
        ] {
            assert!(
                snapshot_count(malformed).is_err(),
                "{}",
                String::from_utf8_lossy(malformed)
            );
        }
    }

    #[test]
    fn diskutil_answers_that_are_not_an_empty_list_fall_back() {
        assert!(!volume_lists_no_snapshot(Path::new("/nonexistent-devtrim")));
        assert!(!volume_lists_no_snapshot(Path::new("relative")));
    }

    use std::os::unix::{ffi::OsStringExt, fs::PermissionsExt, fs::symlink};

    fn temp(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("devtrim-{name}-{}", std::process::id()));
        crate::ops::remove_test_path(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    /// The roots are spelled out: read from `PROTECTED`, the expectation would
    /// shrink with the table and a dropped root would go unnoticed.
    #[test]
    fn protected_system_roots_and_descendants() {
        let home = Path::new("/Users/example");
        assert!(is_protected(Path::new("/"), home));
        for root in [
            "/System",
            "/bin",
            "/sbin",
            "/usr",
            "/etc",
            "/var",
            "/private/etc",
            "/private/var",
            "/Applications",
            "/Library",
            "/boot",
            "/dev",
            "/Volumes",
        ] {
            let root = Path::new(root);
            assert!(is_protected(root, home), "{}", root.display());
            assert!(
                is_protected(&root.join("child"), home),
                "{}/child",
                root.display()
            );
        }
    }

    #[test]
    fn protected_user_roots_and_descendants() {
        let home = Path::new("/Users/example");
        for (name, descendants) in [("Library", false), (".ssh", true), (".gnupg", true)] {
            let root = home.join(name);
            assert!(is_protected(&root, home), "{name}");
            assert!(
                !descendants || is_protected(&root.join("child"), home),
                "{name}/child"
            );
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            cases: 64,
            failure_persistence: None,
            rng_seed: RngSeed::Fixed(0xD37_71A),
            ..ProptestConfig::default()
        })]

        #[test]
        fn library_managed_namespaces_are_exact_exceptions(
            index in 0usize..4,
            leaf in "[a-z]{1,12}",
        ) {
            let home = Path::new("/Users/example");
            let managed = [
                "Developer/Toolchains",
                "Developer/Xcode/iOS DeviceSupport",
                "Developer/Xcode/DerivedData",
                "Caches/Homebrew",
            ];
            let root = home.join("Library").join(managed[index]);
            prop_assert!(!is_protected(&root, home));
            prop_assert!(!is_protected(&root.join(leaf), home));
            prop_assert!(is_protected(&home.join("Library/Application Support"), home));
            prop_assert!(is_protected(&home.join("Library/Developer/Xcode/Archives"), home));
        }

        #[test]
        fn cleaned_parent_aliases_to_user_secrets_are_protected(
            index in 0usize..2,
            leaf in "[a-z]{1,12}",
        ) {
            let home = Path::new("/Users/example");
            let secret = [".ssh", ".gnupg"][index];
            let alias = home.join("dev").join("..").join(secret).join(leaf);
            prop_assert!(is_protected(&alias, home));
        }

        #[test]
        fn validation_preserves_arbitrary_non_utf8_leaf_identity(
            raw in proptest::collection::vec(any::<u8>(), 0..24),
        ) {
            let fixture = crate::ops::TestFixture::new("devtrim-nonutf8");
            let home = fixture.path().to_path_buf();
            std::fs::create_dir_all(&home).unwrap();
            let mut bytes = vec![0xff];
            bytes.extend(raw.into_iter().map(|byte| match byte {
                0 | b'/' => b'_',
                value => value,
            }));
            let target = home.join(std::ffi::OsString::from_vec(bytes));
            let verified = validate_path_for_deletion(&target, &home, &[]).unwrap();
            prop_assert_eq!(verified.into_parts().0, target);
            crate::ops::remove_test_path(home);
        }
    }

    #[test]
    fn protects_case_variant_aliases() {
        let home = PathBuf::from("/Users/example");
        assert!(is_protected(&home, &home));
        assert!(is_protected(&home.join(".Trash"), &home));
        assert!(is_protected(Path::new("/system"), &home));
        assert!(is_protected(Path::new("/system/tmp"), &home));
        assert!(is_protected(Path::new("/applications"), &home));
        assert!(is_protected(Path::new("/applications/Foo.app"), &home));
        assert!(is_protected(Path::new("/private/var/tmp"), &home));
        assert!(is_protected(Path::new("/volumes/Disk"), &home));
        assert!(!is_protected(Path::new("/systematic/tmp"), &home));
        assert!(is_protected(&home.join(".SSH"), &home));
        assert!(is_protected(Path::new("/users/example/.SSH"), &home));
        assert!(is_protected(Path::new("/users/example/Library"), &home));
        assert!(!is_protected(Path::new("/users/examples/.SSH"), &home));
        assert!(is_protected(&home.join(".GnUpG"), &home));
        assert!(is_protected(&home.join("library"), &home));
        assert!(!is_protected(&home.join("dev/project"), &home));
    }

    #[test]
    fn configured_protect_expands_tilde_and_rejects_relative_entries() {
        let home = Path::new("/Users/example");
        let (protect, warnings) = configured_protect(vec!["~/dev/keep".into()], home).unwrap();
        assert_eq!(
            configured_protect_values(&protect),
            &[home.join("dev/keep"), home.join("dev/keep")]
        );
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("~/dev/keep"));
        assert!(warnings[0].contains("does not currently resolve"));
        let error = configured_protect(vec!["dev/keep".into()], home).unwrap_err();
        assert!(error.to_string().contains("dev/keep"));
        assert!(error.to_string().contains("absolute"));
    }

    /// Without configured roots devtrim scans every conventional project
    /// folder that exists, not only `~/dev`; a folder that is absent, not a
    /// directory, or a broken link is left out, and two names for one folder
    /// are scanned once.
    #[test]
    fn default_roots_are_the_conventional_project_folders_that_exist() {
        let home = temp("default-roots").canonicalize().unwrap();
        std::fs::create_dir_all(home.join("dev")).unwrap();
        std::fs::create_dir_all(home.join("Projects")).unwrap();
        // Codex keeps its managed worktrees in `$CODEX_HOME/worktrees`.
        std::fs::create_dir_all(home.join(".codex/worktrees")).unwrap();
        std::fs::write(home.join("Code"), "not a folder").unwrap();
        symlink(home.join("dev"), home.join("Repos")).unwrap();
        symlink(home.join("missing"), home.join("GitHub")).unwrap();
        // A folder linked into another root is already scanned through it.
        std::fs::create_dir_all(home.join("dev/inner")).unwrap();
        symlink(home.join("dev/inner"), home.join("Development")).unwrap();
        // One unreadable default folder must not fail every project command.
        let unreadable = home.join("Workspace");
        std::fs::create_dir_all(&unreadable).unwrap();
        std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o000)).unwrap();
        // A link to the home folder would make the whole home a default root,
        // and would swallow every narrower folder beside it.
        symlink(&home, home.join("www")).unwrap();

        let resolved = resolve_roots(&[], &[], &home);
        std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let resolved = resolved.unwrap();

        assert_eq!(resolved.origin, RootsOrigin::Default);
        assert_eq!(
            resolved.roots,
            vec![
                home.join("dev"),
                home.join("Projects"),
                home.join(".codex/worktrees")
            ],
            "PV roots/default-home-link: a default folder widened the scan"
        );
        assert_eq!(resolved.warnings.len(), 3, "{:?}", resolved.warnings);
        assert!(resolved.warnings[0].contains("GitHub"));
        assert!(resolved.warnings[1].contains("Workspace"));
        assert!(
            resolved.warnings[2].contains("www") && resolved.warnings[2].contains("home folder"),
            "{:?}",
            resolved.warnings
        );

        let empty = temp("default-roots-empty").canonicalize().unwrap();
        let resolved = resolve_roots(&[], &[], &empty).unwrap();
        assert!(resolved.roots.is_empty());
        assert!(resolved.warnings.is_empty());
        crate::ops::remove_test_path(home);
        crate::ops::remove_test_path(empty);
    }

    /// Every folder at or above the home folder is protected, not only the
    /// home folder: removing `/Users` would remove the home folder with it.
    #[test]
    fn folders_above_the_home_folder_are_protected() {
        let home = Path::new("/Users/example");
        for path in ["/", "/Users", "/users", "/Users/example", "/Users/Example"] {
            assert!(
                is_protected(Path::new(path), home),
                "PV protect/home-ancestors: {path}"
            );
        }
        for path in ["/Users/other", "/Users/example/dev", "/Users/examples"] {
            assert!(!is_protected(Path::new(path), home), "{path}");
        }
    }

    /// `explain` names the rule: each built-in reason is given exactly when
    /// `is_protected` refuses, and a configured entry loaded as a
    /// literal/resolved pair is named by its literal spelling even when only
    /// the resolved spelling matched.
    #[test]
    fn protection_names_the_rule_that_refuses() {
        let home = Path::new("/Users/example");
        let reasons = [
            ("/Users", "the home folder and every folder above it"),
            ("/Users/example/.Trash", "the Trash folder itself"),
            ("/System/Library", "/System is a protected system folder"),
            ("/Users/example/.ssh/id", "~/.ssh is protected"),
            ("/Users/example/Library/Keychains", "~/Library is protected"),
        ];
        for (path, reason) in reasons {
            let path = Path::new(path);
            assert!(
                is_protected(path, home)
                    && protection_reason(path, home).is_some_and(|given| given.starts_with(reason)),
                "{}: {:?}",
                path.display(),
                protection_reason(path, home)
            );
        }
        for path in ["/Users/example/dev", "/Users/example/Library/Caches/pip"] {
            let path = Path::new(path);
            assert!(!is_protected(path, home) && protection_reason(path, home).is_none());
        }

        let protect = [
            PathBuf::from(CONFIG_PROTECT_SNAPSHOT_MARKER),
            PathBuf::from("/Users/example/keep"),
            PathBuf::from("/Volumes/Data/keep"),
            PathBuf::from("/Users/example/also"),
            PathBuf::from("/Users/example/also"),
        ];
        assert_eq!(
            config_protect_entry(Path::new("/Volumes/Data/keep/file"), &protect),
            Some(Path::new("/Users/example/keep"))
        );
        assert_eq!(
            config_protect_entry(Path::new("/Users/example"), &protect),
            Some(Path::new("/Users/example/keep")),
            "an ancestor of an entry is refused with it"
        );
        assert_eq!(
            config_protect_entry(Path::new("/Users/example/also/x"), &protect),
            Some(Path::new("/Users/example/also"))
        );
        assert_eq!(
            config_protect_entry(Path::new("/Users/example/dev"), &protect),
            None
        );
    }

    /// A scan root inside a protected system folder is named in a warning:
    /// nothing below it can be offered, and saying so beats an empty preview.
    #[test]
    fn a_root_inside_a_protected_system_folder_is_named() {
        // The checkout's `target`, not the temporary folder, which resolves
        // inside the protected `/private/var`.
        let home = std::env::current_dir().unwrap().join("target");
        let inside = resolve_roots(&["/Volumes".to_owned()], &[], &home).unwrap();
        assert!(
            inside
                .warnings
                .iter()
                .any(|warning| warning.contains("/Volumes")),
            "{:?}",
            inside.warnings
        );
        // The checkout's `src`: neither protected nor holding the home folder.
        let source = std::env::current_dir().unwrap().join("src");
        let outside = resolve_roots(&[source.display().to_string()], &[], &home).unwrap();
        assert!(outside.warnings.is_empty(), "{:?}", outside.warnings);
    }

    #[test]
    fn explicit_roots_replace_the_defaults() {
        // Under `target`: the temporary folder resolves inside the protected
        // `/private/var`, which adds a warning for every root.
        let fixture = crate::ops::TestFixture::new("devtrim-explicit-roots");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        std::fs::create_dir_all(home.join("dev")).unwrap();
        std::fs::create_dir_all(home.join("Projects")).unwrap();

        let flagged = resolve_roots(&["~/Projects".into()], &["~/dev".into()], &home).unwrap();
        assert_eq!(flagged.origin, RootsOrigin::Flag);
        assert_eq!(flagged.roots, vec![home.join("Projects")]);

        let configured = resolve_roots(&[], &["~/dev".into(), "~/missing".into()], &home).unwrap();
        assert_eq!(configured.origin, RootsOrigin::Config);
        assert_eq!(
            configured.roots,
            vec![home.join("dev"), home.join("missing")]
        );
        assert_eq!(configured.warnings.len(), 1);
        assert!(configured.warnings[0].contains("missing"));
    }

    /// Lowering the project window must never shorten how long irreplaceable
    /// files are kept: unset retention follows the project window only upward.
    #[test]
    fn retention_defaults_to_at_least_thirty_days() {
        assert_eq!(activity_windows(None, None), (30, 30));
        assert_eq!(activity_windows(Some(3), None), (3, 30));
        assert_eq!(activity_windows(Some(60), None), (60, 60));
        assert_eq!(activity_windows(Some(3), Some(7)), (3, 7));
        assert_eq!(activity_windows(Some(0), Some(0)), (1, 1));
    }

    /// A folder can hold the home folder under a spelling that shares no text
    /// prefix with it: `/var` and `/private/var` here, the data-volume firmlink
    /// `/System/Volumes/Data/Users/<name>` on a real Mac. Only the volume's
    /// identity can tell, so the textual check alone must not decide.
    #[test]
    fn the_home_folder_is_recognized_under_any_spelling() {
        let base = temp("home-alias");
        let real = base.join("real");
        let home = real.join("home");
        std::fs::create_dir_all(home.join("dev")).unwrap();
        std::fs::create_dir_all(real.join("elsewhere")).unwrap();
        let alias = base.join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        assert!(
            !home.starts_with(&alias),
            "the fixture needs two spellings: {} and {}",
            home.display(),
            alias.display()
        );

        assert!(
            holds_home(&alias, &home),
            "PV roots/default-home-identity: a respelled ancestor of home was not recognized"
        );
        assert!(holds_home(&alias.join("home"), &home));
        assert!(!holds_home(&alias.join("elsewhere"), &home));
        assert!(!holds_home(&alias.join("home/dev"), &home));
        crate::ops::remove_test_path(base);
    }

    #[test]
    fn deletion_validation_refuses_git_repository_and_worktree_roots() {
        let fixture = crate::ops::TestFixture::new("devtrim-git-roots");
        let home = fixture.path().to_path_buf();
        let repository = home.join("dev/repository");
        let worktree = home.join("dev/worktree");
        std::fs::create_dir_all(repository.join(".git")).unwrap();
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(
            worktree.join(".git"),
            "gitdir: ../repository/.git/worktrees/test\n",
        )
        .unwrap();
        let home = home.canonicalize().unwrap();

        for target in [home.join("dev/repository"), home.join("dev/worktree")] {
            let error = validate_path_for_deletion(&target, &home, &[]).unwrap_err();
            assert!(error.to_string().contains("Git repository/worktree root"));
            assert!(target.exists());
        }
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn deletion_validation_refuses_git_metadata_case_variants() {
        let fixture = crate::ops::TestFixture::new("devtrim-git-case");
        let home = fixture.path().to_path_buf();
        let repository = home.join("dev/repository");
        let metadata_target = home.join("dev/repository/.GIT/objects/target");
        let normal_target = home.join("dev/repository/git/objects/target");
        std::fs::create_dir_all(&metadata_target).unwrap();
        std::fs::create_dir_all(&normal_target).unwrap();
        let home = home.canonicalize().unwrap();

        for variant in [".GIT", ".Git", ".gIt"] {
            let target = home
                .join("dev/repository")
                .join(variant)
                .join("objects/target");
            let error = validate_path_for_deletion(&target, &home, &[]).unwrap_err();
            assert!(error.to_string().contains("inside Git metadata"));
        }
        assert!(validate_path_for_deletion(&normal_target, &home, &[]).is_ok());
        let repository_error = validate_path_for_deletion(&repository, &home, &[]).unwrap_err();
        assert!(
            repository_error
                .to_string()
                .contains("Git repository/worktree root")
        );
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn deletion_validation_fails_closed_when_protect_alias_drifts() {
        let fixture = crate::ops::TestFixture::new("devtrim-protect-drift");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("dev/protected-original")).unwrap();
        std::fs::create_dir_all(home.join("dev/protected-replacement")).unwrap();
        std::fs::create_dir_all(home.join("dev/deletable")).unwrap();
        symlink(home.join("dev/protected-original"), home.join("keep")).unwrap();
        let home = home.canonicalize().unwrap();
        let (protect, warnings) = configured_protect(vec!["~/keep".into()], &home).unwrap();
        assert!(warnings.is_empty());

        std::fs::remove_file(home.join("keep")).unwrap();
        symlink(home.join("dev/protected-replacement"), home.join("keep")).unwrap();
        let retargeted =
            validate_path_for_deletion(&home.join("dev/deletable"), &home, &protect).unwrap_err();
        assert!(
            retargeted
                .to_string()
                .contains("protect symlink alias changed")
        );

        std::fs::remove_file(home.join("keep")).unwrap();
        symlink(home.join("dev/missing"), home.join("keep")).unwrap();
        let broken =
            validate_path_for_deletion(&home.join("dev/deletable"), &home, &protect).unwrap_err();
        assert!(
            broken
                .to_string()
                .contains("cannot re-resolve protect symlink alias")
        );

        let (unresolved_protect, warnings) =
            configured_protect(vec!["~/future-keep".into()], &home).unwrap();
        assert_eq!(warnings.len(), 1);
        symlink(
            home.join("dev/protected-replacement"),
            home.join("future-keep"),
        )
        .unwrap();
        let appeared_alias =
            validate_path_for_deletion(&home.join("dev/deletable"), &home, &unresolved_protect)
                .unwrap_err();
        assert!(
            appeared_alias
                .to_string()
                .contains("protect symlink alias changed")
        );
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn configured_protect_refuses_ancestors_and_matches_symlinked_entries() {
        let fixture = crate::ops::TestFixture::new("devtrim-protect-intersect");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("dev/repo/target/important")).unwrap();
        std::fs::create_dir_all(home.join("dev/repo/other")).unwrap();
        let home = home.canonicalize().unwrap();
        let (protect, _) =
            configured_protect(vec!["~/dev/repo/target/important".into()], &home).unwrap();

        // Deleting an ancestor would delete the protected descendant with it.
        assert!(is_config_protected(&home.join("dev/repo/target"), &protect));
        assert!(
            validate_path_for_deletion(&home.join("dev/repo/target"), &home, &protect).is_err()
        );
        assert!(validate_path_for_deletion(&home.join("dev/repo"), &home, &protect).is_err());
        assert!(!is_config_protected(&home.join("dev/repo/other"), &protect));

        // A symlinked entry must protect the canonical location scanners report.
        std::fs::create_dir_all(home.join("dev/project/node_modules")).unwrap();
        symlink(home.join("dev/project"), home.join("keep")).unwrap();
        let (linked, warnings) = configured_protect(vec!["~/keep".into()], &home).unwrap();
        assert!(warnings.is_empty());
        assert!(is_config_protected(
            &home.join("dev/project/node_modules"),
            &linked
        ));
        assert!(
            validate_path_for_deletion(&home.join("dev/project/node_modules"), &home, &linked)
                .is_err()
        );
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn configured_protect_matches_across_unicode_normalization_forms() {
        // NFC in the config, NFD on disk (the common macOS mismatch) and the
        // reverse must both protect; raw byte comparison protects neither.
        let nfc = "caf\u{e9}";
        let nfd = "cafe\u{301}";
        assert!(protect_component_matches(
            std::ffi::OsStr::new(nfd),
            std::ffi::OsStr::new(nfc)
        ));
        assert!(protect_component_matches(
            std::ffi::OsStr::new(nfc),
            std::ffi::OsStr::new(nfd)
        ));
        // Full Unicode and APFS case folding must match across NFC and NFD so
        // `CafÉ`, `CafE\u{301}`, `ſ`, `K`, and `Straße` never bypass protect.
        assert!(protect_component_matches(
            std::ffi::OsStr::new("CAFe\u{301}"),
            std::ffi::OsStr::new(nfc)
        ));
        assert!(
            protect_component_matches(std::ffi::OsStr::new("Caf\u{c9}"), std::ffi::OsStr::new(nfc)),
            "PV protect/unicode-casefold: accented uppercase NFC failed to match lowercase NFC"
        );
        assert!(
            protect_component_matches(
                std::ffi::OsStr::new("CafE\u{301}"),
                std::ffi::OsStr::new(nfc)
            ),
            "PV protect/unicode-casefold: accented uppercase NFD failed to match lowercase NFC"
        );
        assert!(
            protect_component_matches(
                std::ffi::OsStr::new("\u{017f}rc"),
                std::ffi::OsStr::new("src")
            ),
            "PV protect/unicode-casefold: APFS long-s failed to match ASCII s"
        );
        assert!(
            protect_component_matches(
                std::ffi::OsStr::new("\u{212a}ey"),
                std::ffi::OsStr::new("key")
            ),
            "PV protect/unicode-casefold: Kelvin sign failed to match ASCII k"
        );
        assert!(
            protect_component_matches(
                std::ffi::OsStr::new("Stra\u{00df}e"),
                std::ffi::OsStr::new("STRASSE")
            ),
            "PV protect/unicode-casefold: eszett failed to match SS"
        );
        assert!(
            protect_component_matches(
                std::ffi::OsStr::new("\u{00b5}s"),
                std::ffi::OsStr::new("\u{03bc}s")
            ),
            "PV protect/unicode-casefold: micro sign failed to match Greek mu"
        );
        assert!(
            protect_component_matches(
                std::ffi::OsStr::new("a\u{0345}"),
                std::ffi::OsStr::new("a\u{03b9}")
            ),
            "PV protect/unicode-casefold: ypogegrammeni failed to match Greek iota"
        );
        assert!(!protect_component_matches(
            std::ffi::OsStr::new("cafes"),
            std::ffi::OsStr::new(nfc)
        ));

        let fixture = crate::ops::TestFixture::new("devtrim-protect-nfc");
        let home = fixture.path().to_path_buf();
        let on_disk = home.join("dev").join(nfd).join("node_modules");
        std::fs::create_dir_all(&on_disk).unwrap();
        let home = home.canonicalize().unwrap();
        let on_disk = home.join("dev").join(nfd).join("node_modules");
        let (protect, _) = configured_protect(vec![format!("~/dev/{nfc}")], &home).unwrap();

        assert!(is_config_protected(&on_disk, &protect));
        let error = validate_path_for_deletion(&on_disk, &home, &protect).unwrap_err();
        assert!(error.to_string().contains("protected"));

        // An unresolved descendant under an existing symlinked parent must
        // resolve its existing prefix so the real parent stays protected, while
        // unrelated apply targets still validate as long as the symlink prefix
        // has not drifted, and fail closed if the symlink retargets.
        let real_parent = home.join("real-workspace");
        let other_parent = home.join("other-workspace");
        let unrelated = home.join("unrelated/node_modules");
        std::fs::create_dir_all(&real_parent).unwrap();
        std::fs::create_dir_all(&other_parent).unwrap();
        std::fs::create_dir_all(&unrelated).unwrap();
        let alias_parent = home.join("alias-workspace");
        symlink(&real_parent, &alias_parent).unwrap();
        let (unresolved_protect, warnings) =
            configured_protect(vec!["~/alias-workspace/future/leaf".into()], &home).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(is_config_protected(&real_parent, &unresolved_protect));
        assert!(validate_path_for_deletion(&real_parent, &home, &unresolved_protect).is_err());
        assert!(
            validate_path_for_deletion(&unrelated, &home, &unresolved_protect).is_ok(),
            "unrelated target must still validate while missing protect suffix stays absent"
        );
        std::fs::remove_file(&alias_parent).unwrap();
        symlink(&other_parent, &alias_parent).unwrap();
        assert!(
            validate_path_for_deletion(&unrelated, &home, &unresolved_protect).is_err(),
            "retargeting the existing prefix of a missing protect path must fail closed"
        );
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn configured_protect_refuses_literal_case_variant_and_children() {
        let fixture = crate::ops::TestFixture::new("devtrim-configured-protect");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let target = home.join("dev/Protected");
        std::fs::create_dir_all(target.join("child")).unwrap();
        let (protect, _) = configured_protect(vec!["~/DEV/protected".into()], &home).unwrap();

        assert!(validate_path_for_deletion(&target, &home, &protect).is_err());
        assert!(validate_path_for_deletion(&target.join("child"), &home, &protect).is_err());
        assert!(is_config_protected(&target, &protect));
        assert!(is_config_protected(&target.join("child"), &protect));

        let resolved = home.join("resolved-protected");
        std::fs::create_dir_all(resolved.join("child")).unwrap();
        symlink(&resolved, home.join("alias")).unwrap();
        let error = validate_path_for_deletion(
            &home.join("alias/child"),
            &home,
            std::slice::from_ref(&resolved),
        )
        .unwrap_err();
        assert!(error.to_string().contains("protected resolved path"));
        crate::ops::remove_test_path(home);
    }

    /// The const assertion above rejects empty and ASCII-whitespace evidence
    /// while compiling, so those cases never reach a test — the crate does not
    /// build at all. What is left is the gap that assertion cannot see:
    /// `is_ascii_whitespace` accepts non-ASCII blanks such as U+00A0, which
    /// `str::trim` strips. That is the only case this loop can catch, and
    /// `scripts/tests/planted-violations.py` (`evidence/library-caches`) plants
    /// exactly it. Asserting facts about the helper here instead would prove
    /// nothing about this loop.
    #[test]
    fn every_managed_library_cache_carries_evidence() {
        for entry in MANAGED_LIBRARY_CACHES {
            assert!(
                !entry.evidence.trim().is_empty(),
                "PV evidence/library-caches: missing deletion evidence: Library/Caches/{}",
                entry.relative
            );
        }
    }

    #[test]
    fn managed_library_caches_are_exact_exceptions() {
        let home = Path::new("/Users/example");
        assert!(!MANAGED_LIBRARY_CACHES.is_empty());
        // Each entry must be exactly one normal component. The list is read by
        // two places that treat it differently: `caches::library_caches` joins
        // it raw, while this boundary only ever sees cleaned paths. An entry
        // containing `..` would therefore be previewed under one spelling and
        // matched under another, letting a target outside the carve-out reach
        // the deletion sink. Nothing but this assertion prevents that.
        for entry in MANAGED_LIBRARY_CACHES {
            let name = entry.relative;
            let mut components = Path::new(name).components();
            assert!(
                matches!(components.next(), Some(std::path::Component::Normal(_))),
                "{name} must be one normal path component"
            );
            assert!(components.next().is_none(), "{name} must be a single name");
        }
        for entry in MANAGED_LIBRARY_CACHES {
            let name = entry.relative;
            let root = home.join("Library/Caches").join(name);
            assert!(!is_protected(&root, home), "{name}");
            assert!(!is_protected(&root.join("nested/file"), home), "{name}");
        }
        for still_protected in [
            "Library",
            "Library/Caches",
            "Library/Caches/com.apple.Safari",
            "Library/Caches/CloudKit",
            "Library/Application Support",
            "Library/Mail",
            // The JetBrains system directory holds non-regenerable Local History.
            "Library/Caches/JetBrains",
            "Library/Caches/JetBrains/IntelliJIdea2026.2/LocalHistory",
            // DENO_DIR holds default-path Deno KV databases and localStorage.
            "Library/Caches/deno",
            "Library/Caches/deno/location_data",
            // Poetry virtualenvs hold project environments; only `cache` and `artifacts` are carved out.
            "Library/Caches/pypoetry",
            "Library/Caches/pypoetry/virtualenvs",
            // A listed name is not a prefix licence for its neighbours.
            "Library/Caches/ms-playwright-extra",
            "Library/Caches/pip-secrets",
        ] {
            assert!(
                is_protected(&home.join(still_protected), home),
                "{still_protected}"
            );
        }
    }

    #[test]
    fn rejects_symlinked_ancestor() {
        let fixture = crate::ops::TestFixture::new("devtrim-ancestor");
        let home = fixture.path().to_path_buf();
        let safe = home.join("dev");
        let protected = home.join("Library");
        std::fs::create_dir_all(protected.join("node_modules")).unwrap();
        std::fs::create_dir_all(&safe).unwrap();
        symlink(&protected, safe.join("linked")).unwrap();
        let target = safe.join("linked/node_modules");
        let error = validate_path_for_deletion(&target, &home, &[]).unwrap_err();
        assert!(error.to_string().contains("symlinked ancestor"));
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn trash_acknowledgment_measures_the_plan_not_the_whole_trash() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let small = Finding::new(
            "Trash item: small",
            Some(PathBuf::from("/Users/example/.Trash/small")),
            1024,
            "permanent purge",
            9,
            crate::ops::Action::Shred,
        );
        let large = Finding::new(
            "Trash item: large",
            Some(PathBuf::from("/Users/example/.Trash/large")),
            10 * GIB,
            "permanent purge",
            9,
            crate::ops::Action::Shred,
        );
        // A 10 GiB item excluded from the plan must not demand `--confirm=10`
        // for the 1 KiB that will actually be purged…
        assert!(trash_gate(std::slice::from_ref(&small), Some(0)).is_ok());
        assert!(trash_gate(std::slice::from_ref(&small), Some(10)).is_err());
        // …and a plan that does include it still requires acknowledging it.
        let both = [small, large];
        assert!(trash_gate(&both, Some(0)).is_err());
        assert!(trash_gate(&both, Some(10)).is_ok());
        assert!(trash_gate(&both, None).is_err());
        // The refusals name what is measured: with `--only-devtrim` the Trash
        // holds more than the plan, so "the Trash holds" would misstate it.
        for refusal in [
            trash_gate(&both, Some(0)).unwrap_err(),
            trash_gate(&both, None).unwrap_err(),
        ] {
            let message = refusal.to_string();
            assert!(message.contains("previewed items"), "{message}");
            assert!(!message.contains("Trash holds"), "{message}");
        }
    }

    #[test]
    fn aggregate_size_escalates() {
        assert_eq!(escalate(3, 11 * 1024 * 1024 * 1024), 7);
        assert_eq!(escalate(3, 51 * 1024 * 1024 * 1024), 8);
    }

    #[test]
    fn yes_does_not_bypass_critical_typed_confirmation() {
        let ctx = Ctx {
            journal_path: PathBuf::from("/tmp/devtrim-test-journal.jsonl"),
            json: true,
            diagnostic_output: DiagnosticOutput::Stderr,
            ..Ctx::for_test(PathBuf::from("/Users/example"))
        };

        let error = gate(9, &ctx, &[]).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("requires interactive typed confirmation")
        );
    }

    fn cwds_complete_was(output: &[u8], exit: i32) -> bool {
        parse_lsof_cwds(output, Some(exit)).unwrap().complete
    }

    #[test]
    fn parses_build_process_probe_outputs() {
        assert!(
            BUILD_PROCESS_PATTERN
                .split('|')
                .any(|name| name == "Python")
        );
        assert_eq!(
            parse_pgrep_pids(b"12\n34\n12\n", Some(0)).unwrap(),
            vec![12, 34]
        );
        assert!(parse_pgrep_pids(b"", Some(1)).unwrap().is_empty());
        assert!(parse_pgrep_pids(b"not-a-pid\n", Some(0)).is_err());
        assert!(parse_pgrep_pids(b"", Some(2)).is_err());

        let cwds = parse_lsof_cwds(
            b"p12\nfcwd\nD0x1000004\nn/tmp/a\np34\nfcwd\nD0x1000005\nn/tmp/b\n",
            Some(0),
        )
        .unwrap();
        assert_eq!(
            cwds.paths,
            vec![
                ProcessCwd {
                    dev: Some(0x1000004),
                    path: PathBuf::from("/tmp/a"),
                },
                ProcessCwd {
                    dev: Some(0x1000005),
                    path: PathBuf::from("/tmp/b"),
                },
            ]
        );
        assert_eq!(cwds.reported.into_iter().collect::<Vec<_>>(), vec![12, 34]);
        assert!(cwds_complete_was(b"p12\nfcwd\nD0x1\nn/tmp/a\n", 0));
        let gone = parse_lsof_cwds(b"", Some(1)).unwrap();
        assert!(gone.paths.is_empty() && gone.reported.is_empty() && !gone.complete);
        assert!(parse_lsof_cwds(b"", Some(0)).is_err());
        assert!(parse_lsof_cwds(b"p1\nn/tmp\n", Some(3)).is_err());
        assert!(parse_lsof_cwds(b"p1\nn/tmp\n", None).is_err());
        for malformed in [
            &b"n/tmp/orphan\n"[..],
            b"p12\nfcwd\n",
            b"p12\np34\nn/tmp/b\n",
            b"p12\nn/tmp/a\np12\nn/tmp/b\n",
            b"px\nn/tmp/a\n",
            b"p\nn/tmp/a\n",
            b"p12\nfcwd\nDnothex\nn/tmp/a\n",
            b"p12\nfcwd\nD0x1\nD0x2\nn/tmp/a\n",
            b"D0x1\np12\nn/tmp/a\n",
            b"p12\nfcwd\nfcwd\nn/tmp/a\n",
            b"p12\nfcwd\nn/tmp/a\nfcwd\n",
        ] {
            assert!(
                parse_lsof_cwds(malformed, Some(0)).is_err(),
                "accepted {}",
                String::from_utf8_lossy(malformed)
            );
        }
    }

    fn pid_set(pids: &[u32]) -> BTreeSet<u32> {
        pids.iter().copied().collect()
    }

    #[test]
    fn lsof_exit_one_passes_only_when_every_unreported_process_is_gone() {
        let lsof = || parse_lsof_cwds(b"p12\nfcwd\nn/work/live\n", Some(1)).unwrap();
        let unused =
            |_: &BTreeSet<u32>| -> Result<LsofCwds> { bail!("no successor lookup expected") };

        // PID 34 exited between pgrep and lsof, and a fresh pgrep agrees.
        let cwds =
            resolve_build_process_cwds(&pid_set(&[12, 34]), lsof(), || Ok(pid_set(&[12])), unused)
                .unwrap();
        assert_eq!(
            cwds,
            vec![ProcessCwd::from_path(PathBuf::from("/work/live"))]
        );

        // An exit 0 that leaves a running PID out proves nothing about it.
        let silent = || parse_lsof_cwds(b"p12\nfcwd\nn/work/live\n", Some(0)).unwrap();
        assert!(
            resolve_build_process_cwds(
                &pid_set(&[12, 34]),
                silent(),
                || Ok(pid_set(&[12, 34])),
                unused
            )
            .is_err(),
            "PV liveness/lsof-silent-omission: an exit 0 without PID 34 was accepted while it runs"
        );

        // PID 34 is still running and lsof could not read it.
        match resolve_build_process_cwds(
            &pid_set(&[12, 34]),
            lsof(),
            || Ok(pid_set(&[12, 34])),
            unused,
        ) {
            Ok(cwds) => panic!(
                "PV liveness/lsof-unreported-running: accepted {cwds:?} with process 34 unread"
            ),
            Err(error) => assert!(
                error.to_string().contains("running build process 34"),
                "PV liveness/lsof-unreported-running: {error:#}"
            ),
        }

        let error = resolve_build_process_cwds(
            &pid_set(&[12, 34]),
            lsof(),
            || Err(anyhow::anyhow!("pgrep failed")),
            unused,
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("pgrep failed"), "{error:#}");

        let error =
            resolve_build_process_cwds(&pid_set(&[12]), lsof(), || Ok(pid_set(&[12])), unused)
                .unwrap_err();
        assert!(error.to_string().contains("after reporting every process"));

        let complete = parse_lsof_cwds(b"p12\nfcwd\nn/work/live\n", Some(0)).unwrap();
        let error =
            resolve_build_process_cwds(&pid_set(&[34]), complete, || Ok(BTreeSet::new()), unused)
                .unwrap_err();
        assert!(error.to_string().contains("was not probed"));

        let complete = parse_lsof_cwds(b"p12\nfcwd\nn/work/live\n", Some(0)).unwrap();
        let cwds =
            resolve_build_process_cwds(&pid_set(&[12]), complete, || Ok(BTreeSet::new()), unused)
                .unwrap();
        assert_eq!(
            cwds,
            vec![ProcessCwd::from_path(PathBuf::from("/work/live"))]
        );
    }

    #[test]
    fn build_processes_started_during_the_probe_are_judged_until_the_list_settles() {
        let lsof = || parse_lsof_cwds(b"p12\nfcwd\nn/work/live\n", Some(1)).unwrap();

        // PID 34 exited; PID 56 (the build's next step) appeared in the recheck.
        let looked_up = std::cell::RefCell::new(BTreeSet::new());
        let cwds = resolve_build_process_cwds(
            &pid_set(&[12, 34]),
            lsof(),
            || Ok(pid_set(&[12, 56])),
            |pids| {
                looked_up.replace(pids.clone());
                Ok(parse_lsof_cwds(b"p56\nfcwd\nn/work/next-step\n", Some(0)).unwrap())
            },
        )
        .unwrap();
        assert_eq!(*looked_up.borrow(), pid_set(&[56]));
        assert_eq!(
            cwds,
            vec![
                ProcessCwd::from_path(PathBuf::from("/work/live")),
                ProcessCwd::from_path(PathBuf::from("/work/next-step")),
            ]
        );

        // The successor exited before its own lookup, and the next recheck
        // agrees: on a busy machine this is routine, and it runs no build.
        let rechecks = std::cell::Cell::new(0);
        let cwds = resolve_build_process_cwds(
            &pid_set(&[12, 34]),
            lsof(),
            || {
                rechecks.set(rechecks.get() + 1);
                Ok(if rechecks.get() == 1 {
                    pid_set(&[12, 56])
                } else {
                    pid_set(&[12])
                })
            },
            |_| parse_lsof_cwds(b"", Some(1)),
        )
        .unwrap();
        assert_eq!(
            cwds,
            vec![ProcessCwd::from_path(PathBuf::from("/work/live"))]
        );

        // The successor is still running but its directory could not be read.
        let error = resolve_build_process_cwds(
            &pid_set(&[12, 34]),
            lsof(),
            || Ok(pid_set(&[12, 56])),
            |_| parse_lsof_cwds(b"", Some(1)),
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("running build process 56"),
            "{error:#}"
        );

        // Every recheck shows a new process that is gone before it is read: the
        // list never settles, so some directory stays unknown.
        let next_pid = std::cell::Cell::new(100);
        match resolve_build_process_cwds(
            &pid_set(&[12, 34]),
            lsof(),
            || {
                next_pid.set(next_pid.get() + 1);
                Ok(pid_set(&[12, next_pid.get()]))
            },
            |_| parse_lsof_cwds(b"", Some(1)),
        ) {
            Ok(cwds) => panic!(
                "PV liveness/lsof-successor: accepted {cwds:?} from a list that never settled"
            ),
            Err(error) => assert!(
                error.to_string().contains("kept changing"),
                "PV liveness/lsof-successor: {error:#}"
            ),
        }

        let error = resolve_build_process_cwds(
            &pid_set(&[12, 34]),
            lsof(),
            || Ok(pid_set(&[12, 56])),
            |_| Err(anyhow::anyhow!("lsof failed")),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("lsof failed"), "{error:#}");
    }

    #[test]
    fn real_lsof_race_with_an_exited_process_is_resolved_not_refused() {
        // Reproduce the race deterministically: probe this test process together
        // with one that has already exited, exactly as `lsof -p` sees it when a
        // build tool exits between `pgrep` and `lsof`.
        let mut child = Command::new("/usr/bin/true").spawn().unwrap();
        let exited = child.id();
        child.wait().unwrap();
        let this = std::process::id();
        let requested = pid_set(&[this, exited]);
        // The production probe itself, so its flags cannot drift from this test.
        let parsed = lsof_cwds_of(&requested).unwrap();
        assert!(!parsed.complete, "control: lsof must exit 1 here");
        let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
        let cwd_dev = std::os::unix::fs::MetadataExt::dev(&std::fs::metadata(&cwd).unwrap());
        let no_successor = |_: &BTreeSet<u32>| -> Result<LsofCwds> { bail!("unexpected lookup") };

        let cwds =
            resolve_build_process_cwds(&requested, parsed, || Ok(pid_set(&[this])), no_successor)
                .unwrap();
        assert!(
            cwds.contains(&ProcessCwd {
                dev: Some(cwd_dev),
                path: cwd.clone(),
            }),
            "{cwds:?} lacks {} on dev 0x{cwd_dev:x}",
            cwd.display()
        );

        // Control: had the exited PID still been running, the same output refuses.
        let parsed = lsof_cwds_of(&requested).unwrap();
        let error =
            resolve_build_process_cwds(&requested, parsed, || Ok(requested.clone()), no_successor)
                .unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("running build process {exited}")),
            "{error:#}"
        );
    }

    #[test]
    fn liveness_pgrep_matches_devtrims_own_ancestors() {
        // `/usr/bin/time` under a unique name runs pgrep as its child, waits,
        // and exits with pgrep's status, so it is an ancestor of the probe — the
        // position of a `make` that runs devtrim — with no shell involved.
        let directory = temp("pgrep-ancestor");
        std::fs::create_dir_all(&directory).unwrap();
        let name = format!("devtrimanc{}", std::process::id());
        let ancestor = directory.join(&name);
        symlink("/usr/bin/time", &ancestor).unwrap();
        let pgrep_status = |match_args: &[&str]| {
            Command::new(&ancestor)
                .arg("pgrep")
                .args(match_args)
                .arg(&name)
                .output()
                .unwrap()
                .status
                .code()
        };
        let with = pgrep_status(&PGREP_MATCH_ARGS);
        let without = pgrep_status(&["-x"]);
        crate::ops::remove_test_path(&directory);

        assert_eq!(with, Some(0), "ancestor not matched");
        // Control: pgrep's default excludes the same ancestor.
        assert_eq!(without, Some(1), "control failed");
    }

    /// Kills and reaps a long-lived fixture process when the test ends or fails.
    struct Reaped(std::process::Child);

    impl Drop for Reaped {
        fn drop(&mut self) {
            self.0.kill().ok();
            self.0.wait().ok();
        }
    }

    /// Codex runs as `codex`; Claude Code's process name is its version number,
    /// and a launcher may call itself `claude`. Each protects the repository it
    /// works in. The invoked name becomes the process name (as in the ancestor
    /// test above), so a symlink to `sleep` stands in for each agent, and the
    /// production probe must report exactly the ones that qualify.
    #[test]
    fn coding_agents_protect_the_repository_holding_their_working_directory() {
        let directory = temp("agent-names");
        let names = [
            ("2.1.999", true),
            ("codex", true),
            ("claude", true),
            ("rust-analyzer", true),
            // A pre-release build of Claude Code is named with its suffix.
            ("2.2.0-beta.1", true),
            ("2.1.0-rc1", true),
            // Near misses: the version pattern is a whole dotted triple with
            // at most a well-formed pre-release suffix, and an agent's helper
            // or a lookalike name is not an agent.
            ("2.1", false),
            ("1.2.3.4", false),
            ("2.2.0-", false),
            ("2.2.0-beta..1", false),
            ("codex-code-mode", false),
            ("claudette", false),
        ];
        let mut spawned = Vec::new();
        for (name, expected) in names {
            let link = directory.join(name);
            symlink("/bin/sleep", &link).unwrap();
            let child = Command::new(&link).arg("60").spawn().unwrap();
            spawned.push((name, expected, Reaped(child)));
        }

        let running = build_process_pids().unwrap();
        for (name, expected, child) in &spawned {
            let tag = if name.contains("-beta") || name.contains("-rc") || name.ends_with('-') {
                "PV liveness/agent-prerelease"
            } else {
                "PV liveness/agent-processes"
            };
            assert_eq!(
                running.contains(&child.0.id()),
                *expected,
                "{tag}: process named {name}"
            );
        }
        drop(spawned);
        crate::ops::remove_test_path(&directory);
    }

    /// `swift build` runs for its whole length as `swift-package` (observed
    /// with Swift 6.4.2: `swift-build`, `swift-run` and `swift-test` are links
    /// to it, and the process holding the package as its working directory
    /// was named `swift-package`), compiling through `swift-frontend`, which
    /// `swift` itself links to. A lookalike is still not a build.
    #[test]
    fn swift_package_builds_protect_the_repository_they_build() {
        let directory = temp("swift-names");
        let names = [
            ("swift-package", true),
            ("swift-build", true),
            ("swift-frontend", true),
            ("swift", true),
            ("swift-format", false),
        ];
        let mut spawned = Vec::new();
        for (name, expected) in names {
            let link = directory.join(name);
            symlink("/bin/sleep", &link).unwrap();
            let child = Command::new(&link).arg("60").spawn().unwrap();
            spawned.push((name, expected, Reaped(child)));
        }

        let running = build_process_pids().unwrap();
        for (name, expected, child) in &spawned {
            assert_eq!(
                running.contains(&child.0.id()),
                *expected,
                "PV liveness/swift-package: process named {name}"
            );
        }
        drop(spawned);
        crate::ops::remove_test_path(&directory);
    }

    /// A probe that cannot finish is not "no process runs". `pgrep` exiting 1
    /// is the only empty answer, and a hung one must refuse instead.
    #[test]
    fn a_probe_that_cannot_finish_refuses_instead_of_reporting_nothing_running() {
        let hung = || {
            let mut command = Command::new("/bin/sleep");
            command.arg("30");
            command
        };
        let limit = Duration::from_millis(400);

        let none = pgrep_pids(
            &mut Command::new("/usr/bin/false"),
            Duration::from_secs(60),
            "probe",
        );
        assert_eq!(none.unwrap(), Vec::<u32>::new(), "control: exit 1 is empty");

        let result = pgrep_pids(&mut hung(), limit, "build-process pgrep probe");
        assert!(
            result.is_err(),
            "PV liveness/probe-timeout: a pgrep that never answered read as nothing running"
        );
        let message = format!("{:#}", result.unwrap_err());
        assert!(message.contains("build-process pgrep probe"), "{message}");
        assert!(
            message.contains("/bin/sleep timed out after 400ms"),
            "{message}"
        );

        // The lsof probes share the bound: a hung one is an error too.
        let lsof = probe_output(&mut hung(), limit, "build-process cwd probe");
        assert!(lsof.is_err(), "a hung lsof returned output");
    }

    #[test]
    fn executable_mappings_refuse_any_mapping_they_cannot_name() {
        let parsed = parse_lsof_mappings(
            b"p1\nftxt\nD0x10\nn/a\nftxt\nD0x20\nn/b\np2\nftxt\nD0x10\nn/c\nftxt\nD0x10\nn/a\n",
            Some(0),
        )
        .unwrap();
        assert_eq!(
            parsed,
            vec![
                MappedExecutable {
                    dev: 0x10,
                    path: PathBuf::from("/a"),
                },
                MappedExecutable {
                    dev: 0x10,
                    path: PathBuf::from("/c"),
                },
                MappedExecutable {
                    dev: 0x20,
                    path: PathBuf::from("/b"),
                },
            ],
            "control: complete output parses"
        );
        for incomplete in [
            // A second process whose mapping lsof could not name.
            &b"p1\nftxt\nD0x1\nn/usr/lib/dyld\np2\nftxt\n"[..],
            b"p1\nftxt\nD0x1\nn/usr/lib/dyld\np2\nftxt\nD0x1\n",
            b"p1\nftxt\nftxt\nD0x1\nn/a\n",
            b"p1\nftxt\np2\nftxt\nD0x1\nn/a\n",
            b"ftxt\nD0x1\nn/a\n",
            b"p1\nD0x1\nn/a\n",
            b"p1\nftxt\nn/a\n",
            b"p1\nftxt\nDzz\nn/a\n",
            b"p1\nftxt\nD16\nn/a\n",
            b"p1\nftxt\nD0x1\nD0x2\nn/a\n",
            b"p1\nftxt\nD0x1\nnrelative\n",
            b"p1\nftxt\nD0x1\nn\n",
            b"p1\nx1\nftxt\nD0x1\nn/a\n",
            b"",
        ] {
            assert!(
                parse_lsof_mappings(incomplete, Some(0)).is_err(),
                "PV liveness/lsof-mapping-names: accepted {}",
                String::from_utf8_lossy(incomplete)
            );
        }
        assert!(parse_lsof_mappings(b"p1\nftxt\nD0x1\nn/a\n", Some(1)).is_err());
        assert!(parse_lsof_mappings(b"p1\nftxt\nD0x1\nn/a\n", None).is_err());
    }

    /// The files Xcode holds open are its absolute names with their device. A
    /// socket, kernel control, pipe or queue is named otherwise and skipped
    /// without one; a file whose name `lsof` could not resolve — Apple's lsof
    /// prints `no more information` and still exits 0 — or of a type it does
    /// not know refuses, as do a file without its device, a name without its
    /// type, an ambiguous escape and anything but a complete, non-empty
    /// listing. A real path ending in a parenthesis is kept: lsof's mount
    /// fallback is judged against the folder's volume, not here.
    #[test]
    fn xcode_open_files_are_absolute_names_from_a_complete_listing() {
        let listing = b"p501\ntREG\nD0x100000e\nn/Applications/Xcode.app/Contents/MacOS/Xcode\ntREG\nD0x1000012\nn/Users/me/Library/Developer/Xcode/DerivedData/App-a/Index.noindex/DataStore/v5/db\ntunix\nn->0xabc\ntPIPE\nn->0x1\ntsystm\nn[ctl com.apple.netsrc id 10 unit 33]\ntNPOLICY\nn\ntIPv4\nn*:49152\np502\ntDIR\nD0x1000012\nn/Users/me/dev/app\ntREG\nD0x1000012\nn/Applications/App.app/Contents/Frameworks/App Helper (Renderer).app/Contents/MacOS/App Helper (Renderer)\n";
        let files = parse_lsof_open_files(listing, Some(0)).unwrap();
        assert_eq!(files.len(), 4, "{files:?}");
        assert!(files.contains(&OpenFile {
            dev: 0x1000012,
            path: PathBuf::from(
                "/Users/me/Library/Developer/Xcode/DerivedData/App-a/Index.noindex/DataStore/v5/db"
            ),
        }));
        assert!(parse_lsof_open_files(listing, Some(1)).is_err());
        assert!(parse_lsof_open_files(listing, None).is_err());
        // The descriptor line lsof prints at each file set's start changes nothing.
        let with_descriptors = b"p501\nftxt\ntREG\nD0x100000e\nn/Applications/Xcode.app/Contents/MacOS/Xcode\nf3\ntREG\nD0x1000012\nn/Users/me/dev/app/x\n";
        assert_eq!(
            parse_lsof_open_files(with_descriptors, Some(0))
                .unwrap()
                .len(),
            2
        );
        for refused in [
            &b"p1\ntREG\nD0x1\nn/x\ntREG\nD0x1\nnno more information\n"[..],
            b"p1\ntREG\nD0x1\nn/x\ntVNEW\nnsomething\n",
            b"p1\ntREG\nD0x1\nn/x\nn/second-without-type\n",
            b"p1\ntREG\nD0x1\nn/x\ntREG\nn/no-device\n",
            b"p1\ntREG\nD0x1\nn/x\ntREG\nDzz\nn/bad-device\n",
            b"tREG\nD0x1\nn/early\np1\ntREG\nD0x1\nn/x\n",
            b"p1\ntREG\nD0x1\nn/odd^Xname\n",
            // A file set that ends without its name leaves its device behind;
            // the next set, which gives none, must not inherit it.
            b"p1\nf3\ntREG\nD0x1\nf4\ntREG\nn/Users/me/Library/Developer/Xcode/DerivedData/x\n",
            // A file set listed without its name is a file whose path is
            // unknown, before another set or at the end of the listing.
            b"p1\nf3\ntREG\nD0x1\nf4\ntREG\nD0x1\nn/x\n",
            b"p1\ntREG\nD0x1\nn/x\nf5\ntREG\nD0x1\n",
            b"p1\nf3\ntREG\nD0x1\np2\ntREG\nD0x1\nn/x\n",
            b"p1\ntREG\nD0x1\ntREG\nD0x2\nn/x\n",
            // A set with a device and no type must not lend that device.
            b"p1\nf3\nD0x1\nf4\ntREG\nn/Users/me/Library/Developer/Xcode/DerivedData/x\n",
            b"p1\ntunix\nn->0x1\n",
            b"p1\n",
        ] {
            assert!(
                parse_lsof_open_files(refused, Some(0)).is_err(),
                "PV liveness/xcode-open-files: accepted {}",
                String::from_utf8_lossy(refused)
            );
        }
    }

    #[test]
    fn lsof_cwd_names_are_decoded_or_refused_never_taken_literally() {
        // Observed on macOS: lsof renders a newline as `\n`, a backslash as
        // `\\`, a byte outside printable ASCII as `\xHH`, and a control byte as
        // `^X` — the last indistinguishable from a literal caret in the name.
        for ambiguous in [
            &b"p1\nn/work/caret^Ay\n"[..],
            b"p1\nn/work/unknown\\q\n",
            b"p1\nn/work/short\\x4\n",
            b"p1\nn/work/trailing\\\n",
        ] {
            assert!(
                parse_lsof_cwds(ambiguous, Some(0)).is_err(),
                "PV liveness/lsof-escape: {} was taken literally",
                String::from_utf8_lossy(ambiguous)
            );
        }
        let cwds = parse_lsof_cwds(
            b"p1\nn/work/a\\nb\np2\nn/work/c\\\\x41d\np3\nn/work/uni\\xe2\\x80\\xaeq\np4\nn/work/v1^2\n",
            Some(0),
        )
        .unwrap();
        assert_eq!(
            cwds.paths,
            vec![
                ProcessCwd::from_path(PathBuf::from("/work/a\nb")),
                ProcessCwd::from_path(PathBuf::from("/work/c\\x41d")),
                ProcessCwd::from_path(PathBuf::from("/work/uni\u{202e}q")),
                ProcessCwd::from_path(PathBuf::from("/work/v1^2")),
            ]
        );
    }

    #[test]
    fn bulk_walk_matches_walkdir_across_links_clones_and_unreadable_subdirs() {
        use std::os::unix::fs::MetadataExt;

        let fixture = crate::ops::TestFixture::new("devtrim-bulk-parity");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(root.join("nested")).unwrap();
        let source = root.join("nested/source.bin");
        std::fs::write(&source, vec![7u8; 64 * 1024]).unwrap();
        std::fs::hard_link(&source, root.join("hardlink.bin")).unwrap();
        std::os::unix::fs::symlink(&source, root.join("symlink.bin")).unwrap();

        let root_dev = std::fs::symlink_metadata(&root).unwrap().dev();
        let mut bulk_usage = DiskUsage::estimating();
        let (stopped, bulk_size, bulk_newest) =
            match walk_stats_bulk(&root, root_dev, &mut bulk_usage, true, |_, _, _| {
                None::<std::convert::Infallible>
            }) {
                Ok(result) => result,
                Err(BulkWalkError::Unsupported) => {
                    panic!("macOS APFS test root unexpectedly returned BulkWalkError::Unsupported")
                }
                Err(BulkWalkError::Failed(error)) => panic!("bulk walk failed: {error:#}"),
            };
        assert!(stopped.is_none());
        let (walkdir_stopped, ref_size, ref_newest) =
            walk_stats_walkdir(&root, DiskUsage::estimating(), |_, _, _| {
                None::<std::convert::Infallible>
            })
            .unwrap();
        assert!(walkdir_stopped.is_none());
        assert_eq!(bulk_size, ref_size);
        assert_eq!(bulk_newest, ref_newest);
        assert_eq!(dir_size(&root).unwrap(), ref_size.allocated);
        assert_eq!(dir_stats(&root).unwrap(), (ref_size, ref_newest));

        let sealed = crate::ops::Unreadable::new(&root.join("sealed"), 0o000);
        let mut denied_usage = DiskUsage::default();
        let denied = walk_stats_bulk(&root, root_dev, &mut denied_usage, false, |_, _, _| {
            None::<std::convert::Infallible>
        });
        drop(sealed);
        assert!(
            matches!(denied, Err(BulkWalkError::Failed(_))),
            "unreadable subdirectory must fail closed"
        );
    }

    /// Where the private size is true, the bulk walk reads it through
    /// `BulkMode::Unshared` and rereads in `Full` only what that cannot settle.
    /// Its lower bound must equal the per-file reading `walkdir` makes, in a
    /// tree where a file's data fork is less than its blocks (a resource fork),
    /// files share blocks (a clone, an edited clone) and both kinds sit in one
    /// folder, with folders read before and after the first shared file.
    #[test]
    fn unshared_bulk_walk_bound_equals_the_per_file_private_size() {
        use std::io::Write;

        let fixture = crate::ops::TestFixture::new("devtrim-unshared-parity");
        let root = fixture.path().join("tree");
        for folder in ["a-solo", "b-clones", "c-after"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        write_incompressible(&root.join("a-solo/solo"));
        std::fs::write(root.join("a-solo/forked"), vec![3u8; 10_000]).unwrap();
        std::fs::write(
            root.join("a-solo/forked/..namedfork/rsrc"),
            vec![5u8; 300_000],
        )
        .unwrap();
        let source = root.join("b-clones/source");
        write_incompressible(&source);
        clone_file(&source, &root.join("b-clones/clone"));
        let edited = root.join("b-clones/edited");
        clone_file(&source, &edited);
        {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .open(&edited)
                .unwrap();
            file.write_all(&vec![9u8; 1 << 20]).unwrap();
            file.sync_all().unwrap();
        }
        write_incompressible(&root.join("b-clones/beside"));
        write_incompressible(&root.join("c-after/late"));
        std::fs::hard_link(root.join("c-after/late"), root.join("a-solo/late-link")).unwrap();

        let _trust = AssumeSnapshotFree::new(true);
        let root_dev =
            std::os::unix::fs::MetadataExt::dev(&std::fs::symlink_metadata(&root).unwrap());
        let mut bulk_usage = DiskUsage::estimating();
        let (_, bulk_size, _) =
            match walk_stats_bulk(&root, root_dev, &mut bulk_usage, false, |_, _, _| {
                None::<std::convert::Infallible>
            }) {
                Ok(result) => result,
                Err(BulkWalkError::Unsupported) => panic!("APFS test root returned Unsupported"),
                Err(BulkWalkError::Failed(error)) => panic!("bulk walk failed: {error:#}"),
            };
        let (_, reference, _) = walk_stats_walkdir(&root, DiskUsage::estimating(), |_, _, _| {
            None::<std::convert::Infallible>
        })
        .unwrap();
        assert_eq!(
            bulk_size, reference,
            "PV estimate/unshared-bound: bulk vs per-file"
        );
        // Not vacuous: the clones keep the bound well under the blocks, and the
        // files that share nothing (solo, beside, a 1 MiB edit) keep it above zero.
        let bound = reference.frees_at_least.unwrap();
        assert!(
            bound > 2 * CLONED_FILE && bound < reference.allocated - CLONED_FILE,
            "{reference:?}"
        );
    }

    #[test]
    fn dir_stats_under_snapshot_uses_stats_no_private_and_preserves_newest_mtime() {
        let fixture = crate::ops::TestFixture::new("devtrim-stats-snapshot");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        let source = tree.join("source");
        write_incompressible(&source);
        clone_file(&source, &tree.join("clone"));
        let expected_mtime = std::fs::symlink_metadata(tree.join("clone"))
            .unwrap()
            .modified()
            .unwrap()
            .max(
                std::fs::symlink_metadata(&source)
                    .unwrap()
                    .modified()
                    .unwrap(),
            );

        let _snapshot = AssumeSnapshotFree::new(false);
        let (stopped, size, newest) =
            walk_stats_while(&tree, DiskUsage::estimating(), true, |_, _, _| None::<()>).unwrap();
        assert_eq!(stopped, None);
        assert_eq!(size.allocated, du_bytes(&tree));
        assert_eq!(size.frees_at_least, None);
        assert_eq!(newest, Some(expected_mtime));
    }

    #[test]
    fn add_bulk_cross_mount_fallback_queries_file_blocks_when_trusted() {
        use std::os::unix::fs::MetadataExt;

        let fixture = crate::ops::TestFixture::new("devtrim-cross-mount-fallback");
        let tree = fixture.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        let source = fixture.path().join("store");
        write_incompressible(&source);
        let installed = tree.join("installed");
        clone_file(&source, &installed);
        let metadata = std::fs::symlink_metadata(&installed).unwrap();

        let _trust = AssumeSnapshotFree::new(true);
        let mut usage = DiskUsage::estimating();
        let entry = apfs_size::BulkEntryRef {
            name: OsStr::new("installed"),
            kind: apfs_size::EntryKind::File,
            dev: metadata.dev(),
            ino: metadata.ino(),
            nlink: 1,
            allocated: metadata.blocks() * 512,
            private: None,
            private_unknown: false,
            modified: None,
            mountpoint: false,
            dir_entry_count: None,
            can_skip_empty: false,
        };
        let allocated =
            usage.add_bulk(entry, &tree, apfs_size::BulkMode::SizeOnly, &mut Vec::new());
        let size = usage.size(allocated);
        assert_eq!(size.allocated, metadata.blocks() * 512);
        assert!(
            size.frees_at_least
                .is_some_and(|bytes| bytes < CLONED_FILE / 10)
        );
    }

    #[test]
    fn verify_execution_identity_rejects_euid_or_home_owner_mismatch() {
        let home = Path::new("/Users/alice");
        assert!(verify_execution_identity(501, 501, 20, 20, 501, home).is_ok());
        assert!(
            verify_execution_identity(501, 0, 20, 20, 501, home).is_err(),
            "PV safety/exec-context: setuid ruid != euid must be refused"
        );
        assert!(
            verify_execution_identity(501, 501, 20, 0, 501, home).is_err(),
            "PV safety/exec-context: setgid rgid != egid must be refused"
        );
        assert!(
            verify_execution_identity(0, 0, 0, 0, 501, home).is_err(),
            "PV safety/exec-context: sudo HOME owner != euid must be refused"
        );
    }

    #[test]
    fn config_owner_is_the_user_or_root() {
        assert!(
            config_owner_trusted(501, 501),
            "the user's own config loads"
        );
        assert!(
            config_owner_trusted(0, 501),
            "a root-owned config (a /nix/store link target) loads"
        );
        assert!(
            !config_owner_trusted(502, 501),
            "another user's config is refused"
        );
    }

    #[test]
    fn load_config_rejects_non_regular_and_oversized_files() {
        let fixture = crate::ops::TestFixture::new("devtrim-config-hardening");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let root = fixture.path().canonicalize().unwrap();

        // Positive control: owned regular file and owned symlink both load.
        let valid = root.join("valid.toml");
        std::fs::write(&valid, "active_days = 14\n").unwrap();
        assert_eq!(load_config(&valid).unwrap().active_days, Some(14));
        let link = root.join("link.toml");
        std::os::unix::fs::symlink(&valid, &link).unwrap();
        assert_eq!(load_config(&link).unwrap().active_days, Some(14));

        // Directory is refused as non-regular.
        let directory = root.join("dir.toml");
        std::fs::create_dir(&directory).unwrap();
        let Err(dir_error) = load_config(&directory) else {
            panic!("directory config must be refused");
        };
        assert!(
            dir_error.to_string().contains("non-regular"),
            "directory config refused for unexpected reason: {dir_error:#}"
        );

        // Oversized file (> 1 MiB) is refused.
        let oversized = root.join("huge.toml");
        std::fs::write(&oversized, vec![b'#'; (CONFIG_MAX_BYTES + 16) as usize]).unwrap();
        let Err(size_error) = load_config(&oversized) else {
            panic!("oversized config must be refused");
        };
        assert!(
            size_error.to_string().contains("exceeds"),
            "oversized config refused for unexpected reason: {size_error:#}"
        );

        // FIFO must fail closed immediately without blocking (O_NONBLOCK).
        let fifo = root.join("fifo.toml");
        let status = std::process::Command::new("/usr/bin/mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(status.success(), "mkfifo failed");
        assert!(
            load_config(&fifo).is_err(),
            "FIFO config must fail closed without blocking"
        );
    }

    #[test]
    fn load_config_refuses_writable_ancestor_directories() {
        use std::os::unix::fs::PermissionsExt as _;

        let fixture = crate::ops::TestFixture::new("devtrim-config-ancestors");
        let root = fixture.path();
        let config_dir = root.join("sub").join(".config");
        std::fs::create_dir_all(&config_dir).unwrap();
        let config_file = config_dir.join("devtrim.toml");
        std::fs::write(&config_file, "active_days = 10\n").unwrap();

        // Positive control: private ancestor chain loads cleanly.
        assert_eq!(load_config(&config_file).unwrap().active_days, Some(10));

        // Group-writable immediate parent is refused.
        std::fs::set_permissions(&config_dir, std::fs::Permissions::from_mode(0o775)).unwrap();
        let Err(error) = load_config(&config_file) else {
            panic!("PV safety/config-ancestor: group-writable parent must fail closed");
        };
        assert!(
            error.to_string().contains("config ancestor"),
            "PV safety/config-ancestor: group-writable parent must fail closed: {error:#}"
        );
        // Sticky bit on the immediate parent still refuses (sticky only exempts
        // shared ancestors like `/private/tmp` above the immediate parent).
        std::fs::set_permissions(&config_dir, std::fs::Permissions::from_mode(0o1777)).unwrap();
        assert!(
            load_config(&config_file).is_err(),
            "sticky immediate parent must fail closed"
        );
        std::fs::set_permissions(&config_dir, std::fs::Permissions::from_mode(0o700)).unwrap();

        // Group-writable higher ancestor (non-sticky) is also refused.
        let sub = root.join("sub");
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o775)).unwrap();
        let Err(error) = load_config(&config_file) else {
            panic!("non-sticky writable higher ancestor must fail closed");
        };
        assert!(
            error.to_string().contains("config ancestor"),
            "non-sticky writable higher ancestor must fail closed: {error:#}"
        );
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o755)).unwrap();

        // Symlinked config leaf pointing into a writable target directory is refused.
        let target_dir = root.join("writable-target");
        std::fs::create_dir_all(&target_dir).unwrap();
        let target_file = target_dir.join("real.toml");
        std::fs::write(&target_file, "active_days = 9\n").unwrap();
        std::fs::set_permissions(&target_dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        let link = config_dir.join("linked.toml");
        std::os::unix::fs::symlink(&target_file, &link).unwrap();
        assert!(
            load_config(&link).is_err(),
            "symlinked config pointing into writable target dir must fail closed"
        );
        std::fs::set_permissions(&target_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(load_config(&link).unwrap().active_days, Some(9));

        // Intermediate symlink hopping through a writable directory must be refused.
        let hop_dir = root.join("writable-hop");
        std::fs::create_dir_all(&hop_dir).unwrap();
        let hop_link = hop_dir.join("inner.toml");
        std::os::unix::fs::symlink(&target_file, &hop_link).unwrap();
        std::fs::set_permissions(&hop_dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        let outer_link = config_dir.join("hopped.toml");
        std::os::unix::fs::symlink(&hop_link, &outer_link).unwrap();
        assert!(
            load_config(&outer_link).is_err(),
            "symlink chain passing through a writable intermediate directory must fail closed"
        );
        std::fs::set_permissions(&hop_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(load_config(&outer_link).unwrap().active_days, Some(9));

        // A dangling config symlink (disappeared target after observing the leaf)
        // must fail closed rather than silently falling back to default config.
        let dangling = config_dir.join("dangling.toml");
        std::os::unix::fs::symlink(target_dir.join("missing.toml"), &dangling).unwrap();
        let Err(dangling_error) = load_config(&dangling) else {
            panic!("dangling config symlink must fail closed rather than dropping protect");
        };
        assert!(
            dangling_error.to_string().contains("disappeared"),
            "unexpected dangling error: {dangling_error:#}"
        );
    }

    #[test]
    fn a_permission_check_starts_over_when_its_folder_changes_and_refuses_one_that_never_settles() {
        use std::os::unix::fs::PermissionsExt as _;

        let fixture = crate::ops::TestFixture::new("devtrim-config-settled");
        let folder = fixture.path();
        std::fs::create_dir_all(folder).unwrap();
        let open = std::fs::File::open(folder).unwrap();
        let reads = std::cell::Cell::new(0usize);

        // Another program writes a file beside the config during the first read.
        check_settled(&open, "config ancestor", folder, |_| {
            reads.set(reads.get() + 1);
            if reads.get() == 1 {
                std::fs::write(folder.join("history.lock"), "")?;
            }
            Ok(())
        })
        .expect("a folder in use is not a permission change");
        assert_eq!(
            reads.get(),
            2,
            "PV safety/config-one-state: a state that changed during the check was accepted"
        );

        // Permissions that move during every read never describe one state.
        reads.set(0);
        let error = check_settled(&open, "config ancestor", folder, |_| {
            reads.set(reads.get() + 1);
            let mode = if reads.get().is_multiple_of(2) {
                0o700
            } else {
                0o750
            };
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode))?;
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains("kept changing"), "{error:#}");
        assert_eq!(reads.get(), PERMISSION_READS);
    }

    #[test]
    fn flock_guard_explicitly_unlocks_on_drop() {
        let fixture = crate::ops::TestFixture::new("devtrim-flock-guard");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let lock_path = fixture.path().join("test.lock");
        let f1 = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .unwrap();
        let guard = FlockGuard::lock_shared(f1).unwrap();
        // While held, a separate open file description cannot acquire an exclusive lock.
        let f2 = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        assert!(FlockGuard::try_lock_exclusive(f2).unwrap().is_none());
        drop(guard);
        let f3 = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        assert!(FlockGuard::try_lock_exclusive(f3).unwrap().is_some());
    }

    #[test]
    fn validate_config_protect_for_command_rejects_protected_and_changed_alias() {
        let fixture = crate::ops::TestFixture::new("devtrim-cmd-protect");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let devices = home.join("Library/Developer/CoreSimulator/Devices");
        let dev_a = devices.join("11111111-2222-3333-4444-555555555555");
        let dev_b = devices.join("66666666-7777-8888-9999-aaaaaaaaaaaa");
        std::fs::create_dir_all(&dev_a).unwrap();
        std::fs::create_dir_all(&dev_b).unwrap();

        // Empty protect allows any device.
        assert!(validate_config_protect_for_command(&dev_a, &[]).is_ok());

        // Configured protect refuses matching device and allows sibling.
        let (protect, _) = configured_protect(vec![dev_a.display().to_string()], &home).unwrap();
        assert!(
            validate_config_protect_for_command(&dev_a, &protect).is_err(),
            "PV safety/cmd-protect: protected device must fail closed"
        );
        assert!(validate_config_protect_for_command(&dev_b, &protect).is_ok());

        // A symlink loop at the device path must fail closed (never swallow ELOOP).
        let loop_a = devices.join("loop-a");
        let loop_b = devices.join("loop-b");
        std::os::unix::fs::symlink(&loop_b, &loop_a).unwrap();
        std::os::unix::fs::symlink(&loop_a, &loop_b).unwrap();
        assert!(
            validate_config_protect_for_command(&loop_a, &protect).is_err(),
            "symlink loop at simulator device must fail closed"
        );

        // A changed symlink alias in protect refuses even an unrelated device.
        let target_one = home.join("alias-one");
        let target_two = home.join("alias-two");
        std::fs::create_dir_all(&target_one).unwrap();
        std::fs::create_dir_all(&target_two).unwrap();
        let alias = home.join("protect-link");
        std::os::unix::fs::symlink(&target_one, &alias).unwrap();
        let (aliased_protect, _) =
            configured_protect(vec![alias.display().to_string()], &home).unwrap();
        std::fs::remove_file(&alias).unwrap();
        std::os::unix::fs::symlink(&target_two, &alias).unwrap();
        assert!(
            validate_config_protect_for_command(&dev_b, &aliased_protect).is_err(),
            "PV safety/cmd-protect: changed protect alias must fail closed"
        );
    }

    #[test]
    fn config_symlink_requiring_directory_target_is_refused() {
        let fixture = crate::ops::TestFixture::new("devtrim-config-trailing-slash");
        let dir = fixture.path().join("cfg");
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.toml");
        std::fs::write(&real, "active_days = 7\n").unwrap();

        let slash_link = dir.join("slash.toml");
        std::os::unix::fs::symlink(format!("{}/", real.display()), &slash_link).unwrap();
        assert!(
            load_config(&slash_link).is_err(),
            "symlink ending in / pointing to regular file must be refused"
        );

        let dot_link = dir.join("dot.toml");
        std::os::unix::fs::symlink(format!("{}/.", real.display()), &dot_link).unwrap();
        assert!(
            load_config(&dot_link).is_err(),
            "symlink ending in /. pointing to regular file must be refused"
        );
    }
}
