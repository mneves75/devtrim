//! Read-only disk growth tracking and days-until-full runway forecasting.
//!
//! Snapshots live in `<state_dir>/snapshots.jsonl` (honoring absolute
//! `$XDG_STATE_HOME` just like `journal.jsonl`), bounded to `MAX_SAMPLES`
//! entries. Reading is strictly read-only; recording requires `--record` on the
//! CLI, opens every ancestor without following symlinks, holds an exclusive
//! `flock` across read-modify-rename, writes one private `0600` staging file, and
//! withholds persistence whenever volume or scan measurements fail.

use anyhow::{Context, Result, bail};
use colored::Colorize;
use rustix::fs::{Mode, OFlags, mkdirat, open, openat, renameat};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use crate::ops;
use crate::ops::project::unix_secs;
use crate::report;
use crate::safety::{Ctx, FlockGuard};
use crate::volume;

const DAY_SECS: u64 = 86_400;
const MAX_SNAPSHOT_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SAMPLES: usize = 720;
const ANOMALY_MIN_BYTES: i64 = 500 * 1024 * 1024;

const STAGING_FILE: &str = ".snapshots.tmp";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct Snapshot {
    pub ts: u64,
    pub free_bytes: u64,
    pub total_bytes: u64,
    pub categories: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct CategoryDelta {
    pub category: String,
    pub current_bytes: u64,
    pub delta_bytes: Option<i64>,
    pub anomaly: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GrowthReport {
    pub operation: &'static str,
    pub since_days: u32,
    pub recorded: bool,
    pub sample_count: usize,
    pub baseline_ts: Option<u64>,
    pub current: Snapshot,
    pub free_delta_bytes: Option<i64>,
    pub daily_burn_bytes: Option<i64>,
    pub days_until_full: Option<f64>,
    pub categories: Vec<CategoryDelta>,
    pub errors: Vec<String>,
}

pub(crate) fn snapshots_path(home: &Path) -> PathBuf {
    crate::safety::state_file_path(home, "snapshots.jsonl")
}

/// Opens `parent` component-by-component from `/` without following any symlink.
/// Returns `Ok(None)` when `create == false` and a component does not exist.
fn open_state_dir(parent: &Path, create: bool) -> Result<Option<File>> {
    if !parent.is_absolute() {
        bail!("state directory must be absolute: {}", parent.display());
    }
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut current = File::from(
        open(Path::new("/"), dir_flags, Mode::empty())
            .map_err(io::Error::from)
            .context("cannot open root directory")?,
    );
    for component in parent.components() {
        match component {
            Component::RootDir => continue,
            Component::Normal(segment) => {
                match openat(&current, segment, dir_flags, Mode::empty()) {
                    Ok(next) => {
                        current = File::from(next);
                    }
                    Err(error) if error == rustix::io::Errno::NOENT && !create => {
                        return Ok(None);
                    }
                    Err(error) if error == rustix::io::Errno::NOENT && create => {
                        let mode = Mode::from_bits_truncate(0o700);
                        match mkdirat(&current, segment, mode) {
                            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                            Err(mkdir_err) => {
                                return Err(io::Error::from(mkdir_err)).with_context(|| {
                                    format!(
                                        "cannot create state directory under {}",
                                        parent.display()
                                    )
                                });
                            }
                        }
                        let next = openat(&current, segment, dir_flags, Mode::empty())
                            .map_err(io::Error::from)
                            .with_context(|| {
                                format!(
                                    "refusing symlinked or unreadable state directory {}",
                                    parent.display()
                                )
                            })?;
                        current = File::from(next);
                    }
                    Err(error) => {
                        return Err(io::Error::from(error)).with_context(|| {
                            format!(
                                "refusing symlinked or unreadable state ancestor in {}",
                                parent.display()
                            )
                        });
                    }
                }
            }
            Component::CurDir | Component::ParentDir | Component::Prefix(_) => {
                bail!(
                    "refusing non-normal state directory path {}",
                    parent.display()
                );
            }
        }
    }
    if create {
        const MNT_IGNORE_OWNERSHIP: u32 = 0x0020_0000;
        let euid = rustix::process::geteuid().as_raw();
        let stat = rustix::fs::fstat(&current)
            .map_err(io::Error::from)
            .with_context(|| format!("cannot stat state dir {}", parent.display()))?;
        let fs_stat = rustix::fs::fstatfs(&current)
            .map_err(io::Error::from)
            .with_context(|| format!("cannot inspect volume of {}", parent.display()))?;
        if (fs_stat.f_flags & MNT_IGNORE_OWNERSHIP) != 0 {
            bail!(
                "refusing state dir {} on a volume that ignores ownership",
                parent.display()
            );
        }
        if stat.st_uid != euid {
            bail!(
                "refusing state dir {} owned by uid {}",
                parent.display(),
                stat.st_uid
            );
        }
        if (u32::from(stat.st_mode) & 0o022) != 0 {
            bail!(
                "refusing group/world-writable state dir {}",
                parent.display()
            );
        }
        if apfs_size::fd_has_acl_allow(&current)
            .with_context(|| format!("cannot inspect ACLs of {}", parent.display()))?
        {
            bail!(
                "refusing state dir {}: extended ACL grants access",
                parent.display()
            );
        }
    }
    Ok(Some(current))
}

fn verify_owned_regular_single_link(file: &File, display_path: &Path) -> Result<()> {
    let metadata = file
        .metadata()
        .with_context(|| format!("cannot inspect {}", display_path.display()))?;
    if !metadata.file_type().is_file() {
        bail!("refusing non-regular state file {}", display_path.display());
    }
    if metadata.nlink() != 1 {
        bail!("refusing hard-linked state file {}", display_path.display());
    }
    if metadata.uid() != rustix::process::geteuid().as_raw() {
        bail!(
            "refusing state file not owned by current user: {}",
            display_path.display()
        );
    }
    Ok(())
}

fn read_snapshots_at(dir: &File, leaf: &OsStr, display_path: &Path) -> Result<Vec<Snapshot>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = match openat(dir, leaf, flags, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(error) if error == rustix::io::Errno::NOENT => return Ok(Vec::new()),
        Err(error) => {
            return Err(io::Error::from(error))
                .with_context(|| format!("cannot open snapshot file {}", display_path.display()));
        }
    };
    verify_owned_regular_single_link(&file, display_path)?;
    let mut raw = Vec::new();
    file.take(MAX_SNAPSHOT_FILE_BYTES + 1)
        .read_to_end(&mut raw)
        .with_context(|| format!("cannot read snapshot file {}", display_path.display()))?;
    if raw.len() as u64 > MAX_SNAPSHOT_FILE_BYTES {
        bail!(
            "snapshot file {} exceeds {} byte safety cap",
            display_path.display(),
            MAX_SNAPSHOT_FILE_BYTES
        );
    }
    let content = String::from_utf8(raw).with_context(|| {
        format!(
            "snapshot file {} is not valid UTF-8",
            display_path.display()
        )
    })?;
    let mut samples = Vec::new();
    for (line_no, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let sample: Snapshot = serde_json::from_str(trimmed).with_context(|| {
            format!(
                "malformed snapshot record at {} line {}",
                display_path.display(),
                line_no + 1
            )
        })?;
        samples.push(sample);
    }
    samples.sort_by_key(|sample| sample.ts);
    Ok(samples)
}

pub(crate) fn read_snapshots(path: &Path) -> Result<Vec<Snapshot>> {
    let Some(parent) = path.parent() else {
        bail!("snapshot path has no parent: {}", path.display());
    };
    let Some(leaf) = path.file_name() else {
        bail!("snapshot path has no file name: {}", path.display());
    };
    let Some(dir) = open_state_dir(parent, false)? else {
        return Ok(Vec::new());
    };
    read_snapshots_at(&dir, leaf, path)
}

/// A staging file whose records are on disk. Only [`stage_snapshots`] makes one,
/// so publishing a file that was not synced does not compile.
struct SyncedSnapshots<'a> {
    dir: &'a File,
}

/// Writes and syncs the staging file. One name is enough under the caller's
/// exclusive lock, and a write that failed (a full disk, say) leaves at most this
/// one file, which the next attempt empties and uses again. A file that others can
/// open, or its owner cannot read, is refused: the history would take its permissions.
fn stage_snapshots<'a>(
    dir: &'a File,
    parent: &Path,
    samples: &[Snapshot],
) -> Result<SyncedSnapshots<'a>> {
    let path = parent.join(STAGING_FILE);
    let flags =
        OFlags::WRONLY | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let mut file = File::from(
        openat(dir, STAGING_FILE, flags, Mode::from_bits_truncate(0o600))
            .map_err(io::Error::from)
            .with_context(|| format!("cannot create {}", path.display()))?,
    );
    verify_owned_regular_single_link(&file, &path)?;
    let metadata = file
        .metadata()
        .with_context(|| format!("cannot inspect {}", path.display()))?;
    let acl_grants = apfs_size::fd_has_acl_allow(&file)
        .with_context(|| format!("cannot inspect ACLs of {}", path.display()))?;
    if metadata.mode() & 0o777 != 0o600 || acl_grants {
        bail!(
            "refusing {}: its permissions must be 600 with no ACL grants",
            path.display()
        );
    }
    // The folder can hand a new file a rule that denies its owner the read.
    let read = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    openat(dir, STAGING_FILE, read, Mode::empty())
        .map_err(io::Error::from)
        .with_context(|| format!("cannot read {} back", path.display()))?;
    let mut records = String::new();
    for sample in samples {
        records.push_str(&serde_json::to_string(sample).context("cannot serialize snapshot")?);
        records.push('\n');
    }
    file.set_len(0)
        .and_then(|()| file.write_all(records.as_bytes()))
        .and_then(|()| file.sync_all())
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(SyncedSnapshots { dir })
}

impl SyncedSnapshots<'_> {
    fn publish(self, leaf: &OsStr, path: &Path) -> Result<()> {
        renameat(self.dir, STAGING_FILE, self.dir, leaf)
            .map_err(io::Error::from)
            .with_context(|| format!("cannot commit snapshot file {}", path.display()))
    }
}

pub(crate) fn append_snapshot(path: &Path, snapshot: &Snapshot) -> Result<()> {
    let Some(parent) = path.parent() else {
        bail!("snapshot path has no parent: {}", path.display());
    };
    let Some(leaf) = path.file_name() else {
        bail!("snapshot path has no file name: {}", path.display());
    };
    let Some(dir) = open_state_dir(parent, true)? else {
        bail!("cannot open state directory {}", parent.display());
    };
    let lock_path = parent.join("snapshots.lock");
    let lock_file = File::from(
        openat(
            &dir,
            OsStr::new("snapshots.lock"),
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )
        .map_err(io::Error::from)
        .with_context(|| format!("cannot open snapshot lock {}", lock_path.display()))?,
    );
    verify_owned_regular_single_link(&lock_file, &lock_path)?;
    let _lock = FlockGuard::lock_exclusive(lock_file)
        .with_context(|| format!("cannot lock {}", lock_path.display()))?;

    let mut kept = read_snapshots_at(&dir, leaf, path)?;
    kept.push(snapshot.clone());
    if kept.len() > MAX_SAMPLES {
        let drop_count = kept.len() - MAX_SAMPLES;
        kept.drain(..drop_count);
    }

    stage_snapshots(&dir, parent, &kept)?.publish(leaf, path)
}

fn current_snapshot(ctx: &Ctx, scan: &ops::ScanResult) -> (Snapshot, bool, Vec<String>) {
    let mut errors = Vec::new();
    let (free_bytes, total_bytes, volume_ok) = match volume::free_space(&ctx.home) {
        Ok(space) => (space.available, space.total, true),
        Err(error) => {
            errors.push(format!("volume space unavailable: {error:#}"));
            (0, 0, false)
        }
    };
    errors.extend_from_slice(&scan.errors);
    let mut categories = BTreeMap::new();
    for section in &scan.sections {
        let bytes = report::actionable_bytes(&scan.findings[section.range.clone()]);
        categories.insert(section.category.to_owned(), bytes);
    }
    (
        Snapshot {
            ts: unix_secs(),
            free_bytes,
            total_bytes,
            categories,
        },
        volume_ok,
        errors,
    )
}

#[cfg(test)]
pub(crate) fn compute(
    samples: &[Snapshot],
    current: Snapshot,
    since_days: u32,
    recorded: bool,
    errors: Vec<String>,
) -> GrowthReport {
    compute_with_volume_ok(samples, current, since_days, recorded, true, errors)
}

fn compute_with_volume_ok(
    samples: &[Snapshot],
    current: Snapshot,
    since_days: u32,
    recorded: bool,
    volume_ok: bool,
    errors: Vec<String>,
) -> GrowthReport {
    let window_secs = u64::from(since_days.max(1)).saturating_mul(DAY_SECS);
    let target_ts = current.ts.saturating_sub(window_secs);
    // Pick the sample closest to `target_ts` strictly earlier than `current.ts`.
    let baseline = samples
        .iter()
        .filter(|sample| sample.ts < current.ts)
        .min_by_key(|sample| sample.ts.abs_diff(target_ts));

    let free_delta_bytes = if volume_ok {
        baseline.map(|base| {
            let diff = i128::from(current.free_bytes) - i128::from(base.free_bytes);
            i64::try_from(diff).unwrap_or(if diff < 0 { i64::MIN } else { i64::MAX })
        })
    } else {
        None
    };

    let (daily_burn_bytes, days_until_full) = match (baseline, free_delta_bytes) {
        (Some(base), Some(delta)) if volume_ok && current.ts > base.ts => {
            let elapsed_days = (current.ts - base.ts) as f64 / DAY_SECS as f64;
            if elapsed_days >= 1.0 / 24.0 {
                let burn_per_day = -(delta as f64) / elapsed_days;
                let burn_i64 = burn_per_day.round() as i64;
                let runway = if burn_per_day > 1.0 && current.free_bytes > 0 {
                    Some(((current.free_bytes as f64 / burn_per_day) * 10.0).round() / 10.0)
                } else {
                    None
                };
                (Some(burn_i64), runway)
            } else {
                (None, None)
            }
        }
        _ => (None, None),
    };

    let mut categories = Vec::new();
    for (category, &current_bytes) in &current.categories {
        let delta_bytes = baseline.and_then(|base| {
            base.categories.get(category).map(|&old| {
                let diff = i128::from(current_bytes) - i128::from(old);
                i64::try_from(diff).unwrap_or(if diff < 0 { i64::MIN } else { i64::MAX })
            })
        });
        let anomaly = delta_bytes.is_some_and(|delta| {
            let prev = baseline
                .and_then(|base| base.categories.get(category).copied())
                .unwrap_or(0);
            delta >= ANOMALY_MIN_BYTES && (prev == 0 || (delta as u64).saturating_mul(4) >= prev)
        });
        categories.push(CategoryDelta {
            category: category.clone(),
            current_bytes,
            delta_bytes,
            anomaly,
        });
    }
    categories.sort_by(|left, right| {
        right
            .delta_bytes
            .unwrap_or(i64::MIN)
            .cmp(&left.delta_bytes.unwrap_or(i64::MIN))
            .then_with(|| right.current_bytes.cmp(&left.current_bytes))
            .then_with(|| left.category.cmp(&right.category))
    });

    GrowthReport {
        operation: "growth",
        since_days: since_days.max(1),
        recorded,
        sample_count: samples.len(),
        baseline_ts: baseline.map(|base| base.ts),
        current,
        free_delta_bytes,
        daily_burn_bytes,
        days_until_full,
        categories,
        errors,
    }
}

/// Compares `scan`, which must cover every category, with the recorded samples.
pub(crate) fn build_report(
    ctx: &Ctx,
    scan: &ops::ScanResult,
    since_days: u32,
    record: bool,
) -> GrowthReport {
    let path = snapshots_path(&ctx.home);
    let (current, volume_ok, mut errors) = current_snapshot(ctx, scan);
    let mut samples = match read_snapshots(&path) {
        Ok(samples) => samples,
        Err(error) => {
            errors.push(format!("{error:#}"));
            Vec::new()
        }
    };
    let mut recorded = false;
    if record {
        if !volume_ok || !errors.is_empty() {
            errors.push(
                "refused to record incomplete growth snapshot because volume or category probes reported errors"
                    .to_owned(),
            );
        } else {
            match append_snapshot(&path, &current) {
                Ok(()) => {
                    recorded = true;
                    samples.push(current.clone());
                }
                Err(error) => errors.push(format!("{error:#}")),
            }
        }
    }
    compute_with_volume_ok(&samples, current, since_days, recorded, volume_ok, errors)
}

pub(crate) fn run(ctx: &Ctx, since_days: u32, record: bool) -> Result<ExitCode> {
    let document = build_report(ctx, &ops::scan_all(ctx), since_days, record);
    if ctx.json {
        let output = serde_json::to_vec(&document).context("cannot serialize growth report")?;
        report::write_json_line(output)?;
    } else {
        let free_label = if document.current.total_bytes > 0 {
            format!(
                "{} / {}",
                report::gb(document.current.free_bytes),
                report::gb(document.current.total_bytes)
            )
        } else {
            "unavailable".to_owned()
        };
        report::print_line(&format!(
            "{} (window: {}d, samples: {}, free: {free_label})",
            "growth".bold(),
            document.since_days,
            document.sample_count,
        ))?;
        if let Some(delta) = document.free_delta_bytes {
            let sign = if delta >= 0 { "+" } else { "-" };
            report::print_line(&format!(
                "  free space change: {sign}{}",
                report::gb(delta.unsigned_abs())
            ))?;
        } else {
            report::print_line(
                "  no prior snapshot yet; run `devtrim growth --record` periodically to build history",
            )?;
        }
        if let Some(days) = document.days_until_full {
            report::print_line(&format!(
                "  runway at current burn rate: {} (~{:.1} days until full)",
                format!("{:.1} days", days).yellow().bold(),
                days
            ))?;
        }
        for row in &document.categories {
            let delta = match row.delta_bytes {
                Some(delta) if delta > 0 => format!(" (+{})", report::gb(delta as u64)),
                Some(delta) if delta < 0 => format!(" (-{})", report::gb(delta.unsigned_abs())),
                Some(_) => " (0 B)".into(),
                None => String::new(),
            };
            let flag = if row.anomaly { " [spike]" } else { "" };
            report::print_line(&format!(
                "  {:14} {:>10}{delta}{flag}",
                row.category,
                report::gb(row.current_bytes)
            ))?;
        }
        for error in &document.errors {
            eprintln!("{} {}", "warn".yellow(), report::terminal_safe(error));
        }
    }
    Ok(if document.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}
