//! Op registry: every category is scan-then-apply with a danger score.

pub mod agents;
pub mod artifacts;
pub mod caches;
pub mod docker;
pub mod icloud;
pub mod installers;
pub mod leftovers;
pub mod node_modules;
pub mod optimize;
pub(crate) mod project;
/// Composite of `node-modules` and `artifacts`; outside [`all`] so a scan never
/// lists the same target twice.
pub mod purge;
pub mod simulators;
pub mod toolchains;
pub mod xcode;

use anyhow::{Context, Result};
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::process::{BoundedCommand as _, MUTATION_TIMEOUT};
pub use crate::report::{Action, Finding, Summary};
use crate::safety::{Ctx, FileIdentity, MarkerGrant, VerifiedTarget, is_git_metadata_name};
pub(crate) use crate::safety::{dir_measure, dir_size};

static QUARANTINE_ATTEMPT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn is_node_modules_name(name: &OsStr) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_ascii() {
        return bytes.eq_ignore_ascii_case(b"node_modules");
    }
    match name.to_str() {
        Some(text) => crate::ops::artifacts::fold_apfs_ascii(text) == "node_modules",
        None => bytes.eq_ignore_ascii_case(b"node_modules"),
    }
}

pub(crate) fn has_node_modules_ancestor(path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .filter_map(|ancestor| ancestor.file_name())
        .any(is_node_modules_name)
}

/// Refuses raw paths containing `.`, `..`, or empty interior/trailing segments
/// so `Op::apply` checks and the sink's `clean(path)` always judge the exact
/// same path.
pub(crate) fn reject_non_normal_raw_path(path: &Path, kind: &str) -> Result<()> {
    for (index, segment) in path
        .as_os_str()
        .as_bytes()
        .split(|byte| *byte == b'/')
        .enumerate()
    {
        if segment.is_empty() {
            if index == 0 && path.is_absolute() {
                continue;
            }
            anyhow::bail!("refusing non-normal {kind} target: {}", path.display());
        }
        if segment == b"." || segment == b".." {
            anyhow::bail!("refusing non-normal {kind} target: {}", path.display());
        }
    }
    Ok(())
}

pub(crate) use icloud::icloud_status;

/// A command that could not start or exited unsuccessfully, named with its exit
/// status and stderr so the error and the journal say what actually failed.
fn successful_output(output: io::Result<Output>, command: &str) -> Result<Output> {
    let output = output.with_context(|| format!("cannot run {command}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        if detail.is_empty() {
            anyhow::bail!("{command} failed with {}", output.status);
        }
        anyhow::bail!("{command} failed with {}: {detail}", output.status);
    }
    Ok(output)
}

pub(crate) fn command_stdout(output: io::Result<Output>, command: &str) -> Result<String> {
    let output = successful_output(output, command)?;
    String::from_utf8(output.stdout).with_context(|| format!("{command} returned non-UTF-8 output"))
}

/// Journals and runs one typed command whose program and arguments come only
/// from its closed authority; `note` receives the displayed command line.
pub(crate) fn run_command_authority(
    op: &str,
    authority: &crate::report::CommandAuthority,
    size_bytes: u64,
    ctx: &Ctx,
    note: impl FnOnce(&str) -> String,
) -> Result<String> {
    let (program, args) = authority.parts();
    let command = format!("`{program} {}`", args.join(" "));
    // Validate and read `DOCKER_CONFIG` / `config.json` before `journal::begin`
    // acquires `journal.lock` and writes an `attempt` record, preserving both
    // the `ApplyStopped` nothing-written invariant and fail-closed FIFO handling.
    let docker_plugin_dirs = matches!(
        authority,
        crate::report::CommandAuthority::DockerImagePrune { .. }
            | crate::report::CommandAuthority::DockerBuildxPrune { .. }
            | crate::report::CommandAuthority::DockerBuilderPrune { .. }
    )
    .then(|| crate::ops::docker::resolve_docker_cli_plugin_dirs(&ctx.home))
    .transpose()?;
    let attempt = crate::journal::begin(
        ctx,
        crate::journal::JournalRecord::command_attempt(op, program, &args, size_bytes),
    )
    .with_context(|| {
        format!(
            "cannot write apply journal {} before running {command}",
            ctx.journal_path.display()
        )
    })?;
    let result = (|| -> Result<String> {
        let mut child = std::process::Command::new(program);
        child.args(&args);
        let _docker_config_guard = match authority {
            crate::report::CommandAuthority::DockerBuildxPrune { builder, nodes, .. } => {
                let pinned_config = crate::ops::docker::write_pinned_buildx_config(
                    ctx,
                    builder,
                    nodes,
                    docker_plugin_dirs.as_deref().unwrap_or(&[]),
                )?;
                child
                    .current_dir(&ctx.home)
                    .env("DOCKER_CONFIG", pinned_config.path())
                    .env("BUILDX_CONFIG", pinned_config.path().join("buildx"))
                    .env_remove("DOCKER_CONTEXT")
                    .env_remove("BUILDX_BUILDER");
                Some(pinned_config)
            }
            crate::report::CommandAuthority::DockerBuilderPrune { .. }
            | crate::report::CommandAuthority::DockerImagePrune { .. } => {
                let isolated_config = crate::ops::docker::write_isolated_builder_config(
                    ctx,
                    docker_plugin_dirs.as_deref().unwrap_or(&[]),
                )?;
                child
                    .current_dir(&ctx.home)
                    .env("DOCKER_CONFIG", isolated_config.path())
                    .env("BUILDX_CONFIG", isolated_config.path().join("buildx"))
                    .env_remove("DOCKER_CONTEXT")
                    .env_remove("BUILDX_BUILDER");
                Some(isolated_config)
            }
            _ => None,
        };
        successful_output(child.output_within(MUTATION_TIMEOUT), &command).map(|_| note(&command))
    })();
    attempt.finish(ctx, result)
}

/// Removes a private per-attempt Docker config directory created under
/// devtrim's state directory through the verified-target sink.
pub(crate) fn cleanup_private_docker_config(path: &Path, home: &Path, expected: FileIdentity) {
    if let Ok(verified) = crate::safety::validate_path_for_deletion(path, home, &[]) {
        let _ = remove_path(verified, true, expected);
    }
}

pub(crate) fn optional_command_stdout(
    output: io::Result<Output>,
    command: &str,
) -> Result<Option<String>> {
    match output {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        output => command_stdout(output, command).map(Some),
    }
}

pub(crate) fn removal_note(finding: &Finding, subject: impl std::fmt::Display) -> String {
    format!(
        "{} {subject}",
        if finding.action == Action::Shred {
            "permanently deleted"
        } else {
            "trashed"
        }
    )
}

pub(crate) trait Op: Sync {
    fn name(&self) -> &'static str;
    /// Whether the scan walks the configured project roots (`--root`, `roots`,
    /// or the default project folders); previews then name those roots.
    fn scans_roots(&self) -> bool {
        false
    }
    fn scan(&self, ctx: &Ctx, observations: &project::ScanObservations) -> Result<Vec<Finding>>;
    fn apply(&self, findings: &[Finding], ctx: &Ctx) -> Result<ApplyOutcome>;
}

#[derive(Debug)]
pub(crate) struct ApplyOutcome {
    pub summary: Summary,
    pub errors: Vec<String>,
    /// Findings the journal refused because the operator asked the apply to
    /// stop ([`crate::journal::ApplyStopped`]): never attempted, and kept out
    /// of `errors` so a stop reads as one line rather than one per finding.
    pub stopped: usize,
}

impl ApplyOutcome {
    pub(crate) fn new(operation: &str) -> Self {
        Self {
            summary: Summary {
                op: operation.into(),
                items_touched: 0,
                bytes_freed_estimate: 0,
                bytes_trashed_estimate: 0,
                notes: Vec::new(),
                home_volume: None,
            },
            errors: Vec::new(),
            stopped: 0,
        }
    }

    pub(crate) fn record(&mut self, finding: &Finding, note: String) {
        self.summary.items_touched = self.summary.items_touched.saturating_add(1);
        self.summary.bytes_freed_estimate = self
            .summary
            .bytes_freed_estimate
            .saturating_add(finding.size_bytes);
        if finding.action == Action::Trash {
            self.summary.bytes_trashed_estimate = self
                .summary
                .bytes_trashed_estimate
                .saturating_add(finding.size_bytes);
        }
        self.summary.notes.push(note);
    }

    /// Folds another category's outcome into this one, keeping every note and
    /// error; used by commands that apply through more than one category.
    pub(crate) fn merge(&mut self, other: Self) {
        let summary = other.summary;
        self.summary.items_touched = self
            .summary
            .items_touched
            .saturating_add(summary.items_touched);
        self.summary.bytes_freed_estimate = self
            .summary
            .bytes_freed_estimate
            .saturating_add(summary.bytes_freed_estimate);
        self.summary.bytes_trashed_estimate = self
            .summary
            .bytes_trashed_estimate
            .saturating_add(summary.bytes_trashed_estimate);
        self.summary.notes.extend(summary.notes);
        self.errors.extend(other.errors);
        self.stopped = self.stopped.saturating_add(other.stopped);
    }

    /// After an apply the operator asked to stop: how many findings of the
    /// plan were never attempted, as one error line, so the run still reads as
    /// partial. Counted from the plan rather than from the refusals alone,
    /// because a category that stops at its first failure (Docker) never asks
    /// the journal about the findings after it; every attempt with a result and
    /// every other failure is taken off first. Only a stop that refused
    /// something says so: one asked during the last attempt, or a plan whose
    /// rest was skipped for its own reasons (a target that vanished), stopped
    /// nothing.
    pub(crate) fn settle_stop(&mut self, monitor: &crate::journal::ApplyMonitor) {
        if !monitor.stop_requested() || self.stopped.max(monitor.stopped()) == 0 {
            return;
        }
        let unaccounted = monitor
            .total_findings
            .saturating_sub(monitor.finished())
            .saturating_sub(self.errors.len());
        self.stopped = self.stopped.max(monitor.stopped()).max(unaccounted);
        if self.stopped > 0 {
            self.errors
                .push(format!("stopped by you: {} not attempted", self.stopped));
        }
    }

    pub(crate) fn fail(&mut self, error: anyhow::Error) {
        // Found through every context a category wrapped it in.
        if error
            .downcast_ref::<crate::journal::ApplyStopped>()
            .is_some()
        {
            self.stopped = self.stopped.saturating_add(1);
            return;
        }
        self.errors.push(format!("{error:#}"));
    }
}
pub(crate) struct ScanResult {
    pub findings: Vec<Finding>,
    /// Each category's contiguous slice of `findings`, in registry order.
    pub sections: Vec<crate::report::ScanSection>,
    pub errors: Vec<String>,
}

/// The registered categories a scan has no section for: every category that
/// scanned has one, even an empty one, so these are the ones that failed.
pub(crate) fn failed_categories(sections: &[crate::report::ScanSection]) -> Vec<&'static str> {
    all()
        .iter()
        .map(|operation| operation.name())
        .filter(|name| !sections.iter().any(|section| section.category == *name))
        .collect()
}

pub(crate) fn all() -> Vec<Box<dyn Op>> {
    vec![
        Box::new(caches::Caches),
        Box::new(node_modules::NodeModules),
        Box::new(artifacts::Artifacts),
        Box::new(simulators::Simulators),
        Box::new(xcode::Xcode),
        Box::new(docker::Docker),
        Box::new(toolchains::Toolchains),
        Box::new(installers::Installers),
        Box::new(agents::Agents),
        Box::new(leftovers::Leftovers),
    ]
}

pub(crate) fn for_target(target: crate::cli::Target) -> Box<dyn Op> {
    match target {
        crate::cli::Target::Caches => Box::new(caches::Caches),
        crate::cli::Target::NodeModules => Box::new(node_modules::NodeModules),
        crate::cli::Target::Artifacts => Box::new(artifacts::Artifacts),
        crate::cli::Target::Simulators => Box::new(simulators::Simulators),
        crate::cli::Target::Xcode => Box::new(xcode::Xcode),
        crate::cli::Target::Docker => Box::new(docker::Docker),
        crate::cli::Target::Toolchains => Box::new(toolchains::Toolchains),
        crate::cli::Target::Installers => Box::new(installers::Installers),
        crate::cli::Target::Agents => Box::new(agents::Agents),
        crate::cli::Target::Leftovers => Box::new(leftovers::Leftovers),
    }
}

pub(crate) fn scan_all(ctx: &Ctx) -> ScanResult {
    scan_all_observed(ctx, None)
}

pub(crate) fn scan_category(ctx: &Ctx, target: crate::cli::Target) -> ScanResult {
    scan_operations(ctx, &[for_target(target).as_ref()], None)
}

/// Previewed multi-category cleanup plan for unified `devtrim clean` / `devtrim clean all`.
///
/// Creates zero deletion authority of its own: it collects only already-authorized
/// actionable findings from [`scan_all`] (excluding report-only `leftovers`) and
/// routes every item back through [`apply_routed`] to its owning category's `Op::apply`.
#[derive(Debug, Clone)]
pub(crate) struct CleanAllPlan {
    pub(crate) items: Vec<(&'static str, Finding)>,
    pub(crate) errors: Vec<String>,
}

impl CleanAllPlan {
    pub(crate) fn findings(&self) -> Vec<Finding> {
        self.items
            .iter()
            .map(|(_, finding)| finding.clone())
            .collect()
    }
}

pub(crate) fn plan_clean_all(ctx: &Ctx, shred: bool) -> CleanAllPlan {
    let mut scan = scan_all(ctx);
    crate::report::effective_actions(&mut scan.findings, shred);
    let mut items = Vec::new();
    for section in &scan.sections {
        if section.category == "leftovers" {
            continue;
        }
        for finding in &scan.findings[section.range.clone()] {
            if finding.action.is_actionable() {
                items.push((section.category, finding.clone()));
            }
        }
    }
    CleanAllPlan {
        items,
        errors: scan.errors,
    }
}

/// Applies multi-category findings by routing each batch back to its owning
/// category's [`Op::apply`], preserving every category's independent
/// reassertions, liveness probes, locks, journal writes, and `VerifiedTarget`
/// sink. Refuses any finding whose category is unknown or report-only.
pub(crate) fn apply_routed(
    operation_name: &str,
    items: &[(&'static str, Finding)],
    ctx: &Ctx,
) -> Result<ApplyOutcome> {
    let mut grouped: std::collections::BTreeMap<&'static str, Vec<Finding>> =
        std::collections::BTreeMap::new();
    for (category, finding) in items {
        if finding.action.is_actionable() {
            grouped.entry(*category).or_default().push(finding.clone());
        }
    }
    let mut outcome = ApplyOutcome::new(operation_name);
    for operation in all() {
        let name = operation.name();
        let Some(batch) = grouped.remove(name) else {
            continue;
        };
        if batch.is_empty() {
            continue;
        }
        if name == "leftovers" {
            outcome.fail(anyhow::anyhow!(
                "refusing {} finding(s) for report-only category `leftovers`",
                batch.len()
            ));
            continue;
        }
        match operation.apply(&batch, ctx) {
            Ok(part) => outcome.merge(part),
            Err(error) => outcome.fail(error.context(name)),
        }
    }
    for (unknown_category, batch) in grouped {
        if !batch.is_empty() {
            outcome.fail(anyhow::anyhow!(
                "refusing {} finding(s) for unknown category `{unknown_category}`",
                batch.len()
            ));
        }
    }
    Ok(outcome)
}

pub(crate) fn apply_clean_all(plan: &CleanAllPlan, ctx: &Ctx) -> Result<ApplyOutcome> {
    apply_routed("clean", &plan.items, ctx)
}

/// What one category's scan came to, sent the moment it returns, in
/// completion order, so a screen can show a long scan as it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CategoryDone {
    pub category: &'static str,
    /// The category's tally, or why its scan failed.
    pub tally: std::result::Result<CategoryTally, String>,
}

/// One finished category as its section will read: what it offers, after
/// the protected targets the preview drops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CategoryTally {
    pub actionable_bytes: u64,
    pub findings: usize,
    /// Findings that stand for something the scan could not judge.
    pub unjudged: usize,
}

/// Called from each scan thread as its category finishes.
pub(crate) type ScanObserver<'a> = &'a (dyn Fn(CategoryDone) + Sync);

/// [`scan_all`], telling `observer` about each category as it finishes. The
/// result is the same with or without one: it is still assembled in registry
/// order after every thread has joined.
pub(crate) fn scan_all_observed(ctx: &Ctx, observer: Option<ScanObserver<'_>>) -> ScanResult {
    let operations = all();
    let operations: Vec<&dyn Op> = operations.iter().map(Box::as_ref).collect();
    scan_operations(ctx, &operations, observer)
}

/// [`scan_all_observed`] over the named operations only.
pub(crate) fn scan_operations(
    ctx: &Ctx,
    operations: &[&dyn Op],
    observer: Option<ScanObserver<'_>>,
) -> ScanResult {
    let observations = project::ScanObservations::default();
    let mut findings = Vec::new();
    let mut sections = Vec::new();
    let mut errors = Vec::new();
    // Scans may run concurrently; apply never does, because the journal
    // serializes each attempt/result pair.
    std::thread::scope(|scope| {
        let mut scans = Vec::with_capacity(operations.len());
        for &operation in operations {
            let name = operation.name();
            let observations = &observations;
            scans.push((
                name,
                scope.spawn(move || {
                    let mut report = DoneReport {
                        observer,
                        category: name,
                    };
                    let result = operation.scan(ctx, observations);
                    if observer.is_some() {
                        report.send(match &result {
                            Ok(findings) => Ok(category_tally(findings, ctx)),
                            Err(error) => Err(format!("{error:#}")),
                        });
                    }
                    result
                }),
            ));
        }
        for (name, scan_thread) in scans {
            match scan_thread.join() {
                Ok(Ok(mut operation_findings)) => {
                    filter_protected_findings(&mut operation_findings, ctx);
                    errors.extend(
                        operation_findings
                            .iter()
                            .filter_map(Finding::scan_error)
                            .map(|error| format!("{name}: {error}")),
                    );
                    let start = findings.len();
                    findings.append(&mut operation_findings);
                    sections.push(crate::report::ScanSection {
                        category: name,
                        range: start..findings.len(),
                    });
                }
                Ok(Err(error)) => errors.push(format!("{name}: {error:#}")),
                Err(_) => errors.push(format!("{name}: scan thread terminated abnormally")),
            }
        }
    });
    ScanResult {
        findings,
        sections,
        errors,
    }
}

/// Tells the observer how one category ended; a scan that panics reports
/// from the drop, so the screen never waits on a category that is gone.
struct DoneReport<'a> {
    observer: Option<ScanObserver<'a>>,
    category: &'static str,
}

impl DoneReport<'_> {
    fn send(&mut self, tally: std::result::Result<CategoryTally, String>) {
        if let Some(observer) = self.observer.take() {
            observer(CategoryDone {
                category: self.category,
                tally,
            });
        }
    }
}

impl Drop for DoneReport<'_> {
    fn drop(&mut self) {
        if self.observer.is_some() {
            self.send(Err("scan thread terminated abnormally".into()));
        }
    }
}

/// The section a category's findings will make once the preview has dropped
/// what the sink would refuse, counted without the diagnostics that dropping
/// writes, which stay in registry order on the joining thread.
fn category_tally(findings: &[Finding], ctx: &Ctx) -> CategoryTally {
    let kept = findings
        .iter()
        .filter(|finding| protected_target(finding, ctx).is_none());
    let mut tally = CategoryTally {
        actionable_bytes: 0,
        findings: 0,
        unjudged: 0,
    };
    for finding in kept {
        tally.findings += 1;
        if finding.scan_error().is_some() {
            tally.unjudged += 1;
        }
        if finding.action.is_actionable() {
            tally.actionable_bytes = tally.actionable_bytes.saturating_add(finding.size_bytes);
        }
    }
    tally
}

/// The target of an actionable finding the sink would refuse as protected.
fn protected_target<'a>(finding: &'a Finding, ctx: &Ctx) -> Option<&'a Path> {
    finding
        .action
        .is_actionable()
        .then(|| finding.target())
        .flatten()
        .filter(|target| {
            crate::safety::is_protected(target, &ctx.home)
                || crate::safety::is_config_protected(target, &ctx.protect)
        })
}

/// Drops actionable findings the sink would refuse as protected — a built-in
/// protected path (`/Volumes`, `~/Library` outside its carve-out) or a
/// configured `protect` entry — so a preview never offers what apply refuses.
pub(crate) fn filter_protected_findings(findings: &mut Vec<Finding>, ctx: &Ctx) {
    findings.retain(|finding| {
        if let Some(target) = protected_target(finding, ctx) {
            ctx.diagnostic(
                "info",
                format!("skipping protected path: {}", target.display()),
            );
            false
        } else {
            true
        }
    });
}

pub(crate) fn apply_filesystem_finding(op: &str, finding: &Finding, ctx: &Ctx) -> Result<()> {
    apply_verified_finding(op, finding, ctx, Ok)
}

/// The same sink for uv's cache: the held lock is what lets it tolerate uv's
/// source-distribution marker, so no other path can remove a uv cache that a
/// running uv holds.
pub(crate) fn apply_uv_cache_finding(
    operation: &str,
    finding: &Finding,
    ctx: &Ctx,
    lock: &crate::safety::UvCacheLock,
) -> Result<()> {
    apply_verified_finding(operation, finding, ctx, |verified| {
        verified.grant_uv_marker(lock)
    })
}

/// Applies an item directly in the Trash, which may be a uv cache `clean
/// caches` moved there with its marker.
fn apply_trashed_finding(finding: &Finding, ctx: &Ctx, trash: &Path) -> Result<()> {
    apply_verified_finding("trash-empty", finding, ctx, |verified| {
        Ok(verified
            .grant_trashed_markers(trash)?
            .require_trash_entry(finding.trash_entry()))
    })
}

fn apply_verified_finding(
    operation: &str,
    finding: &Finding,
    ctx: &Ctx,
    grant: impl FnOnce(VerifiedTarget) -> Result<VerifiedTarget>,
) -> Result<()> {
    let (permanent, action) = match finding.action {
        Action::Trash => (false, "trash"),
        Action::Shred => (true, "shred"),
        _ => anyhow::bail!("refusing non-filesystem action at deletion sink"),
    };
    let target = finding
        .target()
        .ok_or_else(|| anyhow::anyhow!("filesystem finding missing internal target"))?;
    // A move to the Trash keeps the item's identity, so recording it lets a
    // later `trash-empty --only-devtrim` tell this item from everyone else's.
    // The record names only the object this finding approved: one read gives
    // both the identity the sink then enforces and the birth time journaled,
    // so an item swapped in before that read is never recorded as devtrim's.
    let trashed = (!permanent)
        .then(|| std::fs::symlink_metadata(target).ok())
        .flatten()
        .filter(|metadata| finding.identity() == Some(FileIdentity::from_std_metadata(metadata)))
        .and_then(|metadata| crate::journal::TrashedIdentity::from_metadata(&metadata));
    let attempt = crate::journal::begin(
        ctx,
        crate::journal::JournalRecord::filesystem_attempt(
            operation,
            action,
            target,
            finding.size_bytes,
        )
        .with_trashed_identity(trashed),
    )
    .with_context(|| format!("cannot write apply journal: {}", ctx.journal_path.display()))?;
    let result = crate::safety::validate_path_for_deletion(target, &ctx.home, &ctx.protect)
        .and_then(grant)
        .and_then(|verified| {
            let expected = finding
                .identity()
                .ok_or_else(|| anyhow::anyhow!("finding lacks preview identity"))?;
            remove_path(verified, permanent, expected)
        });
    let (result, changed) = match result {
        Ok(changed) => (Ok(()), changed),
        Err(error) => (Err(error), None),
    };
    attempt.finish_trashed(ctx, result, changed)
}

/// The Trash move devtrim uses: `NSFileManager.trashItemAtURL`, never Finder.
///
/// The crate's default asks Finder through AppleScript, which needs Automation
/// permission for whatever process runs devtrim (it failed with that
/// permission error on 2026-10-02) and queues behind Finder on a busy machine.
/// `NSFileManager` needs no extra permission. The cost is Finder's "Put Back":
/// the item is in the Trash but may not remember where it came from.
#[cfg(target_os = "macos")]
fn trash_context() -> trash::TrashContext {
    use trash::macos::{DeleteMethod, TrashContextExtMacos as _};

    let mut context = trash::TrashContext::new();
    context.set_delete_method(DeleteMethod::NsFileManager);
    context
}

#[cfg(not(target_os = "macos"))]
fn trash_context() -> trash::TrashContext {
    trash::TrashContext::new()
}

/// Validates one opened directory descriptor in the Trash ancestor chain:
/// an APFS or HFS+ volume that enforces ownership, no ACL `allow` (or unknown non-`deny`) entry,
/// directory type, owner current user or root, and writable by others only
/// when sticky and strictly above `parent` (in `parent` itself a `delete`
/// grant on the target outranks the sticky bit).
///
/// ACLs are checked on the exact same descriptor before mode bits: once no
/// ACL grants another account access, only the owner verified next can change
/// the directory's mode or ACL.
fn validate_trash_ancestor_fd(
    descriptor: &rustix::fd::OwnedFd,
    folder: &Path,
    is_parent: bool,
    path: &Path,
    uid: u32,
) -> Result<FileIdentity> {
    // Foundation resolves the path again in a decomposed spelling. APFS and
    // HFS+ look a name up whatever its normalization, so that spelling names
    // this same folder; on any other filesystem it can name a sibling, and the
    // target's own volume says nothing about the folders above it.
    #[cfg(target_os = "macos")]
    if !on_apple_fs(descriptor) {
        anyhow::bail!(
            "refusing Trash move for {}: {} is on a non-APFS/HFS filesystem; use --shred for descriptor-anchored permanent removal",
            path.display(),
            folder.display()
        );
    }
    if project::fd_ignores_ownership(descriptor, &folder.display().to_string())? {
        anyhow::bail!(
            "refusing Trash move for {}: the volume of {} ignores ownership",
            path.display(),
            folder.display()
        );
    }
    if apfs_size::fd_has_acl_allow(descriptor)
        .with_context(|| format!("cannot read the ACLs of {}", folder.display()))?
    {
        anyhow::bail!(
            "refusing Trash move for {}: an ACL lets another account change {}; use --shred for descriptor-anchored permanent removal",
            path.display(),
            folder.display()
        );
    }
    let stat = rustix::fs::fstat(descriptor)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot inspect {}", folder.display()))?;
    let file_type = rustix::fs::FileType::from_raw_mode(stat.st_mode);
    let mode_bits = u32::from(stat.st_mode);
    let others_write = mode_bits & 0o022 != 0;
    let sticky = mode_bits & 0o1000 != 0;
    let trusted = file_type == rustix::fs::FileType::Directory
        && (stat.st_uid == uid || stat.st_uid == 0)
        && (!others_write || (!is_parent && sticky));
    if !trusted {
        anyhow::bail!(
            "refusing Trash move for {}: another account could change {}; use --shred for descriptor-anchored permanent removal",
            path.display(),
            folder.display()
        );
    }
    Ok(FileIdentity::from_rustix_stat(&stat))
}

/// Refuses a Trash move unless no other account can change any folder from `/`
/// down to `parent`, and that exact chain resolves to `expected_parent`.
///
/// `NSFileManager` resolves `path` again after the parent-anchored identity
/// check, so an account able to rename or replace a folder above the target
/// could have a different object moved in between. Walking top-down from `/`
/// with `openat(..., O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)` validates volume
/// ownership, ACLs (`acl_get_fd_np`), and mode bits on each exact opened
/// directory descriptor, then re-verifies each directory's binding in its
/// already-validated parent via `statat(..., SYMLINK_NOFOLLOW)` so an account
/// holding a `delete` ACL under a sticky ancestor cannot swap directories
/// between checks. A same-user process can still race the move, which
/// SECURITY.md discloses.
fn refuse_shared_trash_ancestors(
    parent: &Path,
    expected_parent: FileIdentity,
    path: &Path,
) -> Result<()> {
    use std::path::Component;

    let mut components = parent.components();
    if !matches!(components.next(), Some(Component::RootDir)) {
        anyhow::bail!(
            "refusing Trash move for {}: parent path {} is not absolute",
            path.display(),
            parent.display()
        );
    }
    let mut segments = Vec::new();
    for component in components {
        match component {
            Component::Normal(segment) => segments.push(segment),
            _ => {
                anyhow::bail!(
                    "refusing Trash move for {}: parent path {} is not normalized",
                    path.display(),
                    parent.display()
                );
            }
        }
    }

    let uid = rustix::process::getuid().as_raw();
    let open_flags = rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::DIRECTORY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC;

    let mut current_path = PathBuf::from("/");
    let mut current_fd = rustix::fs::open(&current_path, open_flags, rustix::fs::Mode::empty())
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot open {} for Trash preflight", current_path.display()))?;
    let mut current_identity =
        validate_trash_ancestor_fd(&current_fd, &current_path, segments.is_empty(), path, uid)?;

    for (index, segment) in segments.iter().enumerate() {
        let is_parent = index + 1 == segments.len();
        current_path.push(segment);
        let next_fd =
            rustix::fs::openat(&current_fd, *segment, open_flags, rustix::fs::Mode::empty())
                .map_err(std::io::Error::from)
                .with_context(|| {
                    format!("cannot open {} for Trash preflight", current_path.display())
                })?;
        let next_identity =
            validate_trash_ancestor_fd(&next_fd, &current_path, is_parent, path, uid)?;
        let bound =
            rustix::fs::statat(&current_fd, *segment, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)
                .map_err(std::io::Error::from)
                .with_context(|| {
                    format!(
                        "cannot recheck {} for Trash preflight",
                        current_path.display()
                    )
                })?;
        if FileIdentity::from_rustix_stat(&bound) != next_identity {
            anyhow::bail!(
                "Trash ancestor changed during preflight: {}",
                current_path.display()
            );
        }
        current_fd = next_fd;
        current_identity = next_identity;
    }

    if current_identity != expected_parent {
        anyhow::bail!(
            "target parent changed during Trash preflight: {}",
            path.display()
        );
    }
    Ok(())
}

/// Explicit state machine for a quarantined directory undergoing permanent
/// removal: repairs made before the first deletion are tracked so a refusal
/// before any unlink/rmdir restores both permissions and the original name;
/// once deletion begins, the machine transitions irreversibly to `Removing`,
/// making post-deletion restoration unrepresentable.
enum QuarantineCleanup {
    Preparing {
        repaired: Vec<(cap_std::fs::Dir, PathBuf, rustix::fs::Mode)>,
    },
    Removing,
}

impl QuarantineCleanup {
    fn new() -> Self {
        Self::Preparing {
            repaired: Vec::new(),
        }
    }

    fn record_repair(
        &mut self,
        dir: &cap_std::fs::Dir,
        path: &Path,
        mode: rustix::fs::Mode,
    ) -> Result<()> {
        match self {
            Self::Preparing { repaired } => {
                repaired.push((dir.try_clone()?, path.to_path_buf(), mode));
                Ok(())
            }
            Self::Removing => Ok(()),
        }
    }

    fn mark_removal_started(&mut self) {
        *self = Self::Removing;
    }

    fn finish_or_restore(
        self,
        result: Result<()>,
        dir: &cap_std::fs::Dir,
        leaf: &Path,
        quarantine_name: &Path,
        quarantine_path: &Path,
        path: &Path,
    ) -> Result<()> {
        let Err(error) = result else {
            return Ok(());
        };
        let Self::Preparing { repaired } = self else {
            return Err(error);
        };
        // Rename the quarantined directory back while it still has owner write
        // permission (XNU on macOS 15 checks VWRITE on a moved directory), then
        // restore every repaired mode through its open descriptor.
        let restore_result =
            restore_quarantined_target(dir, leaf, quarantine_name, quarantine_path);
        let unrestored_modes = repaired
            .iter()
            .rev()
            .filter(|(dir, _, mode)| rustix::fs::fchmod(dir, *mode).is_err())
            .map(|(_, path, _)| path.display().to_string())
            .collect::<Vec<_>>();
        if let Err(restore_error) = restore_result {
            anyhow::bail!(
                "permanent deletion preparation refused {}; restore failed and nothing was deleted: {restore_error:#} (preparation error: {error:#})",
                quarantine_path.display()
            );
        }
        if !unrestored_modes.is_empty() {
            anyhow::bail!(
                "permanent deletion preparation refused {}; nothing was deleted and the name was restored, but the permissions of {} could not be restored (preparation error: {error:#})",
                path.display(),
                unrestored_modes.join(", ")
            );
        }
        Err(restored_error(
            &format!("permanent deletion preparation refused {}", path.display()),
            path,
            quarantine_path,
            &format!("{error:#}"),
        ))
    }
}

/// Removes the verified target. A move to the Trash returns when the entry it
/// left there last changed ([`crate::journal::EntryChanged`]), when that can
/// be read for it.
fn remove_path(
    target: VerifiedTarget,
    permanent: bool,
    expected: FileIdentity,
) -> Result<Option<crate::journal::EntryChanged>> {
    let target_trash_entry = target.required_trash_entry();
    let (path, markers) = target.into_parts();
    if !permanent && path.to_str().is_none() {
        anyhow::bail!(
            "refusing Trash move for non-UTF-8 path {}: macOS Trash re-encodes non-UTF-8 bytes; use --shred for descriptor-anchored permanent removal",
            path.display()
        );
    }
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("refusing target without parent: {}", path.display()))?;
    let leaf = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("refusing target without leaf: {}", path.display()))?;
    let leaf = Path::new(leaf);

    // Validation rejected symlinked ancestors. The open parent anchors identity
    // checks and permanent deletion; Trash remains the documented path-based
    // exception.
    let dir = cap_std::fs::Dir::open_ambient_dir(parent, cap_std::ambient_authority())
        .with_context(|| format!("cannot open target parent: {}", parent.display()))?;
    let actual = file_identity_at(&dir, leaf)
        .with_context(|| format!("cannot inspect deletion target: {}", path.display()))?;
    // Both modes hold the target to its parent's device, so a target that is
    // itself a mount point is refused before Trash or permanent removal.
    let parent_identity = file_identity_for_dir(&dir)
        .with_context(|| format!("cannot inspect target parent: {}", parent.display()))?;
    let deletion_device = checked_removal_root(actual, expected, parent_identity.dev, &path)?;
    if let Some(required) = target_trash_entry {
        let found = rustix::fs::statat(&dir, leaf, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)
            .ok()
            .and_then(|stat| entry_changed_of(&stat));
        if found != Some(required) {
            anyhow::bail!(
                "refusing {}: the Trash entry changed since it was matched to devtrim's move",
                path.display()
            );
        }
    }

    if !permanent {
        refuse_shared_trash_ancestors(parent, parent_identity, &path)?;
        let metadata = dir
            .symlink_metadata(leaf)
            .with_context(|| format!("cannot inspect deletion target: {}", path.display()))?;
        // Held across the move, so the entry it leaves is read by descriptor:
        // the Trash names it as it likes.
        let mut held: Option<rustix::fd::OwnedFd> = None;
        if metadata.is_file() {
            held = rustix::fs::openat(
                &dir,
                leaf,
                rustix::fs::OFlags::RDONLY
                    | rustix::fs::OFlags::NOFOLLOW
                    | rustix::fs::OFlags::NONBLOCK
                    | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::empty(),
            )
            .ok()
            .filter(|fd| {
                rustix::fs::fstat(fd)
                    .is_ok_and(|stat| FileIdentity::from_rustix_stat(&stat) == expected)
            });
        }
        if metadata.is_dir() {
            let target_dir = dir
                .open_dir(leaf)
                .with_context(|| format!("cannot open deletion target: {}", path.display()))?;
            let handle_identity = file_identity_for_dir(&target_dir)
                .with_context(|| format!("cannot inspect deletion target: {}", path.display()))?;
            if handle_identity != expected {
                anyhow::bail!(
                    "directory identity changed during Trash preflight: {}",
                    path.display()
                );
            }
            preflight_same_device_tree(&target_dir, deletion_device, &path, &markers)
                .context("Trash deletion preflight failed")?;
            held = Some(target_dir.into_std_file().into());
        }
        let final_identity = file_identity_at(&dir, leaf)
            .with_context(|| format!("cannot recheck deletion target: {}", path.display()))?;
        if final_identity != expected {
            anyhow::bail!(
                "target identity changed during Trash preflight: {}",
                path.display()
            );
        }
        // macOS Trash has no descriptor-relative API; a residual rename window
        // remains after this final parent-anchored identity check.
        trash_context().delete(&path)?;
        return Ok(held.as_ref().and_then(trash_entry_changed));
    }

    let quarantine_name = next_quarantine_name(&dir)?;
    let quarantine_path = parent.join(&quarantine_name);
    rename_no_replace(&dir, leaf, &quarantine_name)
        .with_context(|| format!("cannot quarantine deletion target: {}", path.display()))?;
    let quarantined =
        verify_quarantined_target(&dir, leaf, &quarantine_name, &quarantine_path, expected)?;
    if quarantined.is_dir() {
        // Bind the recursive deletion to the verified object itself: open the
        // quarantined directory, re-verify identity on the open handle, and
        // delete through that handle. Even a raced rename of the quarantine
        // name can no longer redirect the recursion to a different tree.
        let target_dir = match dir.open_dir(&quarantine_name) {
            Ok(target_dir) => target_dir,
            Err(error) => {
                if let Err(restore_error) =
                    restore_quarantined_target(&dir, leaf, &quarantine_name, &quarantine_path)
                {
                    anyhow::bail!(
                        "cannot open quarantined directory {}; restore failed and nothing was deleted: {restore_error:#} (open error: {error})",
                        quarantine_path.display()
                    );
                }
                return Err(restored_error(
                    &format!("cannot open {} in quarantine", path.display()),
                    &path,
                    &quarantine_path,
                    &error.to_string(),
                ));
            }
        };
        let mut cleanup = QuarantineCleanup::new();
        let removal_result = (|| -> Result<()> {
            let handle_identity = file_identity_for_dir(&target_dir).with_context(|| {
                format!(
                    "cannot verify quarantined directory handle: {}",
                    quarantine_path.display()
                )
            })?;
            if handle_identity != expected {
                anyhow::bail!("quarantined directory identity changed");
            }
            // One reading of the rules serves the preflight and the removal
            // walk, so both apply the same marker rule to this tree.
            let rules = MarkerRules::new(&markers, &target_dir);
            let writability = if markers.owned_permissions() {
                Writability::RepairOwned
            } else {
                Writability::Require
            };
            preflight_tree(
                &target_dir,
                deletion_device,
                &quarantine_path,
                rules,
                0,
                GitMarkerScope::Strict,
                writability,
            )
            .context("permanent deletion preflight failed")?;
            if let Some(mode) = make_removable(&target_dir, &quarantine_path, writability)? {
                cleanup.record_repair(&target_dir, &quarantine_path, mode)?;
            }
            struct RemovalFrame {
                dir: cap_std::fs::Dir,
                path: PathBuf,
                identity: FileIdentity,
                names: Vec<std::ffi::OsString>,
                next: usize,
                scope: GitMarkerScope,
            }
            enum RemovalStep {
                Continue,
                Descend(RemovalFrame),
                Finish,
            }

            let root_identity = file_identity_for_dir(&target_dir).with_context(|| {
                format!(
                    "cannot inspect open directory: {}",
                    quarantine_path.display()
                )
            })?;
            ensure_same_device(root_identity, deletion_device, &quarantine_path)?;
            let names = directory_entry_names(&target_dir, &quarantine_path)?;
            refuse_git_repository_root_names(
                &target_dir,
                &names,
                &quarantine_path,
                GitMarkerScope::Strict,
            )?;
            let mut frames = vec![RemovalFrame {
                dir: target_dir,
                path: quarantine_path.clone(),
                identity: root_identity,
                names,
                next: 0,
                scope: GitMarkerScope::Strict,
            }];
            loop {
                // A child of the last frame sits one level below it.
                let child_depth = frames.len();
                let step = {
                    let Some(frame) = frames.last_mut() else {
                        break;
                    };
                    if frame.next < frame.names.len() {
                        let name = frame.names[frame.next].clone();
                        frame.next += 1;
                        let child_path = frame.path.join(&name);
                        let metadata = frame.dir.symlink_metadata(&name).with_context(|| {
                            format!("cannot inspect entry: {}", child_path.display())
                        })?;
                        let entry_identity = file_identity_at(&frame.dir, Path::new(&name))
                            .with_context(|| {
                                format!("cannot inspect entry identity: {}", child_path.display())
                            })?;
                        ensure_same_device(entry_identity, deletion_device, &child_path)?;
                        if metadata.is_dir() {
                            let child = frame.dir.open_dir(&name).with_context(|| {
                                format!("cannot open directory: {}", child_path.display())
                            })?;
                            let opened_identity =
                                file_identity_for_dir(&child).with_context(|| {
                                    format!(
                                        "cannot inspect open directory: {}",
                                        child_path.display()
                                    )
                                })?;
                            ensure_same_device(opened_identity, deletion_device, &child_path)?;
                            if opened_identity != entry_identity {
                                anyhow::bail!(
                                    "directory identity changed during permanent deletion: {}",
                                    child_path.display()
                                );
                            }
                            let names = directory_entry_names(&child, &child_path)?;
                            let scope = git_marker_scope(rules, child_depth, &name);
                            refuse_git_repository_root_names(&child, &names, &child_path, scope)?;
                            if let Some(mode) = make_removable(&child, &child_path, writability)? {
                                cleanup.record_repair(&child, &child_path, mode)?;
                            }
                            RemovalStep::Descend(RemovalFrame {
                                dir: child,
                                path: child_path,
                                identity: opened_identity,
                                names,
                                next: 0,
                                scope,
                            })
                        } else {
                            let current_identity = file_identity_at(&frame.dir, Path::new(&name))
                                .with_context(|| {
                                format!("cannot recheck entry identity: {}", child_path.display())
                            })?;
                            ensure_same_device(current_identity, deletion_device, &child_path)?;
                            if current_identity != entry_identity {
                                anyhow::bail!(
                                    "entry identity changed during permanent deletion: {}",
                                    child_path.display()
                                );
                            }
                            frame.dir.remove_file(&name).with_context(|| {
                                format!("cannot delete entry: {}", child_path.display())
                            })?;
                            cleanup.mark_removal_started();
                            RemovalStep::Continue
                        }
                    } else {
                        refuse_git_repository_root_handle(&frame.dir, &frame.path, frame.scope)?;
                        let final_identity =
                            file_identity_for_dir(&frame.dir).with_context(|| {
                                format!("cannot recheck open directory: {}", frame.path.display())
                            })?;
                        ensure_same_device(final_identity, deletion_device, &frame.path)?;
                        if final_identity != frame.identity {
                            anyhow::bail!(
                                "directory identity changed during permanent deletion: {}",
                                frame.path.display()
                            );
                        }
                        RemovalStep::Finish
                    }
                };
                match step {
                    RemovalStep::Continue => {}
                    RemovalStep::Descend(frame) => frames.push(frame),
                    RemovalStep::Finish => {
                        let Some(frame) = frames.pop() else {
                            anyhow::bail!("deletion traversal stack unexpectedly empty");
                        };
                        frame.dir.remove_open_dir().with_context(|| {
                            format!("cannot delete open directory: {}", frame.path.display())
                        })?;
                        cleanup.mark_removal_started();
                    }
                }
            }
            Ok(())
        })();
        cleanup.finish_or_restore(
            removal_result,
            &dir,
            leaf,
            &quarantine_name,
            &quarantine_path,
            &path,
        )?;
    } else {
        // An unlink names an entry, not an object, so the final single-entry
        // removal is by the private, unpredictable quarantine name after
        // re-verification.
        dir.remove_file(&quarantine_name).with_context(|| {
            format!(
                "cannot delete quarantined entry: {}",
                quarantine_path.display()
            )
        })?;
    }
    // A permanent removal leaves no entry behind to recognize.
    Ok(None)
}

/// A rename that refuses an occupied destination atomically (`renameatx_np`
/// with `RENAME_EXCL`). `Dir::rename` replaces an existing destination, so a
/// check-then-rename would let a file recreated in the gap be overwritten —
/// and on restore that file is one no preview ever showed.
fn rename_no_replace(dir: &cap_std::fs::Dir, from: &Path, to: &Path) -> Result<()> {
    rustix::fs::renameat_with(dir, from, dir, to, rustix::fs::RenameFlags::NOREPLACE)
        .with_context(|| format!("cannot rename {} to {}", from.display(), to.display()))
}

fn file_identity_at(dir: &cap_std::fs::Dir, path: &Path) -> Result<FileIdentity> {
    let metadata = rustix::fs::statat(dir, path, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(FileIdentity::from_rustix_stat(&metadata))
}

/// When the entry a Trash move left last changed, read through the descriptor
/// held across the move: only for a folder or a singly linked file, and only
/// on APFS, whose times keep nanoseconds.
fn trash_entry_changed(fd: &rustix::fd::OwnedFd) -> Option<crate::journal::EntryChanged> {
    let stat = rustix::fs::fstat(fd).ok()?;
    entry_changed_of(&stat).filter(|_| on_apfs(fd))
}

/// The entry time of a folder or a singly linked file, as
/// [`crate::journal::EntryChanged::of`] reads it from metadata.
fn entry_changed_of(stat: &rustix::fs::Stat) -> Option<crate::journal::EntryChanged> {
    let kind = rustix::fs::FileType::from_raw_mode(stat.st_mode);
    let single = kind == rustix::fs::FileType::Directory
        || (kind == rustix::fs::FileType::RegularFile && stat.st_nlink == 1);
    single.then_some(crate::journal::EntryChanged {
        secs: stat.st_ctime,
        nanos: stat.st_ctime_nsec,
    })
}

fn is_apple_fs_name(name: &[u8]) -> bool {
    name == b"apfs" || name == b"hfs"
}

#[cfg(target_os = "macos")]
fn on_apple_fs(folder: impl rustix::fd::AsFd) -> bool {
    rustix::fs::fstatfs(folder).is_ok_and(|statfs| {
        let name = statfs
            .f_fstypename
            .iter()
            .take_while(|byte| **byte != 0)
            .map(|byte| *byte as u8)
            .collect::<Vec<_>>();
        is_apple_fs_name(&name)
    })
}

#[cfg(target_os = "macos")]
fn on_apfs(fd: &rustix::fd::OwnedFd) -> bool {
    rustix::fs::fstatfs(fd).is_ok_and(|statfs| {
        let name = statfs
            .f_fstypename
            .iter()
            .take_while(|byte| **byte != 0)
            .map(|byte| *byte as u8)
            .collect::<Vec<_>>();
        name == b"apfs"
    })
}

#[cfg(not(target_os = "macos"))]
fn on_apfs(_fd: &rustix::fd::OwnedFd) -> bool {
    false
}

fn file_identity_for_dir(dir: &cap_std::fs::Dir) -> Result<FileIdentity> {
    let metadata = rustix::fs::fstat(dir)?;
    Ok(FileIdentity::from_rustix_stat(&metadata))
}

fn ensure_same_device(identity: FileIdentity, expected_device: u64, path: &Path) -> Result<()> {
    if identity.dev != expected_device {
        anyhow::bail!(
            "refusing foreign filesystem device at {} (device {}, expected {})",
            path.display(),
            identity.dev,
            expected_device
        );
    }
    Ok(())
}

/// Root authorization is shared by Trash and permanent removal, before their
/// paths diverge. The target's own device cannot authorize a mount point.
fn checked_removal_root(
    actual: FileIdentity,
    expected: FileIdentity,
    parent_device: u64,
    path: &Path,
) -> Result<u64> {
    if actual != expected {
        anyhow::bail!("target identity changed after preview; refusing");
    }
    ensure_same_device(actual, parent_device, path)?;
    Ok(parent_device)
}

/// The Git-marker exceptions one deletion was granted, fixed for its tree.
#[derive(Clone, Copy, Debug)]
struct MarkerRules {
    /// uv's marker applies: it was granted, and the root carries a valid
    /// `CACHEDIR.TAG`.
    uv_exception: bool,
}

impl MarkerRules {
    /// Rules for the tree open at `dir`. Without uv's grant the tag is not even
    /// read.
    fn new(markers: &MarkerGrant, dir: &cap_std::fs::Dir) -> Self {
        Self {
            uv_exception: markers.uv() && has_cachedir_tag(dir),
        }
    }
}

/// Which Git markers a directory's own entries may carry.
///
/// uv writes an empty `.git` into its source-distribution bucket every time it
/// initialises a cache, so that packages built there never read Git metadata
/// from an enclosing repository (uv 0.9.24 `crates/uv-cache/src/lib.rs:439-449`).
/// Git rejects an empty gitfile as an invalid format, so that file marks no
/// repository or worktree — yet while it refused, no uv cache could ever be
/// removed. It is tolerated in exactly that shape and nowhere else: an empty
/// regular file spelled `.git`, in a bucket named `sdists-v<digits>` that is a
/// direct child of a deletion root carrying a valid `CACHEDIR.TAG`, and only
/// in a target granted it by holding uv's cache lock on that root, or by
/// `trash-empty` once the cache is in the Trash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GitMarkerScope {
    Strict,
    UvSourceDistributionBucket,
}

fn git_marker_scope(rules: MarkerRules, depth: usize, name: &OsStr) -> GitMarkerScope {
    let uv_bucket = name
        .as_bytes()
        .strip_prefix(b"sdists-v")
        .is_some_and(|version| !version.is_empty() && version.iter().all(u8::is_ascii_digit));
    if rules.uv_exception && depth == 1 && uv_bucket {
        GitMarkerScope::UvSourceDistributionBucket
    } else {
        GitMarkerScope::Strict
    }
}

/// Whether the deletion root is a cache directory by the CACHEDIR.TAG
/// convention. Opened without following links and without blocking, so a FIFO
/// or a symlink at the tag's name is simply not a tag. Only a deletion granted
/// uv's exception asks, and any failure to read the tag means "not tagged":
/// that can only withhold the exception, never refuse a target.
fn has_cachedir_tag(dir: &cap_std::fs::Dir) -> bool {
    use rustix::fs::{Mode, OFlags};
    use std::io::Read;

    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let Ok(descriptor) = rustix::fs::openat(dir, "CACHEDIR.TAG", flags, Mode::empty()) else {
        return false;
    };
    let mut file = std::fs::File::from(descriptor);
    if !file
        .metadata()
        .is_ok_and(|metadata| metadata.file_type().is_file())
    {
        return false;
    }
    let mut prefix = [0u8; artifacts::CACHEDIR_SIGNATURE.len()];
    file.read_exact(&mut prefix).is_ok() && &prefix == artifacts::CACHEDIR_SIGNATURE
}

fn is_uv_source_distribution_marker(dir: &cap_std::fs::Dir, name: &OsStr) -> Result<bool> {
    if name.as_bytes() != b".git" {
        return Ok(false);
    }
    let metadata = rustix::fs::statat(dir, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(
        rustix::fs::FileType::from_raw_mode(metadata.st_mode) == rustix::fs::FileType::RegularFile
            && metadata.st_size == 0,
    )
}

fn refuse_git_repository_root_handle(
    dir: &cap_std::fs::Dir,
    path: &Path,
    scope: GitMarkerScope,
) -> Result<()> {
    let names = directory_entry_names(dir, path)?;
    refuse_git_repository_root_names(dir, &names, path, scope)
}

fn refuse_git_repository_root_names(
    dir: &cap_std::fs::Dir,
    names: &[std::ffi::OsString],
    path: &Path,
    scope: GitMarkerScope,
) -> Result<()> {
    for name in names.iter().filter(|name| is_git_metadata_name(name)) {
        if scope == GitMarkerScope::UvSourceDistributionBucket
            && is_uv_source_distribution_marker(dir, name).with_context(|| {
                format!("cannot inspect Git marker: {}", path.join(name).display())
            })?
        {
            continue;
        }
        anyhow::bail!("refusing Git repository/worktree root: {}", path.display());
    }
    Ok(())
}

fn directory_entry_names(dir: &cap_std::fs::Dir, path: &Path) -> Result<Vec<std::ffi::OsString>> {
    dir.entries()
        .with_context(|| format!("cannot read directory: {}", path.display()))?
        .map(|entry| {
            entry
                .map(|entry| entry.file_name())
                .with_context(|| format!("cannot read directory entry under {}", path.display()))
        })
        .collect()
}

fn preflight_same_device_tree(
    dir: &cap_std::fs::Dir,
    expected_device: u64,
    path: &Path,
    markers: &MarkerGrant,
) -> Result<()> {
    preflight_tree(
        dir,
        expected_device,
        path,
        MarkerRules::new(markers, dir),
        0,
        GitMarkerScope::Strict,
        Writability::Ignore,
    )
}

fn preflight_tree(
    dir: &cap_std::fs::Dir,
    expected_device: u64,
    path: &Path,
    rules: MarkerRules,
    depth: usize,
    scope: GitMarkerScope,
    writability: Writability,
) -> Result<()> {
    let root_identity = file_identity_for_dir(dir)
        .with_context(|| format!("cannot inspect open directory: {}", path.display()))?;
    ensure_same_device(root_identity, expected_device, path)?;
    check_removable(dir, path, writability)?;
    let names = directory_entry_names(dir, path)?;
    refuse_git_repository_root_names(dir, &names, path, scope)?;

    for name in names {
        let child_path = path.join(&name);
        let metadata = dir
            .symlink_metadata(&name)
            .with_context(|| format!("cannot inspect entry: {}", child_path.display()))?;
        let entry_identity = file_identity_at(dir, Path::new(&name))
            .with_context(|| format!("cannot inspect entry identity: {}", child_path.display()))?;
        ensure_same_device(entry_identity, expected_device, &child_path)?;
        if metadata.is_dir() {
            let child = dir
                .open_dir(&name)
                .with_context(|| format!("cannot open directory: {}", child_path.display()))?;
            let opened_identity = file_identity_for_dir(&child).with_context(|| {
                format!("cannot inspect open directory: {}", child_path.display())
            })?;
            ensure_same_device(opened_identity, expected_device, &child_path)?;
            if opened_identity != entry_identity {
                anyhow::bail!(
                    "directory identity changed during deletion preflight: {}",
                    child_path.display()
                );
            }
            let child_depth = depth.saturating_add(1);
            preflight_tree(
                &child,
                expected_device,
                &child_path,
                rules,
                child_depth,
                git_marker_scope(rules, child_depth, &name),
                writability,
            )?;
        }
    }
    Ok(())
}

/// What a removal needs from each folder's permissions. Removing an entry
/// needs write and search permission on its folder; a tree with a folder that
/// lacks them would be refused part-way, after the files before it were gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Writability {
    /// A move to the Trash renames the root alone.
    Ignore,
    /// A permanent removal refuses such a tree whole, before removing anything.
    Require,
    /// A granted Trash purge gives a folder the current user owns its owner's
    /// write and search permission first ([`MarkerGrant::owned_permissions`]).
    RepairOwned,
}

fn removable_now(dir: &cap_std::fs::Dir, path: &Path) -> Result<bool> {
    match rustix::fs::accessat(
        dir,
        ".",
        rustix::fs::Access::WRITE_OK | rustix::fs::Access::EXEC_OK,
        rustix::fs::AtFlags::EACCESS,
    ) {
        Ok(()) => Ok(true),
        Err(rustix::io::Errno::ACCESS) => Ok(false),
        Err(error) => Err(std::io::Error::from(error))
            .with_context(|| format!("cannot check whether {} is writable", path.display())),
    }
}

fn owned_by_current_user(dir: &cap_std::fs::Dir, path: &Path) -> Result<bool> {
    let status = rustix::fs::fstat(dir)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot inspect the owner of {}", path.display()))?;
    Ok(status.st_uid == rustix::process::geteuid().as_raw())
}

fn check_removable(dir: &cap_std::fs::Dir, path: &Path, writability: Writability) -> Result<()> {
    if writability == Writability::Ignore || removable_now(dir, path)? {
        return Ok(());
    }
    if writability == Writability::RepairOwned && owned_by_current_user(dir, path)? {
        return Ok(());
    }
    let advice = if writability == Writability::RepairOwned {
        "it belongs to another user"
    } else {
        "move it to the Trash instead; `devtrim trash-empty` purges it there"
    };
    anyhow::bail!(
        "{} is not writable, so it cannot be removed permanently without changing its \
         permissions; {advice}",
        path.display()
    )
}

/// Under [`Writability::RepairOwned`], adds owner write and search permission
/// to a folder the preflight accepted, through its open handle, just before
/// its entries are removed.
fn make_removable(
    dir: &cap_std::fs::Dir,
    path: &Path,
    writability: Writability,
) -> Result<Option<rustix::fs::Mode>> {
    if writability != Writability::RepairOwned || removable_now(dir, path)? {
        return Ok(None);
    }
    if !owned_by_current_user(dir, path)? {
        anyhow::bail!(
            "{} is not writable and belongs to another user",
            path.display()
        );
    }
    let status = rustix::fs::fstat(dir)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot inspect {}", path.display()))?;
    let original = rustix::fs::Mode::from_raw_mode(status.st_mode & 0o7777);
    rustix::fs::fchmod(dir, original | rustix::fs::Mode::RWXU)
        .map_err(std::io::Error::from)
        .with_context(|| format!("cannot make {} writable for its removal", path.display()))?;
    Ok(Some(original))
}

fn next_quarantine_name(dir: &cap_std::fs::Dir) -> Result<PathBuf> {
    for _ in 0..128 {
        let attempt = QUARANTINE_ATTEMPT.fetch_add(1, Ordering::Relaxed);
        // RandomState carries process-random SipHash keys, making the name
        // unpredictable to a concurrent process without adding a dependency.
        let token = {
            use std::hash::{BuildHasher, Hasher};
            std::collections::hash_map::RandomState::new()
                .build_hasher()
                .finish()
        };
        let candidate = PathBuf::from(format!(
            ".devtrim-quarantine-{}-{token:016x}-{attempt}",
            std::process::id()
        ));
        match dir.symlink_metadata(&candidate) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(candidate),
            Ok(_) => continue,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "cannot inspect quarantine name candidate: {}",
                        candidate.display()
                    )
                });
            }
        }
    }
    anyhow::bail!("cannot allocate a private quarantine name")
}

fn verify_quarantined_target(
    dir: &cap_std::fs::Dir,
    leaf: &Path,
    quarantine_name: &Path,
    quarantine_path: &Path,
    expected: FileIdentity,
) -> Result<cap_std::fs::Metadata> {
    let original = quarantine_path.with_file_name(leaf);
    let metadata = match dir.symlink_metadata(quarantine_name) {
        Ok(metadata) => metadata,
        Err(error) => {
            if let Err(restore_error) =
                restore_quarantined_target(dir, leaf, quarantine_name, quarantine_path)
            {
                anyhow::bail!(
                    "cannot inspect quarantined target {}; restore failed and nothing was deleted: {restore_error:#}",
                    quarantine_path.display()
                );
            }
            return Err(restored_error(
                &format!("cannot inspect {} in quarantine", original.display()),
                &original,
                quarantine_path,
                &error.to_string(),
            ));
        }
    };
    let actual = match file_identity_at(dir, quarantine_name) {
        Ok(identity) => identity,
        Err(error) => {
            if let Err(restore_error) =
                restore_quarantined_target(dir, leaf, quarantine_name, quarantine_path)
            {
                anyhow::bail!(
                    "cannot inspect quarantined target identity {}; restore failed and nothing was deleted: {restore_error:#} (identity error: {error:#})",
                    quarantine_path.display()
                );
            }
            return Err(restored_error(
                &format!(
                    "cannot inspect the identity of {} in quarantine",
                    original.display()
                ),
                &original,
                quarantine_path,
                &format!("{error:#}"),
            ));
        }
    };
    if actual == expected {
        return Ok(metadata);
    }

    if let Err(restore_error) =
        restore_quarantined_target(dir, leaf, quarantine_name, quarantine_path)
    {
        anyhow::bail!(
            "target identity changed after quarantine; cannot restore {}; nothing was deleted: {restore_error:#}",
            quarantine_path.display()
        );
    }
    anyhow::bail!(
        "target identity changed after quarantine; restored {} to its name and refusing",
        original.display()
    )
}

/// A refusal raised after the entry went back to its own name. The private
/// quarantine name no longer exists, so a message naming it would point the
/// operator nowhere: the summary names the original path, and the same
/// substitution is made inside the underlying cause. A restore that failed
/// keeps the quarantine path instead, because the entry is still there.
fn restored_error(
    summary: &str,
    original: &Path,
    quarantine_path: &Path,
    cause: &str,
) -> anyhow::Error {
    let cause = cause.replace(
        &quarantine_path.display().to_string(),
        &original.display().to_string(),
    );
    anyhow::anyhow!("{summary}; entry was restored: {cause}")
}

fn restore_quarantined_target(
    dir: &cap_std::fs::Dir,
    leaf: &Path,
    quarantine_name: &Path,
    quarantine_path: &Path,
) -> Result<()> {
    match dir.symlink_metadata(leaf) {
        Ok(_) => anyhow::bail!(
            "cannot restore {} because the original name is occupied",
            quarantine_path.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| {
                format!(
                    "cannot verify the original name before restoring {}",
                    quarantine_path.display()
                )
            });
        }
    }
    rename_no_replace(dir, quarantine_name, leaf).with_context(|| {
        format!(
            "cannot restore quarantined target {}; nothing was deleted",
            quarantine_path.display()
        )
    })
}

pub(crate) fn trash_findings(ctx: &Ctx) -> Result<Vec<Finding>> {
    trash_findings_where(ctx, false, |_| true)
}

/// The Trash items devtrim itself moved there, for `trash-empty
/// --only-devtrim`: those whose identity matches one its journal recorded for
/// a move that succeeded. The Trash is shared with every other program and
/// session, and Finder renames what it moves at will, so the name proves
/// nothing; the identity does. The selection only narrows: an item no record
/// names stays, and a history that cannot be read whole refuses the command,
/// because the record that tells an item apart might be the one missed.
pub(crate) fn trash_findings_moved_by_devtrim(ctx: &Ctx) -> Result<Vec<Finding>> {
    use crate::journal::TrashedIdentity;

    // A complete read refuses a malformed line or an oversized snapshot rather
    // than skip it, so it never returns a history that could be missing the
    // record that tells an item apart.
    let history = crate::journal::read_complete_history(&ctx.journal_path)
        .context("cannot read the apply journal that records what devtrim moved to the Trash")?;
    let moved = history
        .entries
        .iter()
        .filter(|record| record.action == "trash" && record.status.as_deref() == Some("ok"))
        .filter_map(|record| record.identity.zip(record.trash_entry_changed))
        .collect::<std::collections::HashSet<_>>();
    let mut others = 0usize;
    // Object and move alike: the identity says which object devtrim moved, the
    // entry's unchanged status time that this entry is still that move's. An
    // older record, written before the time was kept, matches nothing.
    let findings = trash_findings_where(ctx, true, |metadata| {
        let ours = TrashedIdentity::from_metadata(metadata)
            .zip(crate::journal::EntryChanged::of(metadata))
            .is_some_and(|entry| moved.contains(&entry));
        if !ours {
            others = others.saturating_add(1);
        }
        ours
    })?;
    if others > 0 {
        ctx.diagnostic(
            "info",
            format!("leaving {others} Trash item(s) devtrim did not move there"),
        );
    }
    Ok(findings)
}

/// Direct Trash children `keep` accepts, judged before any is measured.
/// Each item is read once: `keep` judges that observation and the finding
/// carries its identity, so the sink removes only the object judged, never
/// one put at its name afterwards (Finder renames Trash items at will).
/// Direct Trash children `keep` accepts; with `pin_entry`, each finding also
/// carries the entry time it was judged by, which the sink rechecks.
fn trash_findings_where(
    ctx: &Ctx,
    pin_entry: bool,
    mut keep: impl FnMut(&std::fs::Metadata) -> bool,
) -> Result<Vec<Finding>> {
    let directory = crate::safety::validate_trash_root(&ctx.home)?;
    let mut entries = std::fs::read_dir(&directory)
        .and_then(|listing| listing.collect::<std::io::Result<Vec<_>>>())
        .with_context(|| format!("cannot list the Trash: {}", directory.display()))?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    let mut findings = Vec::with_capacity(entries.len());
    let mut unread = Vec::new();
    for entry in entries {
        if is_git_metadata_name(&entry.file_name()) {
            ctx.diagnostic(
                "warn",
                format!(
                    "skipping Git metadata Trash item: {}",
                    entry.path().display()
                ),
            );
            continue;
        }
        let path = entry.path();
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                unread.push(project::UnreadFolder::new(&path, &error.into()));
                continue;
            }
        };
        if !keep(&metadata) {
            continue;
        }
        // One item that cannot be measured (a folder left unreadable) offers
        // nothing and is named; the other items are unrelated to it.
        let size = match dir_measure(&path) {
            Ok(size) => size,
            Err(error) => {
                unread.push(project::UnreadFolder::new(&path, &error));
                continue;
            }
        };
        let finding = Finding::sized(
            format!("Trash item: {}", entry.file_name().to_string_lossy()),
            Some(path),
            size,
            "permanent purge; Finder recovery is no longer available afterward",
            9,
            Action::Shred,
        )
        .with_identity(FileIdentity::from_std_metadata(&metadata));
        let finding = match crate::journal::EntryChanged::of(&metadata).filter(|_| pin_entry) {
            Some(entry) => finding.with_trash_entry(entry),
            None => finding,
        };
        findings.push(finding);
    }
    if !unread.is_empty() {
        findings.push(project::unread_folders_finding("Trash items", &unread));
    }
    Ok(findings)
}

pub(crate) fn purge_trash(findings: &[Finding], ctx: &Ctx) -> Result<ApplyOutcome> {
    let directory = crate::safety::validate_trash_root(&ctx.home)?;
    let mut outcome = ApplyOutcome::new("trash-empty");
    for finding in findings {
        // An error entry for an item that could not be measured carries no
        // target and asks for nothing.
        if !finding.action.is_actionable() && finding.target().is_none() {
            continue;
        }
        let result = (|| -> Result<()> {
            if finding.action != Action::Shred {
                anyhow::bail!("refusing non-permanent Trash action");
            }
            let target = finding
                .target()
                .ok_or_else(|| anyhow::anyhow!("Trash finding missing internal target"))?;
            if target.parent() != Some(directory.as_path()) {
                anyhow::bail!("refusing target outside the previewed Trash root");
            }
            apply_trashed_finding(finding, ctx, &directory)
        })();
        // Trash items are unrelated to one another. One the sink refuses — a
        // trashed project that still holds its repository — must not keep every
        // item after it; each failure is recorded, so the run reports nonzero.
        if let Err(error) = result {
            outcome.fail(error);
            continue;
        }
        outcome.record(finding, format!("permanently deleted {}", finding.label));
    }
    Ok(outcome)
}

/// A test fixture under this checkout's `target/`, where apply tests can
/// mutate outside the protected system temporary directory. It is removed
/// when dropped, so a failing assertion unwinding through the test cannot
/// leave a stale repository behind for a later `purge` to find.
#[cfg(test)]
pub(crate) struct TestFixture(PathBuf);

#[cfg(test)]
impl TestFixture {
    pub(crate) fn new(name: &str) -> Self {
        let path = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("{name}-{}", std::process::id()));
        remove_test_path(&path);
        Self(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(test)]
impl Drop for TestFixture {
    fn drop(&mut self) {
        remove_test_path(&self.0);
    }
}

/// Eight MiB that APFS cannot compress, for clone fixtures.
#[cfg(test)]
pub(crate) const CLONED_FILE: u64 = 8 << 20;

/// Writes and syncs `CLONED_FILE` pseudo-random bytes at `path`.
#[cfg(test)]
pub(crate) fn write_incompressible(path: &Path) {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let data = (0..CLONED_FILE)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .collect::<Vec<_>>();
    std::fs::write(path, data).unwrap();
    std::fs::File::open(path).unwrap().sync_all().unwrap();
}

/// An APFS clone of `source` at `clone` (`cp -c`, `clonefile(2)`).
#[cfg(test)]
pub(crate) fn clone_file(source: &Path, clone: &Path) {
    let status = std::process::Command::new("/bin/cp")
        .arg("-c")
        .arg(source)
        .arg(clone)
        .status()
        .unwrap();
    assert!(status.success(), "cp -c failed");
}

/// A fixture directory this process cannot read, created with `mode` (`0o000`
/// refuses even a lookup inside it; `0o100` allows one but not a listing). It
/// asserts the denial took effect, so a test run with privileges that ignore
/// modes fails instead of passing without exercising anything, and restores
/// the mode when dropped so the fixture can still be removed.
#[cfg(test)]
pub(crate) struct Unreadable(PathBuf);

#[cfg(test)]
impl Unreadable {
    pub(crate) fn new(path: &Path, mode: u32) -> Self {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(path).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        assert!(
            std::fs::read_dir(path).is_err(),
            "fixture {} is still readable; run the tests without privileges that ignore file modes",
            path.display()
        );
        Self(path.to_path_buf())
    }
}

#[cfg(test)]
impl Drop for Unreadable {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755)).ok();
    }
}

#[cfg(test)]
pub(crate) fn remove_test_path(path: impl AsRef<Path>) {
    let path = path.as_ref();
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if metadata.is_dir() {
        std::fs::remove_dir_all(path).ok();
    } else {
        std::fs::remove_file(path).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// The Trash move resolves its path again after the identity check, so a
    /// folder above the target that another account could change refuses it.
    /// Only the helper is exercised: a sink test that passed would move a real
    /// item into the developer's Trash.
    #[test]
    fn trash_refuses_a_folder_above_another_account_could_change() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::process::Command;

        let fixture = TestFixture::new("devtrim-trash-ancestors");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let fixture_root = fixture.path().canonicalize().unwrap();
        let shared = fixture_root.join("shared");
        let parent = shared.join("parent");
        std::fs::create_dir_all(&parent).unwrap();
        let target = parent.join("item");
        let parent_id =
            FileIdentity::from_std_metadata(&std::fs::symlink_metadata(&parent).unwrap());
        let shared_id =
            FileIdentity::from_std_metadata(&std::fs::symlink_metadata(&shared).unwrap());
        let mode = |mode: u32| {
            std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let acl_on = |folder: &Path, args: &[&str]| {
            let status = Command::new("/bin/chmod")
                .args(args)
                .arg(folder)
                .status()
                .unwrap();
            assert!(status.success(), "chmod {args:?} failed");
        };
        // An ACL entry left by a failing assertion is cleared as it unwinds.
        struct ClearAcl(PathBuf);
        impl Drop for ClearAcl {
            fn drop(&mut self) {
                let _ = Command::new("/bin/chmod").arg("-N").arg(&self.0).status();
            }
        }
        let _clear_shared = ClearAcl(shared.clone());
        let _clear_parent = ClearAcl(parent.clone());

        mode(0o755);
        assert!(
            refuse_shared_trash_ancestors(&parent, parent_id, &target).is_ok(),
            "a chain only this user and root can change"
        );
        mode(0o777);
        let refused = refuse_shared_trash_ancestors(&parent, parent_id, &target);
        assert!(
            refused
                .as_ref()
                .is_err_and(|error| error.to_string().contains("another account could change")),
            "PV trash/ancestor-mode: a world-writable folder above the target: {refused:?}"
        );
        mode(0o1777);
        assert!(
            refuse_shared_trash_ancestors(&parent, parent_id, &target).is_ok(),
            "a sticky folder lets no account rename another's entry"
        );
        mode(0o755);
        // In the parent itself a `delete` grant on the target outranks the
        // sticky bit, so a shared parent is refused even when sticky.
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o1777)).unwrap();
        let refused = refuse_shared_trash_ancestors(&parent, parent_id, &target);
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            refused
                .as_ref()
                .is_err_and(|error| error.to_string().contains("another account could change")),
            "PV trash/parent-sticky: a shared sticky parent: {refused:?}"
        );
        acl_on(&shared, &["+a", "group:everyone deny delete"]);
        assert!(
            refuse_shared_trash_ancestors(&parent, parent_id, &target).is_ok(),
            "a deny entry only narrows access"
        );
        acl_on(
            &shared,
            &[
                "+a",
                "group:everyone allow add_file,add_subdirectory,delete_child",
            ],
        );
        assert!(
            refuse_shared_trash_ancestors(&parent, parent_id, &target).is_err(),
            "PV trash/ancestor-acl: an ACL above the target lets another account change it"
        );
        acl_on(&shared, &["-N"]);
        acl_on(&parent, &["+a", "group:everyone allow delete"]);
        assert!(
            refuse_shared_trash_ancestors(&parent, parent_id, &target).is_err(),
            "an ACL on the parent itself is refused"
        );
        acl_on(&parent, &["-N"]);
        assert!(
            refuse_shared_trash_ancestors(&parent, parent_id, &target).is_ok(),
            "ACL removed"
        );
        let mismatched = refuse_shared_trash_ancestors(&parent, shared_id, &target);
        assert!(
            mismatched
                .as_ref()
                .is_err_and(|error| error.to_string().contains("target parent changed")),
            "PV trash/parent-identity: a swapped parent identity must refuse: {mismatched:?}"
        );
        let linked = fixture_root.join("linked-shared");
        symlink(&shared, &linked).unwrap();
        let via_link = linked.join("parent");
        assert!(
            refuse_shared_trash_ancestors(&via_link, parent_id, &via_link.join("item")).is_err(),
            "a symlinked ancestor must refuse"
        );
        // Descriptor-based ACL inspection handles a newline in a folder name
        // without parsing text output.
        let lined = fixture_root.join("new\nline");
        std::fs::create_dir(&lined).unwrap();
        let _clear_lined = ClearAcl(lined.clone());
        let lined_id = FileIdentity::from_std_metadata(&std::fs::symlink_metadata(&lined).unwrap());
        assert!(
            refuse_shared_trash_ancestors(&lined, lined_id, &lined.join("item")).is_ok(),
            "clean folder with newline in name"
        );
        acl_on(&lined, &["+a", "group:everyone allow add_file"]);
        assert!(
            refuse_shared_trash_ancestors(&lined, lined_id, &lined.join("item")).is_err(),
            "newline-named folder with allow ACL must still refuse"
        );
    }

    /// `clean <target>` reaches exactly the categories `scan` runs, each under
    /// the name the CLI parses, so a category added to one list and not the
    /// other, or spelled two ways, fails here.
    #[test]
    fn every_cli_target_is_one_registered_category_under_its_cli_name() {
        use clap::ValueEnum as _;

        let mut from_targets = Vec::new();
        for target in crate::cli::Target::value_variants() {
            let parsed = target.to_possible_value().unwrap();
            assert_eq!(for_target(*target).name(), parsed.get_name());
            assert_eq!(target.as_str(), parsed.get_name());
            from_targets.push(target.as_str());
        }
        let registered = all().iter().map(|op| op.name()).collect::<Vec<_>>();
        assert_eq!(from_targets, registered);
    }

    /// Finder's AppleScript path failed on 2026-10-02 for lack of Automation
    /// permission and is slow on a loaded machine. Moving a real item would put
    /// it in the developer's actual Trash, whatever `HOME` says, so this pins
    /// the method the sink hands to the crate; the move itself stays unproven
    /// here, as Finder's was.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_trash_move_uses_nsfilemanager_never_finder() {
        use trash::macos::{DeleteMethod, TrashContextExtMacos as _};

        assert!(
            matches!(
                trash::TrashContext::new().delete_method(),
                DeleteMethod::Finder
            ),
            "control: the crate default is the Finder method this replaces"
        );
        assert!(
            matches!(trash_context().delete_method(), DeleteMethod::NsFileManager),
            "PV sink/trash-no-finder: the Trash move still goes through Finder"
        );
    }

    #[test]
    fn journal_sync_failure_blocks_filesystem_mutation() {
        let fixture = TestFixture::new("devtrim-journal-sync-fault");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let home = root.canonicalize().unwrap();
        let target = home.join("dev/cache-item");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "keep").unwrap();
        let finding = Finding::new("caches", Some(target.clone()), 4, "test", 9, Action::Shred);
        let ctx = context(home.clone());

        let error = {
            let _fault = crate::journal::inject_next_write_fault(
                crate::journal::WriteFault::SyncDataIoError,
            );
            apply_filesystem_finding("caches", &finding, &ctx)
        };
        assert!(
            error.is_err(),
            "PV journal/sync-before-mutate: sync_data failure did not refuse mutation"
        );
        assert!(
            target.exists(),
            "PV journal/sync-before-mutate: target was removed after sync_data failed"
        );

        // Positive control: once sync_data succeeds, shred completes and journals attempt+result.
        apply_filesystem_finding("caches", &finding, &ctx).unwrap();
        assert!(!target.exists());
        let records: Vec<serde_json::Value> = std::fs::read_to_string(&ctx.journal_path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(records.iter().any(|record| record["phase"] == "attempt"));
        assert!(records.iter().any(|record| record["phase"] == "result"));
    }

    #[test]
    fn journal_enospc_partial_write_blocks_mutation_and_recovers_cleanly() {
        let fixture = TestFixture::new("devtrim-journal-enospc-fault");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let home = root.canonicalize().unwrap();
        let target = home.join("dev/cache-item");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "keep").unwrap();
        let finding = Finding::new("caches", Some(target.clone()), 4, "test", 9, Action::Shred);
        let ctx = context(home.clone());

        let error = {
            let _fault = crate::journal::inject_next_write_fault(
                crate::journal::WriteFault::PartialWriteEnospc(16),
            );
            apply_filesystem_finding("caches", &finding, &ctx)
        };
        assert!(
            error.is_err(),
            "PV journal/enospc-write-ahead: ENOSPC partial write did not refuse mutation"
        );
        assert!(
            target.exists(),
            "PV journal/enospc-write-ahead: target was removed despite ENOSPC journal failure"
        );
        let torn = std::fs::read(&ctx.journal_path).unwrap();
        assert_eq!(torn.len(), 16);
        assert!(!torn.ends_with(b"\n"));

        apply_filesystem_finding("caches", &finding, &ctx).unwrap();
        assert!(!target.exists());
        let content = std::fs::read_to_string(&ctx.journal_path).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(
            lines.len(),
            3,
            "PV journal/torn-tail-newline: recovery fused record onto torn tail: {content:?}"
        );
        assert_eq!(lines[0].len(), 16);
        assert!(serde_json::from_str::<serde_json::Value>(lines[1]).is_ok());
        assert!(serde_json::from_str::<serde_json::Value>(lines[2]).is_ok());

        let journal_path = &ctx.journal_path;
        let history = crate::journal::read_history(journal_path, 20).unwrap();
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].status.as_deref(), Some("ok"));
        assert_eq!(history.errors.len(), 1);
        assert!(
            crate::journal::read_complete_history(journal_path).is_err(),
            "incomplete/torn history must fail closed for complete-history readers"
        );
    }

    /// A tool that hangs is not a tool that is absent: only `NotFound` may
    /// become "not installed", so `docker` or `xcrun` timing out must fail its
    /// category instead of reading as a clean machine.
    #[test]
    fn a_command_that_outlives_its_limit_is_an_error_not_an_absent_tool() {
        let absent = optional_command_stdout(
            std::process::Command::new("/nonexistent/devtrim-no-such-program")
                .output_within(std::time::Duration::from_millis(400)),
            "`docker version`",
        )
        .unwrap();
        assert_eq!(absent, None, "control: a missing program is absent");

        let result = optional_command_stdout(
            std::process::Command::new("/bin/sleep")
                .arg("10")
                .output_within(std::time::Duration::from_millis(400)),
            "`docker version`",
        );
        let message = format!("{:#}", result.unwrap_err());
        assert!(message.contains("`docker version`"), "{message}");
        assert!(
            message.contains("/bin/sleep timed out after 400ms"),
            "{message}"
        );
    }
    use std::path::PathBuf;
    use std::process::Command;

    fn context(home: PathBuf) -> Ctx {
        Ctx {
            roots: vec![],
            ..Ctx::for_test(home)
        }
    }

    /// A preview never offers what the sink refuses as protected: a target in
    /// a built-in protected folder is dropped at preview like a configured one.
    #[test]
    fn a_built_in_protected_target_is_never_previewed() {
        let home = PathBuf::from("/Users/example");
        let ctx = context(home.clone());
        let mut findings = [
            "/Volumes/External/dev/node_modules",
            "/Users/example/dev/node_modules",
        ]
        .into_iter()
        .map(|path| {
            Finding::new(
                "node_modules",
                Some(PathBuf::from(path)),
                1,
                "test",
                5,
                Action::Trash,
            )
        })
        .collect::<Vec<_>>();
        filter_protected_findings(&mut findings, &ctx);
        let kept = findings
            .iter()
            .filter_map(Finding::target)
            .collect::<Vec<_>>();
        assert_eq!(
            kept,
            vec![Path::new("/Users/example/dev/node_modules")],
            "PV protect/built-in-preview: a protected target was previewed"
        );
        assert!(
            ctx.take_diagnostics()
                .iter()
                .any(|line| line.contains("/Volumes/External")),
            "the dropped target is named"
        );
    }

    #[test]
    fn permanent_sink_quarantines_and_deletes_a_verified_normal_path() {
        let fixture = crate::ops::TestFixture::new("devtrim-normal");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("dev/node_modules/nested")).unwrap();
        std::fs::write(home.join("dev/node_modules/nested/payload"), "delete").unwrap();
        std::fs::create_dir_all(home.join("dev/outside")).unwrap();
        std::fs::write(home.join("dev/outside/sentinel"), "keep").unwrap();
        symlink(home.join("dev/outside"), home.join("dev/node_modules/link")).unwrap();
        let home = home.canonicalize().unwrap();
        let target = home.join("dev/node_modules");
        let finding = Finding::new(
            "node_modules",
            Some(target.clone()),
            0,
            "test",
            9,
            Action::Shred,
        );
        apply_filesystem_finding("test", &finding, &context(home.clone())).unwrap();
        assert!(!target.exists());
        assert_eq!(
            std::fs::read_to_string(home.join("dev/outside/sentinel")).unwrap(),
            "keep"
        );
        assert!(std::fs::read_dir(home.join("dev")).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".devtrim-quarantine-")
        }));
        let records = std::fs::read_to_string(home.join("journal.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(records[0]["action"], "shred");
        assert_eq!(records[1]["status"], "ok");
        std::fs::remove_dir_all(home).ok();
    }

    const UV_CACHEDIR_TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n\
        # This file is a cache directory tag created by uv.\n\
        # For information about cache directory tags see https://bford.info/cachedir/\n";

    /// A cache laid out the way uv 0.9.24 initialises one: `CACHEDIR.TAG` at the
    /// root and an empty `.git` in the source-distribution bucket
    /// (`crates/uv-cache/src/lib.rs:439-449`), beside ordinary cache content.
    fn uv_cache_fixture(root: &Path) {
        std::fs::create_dir_all(root.join("sdists-v9/pypi/example/1.0.0")).unwrap();
        std::fs::create_dir_all(root.join("archive-v0/abc123")).unwrap();
        std::fs::write(root.join("CACHEDIR.TAG"), UV_CACHEDIR_TAG).unwrap();
        std::fs::write(root.join(".gitignore"), "*\n").unwrap();
        std::fs::write(root.join("sdists-v9/.gitignore"), "").unwrap();
        std::fs::write(root.join("sdists-v9/.git"), "").unwrap();
        std::fs::write(
            root.join("sdists-v9/pypi/example/1.0.0/setup.py"),
            "setup()\n",
        )
        .unwrap();
        std::fs::write(root.join("archive-v0/abc123/module.py"), "pass\n").unwrap();
    }

    fn sink_test_home(name: &str) -> (TestFixture, PathBuf) {
        let fixture = crate::ops::TestFixture::new(&format!("devtrim-{name}"));
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        (fixture, home)
    }

    /// The Trash preflight of a target no category granted a marker.
    fn trash_preflight(target: &Path) -> Result<()> {
        let dir = cap_std::fs::Dir::open_ambient_dir(target, cap_std::ambient_authority())?;
        let device = file_identity_for_dir(&dir)?.dev;
        preflight_same_device_tree(&dir, device, target, &MarkerGrant::default())
    }

    /// The Trash preflight of a target granted uv's marker exception, as the
    /// `caches` category grants it while holding uv's lock.
    fn trash_preflight_granted(target: &Path) -> Result<()> {
        let lock = crate::safety::lock_uv_cache(target)?;
        let home = target
            .parent()
            .ok_or_else(|| anyhow::anyhow!("fixture has no parent"))?;
        let (_, grant) = crate::safety::validate_path_for_deletion(target, home, &[])?
            .grant_uv_marker(&lock)?
            .into_parts();
        let dir = cap_std::fs::Dir::open_ambient_dir(target, cap_std::ambient_authority())?;
        let device = file_identity_for_dir(&dir)?.dev;
        preflight_same_device_tree(&dir, device, target, &grant)
    }

    fn shred(home: &Path, target: &Path) -> Result<()> {
        let finding = Finding::new(
            "cache",
            Some(target.to_path_buf()),
            0,
            "test",
            9,
            Action::Shred,
        );
        let expected = finding
            .identity()
            .ok_or_else(|| anyhow::anyhow!("fixture has no identity"))?;
        let verified = crate::safety::validate_path_for_deletion(target, home, &[])?;
        remove_path(verified, true, expected).map(drop)
    }

    /// Permanent deletion with uv's marker exception granted by the real lock.
    fn shred_with_uv_lock(home: &Path, target: &Path) -> Result<()> {
        let lock = crate::safety::lock_uv_cache(target)?;
        let finding = Finding::new(
            "cache",
            Some(target.to_path_buf()),
            0,
            "test",
            9,
            Action::Shred,
        );
        let expected = finding
            .identity()
            .ok_or_else(|| anyhow::anyhow!("fixture has no identity"))?;
        let verified =
            crate::safety::validate_path_for_deletion(target, home, &[])?.grant_uv_marker(&lock)?;
        remove_path(verified, true, expected).map(drop)
    }

    /// uv writes that empty `.git` on every cache initialisation, so while every
    /// nested `.git` refused, no uv cache could ever be removed — neither by
    /// `clean caches` nor by a later `trash-empty` of the same tree.
    #[test]
    fn deletion_accepts_the_empty_git_marker_uv_writes_into_its_cache() {
        let (_fixture, home) = sink_test_home("uv-marker-accepted");
        let target = home.join("uv");
        uv_cache_fixture(&target);

        trash_preflight_granted(&target).expect("Trash preflight must accept uv's own marker");
        shred_with_uv_lock(&home, &target).expect("permanent deletion must accept uv's own marker");

        assert!(!target.exists());
        remove_test_path(home);
    }

    /// uv's marker is tolerated only where uv's lock is held. A tagged uv cache
    /// reached any other way — a repository-local `UV_CACHE_DIR` that
    /// `artifacts` offers by its CACHEDIR.TAG — keeps the refusal, so no path
    /// can remove a uv cache under a running uv.
    #[test]
    fn a_uv_cache_without_uv_s_lock_keeps_its_marker_refused() {
        let (_fixture, home) = sink_test_home("uv-marker-ungranted");
        let target = home.join("dev/project/.uv-cache");
        uv_cache_fixture(&target);

        let trash = trash_preflight(&target).expect_err("PV sink/uv-marker-grant: Trash");
        let permanent = shred(&home, &target).expect_err("PV sink/uv-marker-grant: permanent");

        for error in [trash, permanent] {
            assert!(
                format!("{error:#}").contains("Git repository/worktree root"),
                "PV sink/uv-marker-grant: {error:#}"
            );
        }
        assert!(target.join("sdists-v9/.git").exists());
        remove_test_path(home);
    }

    /// Holding uv's lock on one cache grants nothing on another: the grant is
    /// bound to the exact root the lock was taken on.
    #[test]
    fn a_uv_lock_grants_only_its_own_root() {
        let (_fixture, home) = sink_test_home("uv-grant-root");
        let locked = home.join("uv");
        let other = home.join("other-uv");
        uv_cache_fixture(&locked);
        uv_cache_fixture(&other);
        let lock = crate::safety::lock_uv_cache(&locked).unwrap();

        let refused = crate::safety::validate_path_for_deletion(&other, &home, &[])
            .unwrap()
            .grant_uv_marker(&lock)
            .expect_err("PV sink/uv-grant-root: a lock on one cache granted another");

        assert!(
            format!("{refused:#}").contains("refusing uv marker grant"),
            "{refused:#}"
        );
        remove_test_path(home);
    }

    /// The tag is read for every granted directory deletion, so a tag that cannot be
    /// read may only withhold uv's exception — never refuse an ordinary target
    /// that had no reason to consult it.
    #[test]
    fn an_unreadable_cachedir_tag_only_withholds_the_uv_exception() {
        use std::os::unix::fs::PermissionsExt;

        let (_fixture, home) = sink_test_home("uv-tag-unreadable");
        let plain = home.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("CACHEDIR.TAG"), UV_CACHEDIR_TAG).unwrap();
        std::fs::write(plain.join("entry"), "x").unwrap();
        let uv = home.join("uv");
        uv_cache_fixture(&uv);
        for root in [&plain, &uv] {
            std::fs::set_permissions(
                root.join("CACHEDIR.TAG"),
                std::fs::Permissions::from_mode(0o000),
            )
            .unwrap();
        }

        trash_preflight_granted(&plain)
            .expect("an unreadable tag must not refuse an ordinary target");
        shred_with_uv_lock(&home, &plain)
            .expect("an unreadable tag must not refuse an ordinary target");
        assert!(!plain.exists());
        let refused = shred_with_uv_lock(&home, &uv).unwrap_err();
        assert!(
            format!("{refused:#}").contains("Git repository/worktree root"),
            "{refused:#}"
        );
        std::fs::set_permissions(
            uv.join("CACHEDIR.TAG"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        remove_test_path(home);
    }

    /// Everything short of uv's exact shape is still a repository marker, on both
    /// the Trash preflight and the permanent removal walk.
    #[test]
    fn only_the_exact_uv_marker_shape_is_tolerated() {
        type Plant = fn(&Path);
        let cases: &[(&str, Plant)] = &[
            ("PV sink/uv-marker-nonempty", |root| {
                std::fs::write(
                    root.join("sdists-v9/.git"),
                    "gitdir: ../repository/.git/worktrees/example\n",
                )
                .unwrap();
            }),
            ("PV sink/uv-marker-case", |root| {
                std::fs::remove_file(root.join("sdists-v9/.git")).unwrap();
                std::fs::write(root.join("sdists-v9/.GIT"), "").unwrap();
            }),
            ("PV sink/uv-marker-directory", |root| {
                std::fs::remove_file(root.join("sdists-v9/.git")).unwrap();
                std::fs::create_dir(root.join("sdists-v9/.git")).unwrap();
            }),
            ("PV sink/uv-marker-symlink", |root| {
                std::fs::remove_file(root.join("sdists-v9/.git")).unwrap();
                std::fs::write(root.join("sdists-v9/empty"), "").unwrap();
                symlink("empty", root.join("sdists-v9/.git")).unwrap();
            }),
            // Zero bytes like uv's own, but not a regular file: on APFS a
            // directory or symlink already fails the size test, so only this
            // shape proves the file-type test on its own.
            ("PV sink/uv-marker-special-file", |root| {
                std::fs::remove_file(root.join("sdists-v9/.git")).unwrap();
                let status = Command::new("mkfifo")
                    .arg(root.join("sdists-v9/.git"))
                    .status()
                    .unwrap();
                assert!(status.success());
            }),
            ("PV sink/uv-marker-untagged", |root| {
                std::fs::remove_file(root.join("CACHEDIR.TAG")).unwrap();
            }),
            ("PV sink/uv-marker-bad-tag", |root| {
                std::fs::write(
                    root.join("CACHEDIR.TAG"),
                    "Signature: 00000000000000000000000000000000\n",
                )
                .unwrap();
            }),
            // Named like the bucket but a level too deep: only the depth check
            // tells it apart from the one uv writes.
            ("PV sink/uv-marker-depth", |root| {
                std::fs::create_dir_all(root.join("sdists-v9/pypi/sdists-v1")).unwrap();
                std::fs::write(root.join("sdists-v9/pypi/sdists-v1/.git"), "").unwrap();
            }),
            ("PV sink/uv-marker-other-bucket", |root| {
                std::fs::write(root.join("archive-v0/.git"), "").unwrap();
            }),
            ("PV sink/uv-marker-bucket-spelling", |root| {
                std::fs::rename(root.join("sdists-v9"), root.join("sdists-vX")).unwrap();
            }),
        ];
        for (marker, plant) in cases {
            let (_fixture, home) = sink_test_home("uv-marker-refused");
            let target = home.join("uv");
            uv_cache_fixture(&target);
            plant(&target);
            let sentinel = target.join("archive-v0/abc123/module.py");

            // Granted, so only the shape checks can refuse.
            let trash = trash_preflight_granted(&target);
            let shredded = shred_with_uv_lock(&home, &target);

            for (path, result) in [
                ("Trash preflight", &trash),
                ("permanent deletion", &shredded),
            ] {
                assert!(
                    result.as_ref().is_err_and(
                        |error| format!("{error:#}").contains("Git repository/worktree root")
                    ),
                    "{marker}: {path} accepted a marker outside uv's exact shape: {result:?}"
                );
            }
            assert!(
                sentinel.exists(),
                "{marker}: cache content was removed despite the refusal"
            );
            remove_test_path(home);
        }
    }

    /// `trash-empty --only-devtrim` purges what devtrim itself moved to the
    /// Trash, recognized by the identity its journal recorded, under whatever
    /// name Finder gave it; everyone else's items stay, even one carrying the
    /// name devtrim's item had. A failed move and an item that is gone count
    /// for nothing.
    #[test]
    fn only_items_devtrim_moved_to_the_trash_are_offered() {
        use crate::journal::{EntryChanged, JournalRecord, TrashedIdentity, begin};

        let (_fixture, home) = sink_test_home("only-devtrim");
        let trash = home.join(".Trash");
        let ours = trash.join("cache 12.09.42");
        let foreign = trash.join("cache");
        let retrashed = trash.join("restored and trashed again");
        let older = trash.join("moved before 0.17.1");
        for item in [&ours, &foreign, &retrashed, &older] {
            std::fs::create_dir_all(item).unwrap();
            std::fs::write(item.join("file"), "x").unwrap();
        }
        // A file devtrim moved while another name of it sat in the Trash: the
        // two share the object and its status time.
        let linked = trash.join("linked.dmg");
        std::fs::write(&linked, "x").unwrap();
        std::fs::hard_link(&linked, trash.join("linked copy.dmg")).unwrap();
        let gone = home.join("gone");
        std::fs::create_dir_all(&gone).unwrap();
        let gone_identity = TrashedIdentity::of(&gone);
        std::fs::remove_dir(&gone).unwrap();
        let changed = |path: &Path| {
            let metadata = std::fs::symlink_metadata(path).unwrap();
            EntryChanged::of(&metadata).or(Some(EntryChanged {
                secs: std::os::unix::fs::MetadataExt::ctime(&metadata),
                nanos: std::os::unix::fs::MetadataExt::ctime_nsec(&metadata),
            }))
        };
        let ctx = context(home.clone());
        let record =
            |identity: Option<TrashedIdentity>, entry: Option<EntryChanged>, succeeded: bool| {
                let attempt = begin(
                    &ctx,
                    JournalRecord::filesystem_attempt("caches", "trash", Path::new("/x/cache"), 1)
                        .with_trashed_identity(identity),
                )
                .unwrap();
                let result = if succeeded {
                    Ok(())
                } else {
                    Err(anyhow::anyhow!("refused"))
                };
                let _ = attempt.finish_trashed(&ctx, result, entry);
            };
        record(TrashedIdentity::of(&ours), changed(&ours), true);
        record(gone_identity, changed(&trash), true);
        record(TrashedIdentity::of(&foreign), changed(&foreign), false);
        record(TrashedIdentity::of(&linked), changed(&linked), true);
        record(TrashedIdentity::of(&older), None, true);
        // Recorded by its move, then restored and trashed again by someone
        // else: the object is the same, the entry is not that move's.
        record(TrashedIdentity::of(&retrashed), changed(&retrashed), true);
        let restored = home.join("restored");
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::rename(&retrashed, &restored).unwrap();
        std::fs::rename(&restored, &retrashed).unwrap();
        // A time offered with no identity, or with a failed move, is dropped
        // rather than written into a record the reader would refuse.
        record(None, changed(&foreign), true);

        let findings = trash_findings_moved_by_devtrim(&ctx);
        assert!(
            findings.is_ok(),
            "PV trash/entry-time-record: the writer left a record the reader refuses: {:?}",
            findings.as_ref().err()
        );
        let findings = findings.unwrap();
        let offered = findings
            .iter()
            .filter_map(Finding::target)
            .collect::<Vec<_>>();

        assert!(
            !offered.contains(&foreign.as_path()),
            "PV trash/only-devtrim-identity: an item devtrim did not move was offered"
        );
        assert!(
            !offered.contains(&retrashed.as_path()),
            "PV trash/move-provenance: an entry trashed again after devtrim's move was offered"
        );
        assert!(
            !offered.contains(&linked.as_path()),
            "PV trash/single-link: a file sharing its status time with another name was offered"
        );
        assert_eq!(
            offered,
            vec![ours.as_path()],
            "only the entry devtrim's own move left may be offered"
        );
        assert!(
            ctx.take_diagnostics()
                .iter()
                .any(|message| message.contains("5 Trash item(s) devtrim did not move there")),
            "the items left in place must be counted"
        );

        // A history read only in part refuses, though `ours` still matches.
        let mut journal = std::fs::read_to_string(&ctx.journal_path).unwrap();
        journal.push_str("{not json\n");
        std::fs::write(&ctx.journal_path, journal).unwrap();
        let refused = trash_findings_moved_by_devtrim(&ctx);
        assert!(
            refused.is_err(),
            "PV trash/incomplete-history: a partly read history still offered {:?}",
            refused.map(|findings| findings.len())
        );
        remove_test_path(home);
    }

    /// A narrowed purge acts only on the entry it matched: one restored and
    /// trashed again between the preview and the apply is the same object but
    /// not devtrim's move, so the sink refuses it and leaves it; an entry left
    /// alone meanwhile is removed.
    #[test]
    fn a_trash_entry_moved_again_after_the_preview_is_refused_at_apply() {
        use crate::journal::{EntryChanged, JournalRecord, TrashedIdentity, begin};

        let (_fixture, home) = sink_test_home("only-devtrim-apply");
        let trash = home.join(".Trash");
        let kept = trash.join("left alone");
        let moved = trash.join("moved again");
        for item in [&kept, &moved] {
            std::fs::create_dir_all(item).unwrap();
            std::fs::write(item.join("file"), "x").unwrap();
        }
        let ctx = context(home.clone());
        for item in [&kept, &moved] {
            let metadata = std::fs::symlink_metadata(item).unwrap();
            let attempt = begin(
                &ctx,
                JournalRecord::filesystem_attempt("caches", "trash", Path::new("/x/cache"), 1)
                    .with_trashed_identity(TrashedIdentity::of(item)),
            )
            .unwrap();
            attempt
                .finish_trashed(&ctx, Ok(()), EntryChanged::of(&metadata))
                .unwrap();
        }
        let findings = trash_findings_moved_by_devtrim(&ctx).unwrap();
        assert_eq!(findings.len(), 2, "both entries are devtrim's at preview");

        std::thread::sleep(std::time::Duration::from_millis(20));
        let restored = home.join("restored");
        std::fs::rename(&moved, &restored).unwrap();
        std::fs::rename(&restored, &moved).unwrap();

        for finding in &findings {
            let result = apply_trashed_finding(finding, &ctx, &trash);
            if finding.target() == Some(moved.as_path()) {
                assert!(
                    result.is_err() && moved.join("file").exists(),
                    "PV trash/apply-entry: an entry moved again after the preview was removed"
                );
            } else {
                result.unwrap();
            }
        }
        assert!(!kept.exists(), "the entry left alone is removed");
        remove_test_path(home);
    }

    /// The time a Trash move records comes from the descriptor held across it,
    /// and only for an object no other name shares.
    #[test]
    fn the_held_entry_time_is_kept_only_for_a_folder_or_a_single_link() {
        let (_fixture, home) = sink_test_home("held-entry-time");
        let folder = home.join("folder");
        let single = home.join("single");
        let linked = home.join("linked");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&single, "x").unwrap();
        std::fs::write(&linked, "x").unwrap();
        std::fs::hard_link(&linked, home.join("other name")).unwrap();
        let open =
            |path: &Path| -> rustix::fd::OwnedFd { std::fs::File::open(path).unwrap().into() };
        let on_apfs_here = on_apfs(&open(&folder));
        assert!(
            on_apfs_here,
            "the fixture must sit on APFS, or nothing here is judged"
        );
        for path in [&folder, &single] {
            let metadata = std::fs::symlink_metadata(path).unwrap();
            let expected = on_apfs_here
                .then(|| crate::journal::EntryChanged::of(&metadata))
                .flatten();
            assert_eq!(
                trash_entry_changed(&open(path)),
                expected,
                "{}",
                path.display()
            );
        }
        assert_eq!(
            trash_entry_changed(&open(&linked)),
            None,
            "PV trash/held-single-link: a file with another name recorded its status time"
        );
        remove_test_path(home);
    }

    /// The sink records the identity of what it moves to the Trash before it
    /// moves anything, so even a refused move is journaled with it; a
    /// permanent deletion records none. A `protect` entry refuses here, so no
    /// test reaches the real Trash.
    #[test]
    fn the_sink_journals_the_identity_of_what_it_moves_to_the_trash() {
        let (_fixture, home) = sink_test_home("trash-identity-journal");
        let target = home.join("cache");
        std::fs::create_dir_all(&target).unwrap();
        let mut ctx = context(home.clone());
        ctx.protect = vec![target.clone()];
        for action in [Action::Trash, Action::Shred] {
            let finding = Finding::new("cache", Some(target.clone()), 1, "test", 3, action);
            assert!(apply_filesystem_finding("caches", &finding, &ctx).is_err());
        }

        let history = crate::journal::read_history(&ctx.journal_path, 10).unwrap();
        let recorded = |action: &str| {
            history
                .entries
                .iter()
                .find(|record| record.action == action)
                .map(|record| record.identity)
                .unwrap()
        };
        assert_eq!(
            recorded("trash"),
            crate::journal::TrashedIdentity::of(&target),
            "PV trash/journal-identity: a Trash move was journaled without its identity"
        );
        assert!(recorded("trash").is_some());
        assert_eq!(recorded("shred"), None);
        remove_test_path(home);
    }

    /// The Trash grant belongs to items directly in the Trash that
    /// `trash-empty` previewed, and to nothing else.
    #[test]
    fn the_trash_grant_covers_only_items_directly_in_the_trash() {
        let (_fixture, home) = sink_test_home("trash-grant-root");
        let trash = home.join(".Trash");
        for elsewhere in [home.join("dev/uv"), trash.join("folder/uv")] {
            uv_cache_fixture(&elsewhere);
            let refused = crate::safety::validate_path_for_deletion(&elsewhere, &home, &[])
                .unwrap()
                .grant_trashed_markers(&trash)
                .expect_err("PV sink/trash-grant-root: granted outside the Trash");
            assert!(
                format!("{refused:#}").contains("refusing Trash marker grant"),
                "{refused:#}"
            );
        }
        remove_test_path(home);
    }

    #[test]
    fn same_device_preflight_refuses_a_foreign_directory_before_deletion() {
        let fixture = crate::ops::TestFixture::new("devtrim-foreign-device");
        let home = fixture.path().to_path_buf();
        let target = home.join("cache");
        std::fs::create_dir_all(&target).unwrap();
        let sentinel = target.join("sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        let home = home.canonicalize().unwrap();
        let target = home.join("cache");
        let target_dir =
            cap_std::fs::Dir::open_ambient_dir(&target, cap_std::ambient_authority()).unwrap();
        let actual_device = file_identity_for_dir(&target_dir).unwrap().dev;

        let error = preflight_same_device_tree(
            &target_dir,
            actual_device.wrapping_add(1),
            &target,
            &MarkerGrant::default(),
        )
        .unwrap_err();

        assert!(error.to_string().contains("foreign filesystem device"));
        assert_eq!(std::fs::read_to_string(sentinel).unwrap(), "keep");
        remove_test_path(home);
    }

    #[test]
    fn both_removal_modes_refuse_a_root_on_a_foreign_parent_device() {
        let fixture = TestFixture::new("devtrim-root-device");
        let target = fixture.path().join("cache");
        std::fs::create_dir_all(&target).unwrap();
        let sentinel = target.join("sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        let parent =
            cap_std::fs::Dir::open_ambient_dir(fixture.path(), cap_std::ambient_authority())
                .unwrap();
        let actual = file_identity_at(&parent, Path::new("cache")).unwrap();
        let parent_device = file_identity_for_dir(&parent).unwrap().dev;
        assert_eq!(
            checked_removal_root(actual, actual, parent_device, &target).unwrap(),
            parent_device,
            "a same-device root with the previewed identity remains eligible",
        );
        // Supply a foreign observed parent device, while the preview identity
        // still matches exactly. No mounted volume or Finder move is exercised.
        let refusal = checked_removal_root(actual, actual, actual.dev.wrapping_add(1), &target)
            .expect_err("PV sink/removal-root-device: a foreign root was authorized");
        assert!(format!("{refusal:#}").contains("foreign filesystem device"));
        assert_eq!(std::fs::read_to_string(sentinel).unwrap(), "keep");
    }

    /// A permanent removal refused at its first entry has removed nothing, so
    /// the target is restored to its own name rather than left under the
    /// quarantine name, where no preview would ever show it again.
    #[test]
    fn a_removal_refused_before_anything_is_deleted_is_restored() {
        struct Immutable(PathBuf);
        impl Immutable {
            fn set(path: &Path, flag: &str) -> bool {
                std::process::Command::new("/usr/bin/chflags")
                    .arg(flag)
                    .arg(path)
                    .status()
                    .is_ok_and(|status| status.success())
            }
        }
        impl Drop for Immutable {
            fn drop(&mut self) {
                std::process::Command::new("/usr/bin/chflags")
                    .args(["-R", "nouchg"])
                    .arg(&self.0)
                    .status()
                    .ok();
            }
        }
        let fixture = crate::ops::TestFixture::new("devtrim-refused-removal");
        std::fs::create_dir_all(fixture.path().join("dev/node_modules")).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let target = home.join("dev/node_modules");
        let locked = target.join("locked");
        std::fs::write(&locked, "keep").unwrap();
        assert!(Immutable::set(&locked, "uchg"), "chflags uchg failed");
        let _guard = Immutable(home.clone());
        let finding = Finding::new(
            "node_modules",
            Some(target.clone()),
            0,
            "test",
            9,
            Action::Shred,
        );

        let error = apply_filesystem_finding("test", &finding, &context(home.clone())).unwrap_err();

        assert_eq!(
            std::fs::read_to_string(&locked).ok().as_deref(),
            Some("keep"),
            "PV sink/refused-removal-restored: {error:#}"
        );
        assert!(std::fs::read_dir(home.join("dev")).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".devtrim-quarantine-")
        }));
    }

    /// A permanent removal that may repair owner permissions (a Go module
    /// cache in the Trash) and is then refused before removing anything hands
    /// the tree back exactly as it was, its folders' modes included.
    #[test]
    fn a_refused_removal_restores_the_permissions_it_repaired() {
        use std::os::unix::fs::PermissionsExt as _;

        struct Unlock(PathBuf);
        impl Drop for Unlock {
            fn drop(&mut self) {
                for (program, args) in [
                    ("/usr/bin/chflags", ["-R", "nouchg"]),
                    ("/bin/chmod", ["-R", "u+rwx"]),
                ] {
                    std::process::Command::new(program)
                        .args(args)
                        .arg(&self.0)
                        .status()
                        .ok();
                }
            }
        }
        let (_fixture, home) = sink_test_home("refused-repaired-modes");
        let trash = home.join(".Trash");
        let item = trash.join("mod");
        let sub = item.join("cache");
        std::fs::create_dir_all(&sub).unwrap();
        let locked = sub.join("locked");
        std::fs::write(&locked, "keep").unwrap();
        let _unlock = Unlock(home.clone());
        assert!(
            std::process::Command::new("/usr/bin/chflags")
                .arg("uchg")
                .arg(&locked)
                .status()
                .is_ok_and(|status| status.success()),
            "chflags uchg failed"
        );
        // Only the inner folder is read-only: macOS 15 refuses to rename a
        // read-only directory at all, which refuses the item before the
        // quarantine and never reaches the repair this proves.
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o500)).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
        let item_mode = mode(&item);
        let finding = Finding::new("mod", Some(item.clone()), 0, "test", 9, Action::Shred);

        let error = apply_trashed_finding(&finding, &context(home.clone()), &trash).unwrap_err();

        assert!(
            format!("{error:#}").contains("entry was restored"),
            "the removal must be refused after quarantine, or nothing was repaired: {error:#}"
        );
        assert_eq!(
            std::fs::read_to_string(&locked).unwrap(),
            "keep",
            "{error:#}"
        );
        assert_eq!(
            (mode(&item), mode(&sub)),
            (item_mode, 0o500),
            "PV sink/restored-modes: {error:#}"
        );
    }

    #[test]
    fn quarantine_identity_mismatch_restores_the_original_name() {
        let fixture = crate::ops::TestFixture::new("devtrim-quarantine-restore");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("dev")).unwrap();
        let home = home.canonicalize().unwrap();
        let parent = home.join("dev");
        let target = parent.join("cache");
        std::fs::write(&target, "original").unwrap();
        let expected = Finding::new("cache", Some(target.clone()), 0, "test", 9, Action::Shred)
            .identity()
            .unwrap();
        let mismatched = FileIdentity {
            ino: expected.ino.wrapping_add(1),
            ..expected
        };
        let dir =
            cap_std::fs::Dir::open_ambient_dir(&parent, cap_std::ambient_authority()).unwrap();
        let leaf = Path::new("cache");
        let quarantine_name = PathBuf::from(format!(
            ".devtrim-quarantine-test-restore-{}",
            std::process::id()
        ));
        let quarantine_path = parent.join(&quarantine_name);
        dir.rename(leaf, &dir, &quarantine_name).unwrap();

        let error =
            verify_quarantined_target(&dir, leaf, &quarantine_name, &quarantine_path, mismatched)
                .unwrap_err();

        assert!(error.to_string().contains("identity changed"));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original");
        assert!(std::fs::symlink_metadata(&quarantine_path).is_err());
        remove_test_path(home);
    }

    #[test]
    fn quarantine_rename_never_replaces_an_occupied_name() {
        let fixture = crate::ops::TestFixture::new("devtrim-rename-no-replace");
        let base = fixture.path().to_path_buf();
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("quarantined"), "quarantined").unwrap();
        std::fs::write(base.join("recreated"), "recreated after the check").unwrap();
        let dir = cap_std::fs::Dir::open_ambient_dir(&base, cap_std::ambient_authority()).unwrap();

        let result = rename_no_replace(&dir, Path::new("quarantined"), Path::new("recreated"));

        assert!(
            result.as_ref().is_err_and(|error| error
                .root_cause()
                .downcast_ref::<rustix::io::Errno>()
                .is_some_and(|errno| *errno == rustix::io::Errno::EXIST)),
            "PV sink/rename-no-replace: an occupied destination must refuse with EEXIST: {result:?}"
        );
        assert_eq!(
            std::fs::read_to_string(base.join("recreated")).unwrap(),
            "recreated after the check"
        );
        assert_eq!(
            std::fs::read_to_string(base.join("quarantined")).unwrap(),
            "quarantined"
        );
        rename_no_replace(&dir, Path::new("quarantined"), Path::new("free")).unwrap();
        assert!(
            base.join("free").exists(),
            "positive control: a free name renames"
        );
        remove_test_path(base);
    }

    #[test]
    fn quarantine_restore_failure_preserves_both_names_and_reports_quarantine_path() {
        let fixture = crate::ops::TestFixture::new("devtrim-quarantine-held");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("dev")).unwrap();
        let home = home.canonicalize().unwrap();
        let parent = home.join("dev");
        let target = parent.join("cache");
        std::fs::write(&target, "quarantined").unwrap();
        let expected = Finding::new("cache", Some(target.clone()), 0, "test", 9, Action::Shred)
            .identity()
            .unwrap();
        let mismatched = FileIdentity {
            ino: expected.ino.wrapping_add(1),
            ..expected
        };
        let dir =
            cap_std::fs::Dir::open_ambient_dir(&parent, cap_std::ambient_authority()).unwrap();
        let leaf = Path::new("cache");
        let quarantine_name = PathBuf::from(format!(
            ".devtrim-quarantine-test-held-{}",
            std::process::id()
        ));
        let quarantine_path = parent.join(&quarantine_name);
        dir.rename(leaf, &dir, &quarantine_name).unwrap();
        std::fs::write(&target, "replacement").unwrap();

        let error =
            verify_quarantined_target(&dir, leaf, &quarantine_name, &quarantine_path, mismatched)
                .unwrap_err();

        assert!(
            error
                .to_string()
                .contains(&quarantine_path.to_string_lossy().into_owned())
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "replacement");
        assert_eq!(
            std::fs::read_to_string(&quarantine_path).unwrap(),
            "quarantined"
        );
        remove_test_path(home);
    }

    #[test]
    fn shared_sink_refuses_file_swap_to_symlink() {
        let fixture = crate::ops::TestFixture::new("devtrim-file-swap");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("dev")).unwrap();
        std::fs::create_dir_all(home.join("Library")).unwrap();
        let target = home.join("dev/cache-file");
        let protected = home.join("Library/protected");
        std::fs::write(&target, "previewed").unwrap();
        std::fs::write(&protected, "keep protected").unwrap();
        let home = home.canonicalize().unwrap();
        let target = home.join("dev/cache-file");
        let protected = home.join("Library/protected");
        let finding = Finding::new(
            "cache file",
            Some(target.clone()),
            0,
            "test",
            9,
            Action::Shred,
        );
        std::fs::remove_file(&target).unwrap();
        symlink(&protected, &target).unwrap();

        let error = apply_filesystem_finding("test", &finding, &context(home.clone())).unwrap_err();

        assert!(error.to_string().contains("identity changed"));
        assert!(
            std::fs::symlink_metadata(&target)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(protected).unwrap(),
            "keep protected"
        );
        remove_test_path(home);
    }

    #[test]
    fn shared_sink_refuses_finding_without_preview_identity() {
        let fixture = crate::ops::TestFixture::new("devtrim-missing-identity");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("dev")).unwrap();
        let home = home.canonicalize().unwrap();
        let target = home.join("dev/missing");
        let finding = Finding::new("missing", Some(target), 0, "test", 9, Action::Shred);

        let error = apply_filesystem_finding("test", &finding, &context(home.clone())).unwrap_err();

        assert!(error.to_string().contains("finding lacks preview identity"));
        remove_test_path(home);
    }

    #[test]
    fn shared_sink_rejects_missing_targets_and_non_filesystem_actions() {
        let fixture = crate::ops::TestFixture::new("devtrim-reject");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(&home).unwrap();
        let target = home.join("sentinel");
        std::fs::write(&target, "keep").unwrap();
        let missing = Finding::new("missing", None, 0, "test", 9, Action::Shred);
        assert!(apply_filesystem_finding("test", &missing, &context(home.clone())).is_err());

        let command = Finding::new(
            "wrong action",
            Some(target.clone()),
            0,
            "test",
            1,
            Action::Info,
        );
        assert!(apply_filesystem_finding("test", &command, &context(home.clone())).is_err());
        assert!(target.exists());
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn purge_trash_refuses_symlinked_root_and_preserves_sentinel() {
        let home = std::env::temp_dir().join(format!("devtrim-purge-{}", std::process::id()));
        std::fs::remove_dir_all(&home).ok();
        let outside = home.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let sentinel = outside.join("sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        symlink(&outside, home.join(".Trash")).unwrap();

        assert!(purge_trash(&[], &context(home.clone())).is_err());
        assert_eq!(std::fs::read_to_string(sentinel).unwrap(), "keep");

        std::fs::remove_file(home.join(".Trash")).ok();
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn purge_trash_consumes_only_exact_previewed_children() {
        let fixture = crate::ops::TestFixture::new("devtrim-trash-plan");
        let home = fixture.path().to_path_buf();
        let trash = home.join(".Trash");
        std::fs::create_dir_all(&trash).unwrap();
        let home = home.canonicalize().unwrap();
        let trash = home.join(".Trash");
        let previewed = trash.join("previewed");
        let added_later = trash.join("added-later");
        std::fs::write(&previewed, "remove").unwrap();
        let ctx = context(home.clone());
        let findings = trash_findings(&ctx).unwrap();
        std::fs::write(&added_later, "keep").unwrap();

        let outcome = purge_trash(&findings, &ctx).unwrap();

        assert_eq!(outcome.summary.items_touched, 1);
        assert!(!previewed.exists());
        assert_eq!(std::fs::read_to_string(&added_later).unwrap(), "keep");
        std::fs::remove_dir_all(home).ok();
    }

    /// A Trash item the sink refuses — a trashed project that still holds its
    /// repository — must not stop the purge of the unrelated items after it.
    #[test]
    fn a_refused_trash_item_does_not_block_the_rest_of_the_purge() {
        let fixture = crate::ops::TestFixture::new("devtrim-trash-continue");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(root.join(".Trash/a-project/.git")).unwrap();
        std::fs::write(
            root.join(".Trash/a-project/.git/HEAD"),
            "ref: refs/heads/main\n",
        )
        .unwrap();
        std::fs::write(root.join(".Trash/z-later"), "delete").unwrap();
        let home = root.canonicalize().unwrap();
        let ctx = context(home.clone());
        let findings = trash_findings(&ctx).unwrap();
        assert_eq!(findings.len(), 2);

        let outcome = purge_trash(&findings, &ctx).unwrap();

        assert_eq!(
            outcome.errors.len(),
            1,
            "the refusal must still be reported"
        );
        assert!(
            outcome.errors[0].contains("Git repository/worktree root"),
            "{:?}",
            outcome.errors
        );
        assert_eq!(
            outcome.summary.items_touched, 1,
            "PV trash/continue-past-refusal: the item after the refused one was not purged"
        );
        assert!(home.join(".Trash/a-project/.git/HEAD").exists());
        assert!(!home.join(".Trash/z-later").exists());
        remove_test_path(root);
    }

    /// An item put at a judged Trash item's name after it was judged — Finder
    /// renames items at will — is never purged in its place: the finding
    /// carries the identity of the object judged, which the sink enforces.
    #[test]
    fn a_trash_item_replaced_after_it_was_judged_is_never_purged() {
        let fixture = crate::ops::TestFixture::new("devtrim-trash-swap");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(root.join(".Trash/judged")).unwrap();
        let home = root.canonicalize().unwrap();
        let item = home.join(".Trash/judged");
        let ctx = context(home.clone());
        let findings = trash_findings_where(&ctx, false, |_| {
            std::fs::rename(&item, home.join("judged-elsewhere")).unwrap();
            std::fs::create_dir(&item).unwrap();
            std::fs::write(item.join("unrelated"), "keep").unwrap();
            true
        })
        .unwrap();
        let now = std::fs::symlink_metadata(&item).unwrap();
        assert_ne!(
            findings[0].identity(),
            Some(FileIdentity::from_std_metadata(&now)),
            "PV trash/judged-identity: the finding took the identity of the item put there later"
        );

        let outcome = purge_trash(&findings, &ctx).unwrap();

        assert_eq!(outcome.errors.len(), 1, "{:?}", outcome.errors);
        assert!(item.join("unrelated").exists(), "the later item was purged");
        remove_test_path(root);
    }

    /// The sink journals a Trash move's identity only for the object its
    /// finding approved, so an item swapped in after the preview is never
    /// recorded as one devtrim moved; a later `--only-devtrim` would
    /// otherwise offer it.
    #[test]
    fn the_sink_journals_no_identity_for_an_item_swapped_in_after_preview() {
        let (_fixture, home) = sink_test_home("trash-identity-swap");
        let target = home.join("cache");
        std::fs::create_dir_all(&target).unwrap();
        let finding = Finding::new("cache", Some(target.clone()), 1, "test", 3, Action::Trash);
        std::fs::rename(&target, home.join("cache-approved")).unwrap();
        std::fs::create_dir(&target).unwrap();
        let mut ctx = context(home.clone());
        ctx.protect = vec![target.clone()];
        assert!(apply_filesystem_finding("caches", &finding, &ctx).is_err());

        let history = crate::journal::read_history(&ctx.journal_path, 10).unwrap();
        assert_eq!(
            history.entries[0].identity, None,
            "PV trash/journal-approved-identity: the swapped-in item was journaled as moved"
        );
        remove_test_path(home);
    }

    #[test]
    fn permanent_trash_purge_deletes_a_fifo() {
        let fixture = crate::ops::TestFixture::new("devtrim-trash-fifo");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join(".Trash")).unwrap();
        let home = home.canonicalize().unwrap();
        let fifo = home.join(".Trash/pipe");
        let status = Command::new("mkfifo").arg(&fifo).status().unwrap();
        assert!(status.success());
        let ctx = context(home.clone());
        let findings = trash_findings(&ctx).unwrap();

        let outcome = purge_trash(&findings, &ctx).unwrap();

        assert_eq!(outcome.summary.items_touched, 1);
        assert!(outcome.errors.is_empty());
        assert!(std::fs::symlink_metadata(&fifo).is_err());
        remove_test_path(home);
    }

    #[test]
    fn purge_trash_rejects_a_forged_target_outside_trash() {
        let fixture = crate::ops::TestFixture::new("devtrim-trash-forged");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join(".Trash")).unwrap();
        let home = home.canonicalize().unwrap();
        let sentinel = home.join("sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        let finding = Finding::new(
            "forged",
            Some(sentinel.clone()),
            4,
            "test",
            9,
            Action::Shred,
        );

        let outcome = purge_trash(&[finding], &context(home.clone())).unwrap();

        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1);
        assert_eq!(std::fs::read_to_string(&sentinel).unwrap(), "keep");
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn preview_filter_drops_only_protected_actionable_findings() {
        let fixture = crate::ops::TestFixture::new("devtrim-filter-protected");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(home.join("protected")).unwrap();
        let home = home.canonicalize().unwrap();
        let target = home.join("protected");
        let mut ctx = context(home.clone());
        ctx.protect = vec![target.clone()];
        let mut findings = vec![
            Finding::new(
                "actionable",
                Some(target.clone()),
                4,
                "test",
                3,
                Action::Trash,
            ),
            Finding::new("informational", Some(target), 4, "test", 0, Action::Info),
        ];

        filter_protected_findings(&mut findings, &ctx);

        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].label, "informational");
        assert!(
            ctx.take_diagnostics()
                .iter()
                .any(|message| message.contains("skipping protected path"))
        );
        crate::ops::remove_test_path(home);
    }

    fn trash_of_three(name: &str) -> (TestFixture, PathBuf) {
        let fixture = TestFixture::new(name);
        let trash = fixture.path().join(".Trash");
        std::fs::create_dir_all(&trash).unwrap();
        for (item, bytes) in [("a-first", 1), ("b-second", 2), ("c-third", 3)] {
            std::fs::write(trash.join(item), vec![b'x'; bytes * 4096]).unwrap();
        }
        let home = fixture.path().canonicalize().unwrap();
        (fixture, home)
    }

    fn journal_records(ctx: &Ctx) -> Vec<crate::journal::JournalRecord> {
        std::fs::read_to_string(&ctx.journal_path)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// A stop asked from inside the first attempt's finish lets that one
    /// target go and refuses every later one at the journal: nothing else is
    /// removed or journaled, every attempt keeps its result, and the outcome
    /// says how many were not attempted in one line.
    #[test]
    fn a_stop_between_targets_removes_only_the_finished_one() {
        let (_fixture, home) = trash_of_three("devtrim-stop-between");
        let ctx = context(home.clone());
        let mut findings = trash_findings(&ctx).unwrap();
        findings.sort_by(|a, b| a.label.cmp(&b.label));
        assert_eq!(findings.len(), 3);
        let untouched: Vec<(PathBuf, Vec<u8>)> = ["b-second", "c-third"]
            .iter()
            .map(|name| {
                let path = home.join(".Trash").join(name);
                let bytes = std::fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect();
        let monitor = std::sync::Arc::new(crate::journal::ApplyMonitor::stopping_after(
            3,
            crate::report::actionable_bytes(&findings),
            1,
        ));

        let mut outcome =
            ctx.with_apply_monitor(monitor.clone(), || purge_trash(&findings, &ctx).unwrap());
        outcome.settle_stop(&monitor);

        assert_eq!(
            outcome.summary.items_touched, 1,
            "PV journal-stop/begin: the stop did not hold the targets after the first"
        );
        assert!(!home.join(".Trash/a-first").exists());
        for (path, bytes) in &untouched {
            assert_eq!(
                &std::fs::read(path).unwrap(),
                bytes,
                "{} changed",
                path.display()
            );
        }
        let records = journal_records(&ctx);
        assert_eq!(
            records.iter().map(|r| r.phase.as_str()).collect::<Vec<_>>(),
            ["attempt", "result"],
            "only the finished target is journaled, with its result"
        );
        assert_eq!(records[0].id, records[1].id);
        assert_eq!(outcome.stopped, 2);
        assert_eq!(outcome.errors, ["stopped by you: 2 not attempted"]);
        assert_eq!(monitor.finished(), 1);
        assert_eq!(monitor.bytes_finished(), findings[0].size_bytes);
    }

    /// Unwatched, or watched without a stop, the same plan finishes whole and
    /// the monitor's counts equal the plan's.
    #[test]
    fn the_monitor_counts_equal_the_plan_after_a_full_apply() {
        let (_fixture, home) = trash_of_three("devtrim-monitor-counts");
        let ctx = context(home.clone());
        let findings = trash_findings(&ctx).unwrap();
        let total = crate::report::actionable_bytes(&findings);
        let monitor = std::sync::Arc::new(crate::journal::ApplyMonitor::new(3, total));

        let mut outcome =
            ctx.with_apply_monitor(monitor.clone(), || purge_trash(&findings, &ctx).unwrap());
        outcome.settle_stop(&monitor);

        assert_eq!(outcome.summary.items_touched, 3);
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert_eq!(monitor.finished(), 3);
        assert_eq!(monitor.bytes_finished(), total);
        assert!(
            monitor
                .current()
                .is_some_and(|item| !item.command && item.op == "trash-empty")
        );
        assert!(ctx.apply_monitor().is_none());
    }

    /// A typed command is refused the same way: the first one runs and is
    /// journaled; once the stop is asked the next never starts. The command
    /// is a Docker prune aimed at a socket that does not exist, so running
    /// it, even with the guard removed, can change nothing.
    #[test]
    fn a_stop_between_typed_commands_runs_only_the_finished_one() {
        let fixture = TestFixture::new("devtrim-stop-commands");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let ctx = context(home.clone());
        let host = format!("unix://{}/absent.sock", home.display());
        let authority = crate::report::CommandAuthority::DockerImagePrune { host };
        let monitor = std::sync::Arc::new(crate::journal::ApplyMonitor::stopping_after(2, 0, 1));
        let results = ctx.with_apply_monitor(monitor.clone(), || {
            (0..2)
                .map(|_| run_command_authority("docker", &authority, 0, &ctx, |c| c.to_string()))
                .collect::<Vec<_>>()
        });
        assert!(
            results[1].as_ref().err().is_some_and(|error| error
                .downcast_ref::<crate::journal::ApplyStopped>()
                .is_some()),
            "PV journal-stop/command: the second command was not refused by the stop"
        );
        let records = journal_records(&ctx);
        assert_eq!(
            records.iter().map(|r| r.phase.as_str()).collect::<Vec<_>>(),
            ["attempt", "result"]
        );
        assert!(records[0].argv.is_some());
        // Docker stops at its first failure; the plan still counts it.
        let mut outcome = ApplyOutcome::new("docker");
        for result in results {
            if let Err(error) = result {
                outcome.fail(error);
            }
        }
        outcome.settle_stop(&monitor);
        assert_eq!(outcome.stopped, 1);
        assert_eq!(outcome.errors.len(), 2, "{:?}", outcome.errors);
        assert_eq!(outcome.errors[1], "stopped by you: 1 not attempted");
    }

    /// The stop refusal is recognized through every context a category and
    /// `purge` wrap around it, and a category that breaks at its first
    /// failure still has its untried findings counted.
    #[test]
    fn a_stop_refusal_is_counted_through_contexts_and_after_a_break() {
        let mut outcome = ApplyOutcome::new("purge");
        let wrapped = anyhow::Error::new(crate::journal::ApplyStopped)
            .context("cannot write apply journal")
            .context("failed to remove a cache")
            .context("node_modules");
        outcome.fail(wrapped);
        outcome.fail(anyhow::anyhow!("an unrelated refusal"));
        assert_eq!(outcome.stopped, 1);
        assert_eq!(outcome.errors, ["an unrelated refusal"]);
        let mut total = ApplyOutcome::new("purge");
        total.merge(outcome);
        assert_eq!(total.stopped, 1);

        // Five findings, none finished, one refused for its own reason, one
        // refused by the stop, and three its loop never offered the journal.
        let monitor = crate::journal::ApplyMonitor::new(5, 0);
        monitor.request_stop();
        let mut broke = ApplyOutcome::new("docker");
        broke.stopped = 1;
        broke.errors.push("an unrelated refusal".into());
        broke.settle_stop(&monitor);
        assert_eq!(broke.stopped, 4);
        assert_eq!(
            broke.errors.last().unwrap(),
            "stopped by you: 4 not attempted"
        );
        let mut unasked = ApplyOutcome::new("docker");
        unasked.settle_stop(&crate::journal::ApplyMonitor::new(5, 0));
        assert!(unasked.errors.is_empty(), "no stop, no line");
        // Asked during the last attempt while an earlier finding was skipped
        // for its own reason: the stop refused nothing and says nothing.
        let mut late = ApplyOutcome::new("node_modules");
        late.summary
            .notes
            .push("skipped vanished /x/node_modules".into());
        late.settle_stop(&monitor);
        assert_eq!(late.stopped, 0);
        assert!(late.errors.is_empty(), "{:?}", late.errors);
    }

    #[derive(Clone, Copy)]
    enum Fake {
        /// Finishes only after `Last` has, so completion order is reversed.
        WaitsForLast,
        Protected,
        Fails,
        Panics,
        Last,
    }

    struct FakeOp {
        name: &'static str,
        fake: Fake,
        last_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
        /// Whether `last` raises the flag itself; an observed scan raises it
        /// only once the observer has heard `last`, so `waits` cannot be heard
        /// first, however the threads are scheduled.
        last_signals: bool,
    }

    impl Op for FakeOp {
        fn name(&self) -> &'static str {
            self.name
        }
        fn scan(&self, _: &Ctx, _: &project::ScanObservations) -> Result<Vec<Finding>> {
            let finding = |label: &str, path: &str, size| {
                Finding::new(
                    label,
                    Some(PathBuf::from(path)),
                    size,
                    "test",
                    3,
                    Action::Trash,
                )
            };
            match self.fake {
                Fake::WaitsForLast => {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                    while !self.last_done.load(std::sync::atomic::Ordering::SeqCst) {
                        assert!(std::time::Instant::now() < deadline, "Last never finished");
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Ok(vec![
                        finding("one", "/Users/example/dev/a/node_modules", 4096),
                        Finding::new("not judged", None, 0, "x", 0, Action::Info)
                            .with_scan_error("synthetic".into()),
                    ])
                }
                Fake::Protected => Ok(vec![
                    finding("kept", "/Users/example/dev/b/target", 8192),
                    finding("protected", "/Volumes/External/target", 1 << 20),
                ]),
                Fake::Fails => anyhow::bail!("synthetic scan failure"),
                Fake::Panics => panic!("synthetic scan panic"),
                Fake::Last => {
                    if self.last_signals {
                        self.last_done
                            .store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    Ok(vec![finding("last", "/Users/example/dev/c/target", 512)])
                }
            }
        }
        fn apply(&self, _: &[Finding], _: &Ctx) -> Result<ApplyOutcome> {
            anyhow::bail!("a scan test never applies")
        }
    }

    fn fake_operations(
        last_done: &std::sync::Arc<std::sync::atomic::AtomicBool>,
        last_signals: bool,
    ) -> Vec<Box<dyn Op>> {
        [
            ("waits", Fake::WaitsForLast),
            ("protected", Fake::Protected),
            ("fails", Fake::Fails),
            ("panics", Fake::Panics),
            ("last", Fake::Last),
        ]
        .into_iter()
        .map(|(name, fake)| {
            Box::new(FakeOp {
                name,
                fake,
                last_done: last_done.clone(),
                last_signals,
            }) as Box<dyn Op>
        })
        .collect()
    }

    /// Watching a scan changes nothing it returns or reports: the result is
    /// assembled in registry order whatever order the categories finish in,
    /// while the observer hears each one as it finishes, failures included,
    /// with the tally its section will have.
    #[test]
    fn an_observed_scan_is_identical_and_keeps_registry_order() {
        let scan = |observed: bool| {
            let ctx = context(PathBuf::from("/Users/example"));
            let heard = std::sync::Mutex::new(Vec::new());
            let last_done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let observer = |done: CategoryDone| {
                let last = done.category == "last";
                heard.lock().unwrap().push(done);
                if last {
                    last_done.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            };
            let operations = fake_operations(&last_done, !observed);
            let operations: Vec<&dyn Op> = operations.iter().map(Box::as_ref).collect();
            let result = scan_operations(&ctx, &operations, observed.then_some(&observer as _));
            (
                result.findings,
                result.sections,
                result.errors,
                ctx.take_diagnostics(),
                heard.into_inner().unwrap(),
            )
        };
        let (findings, sections, errors, diagnostics, unheard) = scan(false);
        let (observed_findings, observed_sections, observed_errors, observed_diagnostics, heard) =
            scan(true);
        assert!(unheard.is_empty());
        assert_eq!(observed_findings, findings);
        assert_eq!(observed_sections, sections);
        assert_eq!(observed_errors, errors);
        assert_eq!(observed_diagnostics, diagnostics);

        assert_eq!(
            sections
                .iter()
                .map(|section| section.category)
                .collect::<Vec<_>>(),
            ["waits", "protected", "last"],
            "the result followed completion order"
        );
        assert_eq!(errors[0], "waits: synthetic");
        assert_eq!(errors[1], "fails: synthetic scan failure");
        assert_eq!(errors[2], "panics: scan thread terminated abnormally");
        assert!(
            diagnostics
                .iter()
                .any(|line| line.contains("/Volumes/External/target"))
        );

        let order: Vec<_> = heard.iter().map(|done| done.category).collect();
        let position = |name| order.iter().position(|heard| *heard == name).unwrap();
        assert_eq!(order.len(), 5, "every category is heard once: {order:?}");
        assert!(
            position("last") < position("waits"),
            "heard in completion order"
        );
        let tally = |name| {
            heard
                .iter()
                .find(|done| done.category == name)
                .unwrap()
                .tally
                .clone()
        };
        assert_eq!(
            tally("waits"),
            Ok(CategoryTally {
                actionable_bytes: 4096,
                findings: 2,
                unjudged: 1
            })
        );
        assert_eq!(
            tally("protected"),
            Ok(CategoryTally {
                actionable_bytes: 8192,
                findings: 1,
                unjudged: 0
            }),
            "the tally drops what the preview drops"
        );
        assert_eq!(tally("fails"), Err("synthetic scan failure".into()));
        assert_eq!(
            tally("panics"),
            Err("scan thread terminated abnormally".into())
        );
    }

    #[test]
    fn trash_refuses_non_utf8_target_before_calling_trash_crate() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let fixture = TestFixture::new("trash-non-utf8");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let parent = home.join("dev");
        std::fs::create_dir_all(&parent).unwrap();
        let mut raw = parent.as_os_str().as_bytes().to_vec();
        raw.extend_from_slice(b"/repo\xff");
        let target_path = PathBuf::from(OsStr::from_bytes(&raw));

        let verified = crate::safety::validate_path_for_deletion(&target_path, &home, &[]).unwrap();
        let dummy_id = FileIdentity::from_std_metadata(&std::fs::metadata(&parent).unwrap());
        let error = remove_path(verified, false, dummy_id).unwrap_err();
        assert!(
            error.to_string().contains("non-UTF-8"),
            "PV trash/non-utf8-refused: expected non-UTF-8 Trash refusal, got {error:#}"
        );

        // Positive control: permanent (--shred) removal does not trigger the
        // Trash-only non-UTF-8 refusal; it proceeds to descriptor-anchored checks.
        let verified_permanent =
            crate::safety::validate_path_for_deletion(&target_path, &home, &[]).unwrap();
        let permanent_error = remove_path(verified_permanent, true, dummy_id).unwrap_err();
        assert!(
            !permanent_error.to_string().contains("non-UTF-8"),
            "permanent removal must not be blocked by the Trash-only non-UTF-8 guard: {permanent_error:#}"
        );

        assert!(is_apple_fs_name(b"apfs"));
        assert!(is_apple_fs_name(b"hfs"));
        for foreign in [
            b"nfs".as_slice(),
            b"smbfs",
            b"exfat",
            b"msdos",
            b"macfuse",
            b"",
        ] {
            assert!(
                !is_apple_fs_name(foreign),
                "foreign filesystem {:?} must not qualify as Apple FS",
                String::from_utf8_lossy(foreign)
            );
        }
    }

    /// Foundation resolves the path it is given again, in a decomposed
    /// spelling. A folder above the target on a filesystem that tells the two
    /// spellings apart could then name a sibling, whatever the target's own
    /// volume is. devfs is the one foreign filesystem every Mac mounts.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_trash_ancestor_on_a_foreign_filesystem_is_refused() {
        // The target's own folder is the last one the walk reaches, and no
        // other check covers it.
        let dev = Path::new("/dev");
        let dev_id = FileIdentity::from_std_metadata(&std::fs::symlink_metadata(dev).unwrap());
        let refused = refuse_shared_trash_ancestors(dev, dev_id, Path::new("/dev/item"))
            .expect_err("a target whose folder is on devfs must refuse the Trash move");
        assert!(
            format!("{refused:#}").contains("/dev is on a non-APFS/HFS filesystem"),
            "the refusal must name the foreign folder: {refused:#}"
        );

        let flags = rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC;
        let uid = rustix::process::getuid().as_raw();
        let item = Path::new("/dev/fd/item");
        // A folder between the root and the target's own: the walk must stop
        // at /dev, before it reaches /dev/fd.
        let fd_dir = Path::new("/dev/fd");
        let fd_id = FileIdentity::from_std_metadata(&std::fs::symlink_metadata(fd_dir).unwrap());
        let refused = refuse_shared_trash_ancestors(fd_dir, fd_id, item)
            .expect_err("a devfs folder further up must refuse the Trash move too");
        assert!(
            format!("{refused:#}").contains("/dev is on a non-APFS/HFS filesystem"),
            "PV trash/ancestor-volume: the refusal must name the first foreign ancestor: {refused:#}"
        );

        let root = rustix::fs::open("/", flags, rustix::fs::Mode::empty()).unwrap();
        validate_trash_ancestor_fd(&root, Path::new("/"), false, item, uid)
            .expect("positive control: the APFS root is an acceptable ancestor");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn on_apple_fs_reads_the_folder_volume_type() {
        // The fixture lives under the checkout's `target/`, on the APFS
        // system volume; a foreign mount needs a disk image no unit test makes.
        let fixture = TestFixture::new("apple-fs");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let dir = cap_std::fs::Dir::open_ambient_dir(fixture.path(), cap_std::ambient_authority())
            .unwrap();
        assert!(on_apple_fs(&dir), "an APFS folder qualifies for the Trash");
    }

    #[test]
    fn quarantine_cleanup_state_machine_prevents_restore_after_removal() {
        use std::os::unix::fs::PermissionsExt as _;

        let fixture = TestFixture::new("quarantine-cleanup-sm");
        let root = fixture.path();
        std::fs::create_dir_all(root.join("quarantine-a")).unwrap();
        std::fs::create_dir_all(root.join("quarantine-b")).unwrap();
        let parent =
            cap_std::fs::Dir::open_ambient_dir(root, cap_std::ambient_authority()).unwrap();

        // Pre-removal abort in `Preparing` restores both repaired permissions
        // and the quarantined name back to the original leaf.
        let quarantined_a = parent.open_dir("quarantine-a").unwrap();
        let original_mode = rustix::fs::Mode::from_raw_mode(0o555);
        rustix::fs::fchmod(&quarantined_a, rustix::fs::Mode::from_raw_mode(0o755)).unwrap();
        let mut preparing = QuarantineCleanup::new();
        preparing
            .record_repair(&quarantined_a, &root.join("quarantine-a"), original_mode)
            .unwrap();
        let restored = preparing
            .finish_or_restore(
                Err(anyhow::anyhow!("preflight refused")),
                &parent,
                Path::new("leaf-a"),
                Path::new("quarantine-a"),
                &root.join("quarantine-a"),
                &root.join("leaf-a"),
            )
            .unwrap_err();
        assert!(restored.to_string().contains("restored"), "{restored:#}");
        assert!(root.join("leaf-a").exists());
        assert!(!root.join("quarantine-a").exists());
        assert_eq!(
            std::fs::symlink_metadata(root.join("leaf-a"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o555
        );
        rustix::fs::fchmod(
            parent.open_dir("leaf-a").unwrap(),
            rustix::fs::Mode::from_raw_mode(0o755),
        )
        .unwrap();

        // Once `mark_removal_started` transitions to `Removing`, repaired modes
        // are dropped, later repairs are ignored, and `finish_or_restore` leaves
        // the target in quarantine without restoring it or its mode.
        let quarantined_b = parent.open_dir("quarantine-b").unwrap();
        rustix::fs::fchmod(&quarantined_b, rustix::fs::Mode::from_raw_mode(0o755)).unwrap();
        let mut removing = QuarantineCleanup::new();
        removing
            .record_repair(&quarantined_b, &root.join("quarantine-b"), original_mode)
            .unwrap();
        removing.mark_removal_started();
        assert!(matches!(removing, QuarantineCleanup::Removing));
        removing
            .record_repair(&quarantined_b, &root.join("quarantine-b"), original_mode)
            .unwrap();
        let failed = removing
            .finish_or_restore(
                Err(anyhow::anyhow!("partial failure")),
                &parent,
                Path::new("leaf-b"),
                Path::new("quarantine-b"),
                &root.join("quarantine-b"),
                &root.join("leaf-b"),
            )
            .unwrap_err();
        assert!(failed.to_string().contains("partial failure"), "{failed:#}");
        assert!(root.join("quarantine-b").exists());
        assert!(!root.join("leaf-b").exists());
        assert_eq!(
            std::fs::symlink_metadata(root.join("quarantine-b"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
    }
}
