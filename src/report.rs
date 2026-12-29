//! Findings model + human/JSON rendering.

use colored::Colorize;
use std::borrow::Cow;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::command_text::clean;
use crate::safety::FileIdentity;

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Action {
    Trash,
    Shred,
    Command { program: String, args: Vec<String> },
    Info,
    None,
}

/// Canonical identity of one BuildKit node inside a local `docker-container`
/// builder, compared structurally at apply so no delimiter in any field can
/// cause two distinct node sets to compare equal.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct BuildxNodeIdentity {
    pub(crate) name: String,
    pub(crate) endpoint: String,
    pub(crate) ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CommandAuthority {
    DockerImagePrune {
        host: String,
    },
    DockerBuilderPrune {
        host: String,
    },
    DockerBuildxPrune {
        host: String,
        builder: String,
        nodes: Vec<BuildxNodeIdentity>,
    },
    DeleteSimulator {
        udid: String,
    },
    Maintenance(MaintenanceTask),
}

/// Closed set of maintenance tasks. Every one is a fixed program with fixed
/// arguments and no caller-supplied data at all, which is why none of them can
/// carry an unvalidated value into a process.
///
/// A DNS entry is deliberately absent. On modern macOS the resolver cache lives
/// in `mDNSResponder`, and `dscacheutil -flushcache` only clears the
/// directory-service cache — it would report success while leaving the cache it
/// advertised intact. Doing it properly needs to signal a privileged service,
/// which this non-root catalog cannot do, so the task is omitted rather than
/// offered as something it is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MaintenanceTask {
    QuickLookCache,
    FontCaches,
    LaunchServices,
}

impl MaintenanceTask {
    pub(crate) const ALL: &'static [Self] =
        &[Self::QuickLookCache, Self::FontCaches, Self::LaunchServices];

    /// Stable CLI name, so a task can be selected without depending on its
    /// human label.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::QuickLookCache => "quicklook",
            Self::FontCaches => "fonts",
            Self::LaunchServices => "launch-services",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|task| task.name() == name)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::QuickLookCache => "QuickLook thumbnail cache",
            Self::FontCaches => "user font caches",
            Self::LaunchServices => "Launch Services database",
        }
    }

    pub(crate) fn note(self) -> &'static str {
        match self {
            Self::QuickLookCache => {
                "regenerates on demand; frees thumbnail storage of an unknown size"
            }
            Self::FontCaches => {
                "regenerates on demand; running apps may need a restart to pick up fonts"
            }
            Self::LaunchServices => {
                "garbage-collects stale Launch Services records and re-registers apps; takes a while"
            }
        }
    }

    pub(crate) fn danger(self) -> u8 {
        match self {
            Self::QuickLookCache => 2,
            Self::FontCaches => 3,
            Self::LaunchServices => 3,
        }
    }
}

impl CommandAuthority {
    pub(crate) fn parts(&self) -> (&'static str, Vec<String>) {
        let (program, args): (&'static str, Vec<&str>) = match self {
            Self::DockerImagePrune { host } => {
                ("docker", vec!["--host", host, "image", "prune", "-a", "-f"])
            }
            Self::DockerBuilderPrune { host } => (
                "docker",
                vec!["--host", host, "builder", "prune", "-a", "-f"],
            ),
            Self::DockerBuildxPrune { host, builder, .. } => (
                "docker",
                vec![
                    "--host",
                    host,
                    "buildx",
                    "prune",
                    "--builder",
                    builder,
                    "-a",
                    "-f",
                ],
            ),
            Self::DeleteSimulator { udid } => ("xcrun", vec!["simctl", "delete", udid]),
            Self::Maintenance(task) => {
                let (program, args): (&'static str, &[&str]) = match task {
                    MaintenanceTask::QuickLookCache => ("qlmanage", &["-r", "cache"]),
                    MaintenanceTask::FontCaches => ("atsutil", &["databases", "-removeUser"]),
                    MaintenanceTask::LaunchServices => (
                        "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
                        // macOS 27 dropped `-kill` and `-domain`; `-delete` needs a
                        // reboot. Collect stale records, then re-register the
                        // local and user domains' apps.
                        &["-gc", "-r", "-f", "-apps", "local,user"],
                    ),
                };
                (program, args.to_vec())
            }
        };
        (program, args.into_iter().map(String::from).collect())
    }

    pub(crate) fn action(&self) -> Action {
        let (program, args) = self.parts();
        Action::Command {
            program: program.into(),
            args,
        }
    }

    pub(crate) fn docker_host(&self) -> Option<&str> {
        match self {
            Self::DockerImagePrune { host }
            | Self::DockerBuilderPrune { host }
            | Self::DockerBuildxPrune { host, .. } => Some(host),
            Self::DeleteSimulator { .. } | Self::Maintenance(_) => None,
        }
    }

    pub(crate) fn simulator_udid(&self) -> Option<&str> {
        match self {
            Self::DeleteSimulator { udid } => Some(udid),
            Self::DockerImagePrune { .. }
            | Self::DockerBuilderPrune { .. }
            | Self::DockerBuildxPrune { .. }
            | Self::Maintenance(_) => None,
        }
    }

    pub(crate) fn maintenance_task(&self) -> Option<MaintenanceTask> {
        match self {
            Self::Maintenance(task) => Some(*task),
            Self::DockerImagePrune { .. }
            | Self::DockerBuilderPrune { .. }
            | Self::DockerBuildxPrune { .. }
            | Self::DeleteSimulator { .. } => None,
        }
    }
}

impl Action {
    #[cfg(test)]
    pub fn command(program: &str, args: &[&str]) -> Self {
        Self::Command {
            program: program.into(),
            args: args.iter().map(|arg| (*arg).into()).collect(),
        }
    }

    pub fn is_actionable(&self) -> bool {
        matches!(self, Self::Trash | Self::Shred | Self::Command { .. })
    }

    fn display(&self) -> String {
        match self {
            Self::Trash => "move to Trash".into(),
            Self::Shred => "permanently delete".into(),
            Self::Command { program, args } => format!("run `{program} {}`", args.join(" ")),
            Self::Info => "information only".into(),
            Self::None => "excluded".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TargetAuthority {
    Standard,
    /// npm's package store, `<npm cache>/_cacache`: what `npm cache clean
    /// --force` removes, never the npx installs beside it.
    NpmCacheStore,
    /// One of pnpm's metadata folders inside `~/Library/Caches/pnpm`, never
    /// the `dlx` installs beside them.
    PnpmMetadata,
    BrewCache,
    /// A direct child of the Homebrew cache, offered instead of the whole
    /// cache when a Git clone Homebrew keeps sits beside it.
    BrewCacheEntry,
}

#[derive(
    Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "kebab-case")]
pub enum RebuildCost {
    /// Already obsolete or zero-cost to discard (e.g., superseded binary release).
    None,
    /// Re-fetched from network caches (e.g., package/tool download caches).
    Redownload,
    /// Re-created locally by running a build or install command.
    Rebuild,
    /// Content that does not come back (e.g., aged session history, device symbols).
    Irreplaceable,
}

impl RebuildCost {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Redownload => "redownload",
            Self::Rebuild => "rebuild",
            Self::Irreplaceable => "irreplaceable",
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct Finding {
    pub label: String,
    pub path: Option<String>,
    /// Estimated allocated bytes (`safety::DiskUsage`): the blocks the target
    /// holds on disk, each hard-linked file counted once. An APFS clone counts
    /// in full though it shares its blocks. Every total, danger level and
    /// confirmation uses this size.
    pub size_bytes: u64,
    /// A lower bound on what removal frees, below `size_bytes` because APFS
    /// clones share blocks (`safety::Size::frees_at_least`). Shown beside the
    /// size; it grants and gates nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frees_at_least_bytes: Option<u64>,
    pub note: String,
    /// 1-10
    pub danger: u8,
    pub action: Action,
    /// Classification of what regenerating or replacing this target costs.
    /// Display and least-regret planning metadata only; never deletion authority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebuild_cost: Option<RebuildCost>,
    /// Short command or explanation describing how the target comes back.
    /// Display metadata only; never executed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebuild_hint: Option<String>,
    /// Repository that owns the target, for grouping a plan by project.
    /// Display only: never parsed back into deletion authority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip)]
    target: Option<PathBuf>,
    #[serde(skip)]
    identity: Option<FileIdentity>,
    /// The Trash entry's status time a narrowed purge matched against the
    /// journal; the sink refuses the entry once it differs.
    #[serde(skip)]
    trash_entry: Option<crate::journal::EntryChanged>,
    #[serde(skip)]
    authority: TargetAuthority,
    #[serde(skip)]
    command_authority: Option<CommandAuthority>,
    #[serde(skip)]
    scan_error: Option<String>,
}

impl Finding {
    pub fn new(
        label: impl Into<String>,
        path: Option<PathBuf>,
        size_bytes: u64,
        note: impl Into<String>,
        danger: u8,
        action: Action,
    ) -> Self {
        let display_path = path.as_ref().map(|value| value.display().to_string());
        let identity = if matches!(action, Action::Info | Action::None) {
            None
        } else {
            path.as_ref().and_then(|target| {
                std::fs::symlink_metadata(target)
                    .ok()
                    .map(|metadata| FileIdentity::from_std_metadata(&metadata))
            })
        };
        Self {
            label: label.into(),
            path: display_path,
            size_bytes,
            frees_at_least_bytes: None,
            note: note.into(),
            danger,
            action,
            rebuild_cost: None,
            rebuild_hint: None,
            project: None,
            target: path,
            identity,
            trash_entry: None,
            authority: TargetAuthority::Standard,
            command_authority: None,
            scan_error: None,
        }
    }

    /// `new` for a measured target: its allocated size, and the lower bound
    /// the measurement reported.
    pub(crate) fn sized(
        label: impl Into<String>,
        path: Option<PathBuf>,
        size: crate::safety::Size,
        note: impl Into<String>,
        danger: u8,
        action: Action,
    ) -> Self {
        let mut finding = Self::new(label, path, size.allocated, note, danger, action);
        finding.frees_at_least_bytes = size.frees_at_least;
        finding
    }

    /// What a size display adds when removal may free less than the size:
    /// `frees at least 78 MB: APFS clones share the rest`.
    pub(crate) fn frees_at_least_text(&self) -> Option<String> {
        self.frees_at_least_bytes
            .map(|bytes| format!("frees at least {}: APFS clones share the rest", gb(bytes)))
    }

    pub(crate) fn with_scan_error(mut self, error: String) -> Self {
        self.scan_error = Some(error);
        self
    }

    pub(crate) fn scan_error(&self) -> Option<&str> {
        self.scan_error.as_deref()
    }

    pub(crate) fn command(
        label: impl Into<String>,
        size_bytes: u64,
        note: impl Into<String>,
        danger: u8,
        authority: CommandAuthority,
    ) -> Self {
        let mut finding = Self::new(label, None, size_bytes, note, danger, authority.action());
        finding.command_authority = Some(authority);
        finding
    }

    pub(crate) fn target(&self) -> Option<&Path> {
        self.target.as_deref()
    }

    pub(crate) fn identity(&self) -> Option<FileIdentity> {
        self.identity
    }

    /// Pins the identity the caller judged the target by, replacing the one
    /// `new` read a moment later, so the sink enforces the object that was
    /// judged rather than whatever then sat at the path. It only narrows: a
    /// target whose identity differs is refused at the sink.
    pub(crate) fn with_identity(mut self, identity: FileIdentity) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Pins the Trash entry time a narrowed purge judged the item by.
    pub(crate) fn with_trash_entry(mut self, entry: crate::journal::EntryChanged) -> Self {
        self.trash_entry = Some(entry);
        self
    }

    pub(crate) fn trash_entry(&self) -> Option<crate::journal::EntryChanged> {
        self.trash_entry
    }

    pub(crate) fn with_project(mut self, project: &Path) -> Self {
        self.project = Some(project.display().to_string());
        self
    }

    pub(crate) fn with_rebuild(mut self, cost: RebuildCost, hint: impl Into<String>) -> Self {
        self.rebuild_cost = Some(cost);
        let hint = hint.into();
        if !hint.is_empty() {
            self.rebuild_hint = Some(hint);
        }
        self
    }

    /// Least-regret cost classification for planning and UI grouping. Explicit
    /// `rebuild_cost` wins; otherwise derived conservatively from `note` and
    /// `danger` so every finding has a deterministic rank.
    pub fn effective_rebuild_cost(&self) -> RebuildCost {
        if let Some(cost) = self.rebuild_cost {
            return cost;
        }
        let lower = self.note.to_ascii_lowercase();
        if lower.contains("not regenerable")
            || lower.contains("does not come back")
            || lower.contains("cannot be re-downloaded")
            || lower.contains("crash logs")
            || self.danger >= 7
        {
            RebuildCost::Irreplaceable
        } else if lower.contains("previous release")
            || lower.contains("unavailable")
            || lower.contains("installer")
        {
            RebuildCost::None
        } else if matches!(self.action, Action::Command { .. })
            || lower.contains("rebuilt on next build")
            || lower.contains("corroboration:")
            || lower.contains("npm install")
            || lower.contains("cargo build")
            || self.project.is_some()
        {
            RebuildCost::Rebuild
        } else {
            RebuildCost::Redownload
        }
    }

    pub(crate) fn with_authority(mut self, authority: TargetAuthority) -> Self {
        self.authority = authority;
        self
    }

    pub(crate) fn authority(&self) -> TargetAuthority {
        self.authority
    }

    pub(crate) fn command_authority(&self) -> Option<&CommandAuthority> {
        self.command_authority.as_ref()
    }
}

/// Cryptographic binding of an exact previewed plan's actionable targets, their
/// projects, filesystem identities, actions, danger scores, and byte estimates. Used by
/// MCP and desktop clients to prove apply acts only on the reviewed plan.
pub(crate) fn plan_digest(operation: &str, findings: &[Finding]) -> String {
    use sha2::{Digest, Sha256};
    use std::os::unix::ffi::OsStrExt as _;

    fn feed_bytes(hasher: &mut Sha256, bytes: &[u8]) {
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }

    let mut hasher = Sha256::new();
    hasher.update(b"devtrim-plan-v1\0");
    feed_bytes(&mut hasher, operation.as_bytes());
    let mut actionable_count = 0u64;
    for finding in findings {
        if !finding.action.is_actionable() {
            continue;
        }
        actionable_count = actionable_count.saturating_add(1);
        feed_bytes(&mut hasher, finding.label.as_bytes());
        match finding.target() {
            Some(path) => {
                hasher.update([1u8]);
                feed_bytes(&mut hasher, path.as_os_str().as_bytes());
            }
            None => hasher.update([0u8]),
        }
        match &finding.project {
            Some(project) => {
                hasher.update([1u8]);
                feed_bytes(&mut hasher, project.as_bytes());
            }
            None => hasher.update([0u8]),
        }
        match finding.identity() {
            Some(id) => {
                hasher.update([1u8]);
                hasher.update(id.dev.to_le_bytes());
                hasher.update(id.ino.to_le_bytes());
                #[cfg(target_os = "macos")]
                hasher.update(id.generation.to_le_bytes());
            }
            None => hasher.update([0u8]),
        }
        match &finding.action {
            Action::Trash => hasher.update([1u8]),
            Action::Shred => hasher.update([2u8]),
            Action::Command { program, args } => {
                hasher.update([3u8]);
                feed_bytes(&mut hasher, program.as_bytes());
                hasher.update((args.len() as u64).to_le_bytes());
                for arg in args {
                    feed_bytes(&mut hasher, arg.as_bytes());
                }
            }
            Action::Info => hasher.update([4u8]),
            Action::None => hasher.update([0u8]),
        }
        match finding.command_authority() {
            None => hasher.update([0u8]),
            Some(CommandAuthority::DockerImagePrune { host }) => {
                hasher.update([1u8]);
                feed_bytes(&mut hasher, host.as_bytes());
            }
            Some(CommandAuthority::DockerBuilderPrune { host }) => {
                hasher.update([2u8]);
                feed_bytes(&mut hasher, host.as_bytes());
            }
            Some(CommandAuthority::DockerBuildxPrune {
                host,
                builder,
                nodes,
            }) => {
                hasher.update([3u8]);
                feed_bytes(&mut hasher, host.as_bytes());
                feed_bytes(&mut hasher, builder.as_bytes());
                hasher.update((nodes.len() as u64).to_le_bytes());
                for node in nodes {
                    feed_bytes(&mut hasher, node.name.as_bytes());
                    feed_bytes(&mut hasher, node.endpoint.as_bytes());
                    hasher.update((node.ids.len() as u64).to_le_bytes());
                    for id in &node.ids {
                        feed_bytes(&mut hasher, id.as_bytes());
                    }
                }
            }
            Some(CommandAuthority::DeleteSimulator { udid }) => {
                hasher.update([4u8]);
                feed_bytes(&mut hasher, udid.as_bytes());
            }
            Some(CommandAuthority::Maintenance(task)) => {
                hasher.update([5u8]);
                feed_bytes(&mut hasher, task.name().as_bytes());
            }
        }
        hasher.update([finding.danger]);
        hasher.update(finding.size_bytes.to_le_bytes());
    }
    hasher.update(actionable_count.to_le_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

pub fn terminal_safe(value: &str) -> String {
    // A quote drives nothing, and with every backslash escaped a literal one
    // stays unambiguous, so `John's app` reads as written.
    escape_for_terminal(value, |character| matches!(character, '\'' | '"'))
}

/// Escapes what could drive or reorder the terminal while keeping line breaks,
/// quotes and backslashes literal, for multi-line text such as a parser error
/// that interpolates an argument from argv.
pub fn terminal_safe_text(value: &str) -> String {
    escape_for_terminal(value, |character| {
        matches!(character, '\n' | '\'' | '"' | '\\')
    })
}

/// `char::escape_debug` for every character, except those `keep` names and a
/// Latin combining accent (U+0300–U+036F but the invisible U+034F) right after a base character, at
/// most two in a row: a name stored decomposed, as NFD volumes and some tools
/// write `café`, then reads as written. Controls, bidirectional overrides,
/// joiners, variation selectors and a mark with nothing to sit on stay escaped.
fn escape_for_terminal(value: &str, keep: impl Fn(char) -> bool) -> String {
    let mut output = String::with_capacity(value.len());
    let mut marks_after_base: Option<u8> = None;
    for character in value.chars() {
        let accent = ('\u{300}'..='\u{36f}').contains(&character) && character != '\u{34f}';
        let literal = keep(character)
            || character.escape_debug().nth(1).is_none()
            || (accent && marks_after_base.is_some_and(|marks| marks < 2));
        if literal {
            output.push(character);
        } else {
            output.extend(character.escape_debug());
        }
        marks_after_base = match (literal, accent) {
            (true, true) => marks_after_base.map(|marks| marks + 1),
            (true, false) => Some(0),
            (false, _) => None,
        };
    }
    output
}

#[derive(Debug, serde::Serialize)]
pub struct Summary {
    pub op: String,
    pub items_touched: usize,
    pub bytes_freed_estimate: u64,
    /// The part of `bytes_freed_estimate` that was moved to Trash. It stays on
    /// the same volume until the Trash is emptied, so it is not free space yet.
    pub bytes_trashed_estimate: u64,
    pub notes: Vec<String>,
    /// Free space on the home folder's volume read around the mutation; absent
    /// when nothing was mutated. It is observed, not attributed to devtrim.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_volume: Option<HomeVolume>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub(crate) enum HomeVolume {
    Measured {
        free_before: u64,
        free_after: u64,
        gained_bytes: i64,
    },
    Unmeasured {
        error: String,
    },
}

/// The measured free-space line under an apply headline, unescaped. It never
/// says devtrim freed the change: other processes and snapshots move it too.
pub(crate) fn home_volume_line(summary: &Summary) -> Option<String> {
    let prefix = "free space on the home volume";
    Some(match summary.home_volume.as_ref()? {
        HomeVolume::Measured {
            free_before,
            free_after,
            gained_bytes,
        } => format!(
            "{prefix}: {} → {} ({}{}), measured; other processes also write",
            gb(*free_before),
            gb(*free_after),
            if *gained_bytes < 0 { "-" } else { "+" },
            gb(gained_bytes.unsigned_abs())
        ),
        HomeVolume::Unmeasured { error } => format!("{prefix}: not measured ({error})"),
    })
}

/// What an apply did, in words that never call Trash moves freed space:
/// `op: N item(s), ~X reclaimed estimate` for permanent work, and the Trash
/// part named as such with the command that actually frees it.
pub fn summary_headline(summary: &Summary) -> String {
    format!("{}: {}", summary.op, summary_counts(summary))
}

pub fn summary_counts(summary: &Summary) -> String {
    let trashed = summary
        .bytes_trashed_estimate
        .min(summary.bytes_freed_estimate);
    let reclaimed = summary.bytes_freed_estimate - trashed;
    let items = format!("{} item(s)", summary.items_touched);
    let freed_later = "freed once the Trash is emptied (devtrim trash-empty)";
    match (reclaimed, trashed) {
        (_, 0) => format!("{items}, ~{} reclaimed estimate", gb(reclaimed)),
        (0, _) => format!(
            "{items}, ~{} moved to Trash; it is {freed_later}",
            gb(trashed)
        ),
        _ => format!(
            "{items}, ~{} reclaimed estimate and ~{} moved to Trash; the Trash part is {freed_later}",
            gb(reclaimed),
            gb(trashed)
        ),
    }
}

#[derive(serde::Serialize)]
struct Response<'a> {
    operation: &'a str,
    applied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_digest: Option<String>,
    findings: &'a [Finding],
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<&'a Summary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    results: Option<&'a [ItemResult]>,
    errors: &'a [String],
}

/// What became of one actionable finding in an apply. `ok` and `error`
/// mirror the result journaled for its exact target or command; a finding
/// its category refused, or never reached, before journaling is
/// `not_attempted`, and the reason, when there is one, is in `errors`.
#[derive(Debug, serde::Serialize, PartialEq, Eq)]
pub struct ItemResult {
    /// Index into the document's `findings`.
    pub finding: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One result per actionable finding, in plan order, joined to this run's
/// journal results by the exact target path or argv the journal recorded.
pub(crate) fn item_results(
    findings: &[Finding],
    records: &[crate::journal::JournalRecord],
) -> Vec<ItemResult> {
    #[derive(Eq, Hash, PartialEq)]
    enum Key<'a> {
        Target(&'a Path),
        Command(&'a str, &'a [String]),
    }

    // A repeated attempt can add a failure, but never erase the first one.
    let mut outcomes = std::collections::HashMap::with_capacity(records.len());
    for record in records {
        let key = match (record.argv.as_deref(), record.exact_target.as_deref()) {
            (Some([program, args @ ..]), _) => Key::Command(program, args),
            (None, Some(path)) => Key::Target(path),
            _ => continue,
        };
        let error = outcomes.entry(key).or_insert(None);
        if error.is_none() {
            *error = record.error.as_ref();
        }
    }

    findings
        .iter()
        .enumerate()
        .filter(|(_, finding)| finding.action.is_actionable())
        .map(|(index, finding)| {
            let command;
            let key = match finding.action {
                Action::Command { .. } => {
                    command = finding.command_authority().map(CommandAuthority::parts);
                    command
                        .as_ref()
                        .map(|(program, args)| Key::Command(program, args))
                }
                _ => finding.target().map(Key::Target),
            };
            let (status, error) = match key.and_then(|key| outcomes.get(&key).copied()) {
                None => ("not_attempted", None),
                Some(None) => ("ok", None),
                Some(Some(message)) => ("error", Some(message.clone())),
            };
            ItemResult {
                finding: index,
                path: finding.path.clone(),
                status,
                error,
            }
        })
        .collect()
}

pub fn gb(bytes: u64) -> String {
    let (divisor, decimals, unit) = gb_unit(bytes);
    if divisor == 1 {
        format!("{bytes} {unit}")
    } else {
        format!("{:.*} {unit}", decimals, bytes as f64 / divisor as f64)
    }
}

/// The TUI's danger ladder (`theme::danger_token`), in `colored`'s colours.
fn danger_tag(danger: u8) -> colored::ColoredString {
    let tag = format!("danger:{danger}");
    match crate::theme::danger_token(danger) {
        crate::theme::Token::DangerLow => tag.green(),
        crate::theme::Token::DangerModerate => tag.yellow(),
        crate::theme::Token::DangerHigh => tag.red(),
        _ => tag.red().bold(),
    }
}

pub(crate) fn preview_actions(findings: &[Finding], shred: bool) -> Cow<'_, [Finding]> {
    let mut preview = Cow::Borrowed(findings);
    if shred
        && findings
            .iter()
            .any(|finding| finding.action == Action::Trash)
    {
        effective_actions(preview.to_mut(), true);
    }
    preview
}

pub fn effective_actions(findings: &mut [Finding], shred: bool) {
    if !shred {
        return;
    }
    for finding in findings {
        if finding.action == Action::Trash {
            finding.action = Action::Shred;
            finding.danger = finding.danger.max(9);
        }
    }
}

pub fn actionable_bytes(findings: &[Finding]) -> u64 {
    findings
        .iter()
        .filter(|finding| finding.action.is_actionable())
        .fold(0, |total, finding| total.saturating_add(finding.size_bytes))
}

pub(crate) fn human_action_display(action: &Action) -> String {
    terminal_safe(&action.display())
}

/// Findings without the closing total, for a report whose sizes must not be
/// added up: each worktree is measured alone, so a file hard-linked or
/// cloned into two counts in both.
pub fn print_findings(findings: &[Finding]) -> std::io::Result<()> {
    write_stdout(findings_text(findings).as_bytes())
}

pub fn print_human(findings: &[Finding]) -> std::io::Result<()> {
    write_stdout(human_text(findings).as_bytes())
}

/// Consecutive findings that share a project, with their combined size.
struct ProjectRun<'a> {
    project: Option<&'a str>,
    findings: std::ops::Range<usize>,
    bytes: u64,
}

fn project_runs(findings: &[Finding]) -> Vec<ProjectRun<'_>> {
    let mut runs: Vec<ProjectRun<'_>> = Vec::new();
    for (index, finding) in findings.iter().enumerate() {
        let project = finding.project.as_deref();
        match runs.last_mut() {
            Some(run) if run.project == project => {
                run.findings.end = index + 1;
                run.bytes = run.bytes.saturating_add(finding.size_bytes);
            }
            _ => runs.push(ProjectRun {
                project,
                findings: index..index + 1,
                bytes: finding.size_bytes,
            }),
        }
    }
    runs
}

/// A category listing this long or shorter is shown whole in a scan.
const SCAN_FULL_LISTING: usize = 8;
/// How many of a longer category's largest findings a scan lists.
const SCAN_LARGEST: usize = 5;

/// One category's contiguous slice of a scan's findings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanSection {
    pub category: &'static str,
    pub range: std::ops::Range<usize>,
}

/// One category's share of a scan, as its summary row counts it: what it
/// offers (`actionable_bytes`), the lower bound on what that frees once APFS
/// clones are set aside, and how many entries are findings or errors. A
/// category that scanned and found nothing still has a total, unlike one
/// whose scan failed, which has no section at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CategoryTotal {
    pub(crate) category: &'static str,
    pub(crate) entries: usize,
    /// Whether anything in it can be applied, even a zero-byte target.
    pub(crate) offers: bool,
    pub(crate) actionable_bytes: u64,
    /// Each actionable finding's `frees_at_least_bytes`, or its size when it
    /// has none; never above `actionable_bytes`.
    pub(crate) frees_at_least_bytes: u64,
    pub(crate) findings: usize,
    pub(crate) errors: usize,
}

impl CategoryTotal {
    pub(crate) fn of(category: &'static str, part: &[Finding]) -> Self {
        let (findings, errors) = finding_and_error_counts(part);
        let frees_at_least_bytes = part
            .iter()
            .filter(|finding| finding.action.is_actionable())
            .fold(0u64, |total, finding| {
                total.saturating_add(
                    finding
                        .frees_at_least_bytes
                        .unwrap_or(finding.size_bytes)
                        .min(finding.size_bytes),
                )
            });
        Self {
            category,
            entries: part.len(),
            offers: part.iter().any(|finding| finding.action.is_actionable()),
            actionable_bytes: actionable_bytes(part),
            frees_at_least_bytes,
            findings,
            errors,
        }
    }
}

/// Every section's total, in section order, empty sections included.
pub(crate) fn category_totals(
    findings: &[Finding],
    sections: &[ScanSection],
) -> Vec<CategoryTotal> {
    sections
        .iter()
        .filter_map(|section| {
            findings
                .get(section.range.clone())
                .map(|part| CategoryTotal::of(section.category, part))
        })
        .collect()
}

/// The note suffix naming what brings a removed target back, or nothing
/// without evidence: `; comes back with: cargo build`. Display only.
pub(crate) fn comes_back_note(command: Option<&str>) -> String {
    command.map_or_else(String::new, |command| {
        format!("; comes back with: {command}")
    })
}

/// A size that may free less than it holds: `1.9–21.8 GB`, the lower bound
/// first in the unit of the size, or one size when both read the same.
pub(crate) fn size_range(at_least: u64, size: u64) -> String {
    let upper = gb(size);
    let (divisor, decimals, unit) = gb_unit(size);
    let lower = if divisor == 1 {
        at_least.to_string()
    } else {
        format!("{:.*}", decimals, at_least as f64 / divisor as f64)
    };
    let upper_number = upper.trim_end_matches(unit).trim_end();
    if lower == upper_number {
        upper
    } else {
        format!("{lower}–{upper}")
    }
}

/// The divisor, decimals and unit [`gb`] uses for `bytes`.
fn gb_unit(bytes: u64) -> (u64, usize, &'static str) {
    if bytes >= 1 << 30 {
        (1 << 30, 1, "GB")
    } else if bytes >= 1 << 20 {
        (1 << 20, 0, "MB")
    } else if bytes >= 1 << 10 {
        (1 << 10, 0, "KB")
    } else {
        (1, 0, "B")
    }
}

/// The scan report: one line per category with its size and the command that
/// acts on it, largest first, then each category's largest findings.
/// `failed` names the categories whose scan returned an error: they keep a
/// row so a failure never reads as a category with nothing to offer. `roots`
/// is what a command over the scan roots needs to look where this scan looked.
pub fn print_scan_human(
    findings: &[Finding],
    sections: &[ScanSection],
    failed: &[&str],
    all: bool,
    roots: &str,
) -> std::io::Result<()> {
    write_stdout(scan_text(findings, sections, failed, all, roots).as_bytes())
}

/// Keep ties in scan order. Count a row once, when it misses the cut or a
/// later row displaces it. Subtracting from a saturated total loses bytes.
pub(crate) fn scan_highlights(part: &[Finding]) -> (Vec<Finding>, u64) {
    let mut top: Vec<&Finding> = Vec::with_capacity(SCAN_LARGEST);
    let mut rest = 0u64;
    for finding in part {
        if let Some(last) = top.get(SCAN_LARGEST - 1) {
            if finding.size_bytes <= last.size_bytes {
                rest = rest.saturating_add(finding.size_bytes);
                continue;
            }
            rest = rest.saturating_add(last.size_bytes);
            top.pop();
        }
        let at = top.partition_point(|row| row.size_bytes >= finding.size_bytes);
        top.insert(at, finding);
    }
    (top.into_iter().cloned().collect(), rest)
}

fn scan_text(
    findings: &[Finding],
    sections: &[ScanSection],
    failed: &[&str],
    all: bool,
    roots: &str,
) -> String {
    let mut ordered: Vec<_> = sections
        .iter()
        .filter_map(|section| {
            findings
                .get(section.range.clone())
                .map(|part| (CategoryTotal::of(section.category, part), part))
        })
        .filter(|(_, part)| !part.is_empty())
        .collect();
    ordered.sort_by_key(|(total, _)| std::cmp::Reverse(total.actionable_bytes));

    let mut output = String::new();
    if !ordered.is_empty() || !failed.is_empty() {
        output.push_str(&format!("{}\n", "Categories".bold()));
    }
    if failed.is_empty()
        && ordered.iter().all(|(total, _)| total.errors == 0)
        && let Some((total, _)) = ordered.iter().find(|(total, part)| {
            total.actionable_bytes > 0
                && part.iter().all(|finding| {
                    !finding.action.is_actionable() || finding.action == Action::Trash
                })
        })
    {
        output.push_str(&format!(
            "  Review first: {} ({}, Trash only). This preview changes nothing.\n",
            clean(total.category, roots).cyan(),
            size_range(total.frees_at_least_bytes, total.actionable_bytes),
        ));
    }
    for (total, part) in &ordered {
        let name = total.category;
        let next = if total.offers {
            // Under `scan --shred` the rows show SHRED; the command that
            // performs what they show must say so too.
            let permanent = if part.iter().any(|finding| finding.action == Action::Shred) {
                " --shred"
            } else {
                ""
            };
            format!("{} --apply{permanent}", clean(name, roots)).cyan()
        } else {
            "report only".dimmed()
        };
        let (counted, errors) = (total.findings, total.errors);
        let errors = if errors == 0 {
            String::new()
        } else {
            format!(", {errors} error(s)")
        };
        output.push_str(&format!(
            "  {name:<13} {:>9}  {counted:>5} finding(s){errors}   {next}\n",
            gb(total.actionable_bytes),
        ));
    }
    for name in failed {
        output.push_str(&format!(
            "  {name:<13} {:>9}  nothing judged; the error is below. Retry: {}\n",
            "failed".red().bold(),
            clean(name, roots).cyan()
        ));
    }
    for (total, part) in &ordered {
        let name = total.category;
        output.push_str(&format!("\n{}\n", name.bold()));
        if all || part.len() <= SCAN_FULL_LISTING {
            output.push_str(&findings_text(part));
            continue;
        }
        let (mut largest, rest_bytes) = scan_highlights(part);
        // Project headers come from consecutive runs, so the shown findings
        // are grouped by project, the project holding the largest first.
        let mut shown = Vec::with_capacity(largest.len());
        while let Some(first) = largest.first() {
            let project = first.project.clone();
            let (same, other): (Vec<Finding>, Vec<Finding>) = largest
                .into_iter()
                .partition(|finding| finding.project == project);
            shown.extend(same);
            largest = other;
        }
        output.push_str(&findings_text(&shown));
        output.push_str(&format!(
            "           … {} more ({}); `{}` lists them, `devtrim scan --all{roots}` lists everything\n",
            part.len() - shown.len(),
            gb(rest_bytes),
            clean(name, roots)
        ));
    }
    output.push_str(&actionable_total(findings));
    if !ordered.is_empty() {
        output.push_str(&format!(
            "Pick items one by one in the interactive view: {}. Project build output together: {}.\n",
            format!("devtrim{roots}").cyan(),
            format!("devtrim purge{roots}").cyan()
        ));
    }
    output
}

fn human_text(findings: &[Finding]) -> String {
    let mut output = findings_text(findings);
    output.push_str(&actionable_total(findings));
    output
}

/// The closing line of every human findings report.
fn actionable_total(findings: &[Finding]) -> String {
    let (counted, errors) = finding_and_error_counts(findings);
    let errors = if errors == 0 {
        String::new()
    } else {
        format!(" and {errors} error(s)")
    };
    if counted > 0
        && !findings
            .iter()
            .any(|finding| finding.action.is_actionable())
    {
        let reported = findings.iter().fold(0u64, |total, finding| {
            total.saturating_add(finding.size_bytes)
        });
        return format!(
            "\n{} reported across {counted} finding(s){errors}; report only, nothing here is removed\n",
            gb(reported).bold(),
        );
    }
    format!(
        "\n{} actionable across {counted} finding(s){errors}\n",
        gb(actionable_bytes(findings)).bold(),
    )
}

/// How many entries are findings and how many stand for an error: an entry
/// carrying a scan error marks something the scan could not judge.
pub(crate) fn finding_and_error_counts(findings: &[Finding]) -> (usize, usize) {
    let errors = findings
        .iter()
        .filter(|finding| finding.scan_error().is_some())
        .count();
    (findings.len() - errors, errors)
}

/// One entry per finding, with a header wherever a new project begins.
fn findings_text(findings: &[Finding]) -> String {
    let mut output = String::new();
    let mut headers = project_runs(findings)
        .into_iter()
        .filter_map(|run| run.project.map(|project| (project, run)))
        .peekable();
    for (index, finding) in findings.iter().enumerate() {
        if let Some((project, run)) = headers.next_if(|(_, run)| run.findings.start == index) {
            output.push_str(&format!(
                "\n{} · {} in {} item(s)\n",
                terminal_safe(project).bold(),
                gb(run.bytes),
                run.findings.len()
            ));
        }
        let path = finding.path.as_deref().unwrap_or("-");
        let frees = finding
            .frees_at_least_text()
            .map(|text| format!("; {text}"))
            .unwrap_or_default();
        output.push_str(&format!(
            "{:>9}  {}  {}  {}\n           └─ {}{frees}; action: {}\n",
            gb(finding.size_bytes),
            danger_tag(finding.danger),
            terminal_safe(&finding.label).bold(),
            terminal_safe(path).dimmed(),
            terminal_safe(&finding.note),
            human_action_display(&finding.action)
        ));
    }
    output
}

pub fn print_summary(summary: &Summary) -> std::io::Result<()> {
    let mut output = String::new();
    for note in &summary.notes {
        output.push_str(&format!("  {}\n", terminal_safe(note)));
    }
    output.push_str(&format!(
        "\n{} {}\n",
        "✓".green().bold(),
        terminal_safe_text(&summary_headline(summary))
    ));
    if let Some(line) = home_volume_line(summary) {
        output.push_str(&format!("{}\n", terminal_safe(&line)));
    }
    write_stdout(output.as_bytes())
}

/// One human-facing line to stdout, tolerant of a closed downstream pipe.
pub fn print_line(line: &str) -> std::io::Result<()> {
    write_stdout(format!("{line}\n").as_bytes())
}

pub fn print_json(
    operation: &str,
    applied: bool,
    findings: &[Finding],
    summary: Option<&Summary>,
    errors: &[String],
) -> std::io::Result<()> {
    write_response(&Response {
        operation,
        applied,
        plan_digest: None,
        findings,
        summary,
        results: None,
        errors,
    })
}

/// Only a complete, actionable preview can supply an --expect-digest value.
pub(crate) fn print_plan_json(
    operation: &str,
    findings: &[Finding],
    errors: &[String],
) -> std::io::Result<()> {
    let complete = errors.is_empty() && findings.iter().any(|item| item.action.is_actionable());
    write_response(&Response {
        operation,
        applied: false,
        plan_digest: complete.then(|| plan_digest(operation, findings)),
        findings,
        summary: None,
        results: None,
        errors,
    })
}

/// The document of an apply that started: `results` says what became of
/// each actionable finding.
pub fn print_apply_json(
    operation: &str,
    findings: &[Finding],
    summary: Option<&Summary>,
    results: &[ItemResult],
    errors: &[String],
) -> std::io::Result<()> {
    write_response(&Response {
        operation,
        applied: true,
        plan_digest: None,
        findings,
        summary,
        results: Some(results),
        errors,
    })
}

fn write_response(response: &Response) -> std::io::Result<()> {
    let output = serde_json::to_vec(response)
        .unwrap_or_else(|_| br#"{"operation":"unknown","applied":false,"findings":[],"errors":["serialization failed"]}"#.to_vec());
    write_json_line(output)
}

pub(crate) fn write_json_line(mut output: Vec<u8>) -> std::io::Result<()> {
    output.push(b'\n');
    write_stdout(&output)
}

pub fn print_error_json(operation: &str, message: &str) -> std::io::Result<()> {
    print_json(operation, false, &[], None, &[message.to_string()])
}

pub fn write_stdout(output: &[u8]) -> std::io::Result<()> {
    let mut stdout = std::io::stdout().lock();
    match stdout.write_all(output).and_then(|()| stdout.flush()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Commands join by their exact argv: the same program against another
    /// Docker endpoint is a different item, and a report-only row gets none.
    #[test]
    fn item_results_join_commands_by_exact_argv() {
        let docker = |host: &str| {
            Finding::command(
                "docker images",
                1,
                "note",
                5,
                CommandAuthority::DockerImagePrune { host: host.into() },
            )
        };
        let findings = [
            Finding::new("report", None, 1, "note", 1, Action::Info),
            docker("unix:///a.sock"),
            docker("unix:///b.sock"),
            docker("unix:///c.sock"),
        ];
        let result = |host: &str, error: Option<&str>| {
            let (program, args) = CommandAuthority::DockerImagePrune { host: host.into() }.parts();
            let mut record =
                crate::journal::JournalRecord::command_attempt("docker", program, &args, 1);
            record.phase = "result".into();
            record.status = Some(if error.is_some() { "error" } else { "ok" }.into());
            record.error = error.map(str::to_owned);
            record
        };
        let records = [
            result("unix:///a.sock", None),
            result("unix:///b.sock", Some("daemon refused")),
        ];

        let results = item_results(&findings, &records);

        let summary: Vec<_> = results
            .iter()
            .map(|item| (item.finding, item.status, item.error.as_deref()))
            .collect();
        assert_eq!(
            summary,
            [
                (1, "ok", None),
                (2, "error", Some("daemon refused")),
                (3, "not_attempted", None)
            ]
        );
    }

    #[test]
    fn finding_preserves_json_text_and_escapes_only_for_terminals() {
        let finding = Finding::new(
            "cache\u{1b}[2Jé",
            Some(PathBuf::from("/tmp/line\nnext\u{202e}")),
            0,
            "note\rhidden",
            1,
            Action::Info,
        );

        let serialized = serde_json::to_value(&finding).unwrap();
        assert_eq!(serialized["label"], "cache\u{1b}[2Jé");
        assert_eq!(serialized["path"], "/tmp/line\nnext\u{202e}");
        assert!(serialized.get("identity").is_none());
        assert_eq!(terminal_safe(&finding.label), "cache\\u{1b}[2Jé");
        assert!(terminal_safe("/tmp/next\u{202e}").contains("\\u{202e}"));
        // A decomposed (NFD) accent reads as written; a mark with nothing to
        // sit on, a stack past two, and a variation selector stay escaped.
        assert_eq!(terminal_safe("cafe\u{301}"), "cafe\u{301}");
        assert_eq!(
            terminal_safe("John's \"app\""),
            "John's \"app\"",
            "PV report/quotes-literal"
        );
        assert_eq!(terminal_safe("a\\'b"), "a\\\\'b");
        assert_eq!(terminal_safe("\u{301}x"), "\\u{301}x");
        assert_eq!(
            terminal_safe("a\u{301}\u{301}\u{301}"),
            "a\u{301}\u{301}\\u{301}"
        );
        assert_eq!(terminal_safe("a\u{fe0f}"), "a\\u{fe0f}");
        // U+034F sits among the accents but draws nothing: it stays escaped.
        assert_eq!(terminal_safe("backup\u{34f}-old"), "backup\\u{34f}-old");
        assert_eq!(terminal_safe_text("cafe\u{301}\n"), "cafe\u{301}\n");
    }

    /// Trash keeps every byte on the same volume until it is emptied, so a
    /// summary that called those bytes "reclaimed" read as freed space while
    /// free space had not moved (observed: 25 GB "reclaimed", `df` unchanged).
    #[test]
    fn summary_headline_never_calls_trashed_bytes_reclaimed() {
        let gib = 1024 * 1024 * 1024;
        let summary = |freed, trashed| Summary {
            op: "caches".into(),
            items_touched: 2,
            bytes_freed_estimate: freed,
            bytes_trashed_estimate: trashed,
            notes: Vec::new(),
            home_volume: None,
        };

        let trashed = summary_headline(&summary(5 * gib, 5 * gib));
        assert!(trashed.contains("~5.0 GB moved to Trash"), "{trashed}");
        assert!(trashed.contains("devtrim trash-empty"), "{trashed}");
        assert!(!trashed.contains("reclaimed"), "{trashed}");

        let permanent = summary_headline(&summary(5 * gib, 0));
        assert!(permanent.contains("~5.0 GB reclaimed"), "{permanent}");
        assert!(!permanent.contains("Trash"), "{permanent}");

        let mixed = summary_headline(&summary(5 * gib, 2 * gib));
        assert!(mixed.contains("~3.0 GB reclaimed"), "{mixed}");
        assert!(mixed.contains("~2.0 GB moved to Trash"), "{mixed}");
    }

    /// A finding listed with a lower bound keeps its allocated size in the
    /// size column and names the lower bound beside its note; one without
    /// says nothing more.
    #[test]
    fn a_listed_finding_names_what_it_frees_at_least() {
        let sized = |frees_at_least| {
            Finding::sized(
                "stale node_modules",
                Some(PathBuf::from("/dev/web/node_modules")),
                crate::safety::Size {
                    allocated: 1_470_000_000,
                    frees_at_least,
                },
                "repo last active 2020-01-01 UTC",
                5,
                Action::Trash,
            )
        };
        let text = findings_text(&[sized(Some(78 << 20))]);
        assert!(text.contains("  1.4 GB  "), "{text}");
        assert!(
            text.contains(
                "repo last active 2020-01-01 UTC; frees at least 78 MB: APFS clones share the rest; action: "
            ),
            "{text}"
        );
        let plain = findings_text(&[sized(None)]);
        assert!(!plain.contains("frees at least"), "{plain}");
        assert!(
            plain.contains("repo last active 2020-01-01 UTC; action: "),
            "{plain}"
        );
    }

    /// The measured line reports a loss as a loss, names a failed read, and
    /// is absent when nothing was measured.
    #[test]
    fn home_volume_line_reports_the_observed_change_or_why_it_is_missing() {
        let mib = 1024 * 1024;
        let mut summary = Summary {
            op: "caches".into(),
            items_touched: 1,
            bytes_freed_estimate: 0,
            bytes_trashed_estimate: 0,
            notes: Vec::new(),
            home_volume: None,
        };
        assert_eq!(home_volume_line(&summary), None);

        summary.home_volume = Some(HomeVolume::Measured {
            free_before: 900 * mib,
            free_after: 600 * mib,
            gained_bytes: -300 * 1024 * 1024,
        });
        assert_eq!(
            home_volume_line(&summary).unwrap(),
            "free space on the home volume: 900 MB → 600 MB (-300 MB), measured; other processes also write"
        );
        summary.home_volume = Some(HomeVolume::Unmeasured {
            error: "after the apply: cannot read free space: /Users/x".into(),
        });
        let line = home_volume_line(&summary).unwrap();
        assert!(line.contains("not measured (after the apply"), "{line}");
    }

    /// A long category lists its largest findings; when two projects
    /// interleave by size, each still gets one header counting what it shows.
    #[test]
    fn a_summarized_category_names_each_project_once() {
        let mib = 1024 * 1024;
        let finding = |project: &str, size: u64, index: usize| {
            Finding::new(
                "node_modules",
                Some(PathBuf::from(format!("/data/item-{index}"))),
                size * mib,
                "stale",
                5,
                Action::Trash,
            )
            .with_project(Path::new(project))
        };
        let findings: Vec<Finding> = [90, 80, 70, 60, 50, 4, 3, 2, 1]
            .into_iter()
            .enumerate()
            .map(|(index, size)| {
                let project = if index % 2 == 0 {
                    "/work/alpha"
                } else {
                    "/work/beta"
                };
                finding(project, size, index)
            })
            .collect();
        let sections = [ScanSection {
            category: "node_modules",
            range: 0..findings.len(),
        }];

        let output = scan_text(&findings, &sections, &[], false, "");

        assert_eq!(output.matches("/work/alpha").count(), 1, "{output}");
        assert_eq!(output.matches("/work/beta").count(), 1, "{output}");
        assert!(output.contains("210 MB in 3 item(s)"), "{output}");
        assert!(output.contains("140 MB in 2 item(s)"), "{output}");
        assert!(
            output.find("/work/alpha") < output.find("/work/beta"),
            "{output}"
        );
        // The largest five are still the ones shown.
        for index in 0..9 {
            assert_eq!(
                output.contains(&format!("/data/item-{index}")),
                index < 5,
                "{output}"
            );
        }
    }

    #[test]
    fn a_size_range_puts_the_lower_bound_first_in_the_size_unit() {
        const GIB: u64 = 1 << 30;
        assert_eq!(
            size_range(1_880 * (1 << 20), 21_770 * (1 << 20)),
            "1.8–21.3 GB"
        );
        assert_eq!(size_range(54 * GIB, 80 * GIB), "54.0–80.0 GB");
        assert_eq!(size_range(5 * GIB, 5 * GIB), "5.0 GB", "equal is one size");
        assert_eq!(
            size_range(5 * GIB - 1, 5 * GIB),
            "5.0 GB",
            "a difference the unit cannot show is one size"
        );
        assert_eq!(size_range(20 << 20, 3 * GIB), "0.0–3.0 GB");
        assert_eq!(size_range(1 << 20, 300 << 20), "1–300 MB");
        assert_eq!(size_range(10, 900), "10–900 B");
    }

    #[test]
    fn category_totals_keep_empty_sections_and_bound_each_lower_bound_by_its_size() {
        let mut cloned = Finding::new("a", None, 100, "", 1, Action::Trash);
        cloned.frees_at_least_bytes = Some(10);
        let plain = Finding::new("b", None, 50, "", 1, Action::Trash);
        let report = Finding::new("c", None, 999, "", 1, Action::Info);
        let error = Finding::new("d", None, 0, "", 0, Action::Info).with_scan_error("x".into());
        let findings = vec![cloned, plain, report, error];
        let sections = [
            ScanSection {
                category: "node_modules",
                range: 0..4,
            },
            ScanSection {
                category: "docker",
                range: 4..4,
            },
        ];
        let totals = category_totals(&findings, &sections);
        assert_eq!(totals.len(), 2);
        assert_eq!(totals[0].actionable_bytes, 150);
        assert_eq!(totals[0].frees_at_least_bytes, 60);
        assert_eq!((totals[0].findings, totals[0].errors), (3, 1));
        assert!(totals[0].offers);
        assert_eq!(totals[1].entries, 0);
        assert!(!totals[1].offers);
    }

    #[test]
    fn human_command_action_escapes_controls_without_changing_json() {
        let raw = "unix:///tmp/\u{1b}]8;;https://example.com\u{7}\nnext\u{202e}";
        let action = Action::command("docker", &["--host", raw, "image", "prune"]);

        let serialized = serde_json::to_value(&action).unwrap();
        assert_eq!(serialized["args"][1], raw);

        let rendered = human_action_display(&action);
        assert!(!rendered.as_bytes().contains(&0x1b));
        assert!(!rendered.contains(raw));
        assert!(rendered.contains("\\u{1b}"));
        assert!(rendered.contains("\\u{7}"));
        assert!(rendered.contains("\\n"));
        assert!(rendered.contains("\\u{202e}"));
    }
}
