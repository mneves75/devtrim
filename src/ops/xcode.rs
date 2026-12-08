//! Xcode support files. Archives are deliberately exempt release artifacts.

use anyhow::{Context, Result};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use super::project::{
    UnreadFolder, activity_window, has_git_marker, unjudged_finding, unread_folders_finding,
};
use super::{
    Action, ApplyOutcome, Finding, Op, apply_filesystem_finding, dir_measure, dir_size,
    removal_note,
};
use crate::safety::{Ctx, OpenFile, XcodeActivity, escalate, xcode_activity};

pub(crate) struct Xcode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum XcodeTargetKind {
    DeviceSupport,
    DerivedData,
    XcodeCache,
    CoreSimulatorCaches,
}

const XCODE_CACHE_RELATIVE: &str = "Caches/com.apple.dt.Xcode";
const CORESIMULATOR_CACHES_RELATIVE: &str = "Developer/CoreSimulator/Caches";
const SIMULATOR_PROCESS_PATTERN: &str =
    r"(/Simulator\.app/Contents/MacOS/Simulator|CoreSimulatorService|/simctl([[:space:]]|$))";

fn simulator_processes() -> Result<Vec<u32>> {
    let uid = rustix::process::getuid().as_raw().to_string();
    crate::safety::pgrep_pids(
        std::process::Command::new("pgrep").args([
            "-a",
            "-U",
            &uid,
            "-f",
            SIMULATOR_PROCESS_PATTERN,
        ]),
        crate::process::PROBE_TIMEOUT,
        "the Simulator/CoreSimulator process probe",
    )
    .context("the Simulator/CoreSimulator process probe failed")
}

const DEVICE_SUPPORT_NOTE: &str = "debug symbols copied from a device; Xcode copies them again only from a connected device running this exact OS build, so a build no device still runs is needed only to symbolicate its crash logs";

/// The folders whose direct children are offered. Apple documents none of
/// the DeviceSupport folders; what they hold was observed for iOS (one folder
/// of symbols per device OS build), and the other three are the same kind of
/// folder for their platform. Their names are the ones LLVM's debugger looks
/// for as Xcode's device support (llvm-project 82911de
/// `lldb/source/Plugins/Platform/MacOSX/PlatformRemote{iOS,AppleWatch,AppleTV,AppleXR}.cpp`
/// `GetDeviceSupportDirectoryNames`; for visionOS, "Xcode 27+ uses
/// "visionOS DeviceSupport""), and Mole V1.56.0 (`lib/clean/dev.sh`) cleans
/// the iOS, watchOS and tvOS ones the same way. `watchOS DeviceSupport` was
/// observed on the development machine, empty; `tvOS` and `visionOS` were not.
/// The pre-27 visionOS folder is left out: lldb spells it `XROS DeviceSupport`
/// and Mole `xrOS DeviceSupport`, and a spelling that differs from the folder
/// on disk only in case would be offered and then refused at the sink.
const TARGETS: &[(&str, &str, &str)] = &[
    (
        "iOS DeviceSupport",
        "Developer/Xcode/iOS DeviceSupport",
        DEVICE_SUPPORT_NOTE,
    ),
    (
        "watchOS DeviceSupport",
        "Developer/Xcode/watchOS DeviceSupport",
        DEVICE_SUPPORT_NOTE,
    ),
    (
        "tvOS DeviceSupport",
        "Developer/Xcode/tvOS DeviceSupport",
        DEVICE_SUPPORT_NOTE,
    ),
    (
        "visionOS DeviceSupport",
        "Developer/Xcode/visionOS DeviceSupport",
        DEVICE_SUPPORT_NOTE,
    ),
    (
        "DerivedData",
        "Developer/Xcode/DerivedData",
        "build output; rebuilt on next build",
    ),
];

impl Op for Xcode {
    fn name(&self) -> &'static str {
        "xcode"
    }

    fn scan(
        &self,
        ctx: &Ctx,
        _observations: &super::project::ScanObservations,
    ) -> Result<Vec<Finding>> {
        let sim_caches = ctx.home.join("Library").join(CORESIMULATOR_CACHES_RELATIVE);
        let sim_running = if std::fs::symlink_metadata(&sim_caches).is_ok() {
            simulator_processes().map(|pids| !pids.is_empty())
        } else {
            Ok(false)
        };
        self.scan_with_activity(ctx, xcode_activity(), sim_running)
    }

    fn apply(&self, findings: &[Finding], ctx: &Ctx) -> Result<ApplyOutcome> {
        let mut needs_xcode_probe = false;
        let mut needs_sim_probe = false;
        for finding in findings {
            if !matches!(finding.action, Action::Trash | Action::Shred) {
                continue;
            }
            if let Some(path) = finding.target()
                && let Ok(kind) = authorize_xcode_target(path, &ctx.home)
            {
                match kind {
                    XcodeTargetKind::DerivedData | XcodeTargetKind::XcodeCache => {
                        needs_xcode_probe = true;
                    }
                    XcodeTargetKind::CoreSimulatorCaches => {
                        needs_sim_probe = true;
                    }
                    XcodeTargetKind::DeviceSupport => {}
                }
            }
        }
        let xcode_build_state = needs_xcode_probe.then(xcode_activity);
        let sim_state = needs_sim_probe.then(|| simulator_processes().map(|pids| !pids.is_empty()));
        self.apply_with_activity(findings, ctx, xcode_build_state, sim_state)
    }
}

impl Xcode {
    #[cfg(test)]
    fn scan_with_xcode_build_state(
        &self,
        ctx: &Ctx,
        xcode_build_state: Result<XcodeActivity>,
    ) -> Result<Vec<Finding>> {
        self.scan_with_activity(ctx, xcode_build_state, Ok(false))
    }

    fn scan_with_activity(
        &self,
        ctx: &Ctx,
        xcode_build_state: Result<XcodeActivity>,
        sim_running: Result<bool>,
    ) -> Result<Vec<Finding>> {
        // A failed probe blocks DerivedData alone and is reported, never a
        // silently smaller plan with exit 0; DeviceSupport is still judged.
        let mut findings = Vec::new();
        let activity = match xcode_build_state.context("cannot verify Xcode build activity") {
            Ok(activity) => Some(activity),
            Err(error) => {
                let derived_data = ctx.home.join("Library/Developer/Xcode/DerivedData");
                findings.push(unjudged_finding("DerivedData", &derived_data, &error));
                None
            }
        };
        let (mut recent, mut open) = (0usize, 0usize);
        let (mut gone, mut gone_bytes) = (0usize, 0u64);
        // A folder that cannot be read or measured offers nothing and is named
        // in one error finding (S8); the folders beside it are still judged.
        let mut unread = Vec::new();
        for (label, relative, note) in TARGETS {
            let activity = match (&activity, *label == "DerivedData") {
                (Some(activity), _) => activity,
                (None, false) => &XcodeActivity::Idle,
                (None, true) => continue,
            };
            let directory = ctx.home.join("Library").join(relative);
            let entries = match std::fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!(
                            "cannot read Xcode support directory {}",
                            directory.display()
                        )
                    });
                }
            };
            for entry in entries {
                let entry = match entry.with_context(|| {
                    format!(
                        "cannot read Xcode support directory {}",
                        directory.display()
                    )
                }) {
                    Ok(entry) => entry,
                    Err(error) => {
                        unread.push(UnreadFolder::new(&directory, &error));
                        break;
                    }
                };
                // Only a real directory is a symbol or build tree. Finder's
                // `.DS_Store` sits beside them, and a symlink child would lend
                // this category's authority to whatever it names.
                let file_type = match entry.file_type().with_context(|| {
                    format!(
                        "cannot inspect Xcode support entry {}",
                        entry.path().display()
                    )
                }) {
                    Ok(file_type) => file_type,
                    Err(error) => {
                        unread.push(UnreadFolder::new(&entry.path(), &error));
                        continue;
                    }
                };
                if !file_type.is_dir() {
                    continue;
                }
                let path = entry.path();
                if *label == "DerivedData" {
                    match derived_data_in_use(&path, activity, ctx.active_days) {
                        Ok(Some(InUse::Recent)) => {
                            recent = recent.saturating_add(1);
                            continue;
                        }
                        Ok(Some(InUse::Open)) => {
                            open = open.saturating_add(1);
                            continue;
                        }
                        Ok(None) => {}
                        // A folder whose use cannot be judged blocks only
                        // itself and is reported.
                        Err(error) => {
                            findings.push(unjudged_finding("DerivedData", &path, &error));
                            continue;
                        }
                    }
                }
                match support_findings(label, note, &path) {
                    Ok(mut offered) => {
                        // Evidence for the reader only: the note grants and
                        // withholds nothing, and every check above stands.
                        if *label == "DerivedData"
                            && !offered.is_empty()
                            && let Some(workspace) = workspace_of(&path)
                        {
                            if matches!(workspace, Workspace::Gone(_)) {
                                gone = gone.saturating_add(1);
                                gone_bytes = offered.iter().fold(gone_bytes, |total, finding| {
                                    total.saturating_add(finding.size_bytes)
                                });
                            }
                            for finding in &mut offered {
                                finding.note = format!("{}; {}", finding.note, workspace.note());
                            }
                        }
                        findings.extend(offered);
                    }
                    Err(error) => unread.push(UnreadFolder::new(&path, &error)),
                }
            }
        }
        // Xcode's own cache (`~/Library/Caches/com.apple.dt.Xcode`) is offered
        // only when no Xcode-family process is running; a failed probe records
        // an unjudged error finding if the directory exists.
        let xcode_cache = ctx.home.join("Library").join(XCODE_CACHE_RELATIVE);
        if std::fs::symlink_metadata(&xcode_cache)
            .map(|meta| meta.file_type().is_dir())
            .unwrap_or(false)
        {
            match &activity {
                Some(XcodeActivity::Idle) => match dir_measure(&xcode_cache) {
                    Ok(size) if size.allocated > 0 => {
                        findings.push(Finding::sized(
                            "Xcode cache",
                            Some(xcode_cache),
                            size,
                            "Xcode IDE and build cache under Library/Caches/com.apple.dt.Xcode; rebuilt on demand",
                            escalate(2, size.allocated),
                            Action::Trash,
                        ));
                    }
                    Ok(_) => {}
                    Err(error) => unread.push(UnreadFolder::new(&xcode_cache, &error)),
                },
                Some(XcodeActivity::Active { .. }) => {
                    ctx.diagnostic(
                        "info",
                        "Xcode is running; skipping ~/Library/Caches/com.apple.dt.Xcode",
                    );
                }
                None => {}
            }
        }
        // CoreSimulator dyld runtime caches (`~/Library/Developer/CoreSimulator/Caches`)
        // regenerate on simulator boot; refused while Simulator or CoreSimulator runs.
        let sim_caches = ctx.home.join("Library").join(CORESIMULATOR_CACHES_RELATIVE);
        if std::fs::symlink_metadata(&sim_caches)
            .map(|meta| meta.file_type().is_dir())
            .unwrap_or(false)
        {
            match &sim_running {
                Ok(false) => match dir_measure(&sim_caches) {
                    Ok(size) if size.allocated > 0 => {
                        findings.push(Finding::sized(
                            "CoreSimulator Caches",
                            Some(sim_caches),
                            size,
                            "CoreSimulator runtime dyld caches; rebuilt on simulator boot",
                            escalate(2, size.allocated),
                            Action::Trash,
                        ));
                    }
                    Ok(_) => {}
                    Err(error) => unread.push(UnreadFolder::new(&sim_caches, &error)),
                },
                Ok(true) => {
                    ctx.diagnostic(
                        "info",
                        "Simulator or CoreSimulator is running; skipping CoreSimulator Caches",
                    );
                }
                Err(error) => {
                    findings.push(unjudged_finding("CoreSimulator Caches", &sim_caches, error));
                }
            }
        }
        // Archives are listed for visibility only: one that cannot be measured
        // joins the unread folders rather than withholding what was judged.
        let archives = ctx.home.join("Library/Developer/Xcode/Archives");
        let archive_size = dir_size(&archives).unwrap_or_else(|error| {
            unread.push(UnreadFolder::new(&archives, &error));
            0
        });
        if archive_size > 0 {
            findings.push(Finding::new(
                "Xcode Archives",
                Some(archives),
                archive_size,
                "EXCLUDED: release artifacts; listed for visibility only",
                0,
                Action::None,
            ));
        }
        if !unread.is_empty() {
            findings.push(unread_folders_finding("Xcode support folders", &unread));
        }
        if recent > 0 || open > 0 {
            ctx.diagnostic(
                "info",
                format!(
                    "Xcode is running; skipping DerivedData still in use: {recent} DerivedData folder(s) changed in {} and {open} open in Xcode",
                    activity_window(ctx.active_days)
                ),
            );
        }
        if gone > 0 {
            ctx.diagnostic(
                "info",
                format!(
                    "{gone} DerivedData folder(s), {}, belong to workspaces that no longer exist",
                    crate::report::gb(gone_bytes)
                ),
            );
        }
        Ok(findings)
    }
    #[cfg(test)]
    fn apply_with_xcode_build_state(
        &self,
        findings: &[Finding],
        ctx: &Ctx,
        xcode_build_state: Option<Result<XcodeActivity>>,
    ) -> Result<ApplyOutcome> {
        self.apply_with_activity(findings, ctx, xcode_build_state, Some(Ok(false)))
    }

    fn apply_with_activity(
        &self,
        findings: &[Finding],
        ctx: &Ctx,
        xcode_build_state: Option<Result<XcodeActivity>>,
        sim_state: Option<Result<bool>>,
    ) -> Result<ApplyOutcome> {
        let mut outcome = ApplyOutcome::new(self.name());
        for finding in findings {
            if !matches!(finding.action, Action::Trash | Action::Shred) {
                if finding.action == Action::None {
                    outcome
                        .summary
                        .notes
                        .push("skipped Xcode Archives by design".into());
                }
                continue;
            }
            let result = (|| -> Result<String> {
                let path = finding
                    .target()
                    .ok_or_else(|| anyhow::anyhow!("Xcode finding missing internal target"))?;
                let target_kind = authorize_xcode_target(path, &ctx.home)?;
                if target_kind == XcodeTargetKind::DerivedData {
                    match xcode_build_state.as_ref() {
                        Some(Ok(activity)) => {
                            let derived_data = ctx.home.join("Library/Developer/Xcode/DerivedData");
                            // A package folder's directory is judged with its folder.
                            let folder = if path.parent() == Some(derived_data.as_path()) {
                                path
                            } else {
                                path.parent().unwrap_or(path)
                            };
                            match derived_data_in_use(folder, activity, ctx.active_days)? {
                                Some(InUse::Recent) => anyhow::bail!(
                                    "Xcode is running and {} changed in {}; refusing DerivedData target {}",
                                    folder.display(),
                                    activity_window(ctx.active_days),
                                    path.display()
                                ),
                                Some(InUse::Open) => anyhow::bail!(
                                    "{} holds a file open in Xcode; refusing DerivedData target {}",
                                    folder.display(),
                                    path.display()
                                ),
                                None => {}
                            }
                        }
                        Some(Err(error)) => {
                            anyhow::bail!(
                                "cannot verify Xcode build activity; refusing DerivedData target {}: {error:#}",
                                path.display()
                            );
                        }
                        None => anyhow::bail!(
                            "missing Xcode build liveness result; refusing DerivedData target {}",
                            path.display()
                        ),
                    }
                }
                if target_kind == XcodeTargetKind::XcodeCache {
                    match xcode_build_state.as_ref() {
                        Some(Ok(XcodeActivity::Idle)) => {}
                        Some(Ok(XcodeActivity::Active { .. })) => {
                            anyhow::bail!(
                                "Xcode is running; refusing Xcode cache target {}",
                                path.display()
                            );
                        }
                        Some(Err(error)) => {
                            anyhow::bail!(
                                "cannot verify Xcode build activity; refusing Xcode cache target {}: {error:#}",
                                path.display()
                            );
                        }
                        None => anyhow::bail!(
                            "missing Xcode build liveness result; refusing Xcode cache target {}",
                            path.display()
                        ),
                    }
                }
                if target_kind == XcodeTargetKind::CoreSimulatorCaches {
                    match sim_state.as_ref() {
                        Some(Ok(false)) => {}
                        Some(Ok(true)) => {
                            anyhow::bail!(
                                "Simulator or CoreSimulator is running; refusing CoreSimulator Caches target {}",
                                path.display()
                            );
                        }
                        Some(Err(error)) => {
                            anyhow::bail!(
                                "cannot verify Simulator activity; refusing CoreSimulator Caches target {}: {error:#}",
                                path.display()
                            );
                        }
                        None => anyhow::bail!(
                            "missing Simulator liveness result; refusing CoreSimulator Caches target {}",
                            path.display()
                        ),
                    }
                }
                apply_filesystem_finding(self.name(), finding, ctx)?;
                Ok(removal_note(finding, path.display()))
            })();
            // A refusal costs only its own finding: a DerivedData folder that
            // holds a Git repository is refused by the sink, and stopping there
            // would strand every build tree after it. Each failure is recorded,
            // so the run still reports nonzero.
            match result {
                Ok(note) => outcome.record(finding, note),
                Err(error) => outcome.fail(error),
            }
        }
        Ok(outcome)
    }
}

/// What one DeviceSupport or DerivedData folder offers: itself, or, for a
/// DerivedData folder holding package checkouts, its directories but
/// `SourcePackages`. Any failure to inspect or measure it offers none of it.
fn support_findings(label: &str, note: &str, path: &Path) -> Result<Vec<Finding>> {
    if label == "DerivedData" && is_package_folder(path)? {
        let folder = path.file_name().unwrap_or_default().to_string_lossy();
        let package_note =
            format!("{note}. SwiftPM package checkouts here are Git clones and stay");
        let mut findings = Vec::new();
        for child in package_folder_children(path)? {
            let size = dir_measure(&child)?;
            findings.push(Finding::sized(
                format!(
                    "{label}: {folder}/{}",
                    child.file_name().unwrap_or_default().to_string_lossy()
                ),
                Some(child),
                size,
                package_note.clone(),
                escalate(4, size.allocated),
                Action::Trash,
            ));
        }
        return Ok(findings);
    }
    let size = dir_measure(path)?;
    Ok(vec![Finding::sized(
        format!(
            "{label}: {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ),
        Some(path.to_path_buf()),
        size,
        note,
        escalate(4, size.allocated),
        Action::Trash,
    )])
}

/// The workspace a DerivedData folder was built from, as Xcode records it in
/// the folder's `info.plist`, and whether that path still exists.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Workspace {
    Present(PathBuf),
    Gone(PathBuf),
}

impl Workspace {
    fn note(&self) -> String {
        match self {
            Self::Present(path) => format!("workspace: {}", path.display()),
            Self::Gone(path) => format!("workspace no longer exists: {}", path.display()),
        }
    }
}

/// Far above the few hundred bytes Xcode writes; a larger file is not one.
const WORKSPACE_PLIST_LIMIT: u64 = 64 * 1024;

/// Optional evidence, so every failure is no claim rather than an error: an
/// unreadable, oversized, binary or malformed plist, a relative path, or a
/// workspace whose existence cannot be read (only `NotFound` says it is gone),
/// or one on a volume that is not mounted (`on_unmounted_volume`).
fn workspace_of(folder: &Path) -> Option<Workspace> {
    let path = parse_workspace_path(&read_workspace_plist(folder)?)?;
    match std::fs::symlink_metadata(&path) {
        Ok(_) => Some(Workspace::Present(path)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            (!on_unmounted_volume(&path)).then_some(Workspace::Gone(path))
        }
        Err(_) => None,
    }
}

/// Whether `path` lies under `/Volumes/<name>` and that mount point does not
/// exist: a project on a disk that is unplugged reads `NotFound` as well, and
/// says nothing about whether the workspace is gone.
fn on_unmounted_volume(path: &Path) -> bool {
    let mut components = path.components();
    let (Some(Component::RootDir), Some(Component::Normal(volumes)), Some(Component::Normal(name))) =
        (components.next(), components.next(), components.next())
    else {
        return false;
    };
    volumes == "Volumes" && std::fs::symlink_metadata(Path::new("/Volumes").join(name)).is_err()
}

/// Opened without following a link and without blocking, as vendor files are
/// (`agents::codex_regular_file`): a link, FIFO or directory planted at the
/// name is not the plist, and a FIFO cannot stall the scan.
fn read_workspace_plist(folder: &Path) -> Option<Vec<u8>> {
    use rustix::fs::{Mode, OFlags};
    use std::io::Read;

    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let descriptor = rustix::fs::open(folder.join("info.plist"), flags, Mode::empty()).ok()?;
    let file = std::fs::File::from(descriptor);
    if !file.metadata().ok()?.file_type().is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(WORKSPACE_PLIST_LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= WORKSPACE_PLIST_LIMIT).then_some(bytes)
}

/// The absolute path in the first `<key>WorkspacePath</key>` of an XML
/// property list, read only as Xcode writes it: the key, optional whitespace,
/// then `<string>…</string>` holding text and the five predefined XML
/// entities. Anything else — a binary plist, another `&`, markup inside the
/// string, a relative path — is no claim.
fn parse_workspace_path(bytes: &[u8]) -> Option<PathBuf> {
    const KEY: &[u8] = b"<key>WorkspacePath</key>";
    const ENTITIES: [(&str, char); 5] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
    ];
    let find = |haystack: &[u8], needle: &[u8]| {
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    };
    let after_key = &bytes[find(bytes, KEY)? + KEY.len()..];
    let value = after_key.trim_ascii_start().strip_prefix(b"<string>")?;
    let text = std::str::from_utf8(&value[..find(value, b"</string>")?]).ok()?;
    let mut decoded = String::with_capacity(text.len());
    let mut remaining = text;
    while let Some(index) = remaining.find(['&', '<']) {
        decoded.push_str(&remaining[..index]);
        let (entity, character) = ENTITIES
            .iter()
            .find(|(entity, _)| remaining[index..].starts_with(entity))?;
        decoded.push(*character);
        remaining = &remaining[index + entity.len()..];
    }
    decoded.push_str(remaining);
    let path = PathBuf::from(decoded);
    path.is_absolute().then_some(path)
}

/// Why a DerivedData folder is still in use while Xcode runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InUse {
    /// A regular file under it changed within the activity window.
    Recent,
    /// An Xcode-family process holds a file under it open.
    Open,
}

/// Whether `folder`, a DerivedData folder, is in use. With no Xcode-family
/// process running, nothing is. Otherwise a build writes there constantly,
/// and the compilers and linkers it runs are not Xcode processes, so the age
/// of its newest regular file is the main guard: one changed within the
/// activity window stays. A file an Xcode process holds open there — an open
/// workspace's index — keeps it too. A folder holding no regular file yet is
/// judged by its own modification time. A modification time that cannot be
/// read refuses rather than guesses. Apply probes Xcode's open files once for
/// its plan and judges each folder's age as it reaches it.
fn derived_data_in_use(
    folder: &Path,
    activity: &XcodeActivity,
    active_days: u32,
) -> Result<Option<InUse>> {
    use std::os::unix::fs::MetadataExt;

    let XcodeActivity::Active { open_files } = activity else {
        return Ok(None);
    };
    let canonical = folder
        .canonicalize()
        .with_context(|| format!("cannot resolve DerivedData folder {}", folder.display()))?;
    let device = std::fs::metadata(&canonical)
        .with_context(|| format!("cannot inspect DerivedData folder {}", folder.display()))?
        .dev();
    // Only a file on the folder's own volume can lie in it, whatever its name
    // says; that also leaves network mounts, other disks and devices aside.
    let same_volume = open_files
        .iter()
        .filter(|file| file.dev == device)
        .collect::<Vec<_>>();
    if !same_volume.is_empty() {
        // For a file it could not name, Apple's lsof prints the mount it lies
        // on followed by that mount's source in parentheses, read from the
        // filesystem (`dmnt.c`, `print.c`): such a name places nothing.
        let fallback = format!(
            " ({})",
            crate::safety::volume_mount_source(&canonical)?.to_string_lossy()
        );
        if let Some(file) = same_volume.iter().find(|file| {
            file.path
                .as_os_str()
                .as_encoded_bytes()
                .ends_with(fallback.as_bytes())
        }) {
            anyhow::bail!(
                "lsof could not name a file Xcode holds open on this volume (`{}`), so whether it lies in {} is unknown",
                file.path.display(),
                folder.display()
            );
        }
    }
    if same_volume
        .iter()
        .any(|file| file.path.starts_with(folder) || file.path.starts_with(&canonical))
        || held_open_by_identity(folder, &same_volume)?
    {
        return Ok(Some(InUse::Open));
    }
    let (_, newest) = crate::safety::dir_stats(folder)?;
    let mut newest = newest.ok_or_else(|| {
        anyhow::anyhow!(
            "cannot read every modification time under {}, so whether Xcode still uses it is unknown",
            folder.display()
        )
    })?;
    // A folder holding no regular file yet — one a build has just created —
    // is judged by its own modification time, not read as maximally stale.
    if newest == std::time::UNIX_EPOCH {
        newest = std::fs::symlink_metadata(folder)
            .and_then(|metadata| metadata.modified())
            .with_context(|| format!("cannot inspect DerivedData folder {}", folder.display()))?;
    }
    let window = std::time::Duration::from_secs(u64::from(active_days).saturating_mul(86_400));
    let cutoff = std::time::SystemTime::now()
        .checked_sub(window)
        .unwrap_or(std::time::UNIX_EPOCH);
    Ok((newest > cutoff).then_some(InUse::Recent))
}

/// Whether an open file lies in `folder` under another spelling: the kernel
/// can name it through a link, or through the `/System/Volumes/Data` firmlink
/// that `realpath` keeps as given. Each open file's DerivedData children — the
/// path up to the component after each `DerivedData` in it — are looked up and
/// compared with `folder` by device and inode. One that no longer exists names no
/// folder; any other failure to look it up refuses.
/// Whether any path in `paths` passes through a folder matching `parent_fold`
/// (case/APFS-folded) whose immediate child resolves by `(dev, ino)` to `wanted`.
pub(super) fn matches_folder_child_identity<'a>(
    wanted: (u64, u64),
    paths: impl IntoIterator<Item = &'a Path>,
    parent_fold: &str,
    context_noun: &str,
) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;

    for candidate in paths {
        let components = candidate.components().collect::<Vec<_>>();
        for (index, component) in components.iter().enumerate() {
            let is_parent = match component.as_os_str().to_str() {
                Some(text) => crate::ops::artifacts::fold_apfs_ascii(text) == parent_fold,
                None => component.as_os_str().eq_ignore_ascii_case(parent_fold),
            };
            if !is_parent || index + 1 >= components.len() {
                continue;
            }
            let child = components[..=index + 1].iter().collect::<PathBuf>();
            match std::fs::metadata(&child) {
                Ok(metadata) if (metadata.dev(), metadata.ino()) == wanted => {
                    return Ok(true);
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!(
                            "cannot inspect the folder of {context_noun} {}",
                            child.display()
                        )
                    });
                }
            }
        }
    }
    Ok(false)
}

fn held_open_by_identity(folder: &Path, open_files: &[&OpenFile]) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;

    let wanted = std::fs::symlink_metadata(folder)
        .with_context(|| format!("cannot inspect DerivedData folder {}", folder.display()))?;
    matches_folder_child_identity(
        (wanted.dev(), wanted.ino()),
        open_files.iter().map(|file| file.path.as_path()),
        "deriveddata",
        "an open file",
    )
}

/// Whether a DerivedData folder is offered directory by directory: it holds
/// SwiftPM package checkouts — Git clones, which the deletion sink never
/// removes — and is not itself a Git repository or worktree. A repository's
/// directories are its worktree, which splitting would hand to the sink one by
/// one past the marker that makes it refuse the whole folder.
fn is_package_folder(folder: &Path) -> Result<bool> {
    Ok(holds_package_checkouts(folder)? && !has_git_marker(folder)?)
}

/// Whether a DerivedData folder holds SwiftPM package checkouts.
fn holds_package_checkouts(folder: &Path) -> Result<bool> {
    let checkouts = folder.join("SourcePackages/checkouts");
    match std::fs::symlink_metadata(&checkouts) {
        Ok(metadata) if metadata.file_type().is_dir() => {}
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", checkouts.display()));
        }
    }
    let first = std::fs::read_dir(&checkouts)
        .with_context(|| format!("cannot read {}", checkouts.display()))?
        .next()
        .transpose()
        .with_context(|| format!("cannot read {}", checkouts.display()))?;
    Ok(first.is_some())
}

/// Every real directory of a DerivedData folder holding package checkouts but
/// `SourcePackages`, which holds them: all of it is build output Xcode rebuilds.
fn package_folder_children(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut children = Vec::new();
    for entry in std::fs::read_dir(folder)
        .with_context(|| format!("cannot read DerivedData folder {}", folder.display()))?
    {
        let entry = entry
            .with_context(|| format!("cannot read DerivedData folder {}", folder.display()))?;
        let file_type = entry
            .file_type()
            .with_context(|| format!("cannot inspect {}", entry.path().display()))?;
        if file_type.is_dir() && !is_source_packages(&entry.file_name()) {
            children.push(entry.path());
        }
    }
    children.sort();
    Ok(children)
}

/// `SourcePackages` under APFS Unicode full-casefolding (ASCII case plus
/// `U+017F` long s, which APFS folds onto `s`).
pub(crate) fn is_source_packages(name: &OsStr) -> bool {
    match name.to_str() {
        Some(text) => crate::ops::artifacts::fold_apfs_ascii(text) == "sourcepackages",
        None => name
            .as_encoded_bytes()
            .eq_ignore_ascii_case(b"SourcePackages"),
    }
}

/// Refuses `SourcePackages` in a DerivedData folder: its checkouts are Git
/// clones, which devtrim never deletes, however the finding reached apply.
fn refuse_package_checkouts(path: &Path, derived_data: &Path) -> Result<()> {
    let in_folder = path
        .parent()
        .is_some_and(|folder| folder.parent() == Some(derived_data));
    if in_folder && path.file_name().is_some_and(is_source_packages) {
        anyhow::bail!(
            "refusing the SwiftPM package checkouts at {}: they are Git clones",
            path.display()
        );
    }
    Ok(())
}

/// Whether `path` is a directory a scan offers inside a DerivedData folder
/// holding package checkouts: a direct child of a real folder that still
/// holds them and is still no repository.
fn is_package_folder_child(path: &Path, derived_data: &Path) -> Result<bool> {
    let Some(folder) = path
        .parent()
        .filter(|folder| folder.parent() == Some(derived_data))
    else {
        return Ok(false);
    };
    let folder_is_directory = std::fs::symlink_metadata(folder)
        .with_context(|| format!("cannot inspect DerivedData folder {}", folder.display()))?
        .file_type()
        .is_dir();
    Ok(folder_is_directory && is_package_folder(folder)?)
}

fn authorize_xcode_target(path: &Path, home: &Path) -> Result<XcodeTargetKind> {
    super::reject_non_normal_raw_path(path, "Xcode")?;
    let derived_data = home.join("Library/Developer/Xcode/DerivedData");
    refuse_package_checkouts(path, &derived_data)?;
    let device_support = TARGETS
        .iter()
        .filter(|(label, _, _)| *label != "DerivedData")
        .any(|(_, relative, _)| {
            path.parent() == Some(home.join("Library").join(relative).as_path())
        });
    let xcode_cache = home.join("Library").join(XCODE_CACHE_RELATIVE);
    let sim_caches = home.join("Library").join(CORESIMULATOR_CACHES_RELATIVE);
    let kind = if device_support {
        XcodeTargetKind::DeviceSupport
    } else if path.parent() == Some(derived_data.as_path())
        || is_package_folder_child(path, &derived_data)?
    {
        XcodeTargetKind::DerivedData
    } else if path == xcode_cache {
        XcodeTargetKind::XcodeCache
    } else if path == sim_caches {
        XcodeTargetKind::CoreSimulatorCaches
    } else {
        anyhow::bail!(
            "refusing Xcode target outside direct DeviceSupport or DerivedData children (or Xcode/CoreSimulator caches): {}",
            path.display()
        )
    };
    let metadata = std::fs::symlink_metadata(path)
        .with_context(|| format!("cannot inspect Xcode target {}", path.display()))?;
    if !metadata.file_type().is_dir() {
        anyhow::bail!("refusing non-directory Xcode target: {}", path.display());
    }
    Ok(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_context(home: std::path::PathBuf) -> Ctx {
        Ctx::for_test(home)
    }

    #[test]
    fn scan_skips_derived_data_when_an_xcode_build_is_running_or_unknown() {
        let home =
            std::env::temp_dir().join(format!("devtrim-xcode-scan-live-{}", std::process::id()));
        crate::ops::remove_test_path(&home);
        std::fs::create_dir_all(home.join("Library/Developer/Xcode/DerivedData/project")).unwrap();
        std::fs::create_dir_all(home.join("Library/Developer/Xcode/iOS DeviceSupport/device"))
            .unwrap();
        let ctx = test_context(home.clone());

        let running = Xcode
            .scan_with_xcode_build_state(
                &ctx,
                Ok(XcodeActivity::Active {
                    open_files: Vec::new(),
                }),
            )
            .unwrap();
        assert_eq!(
            running.len(),
            1,
            "PV xcode/active-empty-folder: a just-created DerivedData folder was offered while Xcode runs"
        );
        assert!(running[0].label.starts_with("iOS DeviceSupport"));
        assert!(
            ctx.take_diagnostics()
                .iter()
                .any(|message| message.contains("skipping DerivedData still in use"))
        );

        // A failed probe blocks DerivedData alone and reports it; the
        // DeviceSupport beside it is still offered.
        let unknown = Xcode
            .scan_with_xcode_build_state(&ctx, Err(anyhow::anyhow!("probe failed")))
            .unwrap();
        assert!(
            unknown
                .iter()
                .any(|finding| finding.label.starts_with("iOS DeviceSupport"))
                && unknown.iter().all(|finding| finding
                    .target()
                    .is_none_or(|path| !path.ends_with("DerivedData/project")))
                && unknown.iter().any(|finding| finding
                    .scan_error()
                    .is_some_and(|error| error.contains("cannot verify Xcode build activity"))),
            "PV xcode/probe-contained: {unknown:?}"
        );
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn scan_offers_only_real_directories_as_xcode_support_children() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-shape-scan");
        let root = fixture.path().to_path_buf();
        let device_support = root.join("Library/Developer/Xcode/iOS DeviceSupport");
        let derived_data = root.join("Library/Developer/Xcode/DerivedData");
        std::fs::create_dir_all(device_support.join("iPhone18,2 27.0 (24A437)")).unwrap();
        std::fs::create_dir_all(derived_data.join("project-abc")).unwrap();
        std::fs::create_dir_all(root.join("elsewhere")).unwrap();
        // Finder writes `.DS_Store` beside the symbol directories; it is not a
        // symbol cache, and a symlink child would borrow the category's authority
        // for whatever it points at.
        std::fs::write(device_support.join(".DS_Store"), "finder").unwrap();
        std::fs::write(derived_data.join(".DS_Store"), "finder").unwrap();
        std::os::unix::fs::symlink(root.join("elsewhere"), device_support.join("linked")).unwrap();
        let home = root.canonicalize().unwrap();

        let findings = Xcode
            .scan_with_xcode_build_state(&test_context(home.clone()), Ok(XcodeActivity::Idle))
            .unwrap();

        let mut labels: Vec<_> = findings
            .iter()
            .filter(|finding| finding.action != Action::None)
            .map(|finding| finding.label.as_str())
            .collect();
        labels.sort_unstable();
        assert_eq!(
            labels,
            [
                "DerivedData: project-abc",
                "iOS DeviceSupport: iPhone18,2 27.0 (24A437)"
            ]
        );
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn apply_refuses_a_non_directory_xcode_support_child() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-shape-apply");
        let root = fixture.path().to_path_buf();
        let device_support = root.join("Library/Developer/Xcode/iOS DeviceSupport");
        std::fs::create_dir_all(device_support.join("real-build")).unwrap();
        std::fs::create_dir_all(root.join("elsewhere")).unwrap();
        std::fs::write(device_support.join(".DS_Store"), "keep").unwrap();
        std::fs::write(root.join("elsewhere/sentinel"), "keep").unwrap();
        std::os::unix::fs::symlink(root.join("elsewhere"), device_support.join("linked")).unwrap();
        let home = root.canonicalize().unwrap();
        let device_support = home.join("Library/Developer/Xcode/iOS DeviceSupport");
        let ctx = test_context(home.clone());
        let finding = |name: &str| {
            Finding::new(
                format!("iOS DeviceSupport: {name}"),
                Some(device_support.join(name)),
                4,
                "test",
                4,
                Action::Shred,
            )
        };

        for name in [".DS_Store", "linked"] {
            let outcome = Xcode
                .apply_with_xcode_build_state(&[finding(name)], &ctx, None)
                .unwrap();
            assert_eq!(
                outcome.summary.items_touched, 0,
                "PV xcode/non-directory-target: {name} was touched"
            );
            assert_eq!(
                outcome.errors.len(),
                1,
                "PV xcode/non-directory-target: {name}"
            );
            assert!(
                outcome.errors[0].contains("refusing non-directory Xcode target"),
                "PV xcode/non-directory-target: {name}: {:?}",
                outcome.errors
            );
        }
        assert_eq!(
            std::fs::read_to_string(device_support.join(".DS_Store")).unwrap(),
            "keep"
        );
        assert_eq!(
            std::fs::read_to_string(home.join("elsewhere/sentinel")).unwrap(),
            "keep"
        );

        // Positive control: the same apply removes a real directory child.
        let outcome = Xcode
            .apply_with_xcode_build_state(&[finding("real-build")], &ctx, None)
            .unwrap();
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert_eq!(outcome.summary.items_touched, 1);
        assert!(!device_support.join("real-build").exists());
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn forged_actionable_archive_is_rejected() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-forged");
        let home = fixture.path().to_path_buf();
        let archive = home.join("Library/Developer/Xcode/Archives/release.xcarchive");
        std::fs::create_dir_all(&archive).unwrap();
        let home = home.canonicalize().unwrap();
        let archive = home.join("Library/Developer/Xcode/Archives/release.xcarchive");
        let sentinel = archive.join("sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        let finding = Finding::new(
            "forged Xcode Archive",
            Some(archive),
            4,
            "test",
            9,
            Action::Shred,
        );
        let ctx = Ctx {
            diagnostic_output: crate::safety::DiagnosticOutput::Stderr,
            ..Ctx::for_test(home.clone())
        };

        let outcome = Xcode.apply(&[finding], &ctx).unwrap();

        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1);
        assert!(sentinel.exists());
        crate::ops::remove_test_path(home);
    }

    /// A DerivedData folder that holds a Git repository — here one forged over
    /// a package checkout, which a scan offers only directory by directory —
    /// is refused by the sink. That refusal must cost only its own folder, not
    /// every build tree after it in the plan.
    #[test]
    fn a_refused_derived_data_folder_does_not_block_the_rest_of_the_plan() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-continue");
        let root = fixture.path().to_path_buf();
        let derived_data = root.join("Library/Developer/Xcode/DerivedData");
        let checkout = derived_data.join("WithPackages/SourcePackages/checkouts/package/.git");
        std::fs::create_dir_all(&checkout).unwrap();
        std::fs::write(checkout.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::create_dir_all(derived_data.join("Plain/Build")).unwrap();
        std::fs::write(derived_data.join("Plain/Build/output"), "remove").unwrap();
        let home = root.canonicalize().unwrap();
        let derived_data = home.join("Library/Developer/Xcode/DerivedData");
        let finding = |name: &str| {
            Finding::new(
                format!("DerivedData: {name}"),
                Some(derived_data.join(name)),
                4,
                "test",
                9,
                Action::Shred,
            )
        };

        let outcome = Xcode
            .apply_with_xcode_build_state(
                &[finding("WithPackages"), finding("Plain")],
                &test_context(home.clone()),
                Some(Ok(XcodeActivity::Idle)),
            )
            .unwrap();

        assert_eq!(outcome.errors.len(), 1, "{:?}", outcome.errors);
        assert!(
            derived_data
                .join("WithPackages/SourcePackages/checkouts/package/.git/HEAD")
                .exists()
        );
        assert_eq!(
            outcome.summary.items_touched, 1,
            "PV xcode/continue-past-refusal: {:?}",
            outcome.errors
        );
        assert!(
            !derived_data.join("Plain").exists(),
            "PV xcode/continue-past-refusal: a refused folder blocked the DerivedData after it"
        );
        crate::ops::remove_test_path(root);
    }

    /// A DerivedData folder of a project using a package: Xcode's checkout of
    /// it is a Git clone beside the folder's build output.
    fn package_folder(folder: &Path) {
        let checkout = folder.join("SourcePackages/checkouts/Example");
        std::fs::create_dir_all(checkout.join(".git/objects")).unwrap();
        std::fs::write(checkout.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(checkout.join("Package.swift"), "// package\n").unwrap();
        std::fs::create_dir_all(folder.join("SourcePackages/repositories/Example-1a2b/objects"))
            .unwrap();
        for child in [
            "Build/Products/Debug",
            "Index.noindex/DataStore",
            "Logs/Build",
        ] {
            std::fs::create_dir_all(folder.join(child)).unwrap();
            std::fs::write(folder.join(child).join("output"), "rebuilt").unwrap();
        }
        std::fs::write(folder.join("info.plist"), "<plist/>").unwrap();
    }

    /// The sink never removes a Git repository, and each package checkout
    /// Xcode keeps in a DerivedData folder is one, so such a folder could
    /// never be cleaned. A scan offers its build output instead — every
    /// directory but `SourcePackages` — and apply removes exactly that.
    #[test]
    fn a_derived_data_folder_holding_package_checkouts_is_cleaned_around_them() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-packages");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let home = root.canonicalize().unwrap();
        let derived_data = home.join("Library/Developer/Xcode/DerivedData");
        package_folder(&derived_data.join("App-pkg"));
        std::fs::create_dir_all(derived_data.join("App-plain/Build")).unwrap();
        std::fs::write(derived_data.join("App-plain/Build/output"), "rebuilt").unwrap();
        let ctx = test_context(home.clone());

        let mut findings = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(XcodeActivity::Idle))
            .unwrap();

        let mut offered: Vec<_> = findings
            .iter()
            .filter_map(Finding::target)
            .map(|path| path.strip_prefix(&derived_data).unwrap().to_path_buf())
            .collect();
        offered.sort();
        assert!(
            !offered.contains(&PathBuf::from("App-pkg/SourcePackages")),
            "PV xcode/package-checkouts-offered: {offered:?}"
        );
        assert_eq!(
            offered,
            [
                "App-pkg/Build",
                "App-pkg/Index.noindex",
                "App-pkg/Logs",
                "App-plain"
            ]
            .map(PathBuf::from)
        );
        crate::report::effective_actions(&mut findings, true);
        let outcome = Xcode
            .apply_with_xcode_build_state(&findings, &ctx, Some(Ok(XcodeActivity::Idle)))
            .unwrap();
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert_eq!(outcome.summary.items_touched, 4);
        assert!(!derived_data.join("App-pkg/Build").exists());
        assert!(!derived_data.join("App-plain").exists());
        assert!(
            derived_data
                .join("App-pkg/SourcePackages/checkouts/Example/.git/HEAD")
                .exists()
        );
        assert!(derived_data.join("App-pkg/info.plist").exists());
        crate::ops::remove_test_path(root);
    }

    /// A DerivedData folder that is itself a Git repository is never split:
    /// its directories are that repository's worktree, which a whole-folder
    /// deletion would refuse. Apply refuses a forged directory of it too.
    #[test]
    fn a_derived_data_folder_that_is_a_repository_is_never_split() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-repository-folder");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let home = root.canonicalize().unwrap();
        let folder = home.join("Library/Developer/Xcode/DerivedData/App-repo");
        package_folder(&folder);
        std::fs::create_dir_all(folder.join(".git")).unwrap();
        std::fs::write(folder.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let ctx = test_context(home.clone());

        let findings = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(XcodeActivity::Idle))
            .unwrap();

        let split: Vec<_> = findings
            .iter()
            .filter_map(Finding::target)
            .filter(|path| path.parent() == Some(folder.as_path()))
            .collect();
        assert!(
            split.is_empty(),
            "PV xcode/repository-folder-scan: a repository's directories were offered: {split:?}"
        );
        let forged = Finding::new(
            "forged directory of a repository",
            Some(folder.join("Build")),
            4,
            "test",
            9,
            Action::Shred,
        );
        let outcome = Xcode
            .apply_with_xcode_build_state(&[forged], &ctx, Some(Ok(XcodeActivity::Idle)))
            .unwrap();
        assert!(
            outcome.summary.items_touched == 0
                && folder.join("Build/Products/Debug/output").exists(),
            "PV xcode/repository-folder-apply: {outcome:?}"
        );
        crate::ops::remove_test_path(root);
    }

    /// The checkouts are Git clones, so a finding naming the directory that
    /// holds them is refused in any spelling, however it reached apply.
    #[test]
    fn apply_never_removes_the_package_checkouts() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-packages-kept");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let home = root.canonicalize().unwrap();
        let folder = home.join("Library/Developer/Xcode/DerivedData/App-pkg");
        package_folder(&folder);
        let ctx = test_context(home.clone());

        for name in ["SourcePackages", "sourcepackages"] {
            let forged = Finding::new(
                "forged package checkouts",
                Some(folder.join(name)),
                4,
                "test",
                9,
                Action::Shred,
            );
            let outcome = Xcode
                .apply_with_xcode_build_state(&[forged], &ctx, Some(Ok(XcodeActivity::Idle)))
                .unwrap();
            assert!(
                outcome.summary.items_touched == 0
                    && outcome
                        .errors
                        .iter()
                        .any(|error| error.contains("SwiftPM package checkouts")),
                "PV xcode/package-checkouts-kept: {name}: {outcome:?}"
            );
        }
        assert!(
            folder
                .join("SourcePackages/checkouts/Example/.git/HEAD")
                .exists()
        );
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn forged_nested_derived_data_target_is_rejected_before_liveness() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-nested");
        let root = fixture.path().to_path_buf();
        let target = root.join("Library/Developer/Xcode/DerivedData/project/nested");
        std::fs::create_dir_all(&target).unwrap();
        let sentinel = target.join("sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        let home = root.canonicalize().unwrap();
        let target = home.join("Library/Developer/Xcode/DerivedData/project/nested");
        let finding = Finding::new(
            "forged nested DerivedData",
            Some(target),
            4,
            "test",
            9,
            Action::Shred,
        );

        let outcome = Xcode
            .apply_with_xcode_build_state(&[finding], &test_context(home.clone()), None)
            .unwrap();

        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1);
        assert!(outcome.errors[0].contains("outside direct DeviceSupport or DerivedData"));
        assert!(sentinel.exists());
        crate::ops::remove_test_path(root);
    }

    /// An open file as `lsof` reports it: its own device, and its name.
    fn open_at(path: PathBuf) -> OpenFile {
        use std::os::unix::fs::MetadataExt;
        let dev = std::fs::metadata(&path).map_or(0, |metadata| metadata.dev());
        OpenFile { dev, path }
    }

    fn aged_file(path: &Path, days: u64) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
        let when = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(when)
            .unwrap();
    }

    /// While Xcode runs, each DerivedData folder is judged on its own (observed:
    /// five stale `App-*` duplicates kept while one project built). A folder
    /// changed within the activity window stays — a build writes there all the
    /// time, and the compilers it runs are not Xcode processes — and so does
    /// one holding a file an Xcode process has open, such as the index of an
    /// open workspace; an old, closed folder is offered, and a package folder
    /// is judged whole before it is split. Apply judges each again.
    #[test]
    fn while_xcode_runs_only_old_closed_derived_data_is_offered() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-active");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let derived_data = home.join("Library/Developer/Xcode/DerivedData");
        aged_file(&derived_data.join("Old-a/Build/out.o"), 10);
        aged_file(&derived_data.join("Fresh-b/Build/out.o"), 0);
        aged_file(
            &derived_data.join("Open-c/Index.noindex/DataStore/v5/db"),
            10,
        );
        aged_file(&derived_data.join("Pkg-d/Build/out.o"), 10);
        aged_file(
            &derived_data.join("Pkg-d/SourcePackages/checkouts/dep/README"),
            10,
        );
        // An old `Build` in a folder that changed today: judged alone it
        // would go, so only judging it with its folder keeps it.
        aged_file(&derived_data.join("PkgFresh-e/Build/out.o"), 10);
        aged_file(&derived_data.join("PkgFresh-e/Index.noindex/fresh"), 0);
        aged_file(
            &derived_data.join("PkgFresh-e/SourcePackages/checkouts/dep/README"),
            10,
        );
        let open = derived_data.join("Open-c/Index.noindex/DataStore/v5/db");
        let mut ctx = test_context(home.clone());
        ctx.active_days = 3;
        let active = || XcodeActivity::Active {
            open_files: vec![open_at(open.clone())],
        };

        let findings = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(active()))
            .unwrap();

        let mut offered = findings
            .iter()
            .filter_map(Finding::target)
            .filter(|path| path.starts_with(&derived_data))
            .collect::<Vec<_>>();
        offered.sort();
        assert_eq!(
            offered,
            vec![
                derived_data.join("Old-a").as_path(),
                derived_data.join("Pkg-d/Build").as_path()
            ],
            "PV xcode/active-folders: a fresh or open folder was offered while Xcode runs"
        );
        let diagnostics = ctx.take_diagnostics();
        assert!(
            diagnostics.iter().any(|message| message
                .contains("2 DerivedData folder(s) changed in the last 3 days")
                && message.contains("1 open in Xcode")),
            "{diagnostics:?}"
        );

        let idle = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(XcodeActivity::Idle))
            .unwrap();
        assert!(
            idle.iter()
                .filter_map(Finding::target)
                .any(|path| path == derived_data.join("Fresh-b")),
            "positive control: with Xcode closed every folder is offered"
        );

        let forged =
            |path: PathBuf| Finding::new("DerivedData", Some(path), 1, "test", 4, Action::Shred);
        let refused = Xcode
            .apply_with_xcode_build_state(
                &[
                    forged(derived_data.join("Fresh-b")),
                    forged(derived_data.join("Open-c")),
                    forged(derived_data.join("PkgFresh-e/Build")),
                ],
                &ctx,
                Some(Ok(active())),
            )
            .unwrap();
        assert!(
            refused.summary.items_touched == 0
                && refused.errors.len() == 3
                && refused
                    .errors
                    .iter()
                    .any(|error| error.contains("changed in the last 3 days"))
                && refused
                    .errors
                    .iter()
                    .any(|error| error.contains("open in Xcode"))
                && derived_data.join("Fresh-b/Build/out.o").exists()
                && open.exists(),
            "PV xcode/active-apply: {refused:?}"
        );
        let removed = Xcode
            .apply_with_xcode_build_state(
                &[forged(derived_data.join("Old-a"))],
                &ctx,
                Some(Ok(active())),
            )
            .unwrap();
        assert!(removed.errors.is_empty(), "{removed:?}");
        assert!(!derived_data.join("Old-a").exists());
    }

    /// A DerivedData folder that is itself a link to a folder of another name
    /// — moved to a larger disk, say — makes `lsof` name the files Xcode holds
    /// under the link's target, with no `DerivedData` component to match by
    /// identity. The folder's real path is what still matches them.
    #[test]
    fn an_open_file_is_matched_under_the_folders_real_path() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-canonical");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let moved = home.join("elsewhere/BuildProducts");
        aged_file(&moved.join("Open-c/Index.noindex/db"), 10);
        std::fs::create_dir_all(home.join("Library/Developer/Xcode")).unwrap();
        std::os::unix::fs::symlink(&moved, home.join("Library/Developer/Xcode/DerivedData"))
            .unwrap();
        let mut ctx = test_context(home);
        ctx.active_days = 3;
        let activity = XcodeActivity::Active {
            open_files: vec![open_at(moved.join("Open-c/Index.noindex/db"))],
        };

        let findings = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(activity))
            .unwrap();

        assert!(
            findings
                .iter()
                .filter_map(Finding::target)
                .all(|path| !path.ends_with("Open-c")),
            "PV xcode/active-canonical: a folder held open under its real path was offered"
        );
    }

    /// The kernel may name an open file through a spelling the scan does not
    /// use — a link, or the `/System/Volumes/Data` firmlink, which `realpath`
    /// keeps as given. The folder an open file lies in is therefore matched by
    /// device and inode too, not only by spelling.
    #[test]
    fn an_open_file_is_matched_by_the_folders_identity() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-identity");
        let real = fixture.path().join("real-home");
        std::fs::create_dir_all(&real).unwrap();
        let real = real.canonicalize().unwrap();
        let alias = fixture.path().canonicalize().unwrap().join("alias-home");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        aged_file(
            &real.join("Library/Developer/Xcode/DerivedData/Open-c/Index.noindex/db"),
            10,
        );
        aged_file(
            &real.join("Library/Developer/Xcode/DerivedData/Old-a/Build/out.o"),
            10,
        );
        let mut ctx = test_context(real.clone());
        ctx.active_days = 3;
        let activity = XcodeActivity::Active {
            open_files: vec![open_at(
                alias.join("Library/Developer/Xcode/DerivedData/Open-c/Index.noindex/db"),
            )],
        };

        let findings = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(activity))
            .unwrap();

        let offered = findings
            .iter()
            .filter_map(Finding::target)
            .collect::<Vec<_>>();
        assert_eq!(
            offered,
            vec![
                real.join("Library/Developer/Xcode/DerivedData/Old-a")
                    .as_path()
            ],
            "PV xcode/active-identity-spelling: a folder held open under another spelling was offered"
        );
    }

    /// The identity match looks after every component named `DerivedData`,
    /// not only the first: a path can pass through another folder of that
    /// name — here a link to the home folder sits inside one — before it
    /// reaches Xcode's.
    #[test]
    fn the_identity_match_looks_past_an_earlier_derived_data_component() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-identity-nested");
        let real = fixture.path().join("real-home");
        std::fs::create_dir_all(&real).unwrap();
        let real = real.canonicalize().unwrap();
        let outer = fixture.path().canonicalize().unwrap().join("DerivedData");
        std::fs::create_dir_all(&outer).unwrap();
        std::os::unix::fs::symlink(&real, outer.join("home")).unwrap();
        aged_file(
            &real.join("Library/Developer/Xcode/DerivedData/Open-c/Index.noindex/db"),
            10,
        );
        let mut ctx = test_context(real.clone());
        ctx.active_days = 3;
        let activity = XcodeActivity::Active {
            open_files: vec![open_at(outer.join(
                "home/Library/Developer/Xcode/DerivedData/Open-c/Index.noindex/db",
            ))],
        };

        let findings = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(activity))
            .unwrap();

        assert!(
            findings
                .iter()
                .filter_map(Finding::target)
                .all(|path| !path.ends_with("Open-c")),
            "PV xcode/active-identity-every-component: an earlier DerivedData component hid the real one"
        );
    }

    /// For a file it could not name, Apple's lsof prints the mount it lies on
    /// and that mount's source in parentheses. On the folder's own volume that
    /// places nothing, so the folder cannot be judged and is reported; on
    /// another device, a network share say, the file cannot lie in the folder
    /// at all and is set aside. A real path ending in a parenthesis is kept.
    #[test]
    fn a_mount_fallback_name_on_the_folders_volume_refuses_the_folder() {
        use std::os::unix::fs::MetadataExt;

        let fixture = crate::ops::TestFixture::new("devtrim-xcode-mount-fallback");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let derived_data = home.join("Library/Developer/Xcode/DerivedData");
        aged_file(&derived_data.join("Old-a/Build/out.o"), 10);
        let device = std::fs::metadata(&derived_data).unwrap().dev();
        let source = crate::safety::volume_mount_source(&derived_data).unwrap();
        let fallback = PathBuf::from(format!(
            "/System/Volumes/Data ({})",
            source.to_string_lossy()
        ));
        let mut ctx = test_context(home.clone());
        ctx.active_days = 3;
        let scan = |open_files: Vec<OpenFile>| {
            Xcode
                .scan_with_xcode_build_state(&ctx, Ok(XcodeActivity::Active { open_files }))
                .unwrap()
        };
        let offered = |findings: &[Finding]| {
            findings
                .iter()
                .filter_map(Finding::target)
                .any(|path| path.ends_with("Old-a"))
        };

        let same_volume = scan(vec![OpenFile {
            dev: device,
            path: fallback.clone(),
        }]);
        assert!(
            !offered(&same_volume)
                && same_volume
                    .iter()
                    .filter_map(Finding::scan_error)
                    .any(|error| error.contains("could not name a file Xcode holds open")),
            "PV xcode/active-mount-fallback: {same_volume:?}"
        );
        let elsewhere = scan(vec![OpenFile {
            dev: device.wrapping_add(1),
            path: PathBuf::from("/Volumes/builds (server:/export)"),
        }]);
        assert!(
            offered(&elsewhere),
            "positive control: another device's file cannot lie here"
        );
        let helper = scan(vec![OpenFile {
            dev: device,
            path: home.join("App Helper (Renderer).app/Contents/MacOS/App Helper (Renderer)"),
        }]);
        assert!(
            offered(&helper),
            "a real path ending in a parenthesis must not refuse"
        );
    }

    /// A folder whose age cannot be read while Xcode runs blocks only itself
    /// and is reported; the folders beside it are still judged.
    #[test]
    fn an_unjudgeable_derived_data_folder_blocks_only_itself() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-unjudged");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let derived_data = home.join("Library/Developer/Xcode/DerivedData");
        aged_file(&derived_data.join("Old-a/Build/out.o"), 10);
        aged_file(&derived_data.join("Locked-b/Build/out.o"), 10);
        let locked =
            crate::ops::Unreadable::new(&derived_data.join("Locked-b/Build/sealed"), 0o000);
        let mut ctx = test_context(home.clone());
        ctx.active_days = 3;
        let activity = XcodeActivity::Active {
            open_files: vec![open_at(home.join("elsewhere"))],
        };

        let findings = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(activity))
            .unwrap();

        drop(locked);
        let offered = findings
            .iter()
            .filter_map(Finding::target)
            .collect::<Vec<_>>();
        assert_eq!(offered, vec![derived_data.join("Old-a").as_path()]);
        assert!(
            findings
                .iter()
                .filter_map(Finding::scan_error)
                .any(|error| error.contains("Locked-b")),
            "{findings:?}"
        );
    }

    #[test]
    fn derived_data_apply_refuses_a_running_or_unknown_xcode_build() {
        let home = std::env::temp_dir().join(format!("devtrim-xcode-live-{}", std::process::id()));
        crate::ops::remove_test_path(&home);
        let target = home.join("Library/Developer/Xcode/DerivedData/project");
        std::fs::create_dir_all(&target).unwrap();
        let sentinel = target.join("sentinel");
        std::fs::write(&sentinel, "keep").unwrap();
        let finding = Finding::new(
            "DerivedData: project",
            Some(target.clone()),
            4,
            "test",
            9,
            Action::Shred,
        );
        let ctx = Ctx {
            diagnostic_output: crate::safety::DiagnosticOutput::Stderr,
            ..Ctx::for_test(home.clone())
        };

        let running = Xcode
            .apply_with_xcode_build_state(
                std::slice::from_ref(&finding),
                &ctx,
                Some(Ok(XcodeActivity::Active {
                    open_files: Vec::new(),
                })),
            )
            .unwrap();
        assert!(
            running.errors[0].contains("Xcode is running"),
            "{:?}",
            running.errors
        );
        assert!(sentinel.exists());

        let unknown = Xcode
            .apply_with_xcode_build_state(
                &[finding],
                &ctx,
                Some(Err(anyhow::anyhow!("probe failed"))),
            )
            .unwrap();
        assert!(unknown.errors[0].contains("cannot verify Xcode build activity"));
        assert!(sentinel.exists());
        crate::ops::remove_test_path(home);
    }

    fn workspace_plist(path: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n\t<key>LastAccessedDate</key>\n\t<date>2026-11-16T01:20:53Z</date>\n\t<key>WorkspacePath</key>\n\t<string>{path}</string>\n</dict>\n</plist>\n"
        )
    }

    #[test]
    fn the_workspace_path_is_read_only_as_xcode_writes_it() {
        let parse = |text: &str| parse_workspace_path(text.as_bytes());
        assert_eq!(
            parse(&workspace_plist("/Users/me/App/ios/App.xcworkspace")),
            Some(PathBuf::from("/Users/me/App/ios/App.xcworkspace"))
        );
        assert_eq!(
            parse(&workspace_plist(
                "/w/R&amp;D &lt;1&gt; &quot;a&quot; &apos;b&apos;.xcodeproj"
            )),
            Some(PathBuf::from("/w/R&D <1> \"a\" 'b'.xcodeproj"))
        );
        assert_eq!(
            parse("<key>WorkspacePath</key><string>/no/whitespace</string>"),
            Some(PathBuf::from("/no/whitespace"))
        );
        for refused in [
            workspace_plist("/w/&#47;numeric"),
            workspace_plist("/w/bare & ampersand"),
            workspace_plist("/w/&amp"),
            workspace_plist("/w/<b>markup</b>"),
            workspace_plist("relative/App.xcworkspace"),
            workspace_plist(""),
            "<dict><key>LastAccessedDate</key><date>2026-11-16T01:20:53Z</date></dict>".into(),
            "<key>WorkspacePath</key>\n<date>2026-11-16T01:20:53Z</date>".into(),
            "<key>WorkspacePath</key>\n<string>/never/closed".into(),
        ] {
            assert_eq!(
                parse(&refused),
                None,
                "claimed a workspace from {refused:?}"
            );
        }
        // A binary plist holds the key's name as raw bytes, never as markup.
        let mut binary =
            b"bplist00\xd2\x01\x02\x03\x04_\x10\x0dWorkspacePath_\x10\x0f/w/App.xcodeproj".to_vec();
        binary.extend_from_slice(&[0x08, 0x0d, 0xff, 0x00]);
        assert_eq!(parse_workspace_path(&binary), None);
    }

    #[test]
    fn the_workspace_plist_is_read_only_as_a_small_regular_file() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-workspace-plist");
        let root = fixture.path().to_path_buf();
        let read = |name: &str| workspace_of(&root.join(name));
        std::fs::create_dir_all(root.join("plain")).unwrap();
        std::fs::write(
            root.join("plain/info.plist"),
            workspace_plist("/devtrim-no-such-folder/App.xcworkspace"),
        )
        .unwrap();
        // Positive control: the same plist read as a plain file is a claim.
        assert_eq!(
            read("plain"),
            Some(Workspace::Gone(PathBuf::from(
                "/devtrim-no-such-folder/App.xcworkspace"
            )))
        );

        std::fs::create_dir_all(root.join("linked")).unwrap();
        std::os::unix::fs::symlink(
            root.join("plain/info.plist"),
            root.join("linked/info.plist"),
        )
        .unwrap();
        assert_eq!(read("linked"), None, "a link at info.plist was followed");

        std::fs::create_dir_all(root.join("pipe")).unwrap();
        let status = std::process::Command::new("mkfifo")
            .arg(root.join("pipe/info.plist"))
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(read("pipe"), None, "a FIFO at info.plist was read");

        std::fs::create_dir_all(root.join("large")).unwrap();
        let mut large = workspace_plist("/devtrim-no-such-folder/App.xcworkspace");
        large.push_str(&" ".repeat(64 * 1024));
        std::fs::write(root.join("large/info.plist"), large).unwrap();
        assert_eq!(read("large"), None, "an oversized plist was read");

        std::fs::create_dir_all(root.join("missing")).unwrap();
        assert_eq!(read("missing"), None);

        // A path that exists, and one whose existence cannot be read: only
        // `NotFound` says a workspace is gone.
        std::fs::create_dir_all(root.join("present")).unwrap();
        std::fs::write(
            root.join("present/info.plist"),
            workspace_plist(&root.display().to_string()),
        )
        .unwrap();
        assert_eq!(read("present"), Some(Workspace::Present(root.clone())));
        std::fs::create_dir_all(root.join("unknowable")).unwrap();
        std::fs::write(
            root.join("unknowable/info.plist"),
            workspace_plist(
                &root
                    .join("plain/info.plist/below-a-file")
                    .display()
                    .to_string(),
            ),
        )
        .unwrap();
        assert_eq!(read("unknowable"), None);
    }

    /// Only a path below a `/Volumes/<name>` that does not exist is on an
    /// unmounted volume; a missing path anywhere else, or below a mounted
    /// volume, is not.
    #[test]
    fn a_workspace_below_a_missing_mount_point_is_on_an_unmounted_volume() {
        assert!(on_unmounted_volume(Path::new(
            "/Volumes/devtrim-no-such-volume/Work/App.xcworkspace"
        )));
        assert!(on_unmounted_volume(Path::new(
            "/Volumes/devtrim-no-such-volume"
        )));
        assert!(!on_unmounted_volume(Path::new(
            "/devtrim-no-such-folder/App.xcworkspace"
        )));
        assert!(!on_unmounted_volume(Path::new("/Volumes")));
        assert!(!on_unmounted_volume(Path::new(
            "Volumes/devtrim-no-such-volume/App.xcworkspace"
        )));
        // A mounted volume (the boot volume's `/Volumes` entry, when there is
        // one) is not unmounted, whatever is missing below it.
        if let Some(mounted) = std::fs::read_dir("/Volumes")
            .ok()
            .and_then(|mut entries| entries.find_map(Result::ok))
        {
            assert!(!on_unmounted_volume(
                &mounted
                    .path()
                    .join("devtrim-no-such-folder/App.xcworkspace")
            ));
        }
    }

    #[test]
    fn a_derived_data_note_names_its_workspace_and_whether_it_is_gone() {
        let fixture = crate::ops::TestFixture::new("devtrim-xcode-workspace-note");
        let root = fixture.path().to_path_buf();
        let derived_data = root.join("Library/Developer/Xcode/DerivedData");
        let existing = root.join("work/App.xcworkspace");
        std::fs::create_dir_all(&existing).unwrap();
        for folder in ["Gone-abc", "Here-abc", "Plain-abc", "Unplugged-abc"] {
            std::fs::create_dir_all(derived_data.join(folder).join("Build")).unwrap();
        }
        // A workspace on a disk that is not mounted reads `NotFound` too, yet
        // is no claim that it is gone.
        std::fs::write(
            derived_data.join("Unplugged-abc/info.plist"),
            workspace_plist("/Volumes/devtrim-no-such-volume/Work/App.xcworkspace"),
        )
        .unwrap();
        std::fs::write(
            derived_data.join("Gone-abc/info.plist"),
            workspace_plist("/devtrim-no-such-folder/Gone.xcworkspace"),
        )
        .unwrap();
        std::fs::write(
            derived_data.join("Here-abc/info.plist"),
            workspace_plist(&existing.display().to_string()),
        )
        .unwrap();
        // A package folder: each offered directory carries its folder's note,
        // and the folder counts once.
        package_folder(&derived_data.join("Pkg-abc"));
        std::fs::write(
            derived_data.join("Pkg-abc/info.plist"),
            workspace_plist("/devtrim-no-such-folder/Pkg.xcworkspace"),
        )
        .unwrap();
        let home = root.canonicalize().unwrap();
        let ctx = test_context(home.clone());

        let findings = Xcode
            .scan_with_xcode_build_state(&ctx, Ok(XcodeActivity::Idle))
            .unwrap();
        let notes = |folder: &str| {
            findings
                .iter()
                .filter(|finding| {
                    finding.target().is_some_and(|target| {
                        target.starts_with(
                            home.join("Library/Developer/Xcode/DerivedData")
                                .join(folder),
                        )
                    })
                })
                .map(|finding| finding.note.clone())
                .collect::<Vec<_>>()
        };
        let gone = notes("Gone-abc");
        assert!(
            gone.len() == 1
                && gone[0].starts_with("build output; rebuilt on next build; ")
                && gone[0].ends_with(
                    "workspace no longer exists: /devtrim-no-such-folder/Gone.xcworkspace"
                ),
            "{gone:?}"
        );
        let here = notes("Here-abc");
        assert!(
            here.len() == 1 && here[0].ends_with(&format!("; workspace: {}", existing.display())),
            "{here:?}"
        );
        assert_eq!(notes("Plain-abc"), ["build output; rebuilt on next build"]);
        assert_eq!(
            notes("Unplugged-abc"),
            ["build output; rebuilt on next build"]
        );
        let package = notes("Pkg-abc");
        assert!(
            package.len() == 3
                && package.iter().all(|note| note.ends_with(
                    "; workspace no longer exists: /devtrim-no-such-folder/Pkg.xcworkspace"
                )),
            "{package:?}"
        );
        let diagnostics = ctx.take_diagnostics();
        assert!(
            diagnostics.iter().any(|message| message
                .starts_with("info: 2 DerivedData folder(s), ")
                && message.ends_with(", belong to workspaces that no longer exist")),
            "{diagnostics:?}"
        );
    }

    #[test]
    fn xcode_apply_refuses_non_normal_paths_and_apfs_folded_source_packages() {
        let root = tempfile::Builder::new()
            .prefix("devtrim-xcode-non-normal")
            .tempdir()
            .unwrap();
        let home = root.path().canonicalize().unwrap();
        let derived_data = home.join("Library/Developer/Xcode/DerivedData");
        let package = derived_data.join("Pkg-abc");
        let checkouts = package.join("SourcePackages/checkouts/dep");
        let build = package.join("Build");
        std::fs::create_dir_all(&checkouts).unwrap();
        std::fs::create_dir_all(&build).unwrap();

        // Positive control: a normal sibling directory inside a package folder is authorized.
        assert!(
            authorize_xcode_target(&build, &home).is_ok(),
            "control: normal DerivedData package child must be authorized"
        );

        // Non-normal `..` escaping back to DerivedData root must be refused.
        let dotdot = package.join("..");
        assert!(
            authorize_xcode_target(&dotdot, &home).is_err(),
            "PV xcode/non-normal-target: DerivedData/<pkg>/.. escaped to DerivedData root"
        );

        // APFS Unicode full-casefold spellings of SourcePackages (`ſ`, U+017F)
        // must be recognized and refused just like ASCII SourcePackages.
        for folded in ["\u{017f}ourcePackages", "SourcePackage\u{017f}"] {
            assert!(
                is_source_packages(OsStr::new(folded)),
                "PV xcode/apfs-source-packages-fold: {folded:?} was not matched as SourcePackages"
            );
            assert!(
                authorize_xcode_target(&package.join(folded), &home).is_err(),
                "PV xcode/apfs-source-packages-fold: {folded:?} was authorized"
            );
        }
    }

    #[test]
    fn xcode_cache_and_coresimulator_caches_honor_liveness_guards() {
        let root = tempfile::Builder::new()
            .prefix("devtrim-xcode-caches")
            .tempdir()
            .unwrap();
        let home = root.path().canonicalize().unwrap();
        let xcode_cache = home.join("Library/Caches/com.apple.dt.Xcode");
        let sim_caches = home.join("Library/Developer/CoreSimulator/Caches");
        std::fs::create_dir_all(&xcode_cache).unwrap();
        std::fs::create_dir_all(&sim_caches).unwrap();
        std::fs::write(xcode_cache.join("data.bin"), vec![b'a'; 8192]).unwrap();
        std::fs::write(sim_caches.join("dyld.bin"), vec![b'b'; 8192]).unwrap();
        let ctx = test_context(home.clone());

        // Idle: both caches are offered.
        let idle = Xcode
            .scan_with_activity(&ctx, Ok(XcodeActivity::Idle), Ok(false))
            .unwrap();
        assert!(
            idle.iter()
                .any(|f| f.target() == Some(xcode_cache.as_path()))
        );
        assert!(
            idle.iter()
                .any(|f| f.target() == Some(sim_caches.as_path()))
        );

        // Active Xcode skips Xcode cache; active Simulator skips CoreSimulator Caches.
        let active = Xcode
            .scan_with_activity(
                &ctx,
                Ok(XcodeActivity::Active {
                    open_files: Vec::new(),
                }),
                Ok(true),
            )
            .unwrap();
        assert!(
            !active
                .iter()
                .any(|f| f.target() == Some(xcode_cache.as_path()))
        );
        assert!(
            !active
                .iter()
                .any(|f| f.target() == Some(sim_caches.as_path()))
        );

        // Apply refuses Xcode cache when Xcode is running and CoreSimulator Caches when Simulator is running.
        let outcome = Xcode
            .apply_with_activity(
                &idle,
                &ctx,
                Some(Ok(XcodeActivity::Active {
                    open_files: Vec::new(),
                })),
                Some(Ok(true)),
            )
            .unwrap();
        assert_eq!(outcome.summary.items_touched, 0);
        assert!(outcome.errors.len() >= 2);
        assert!(xcode_cache.exists());
        assert!(sim_caches.exists());
    }
}
