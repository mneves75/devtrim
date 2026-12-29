//! Narrow, strictly read-only Rust API for companion surfaces (such as the
//! native Rune desktop app).
//!
//! Security boundary: this module never exposes `VerifiedTarget`,
//! `CommandAuthority`, or any mutation sink. Companion UIs read snapshots
//! directly in-process for low latency, and execute every mutation through the
//! verified `devtrim` subprocess binary bound by `--expect-digest`.

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::{
    explain, free, growth, journal, ops, report, safety, snapshots, status, suggest, volume,
};

pub use crate::growth::{CategoryDelta, GrowthReport, Snapshot as GrowthSnapshot};
pub use crate::i18n::Locale;
pub use crate::report::{Action, RebuildCost};
pub use crate::status::StatusReport;

#[derive(Debug, Clone, serde::Serialize)]
pub struct VolumeSpace {
    pub available_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CategoryOverview {
    pub category: String,
    pub actionable_bytes: u64,
    pub actionable_count: usize,
    pub total_findings: usize,
    pub max_danger: u8,
    pub plan_digest: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FindingItem {
    pub category: String,
    pub label: String,
    pub path: Option<String>,
    pub size_bytes: u64,
    pub frees_at_least_bytes: Option<u64>,
    pub note: String,
    pub danger: u8,
    pub rebuild_cost: RebuildCost,
    pub rebuild_hint: Option<String>,
    pub action: Action,
    pub project: Option<String>,
    pub is_actionable: bool,
    /// False when the target's name is not valid UTF-8: `path` then had bytes
    /// replaced and stands for more than one possible target.
    pub path_exact: bool,
    /// Byte-exact, injective printable-ASCII rendering of the raw target path
    /// bytes (double-quoted, `\u{...}` for non-ASCII/controls, `\xNN` for
    /// non-UTF-8 bytes), populated whenever the finding targets a path.
    pub exact_target: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct OverviewSnapshot {
    pub home: String,
    pub roots: Vec<String>,
    pub shred: bool,
    pub disk: Option<VolumeSpace>,
    pub actionable_bytes: u64,
    pub by_rebuild_cost: BTreeMap<String, u64>,
    pub categories: Vec<CategoryOverview>,
    pub findings: Vec<FindingItem>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FreePlanSnapshot {
    pub target_bytes: u64,
    pub selected_bytes: u64,
    pub total_available_bytes: u64,
    pub shortfall_bytes: u64,
    pub plan_danger: u8,
    pub plan_digest: String,
    pub findings: Vec<FindingItem>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ExplainSnapshot {
    pub path: String,
    pub builtin_protected: bool,
    pub builtin_reason: Option<String>,
    pub config_protected: Option<String>,
    /// The `DISK_SPACE_KEEP` marker that pauses the path's checkout.
    pub project_keep: Option<String>,
    /// Whether a marker pauses it cannot be told; `errors` says why.
    pub project_keep_unknown: bool,
    pub offers: Vec<(String, String, FindingItem)>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct HistoryEntryItem {
    pub ts: u64,
    pub op: String,
    pub action: String,
    pub target: Option<String>,
    pub size_bytes: u64,
    pub status: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct HistorySnapshot {
    pub entries: Vec<HistoryEntryItem>,
    pub truncated: bool,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DirEntryItem {
    pub name: String,
    pub path: String,
    #[serde(skip)]
    pub raw_path: PathBuf,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub partial: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DirListing {
    pub entries: Vec<DirEntryItem>,
    pub unread_entries: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ConfigSummary {
    pub home: String,
    pub roots: Vec<String>,
    pub roots_note: String,
    pub protect: Vec<String>,
    pub active_days: u32,
    pub retain_days: u32,
    pub journal_path: String,
}

fn read_only_ctx(roots: &[String]) -> Result<safety::Ctx> {
    let cli = crate::cli::Cli {
        command: Some(crate::cli::Command::Scan { all: true }),
        apply: false,
        yes: false,
        yolo: false,
        shred: false,
        json: true,
        roots: roots.to_vec(),
        expect_digest: None,
    };
    safety::Ctx::from_cli(&cli)
}

/// The Unicode blocks whose letters are strong right-to-left (Hebrew through
/// Arabic Extended, their presentation forms, and the right-to-left planes).
/// The bidirectional controls are escaped by `display_text` already.
fn is_right_to_left(character: char) -> bool {
    matches!(
        character,
        '\u{590}'..='\u{8ff}'
            | '\u{fb1d}'..='\u{fdff}'
            | '\u{fe70}'..='\u{feff}'
            | '\u{10800}'..='\u{10fff}'
            | '\u{1e800}'..='\u{1efff}'
    )
}

/// False for text holding a right-to-left letter. A window lays such text out
/// in another order across separators like `/` and spaces, so a path or a
/// command line can read as a different one than the bytes a digest binds.
/// A consent dialog must not draw a target that fails this.
pub fn reads_left_to_right(text: &str) -> bool {
    !text.chars().any(is_right_to_left)
}

fn to_finding_item(category: &str, finding: &report::Finding) -> FindingItem {
    FindingItem {
        category: category.to_owned(),
        label: finding.label.clone(),
        path: finding.path.clone(),
        size_bytes: finding.size_bytes,
        frees_at_least_bytes: finding.frees_at_least_bytes,
        note: finding.note.clone(),
        danger: finding.danger,
        rebuild_cost: finding.effective_rebuild_cost(),
        rebuild_hint: finding.rebuild_hint.clone(),
        action: finding.action.clone(),
        project: finding.project.clone(),
        path_exact: finding
            .target()
            .is_none_or(|target| target.to_str().is_some()),
        exact_target: finding.target().map(byte_exact_path),
        is_actionable: finding.action.is_actionable(),
    }
}

/// Byte-exact, injective printable-ASCII rendering of arbitrary bytes, bounded
/// in double quotes (`"..."`) so leading, trailing, and repeated spaces are
/// visually explicit.
///
/// Every output byte lies in `0x20..=0x7E` (no RTL reordering, no zero-width
/// joiners, no homoglyphs, no control characters):
/// - `"` -> `\"`, `\` -> `\\`, `\n` -> `\n`, `\r` -> `\r`, `\t` -> `\t`
/// - any other ASCII control (`< 0x20` or `0x7F`) or non-ASCII scalar (`>= 0x80`) -> `\u{<hex>}`
/// - any invalid UTF-8 byte -> `\x<2-hex>`
///
/// Because valid UTF-8 scalars (`\u{...}` / literals) and invalid UTF-8 bytes
/// (`\xNN`) are disjoint and `\` is always escaped, `byte_exact_bytes(a) ==
/// byte_exact_bytes(b)` holds if and only if `a == b`.
pub fn byte_exact_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(bytes.len().saturating_add(2));
    out.push('"');
    for chunk in bytes.utf8_chunks() {
        for ch in chunk.valid().chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                ' '..='~' => out.push(ch),
                other => {
                    let _ = write!(&mut out, "\\u{{{:x}}}", other as u32);
                }
            }
        }
        for &byte in chunk.invalid() {
            let _ = write!(&mut out, "\\x{byte:02x}");
        }
    }
    out.push('"');
    out
}

/// Byte-exact printable-ASCII rendering of a filesystem path's raw OS bytes.
pub fn byte_exact_path(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt as _;
    byte_exact_bytes(path.as_os_str().as_bytes())
}

/// Byte-exact printable-ASCII rendering of a typed command with explicit
/// argument boundaries: `["program", "arg1", "arg2"]`.
pub fn byte_exact_argv(program: &str, args: &[String]) -> String {
    let mut out = String::from("[");
    out.push_str(&byte_exact_bytes(program.as_bytes()));
    for arg in args {
        out.push_str(", ");
        out.push_str(&byte_exact_bytes(arg.as_bytes()));
    }
    out.push(']');
    out
}

/// Byte-exact printable-ASCII rendering for a confirm-row label (unquoted for
/// readability when purely printable ASCII, escaping `\` and every control or
/// non-ASCII scalar so RTL and homoglyphs can never spoof a label).
pub fn byte_exact_label(label: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(label.len());
    for ch in label.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' => out.push(ch),
            other => {
                let _ = write!(&mut out, "\\u{{{:x}}}", other as u32);
            }
        }
    }
    out
}

pub fn format_bytes(bytes: u64) -> String {
    report::gb(bytes)
}

/// A scanned name, a journal record or CLI output as a companion may draw it:
/// the escaping the CLI applies at its terminal sink. A GUI text layout also
/// reorders after a bidirectional override and breaks at a newline, so a
/// hostile name drawn raw could show a confirmation other than the plan. The
/// snapshot fields stay raw because a companion passes paths back to
/// [`HomeScan::explain`] and [`list_directory_entries`]; escape where text is drawn.
pub fn display_text(text: &str) -> String {
    report::terminal_safe(text)
}

/// [`display_text`] for output that is laid out in lines, such as what the CLI
/// printed for an apply: line breaks, quotes and backslashes stay, so text the
/// CLI already escaped is not escaped twice.
pub fn display_block(text: &str) -> String {
    report::terminal_safe_text(text)
}

/// Verifies that `path` is a real, non-symlinked, user-or-root-owned executable
/// whose entire ancestor chain from `/` down lies on ownership-enforcing
/// volumes, carries no macOS ACL `allow` grants, and is not group/world-writable
/// (sticky bit allowed only above the immediate parent directory).
pub fn verify_trusted_executable(path: &Path) -> Result<()> {
    use anyhow::bail;
    use rustix::fs::{Mode, OFlags, fstat, fstatfs, open, openat};

    const MNT_IGNORE_OWNERSHIP: u32 = 0x0020_0000;

    if !path.is_absolute() {
        bail!("executable path must be absolute: {}", path.display());
    }
    let Some(parent) = path.parent() else {
        bail!("executable path has no parent: {}", path.display());
    };
    let Some(leaf) = path.file_name() else {
        bail!("executable path has no filename: {}", path.display());
    };
    let euid = rustix::process::geteuid().as_raw();
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;

    let mut segments = Vec::new();
    for component in parent.components() {
        match component {
            std::path::Component::RootDir => {}
            std::path::Component::Normal(seg) => segments.push(seg),
            _ => bail!("refusing non-normal path component in {}", path.display()),
        }
    }

    let check_dir = |fd: &std::fs::File, is_immediate_parent: bool, label: &str| -> Result<()> {
        let stat = fstat(fd)
            .map_err(std::io::Error::from)
            .with_context(|| format!("cannot stat {label}"))?;
        let fs_stat = fstatfs(fd)
            .map_err(std::io::Error::from)
            .with_context(|| format!("cannot inspect volume of {label}"))?;
        if (fs_stat.f_flags & MNT_IGNORE_OWNERSHIP) != 0 {
            bail!("refusing {label} on a volume that ignores ownership");
        }
        if apfs_size::fd_has_acl_allow(fd)
            .with_context(|| format!("cannot inspect ACLs of {label}"))?
        {
            bail!("refusing {label}: extended ACL grants write/modify access");
        }
        if stat.st_uid != euid && stat.st_uid != 0 {
            bail!("refusing {label} owned by uid {}", stat.st_uid);
        }
        let mode = u32::from(stat.st_mode);
        let group_or_world_writable = (mode & 0o022) != 0;
        let sticky = (mode & 0o1000) != 0;
        if group_or_world_writable && (is_immediate_parent || !sticky) {
            bail!(
                "refusing writable directory {label} (mode {:o})",
                mode & 0o7777
            );
        }
        Ok(())
    };

    let mut current = std::fs::File::from(
        open(Path::new("/"), dir_flags, Mode::empty())
            .map_err(std::io::Error::from)
            .context("cannot open /")?,
    );
    check_dir(&current, segments.is_empty(), "/")?;

    for (index, segment) in segments.iter().enumerate() {
        let next = std::fs::File::from(
            openat(&current, *segment, dir_flags, Mode::empty())
                .map_err(std::io::Error::from)
                .with_context(|| {
                    format!(
                        "refusing symlinked or unreadable ancestor {} in {}",
                        Path::new(segment).display(),
                        path.display()
                    )
                })?,
        );
        let is_immediate_parent = index + 1 == segments.len();
        check_dir(&next, is_immediate_parent, &path.display().to_string())?;
        current = next;
    }

    let leaf_fd = std::fs::File::from(
        openat(
            &current,
            leaf,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(std::io::Error::from)
        .with_context(|| {
            format!(
                "paired CLI binary {} is missing, symlinked, or unreadable",
                path.display()
            )
        })?,
    );
    let leaf_stat = fstat(&leaf_fd)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot stat {}", path.display()))?;
    if rustix::fs::FileType::from_raw_mode(leaf_stat.st_mode) != rustix::fs::FileType::RegularFile {
        bail!("refusing non-regular CLI binary {}", path.display());
    }
    if leaf_stat.st_nlink != 1 {
        bail!("refusing hard-linked CLI binary {}", path.display());
    }
    if leaf_stat.st_uid != euid && leaf_stat.st_uid != 0 {
        bail!(
            "refusing CLI binary {} owned by uid {}",
            path.display(),
            leaf_stat.st_uid
        );
    }
    let leaf_mode = u32::from(leaf_stat.st_mode);
    if (leaf_mode & 0o111) == 0 {
        bail!("paired CLI binary {} is not executable", path.display());
    }
    if (leaf_mode & 0o022) != 0 {
        bail!(
            "refusing group/world-writable CLI binary {} (mode {:o})",
            path.display(),
            leaf_mode & 0o7777
        );
    }
    if apfs_size::fd_has_acl_allow(&leaf_fd)
        .with_context(|| format!("cannot inspect ACLs of {}", path.display()))?
    {
        bail!(
            "refusing CLI binary {}: extended ACL grants access",
            path.display()
        );
    }
    Ok(())
}

/// One read of the home folder, answered from as often as a window asks. Every
/// answer describes the disk as [`HomeScan::read`] found it.
pub struct HomeScan {
    ctx: safety::Ctx,
    scan: ops::ScanResult,
}

impl HomeScan {
    pub fn read(roots: &[String]) -> Result<Self> {
        let ctx = read_only_ctx(roots)?;
        let scan = ops::scan_all(&ctx);
        Ok(Self { ctx, scan })
    }

    pub fn overview(&self, shred: bool) -> OverviewSnapshot {
        overview(&self.ctx, &self.scan, shred)
    }

    pub fn explain(&self, path: &Path) -> Result<ExplainSnapshot> {
        let path = explain::resolve(path)?;
        Ok(explain_snapshot(explain::explain_with(
            &self.ctx, &self.scan, path,
        )))
    }

    pub fn growth(&self, since_days: u32) -> GrowthReport {
        growth::build_report(&self.ctx, &self.scan, since_days.clamp(1, 365), false)
    }

    /// Large folders no category explains, and what could not be read.
    pub fn suggest(&self, top: usize) -> (Vec<FindingItem>, Vec<String>) {
        let result = suggest::unexplained(&self.ctx, &self.scan, Some(top));
        (to_finding_items("suggest", &result.findings), result.errors)
    }
}

fn overview(ctx: &safety::Ctx, scan: &ops::ScanResult, shred: bool) -> OverviewSnapshot {
    let disk = volume::free_space(&ctx.home).ok().map(|s| VolumeSpace {
        available_bytes: s.available,
        total_bytes: s.total,
    });
    let mut categories = Vec::with_capacity(scan.sections.len());
    let mut findings = Vec::with_capacity(scan.findings.len());
    let mut by_rebuild_cost: BTreeMap<String, u64> = BTreeMap::new();
    let mut actionable_bytes = 0u64;

    for section in &scan.sections {
        let supports_shred = !matches!(section.category, "docker" | "simulators" | "leftovers");
        let effective = report::preview_actions(
            &scan.findings[section.range.clone()],
            shred && supports_shred,
        );
        let cat_bytes = report::actionable_bytes(&effective);
        actionable_bytes = actionable_bytes.saturating_add(cat_bytes);
        let actionable_count = effective
            .iter()
            .filter(|f| f.action.is_actionable())
            .count();
        let max_danger = safety::plan_danger(&effective);
        let digest = report::plan_digest(section.category, &effective);
        categories.push(CategoryOverview {
            category: section.category.to_owned(),
            actionable_bytes: cat_bytes,
            actionable_count,
            total_findings: effective.len(),
            max_danger,
            plan_digest: digest,
        });
        for finding in effective.iter() {
            if finding.action.is_actionable() {
                let key = finding.effective_rebuild_cost().as_str().to_owned();
                let subtotal = by_rebuild_cost.entry(key).or_default();
                *subtotal = subtotal.saturating_add(finding.size_bytes);
            }
            findings.push(to_finding_item(section.category, finding));
        }
    }

    OverviewSnapshot {
        home: ctx.home.display().to_string(),
        roots: ctx.roots.iter().map(|r| r.display().to_string()).collect(),
        shred,
        disk,
        actionable_bytes,
        by_rebuild_cost,
        categories,
        findings,
        errors: scan.errors.clone(),
    }
}

pub fn load_free_plan(
    roots: &[String],
    target_bytes: u64,
    shred: bool,
) -> Result<FreePlanSnapshot> {
    let ctx = read_only_ctx(roots)?;
    let plan = free::plan(&ctx, target_bytes, shred);
    let raw_findings = plan.findings();
    let plan_danger = safety::plan_danger(&raw_findings);
    let plan_digest = report::plan_digest("free", &raw_findings);
    let findings = plan
        .items
        .iter()
        .map(|(cat, f)| to_finding_item(cat, f))
        .collect();
    Ok(FreePlanSnapshot {
        target_bytes: plan.target_bytes,
        selected_bytes: plan.selected_bytes,
        total_available_bytes: plan.total_available_bytes,
        shortfall_bytes: plan.shortfall_bytes(),
        plan_danger,
        plan_digest,
        findings,
        errors: plan.errors,
    })
}

fn explain_snapshot(explained: explain::Explanation) -> ExplainSnapshot {
    ExplainSnapshot {
        path: explained.path.display().to_string(),
        builtin_protected: explained.builtin.is_some(),
        builtin_reason: explained.builtin,
        config_protected: explained.config,
        project_keep: explained.project_keep,
        project_keep_unknown: explained.project_keep_unknown,
        offers: explained
            .offers
            .iter()
            .map(|(category, relation, finding)| {
                (
                    (*category).to_owned(),
                    relation.as_str().to_owned(),
                    to_finding_item(category, finding),
                )
            })
            .collect(),
        errors: explained.errors,
    }
}

fn to_finding_items(category: &str, findings: &[report::Finding]) -> Vec<FindingItem> {
    findings
        .iter()
        .map(|finding| to_finding_item(category, finding))
        .collect()
}

/// Local APFS snapshots, and what could not be read.
pub fn load_snapshots() -> (Vec<FindingItem>, Vec<String>) {
    let result = snapshots::scan();
    (
        to_finding_items("snapshots", &result.findings),
        result.errors,
    )
}

pub fn load_history(limit: usize) -> HistorySnapshot {
    let read = safety::default_journal_path()
        .and_then(|path| journal::read_history(&path, limit.clamp(1, 500)));
    let history = match read {
        Ok(history) => history,
        Err(error) => {
            return HistorySnapshot {
                entries: Vec::new(),
                truncated: false,
                errors: vec![format!("{error:#}")],
            };
        }
    };
    let entries = history
        .entries
        .into_iter()
        .map(|rec| HistoryEntryItem {
            ts: rec.ts,
            op: rec.op,
            action: rec.action,
            target: rec.target,
            size_bytes: rec.size_bytes,
            status: rec.status,
            error: rec.error,
        })
        .collect();
    HistorySnapshot {
        entries,
        truncated: history.truncated,
        errors: history.errors,
    }
}

pub fn load_status() -> StatusReport {
    status::collect()
}

pub fn load_config_summary(roots: &[String]) -> Result<ConfigSummary> {
    let ctx = read_only_ctx(roots)?;
    Ok(ConfigSummary {
        home: ctx.home.display().to_string(),
        roots: ctx.roots.iter().map(|r| r.display().to_string()).collect(),
        roots_note: ctx.roots_note(),
        protect: ctx
            .protect
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
        active_days: ctx.active_days,
        retain_days: ctx.retain_days,
        journal_path: ctx.journal_path.display().to_string(),
    })
}

/// Read-only shallow directory listing with single-device allocated byte sizes
/// for the desktop Disk Explorer. Opens the target through a single no-follow
/// directory descriptor, inspects children relative to that handle, keeps exact
/// `PathBuf` values, and reports any unreadable entries explicitly.
pub fn list_directory_entries(dir: &Path) -> Result<DirListing> {
    use rustix::fs::{AtFlags, Mode, OFlags, fstat, open, statat};

    let fd = open(
        dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(std::io::Error::from)
    .with_context(|| format!("cannot open real directory {}", dir.display()))?;
    let root_stat = fstat(&fd)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot stat directory {}", dir.display()))?;
    let root_dev = root_stat.st_dev as u64;
    let handle = cap_std::fs::Dir::from_std_file(std::fs::File::from(fd));
    let entries = handle
        .entries()
        .with_context(|| format!("cannot read directory {}", dir.display()))?;
    let mut rows = Vec::new();
    let mut unread_entries = 0usize;
    for entry in entries {
        let Ok(entry) = entry else {
            unread_entries += 1;
            continue;
        };
        let file_name = entry.file_name();
        let Ok(stat) = statat(&handle, &file_name, AtFlags::SYMLINK_NOFOLLOW) else {
            unread_entries += 1;
            continue;
        };
        let file_type = rustix::fs::FileType::from_raw_mode(stat.st_mode);
        if file_type == rustix::fs::FileType::Symlink || (stat.st_dev as u64) != root_dev {
            continue;
        }
        let is_dir = file_type == rustix::fs::FileType::Directory;
        let raw_path = dir.join(&file_name);
        let (size_bytes, partial) = if is_dir {
            match safety::dir_measure(&raw_path) {
                Ok(size) => (size.allocated, false),
                Err(_) => {
                    unread_entries += 1;
                    (0, true)
                }
            }
        } else {
            ((stat.st_blocks.max(0) as u64).saturating_mul(512), false)
        };
        rows.push(DirEntryItem {
            name: file_name.to_string_lossy().into_owned(),
            path: raw_path.display().to_string(),
            raw_path,
            is_dir,
            size_bytes,
            partial,
        });
    }
    rows.sort_by(|left, right| {
        right
            .size_bytes
            .cmp(&left.size_bytes)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(DirListing {
        entries: rows,
        unread_entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    /// The Desktop window refuses to review a target it cannot show exactly;
    /// this is the only place that fact is established.
    #[test]
    fn a_name_that_is_not_utf8_is_marked_inexact() {
        let finding = |name: Vec<u8>| {
            let path = std::path::PathBuf::from(std::ffi::OsString::from_vec(name));
            report::Finding::new("cache", Some(path), 1, "", 2, report::Action::Trash)
        };
        let exact = to_finding_item("caches", &finding(b"/tmp/caf\xc3\xa9".to_vec()));
        assert!(exact.path_exact, "a UTF-8 name is exact");
        let lossy = to_finding_item("caches", &finding(b"/tmp/caf\xe9".to_vec()));
        assert!(
            !lossy.path_exact,
            "a name the display text replaces bytes of must be marked: {:?}",
            lossy.path
        );
        assert!(reads_left_to_right("/tmp/caf\u{e9}/\u{4e2d}\u{6587}"));
        // One letter from each range: Hebrew, Arabic, both presentation
        // forms, and the two supplementary right-to-left planes.
        for letter in [
            '\u{5d0}',
            '\u{627}',
            '\u{fb1d}',
            '\u{fe70}',
            '\u{10800}',
            '\u{1e900}',
        ] {
            assert!(
                !reads_left_to_right(&format!("/tmp/a{letter}/b")),
                "U+{:X} reorders across the separators",
                letter as u32
            );
        }
    }
}
