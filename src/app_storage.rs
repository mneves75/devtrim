//! Metadata-only application storage inventory; never deletion authority.

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Component, Path, PathBuf};

use crate::report::{Action, Finding};
use crate::safety::DiskUsage;

const WHATSAPP_CONTAINERS: &[&str] = &[
    "group.net.whatsapp.WhatsApp.shared",
    "group.net.whatsapp.WhatsApp.private",
    "group.net.whatsapp.WhatsAppSMB.shared",
    "group.net.whatsapp.family",
];
const DATABASE_FILES: &[&str] = &[
    "ChatStorage.sqlite",
    "ChatStorage.sqlite-wal",
    "ChatStorage.sqlite-shm",
];
const DETAIL_LIMIT: usize = 100;
const ERROR_LIMIT: usize = 32;

pub(crate) struct AppStorageReport {
    pub(crate) findings: Vec<Finding>,
    pub(crate) errors: Vec<String>,
}

#[derive(Default)]
struct Inventory {
    findings: Vec<Finding>,
    errors: Vec<String>,
    omitted_errors: usize,
    usage: DiskUsage,
    measured_files: HashSet<(u64, u64)>,
    measured_bundles: HashSet<(u64, u64)>,
    skipped_links: usize,
    skipped_devices: usize,
    skipped_directories: usize,
}

pub(crate) fn report(home: &Path, roots: &[String]) -> AppStorageReport {
    let mut inventory = Inventory::default();
    for name in WHATSAPP_CONTAINERS {
        let container = home.join("Library/Group Containers").join(name);
        match checked_directory(&container, Some(home), true) {
            Ok(Some(_)) => inventory.whatsapp(&container),
            Ok(None) => {}
            Err(error) => inventory.error(error),
        }
    }
    let mut resolved_roots = BTreeSet::new();
    for raw in roots {
        match explicit_root(home, raw) {
            Ok(root) => {
                resolved_roots.insert(root);
            }
            Err(error) => inventory.error(error),
        }
    }
    let mut bundles = Vec::new();
    let mut omitted_count = 0usize;
    let mut omitted_bytes = 0u64;
    for root in &resolved_roots {
        inventory.screenstudio(root, &mut bundles, &mut omitted_count, &mut omitted_bytes);
    }
    inventory.findings.extend(bundles);
    if omitted_count > 0 {
        inventory.findings.push(Finding::new(
            "Screen Studio bundles omitted",
            None,
            omitted_bytes,
            format!("{omitted_count} additional bundles measured; retained detail is limited to {DETAIL_LIMIT}; not deletion authority"),
            1,
            Action::Info,
        ));
    }
    inventory.findings.push(Finding::new(
        "app-storage scope",
        None,
        0,
        format!(
            "Metadata only, live snapshot: files may change during measurement; no message, media or database contents opened. WhatsApp: four known Group Containers only. Screen Studio: saved .screenstudio bundles under explicit --root paths only ({} root(s)); no implicit home or configured-root search. Estimated allocated regular-file bytes; hard links counted once across the report, APFS clones may share blocks. Symlinks and foreign devices are not followed ({} links, {} device boundaries skipped). Screen Studio excludes .git, node_modules, target, .build, .next, .turbo, .venv, venv, .cache and .app/.framework/.photoslibrary/.xcarchive packages ({} directories skipped). Errors make totals lower bounds; not deletion authority",
            resolved_roots.len(), inventory.skipped_links, inventory.skipped_devices, inventory.skipped_directories
        ),
        1,
        Action::Info,
    ));
    if inventory.omitted_errors > 0 {
        inventory.errors.push(format!(
            "{} additional errors omitted; totals are lower bounds",
            inventory.omitted_errors
        ));
    }
    AppStorageReport {
        findings: inventory.findings,
        errors: inventory.errors,
    }
}

fn walk_same_device(root: &Path) -> walkdir::IntoIter {
    walkdir::WalkDir::new(root)
        .follow_links(false)
        .follow_root_links(false)
        .same_file_system(true)
        .sort_by_file_name()
        .into_iter()
}

/// Staged state for one `getattrlistbulk` inventory walk; committed to
/// [`Inventory`] only on completion so a late `BulkError::Unsupported`
/// fallback to `walkdir` never loses bytes or double-counts skips/errors,
/// while preserving `ERROR_LIMIT` memory bounds during staging.
struct BulkStage {
    measured_files: HashSet<(u64, u64)>,
    hard_links: Vec<(u64, u64)>,
    errors: Vec<String>,
    error_budget: usize,
    omitted_errors: usize,
    skipped_links: usize,
    skipped_devices: usize,
    skipped_directories: usize,
}

impl BulkStage {
    fn new(existing_errors: usize) -> Self {
        Self {
            measured_files: HashSet::new(),
            hard_links: Vec::new(),
            errors: Vec::new(),
            error_budget: ERROR_LIMIT.saturating_sub(existing_errors),
            omitted_errors: 0,
            skipped_links: 0,
            skipped_devices: 0,
            skipped_directories: 0,
        }
    }

    fn push_error(&mut self, error: String) {
        if self.errors.len() < self.error_budget {
            self.errors.push(error);
        } else {
            self.omitted_errors = self.omitted_errors.saturating_add(1);
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "staged file accounting mirrors Inventory::add_file without mutating Inventory before commit"
    )]
    fn record_file(
        &mut self,
        committed_files: &HashSet<(u64, u64)>,
        total: &mut u64,
        dev: u64,
        ino: u64,
        nlink: u32,
        allocated: u64,
        make_path: impl FnOnce() -> PathBuf,
    ) {
        let key = (dev, ino);
        if committed_files.contains(&key) || !self.measured_files.insert(key) {
            return;
        }
        if nlink > 1 {
            self.hard_links.push(key);
        }
        match total.checked_add(allocated) {
            Some(sum) => *total = sum,
            None => {
                let path = make_path();
                self.push_error(format!("allocated size overflow under {}", path.display()));
            }
        }
    }

    fn inspect_other_metadata(&mut self, path: &Path, device: u64) -> Option<std::fs::Metadata> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_symlink() => {
                self.skipped_links = self.skipped_links.saturating_add(1);
                None
            }
            Ok(metadata) if metadata.dev() != device => {
                self.skipped_devices = self.skipped_devices.saturating_add(1);
                None
            }
            Ok(metadata) => Some(metadata),
            Err(error) => {
                self.push_error(format!(
                    "cannot inspect storage entry {}: {error}",
                    path.display()
                ));
                None
            }
        }
    }

    fn inspect_other_whatsapp(
        &mut self,
        path: &Path,
        device: u64,
        database: Option<usize>,
        is_media_entry: bool,
    ) {
        if self.inspect_other_metadata(path, device).is_none() {
            return;
        }
        if is_media_entry {
            self.push_error(format!(
                "WhatsApp media is not a directory: {}",
                path.display()
            ));
        } else if database.is_some() {
            self.push_error(format!(
                "WhatsApp database is not a regular file: {}",
                path.display()
            ));
        } else {
            self.push_error(format!(
                "unsupported WhatsApp storage entry: {}",
                path.display()
            ));
        }
    }

    fn inspect_other_bundle(&mut self, path: &Path, device: u64) {
        if self.inspect_other_metadata(path, device).is_some() {
            self.push_error(format!(
                "unsupported Screen Studio storage entry: {}",
                path.display()
            ));
        }
    }
}

impl Inventory {
    fn error(&mut self, error: String) {
        if self.errors.len() < ERROR_LIMIT {
            self.errors.push(error);
        } else {
            self.omitted_errors = self.omitted_errors.saturating_add(1);
        }
    }

    fn whatsapp(&mut self, container: &Path) {
        let Some(device) = self.device(container) else {
            return;
        };
        let (totals, present) = match self.whatsapp_bulk(container, device) {
            Some(result) => result,
            None => {
                let mut totals = [0u64; 5];
                let mut present = [false; 5];
                present[4] = true;
                self.whatsapp_walkdir(container, device, &mut totals, &mut present);
                (totals, present)
            }
        };
        for (index, (bytes, present)) in totals.into_iter().zip(present).enumerate() {
            if !present {
                continue;
            }
            let (label, path) = match index {
                0 => ("WhatsApp media", container.join("Message/Media")),
                1..=3 => (
                    "WhatsApp database",
                    container.join(DATABASE_FILES[index - 1]),
                ),
                _ => ("WhatsApp other data", container.to_path_buf()),
            };
            self.findings.push(Finding::new(
                label,
                Some(path),
                bytes,
                "metadata-only live snapshot; categories do not overlap; not deletion authority",
                1,
                Action::Info,
            ));
        }
    }

    fn whatsapp_bulk(&mut self, container: &Path, device: u64) -> Option<([u64; 5], [bool; 5])> {
        #[derive(Clone, Copy)]
        enum Zone {
            Root,
            Message,
            Media,
            Other,
        }

        enum StagedItem {
            Dir {
                path: PathBuf,
                zone: Zone,
            },
            File {
                bucket: usize,
                dev: u64,
                ino: u64,
                nlink: u32,
                allocated: u64,
                path: PathBuf,
            },
            Other {
                path: PathBuf,
                database: Option<usize>,
                is_media_entry: bool,
            },
            Error(String),
        }

        let mut totals = [0u64; 5];
        let mut present = [false; 5];
        present[4] = true;
        let mut stage = BulkStage::new(self.errors.len());

        // Push subdirectories and special entries (and files in `Zone::Root` /
        // `Zone::Message`, where siblings map to distinct buckets) onto the DFS
        // stack in exact reverse-sorted filename order to match
        // `WalkDir::sort_by_file_name()` hard-link attribution and error order.
        // Regular files inside `Zone::Media` and `Zone::Other` belong to a
        // single bucket and stream with zero per-file `PathBuf` allocations.
        let mut work = vec![StagedItem::Dir {
            path: container.to_path_buf(),
            zone: Zone::Root,
        }];
        let mut ordered_children: Vec<(std::ffi::OsString, StagedItem)> = Vec::new();
        let completed = crate::safety::with_bulk_buffer(|buffer| {
            while let Some(item) = work.pop() {
                match item {
                    StagedItem::File {
                        bucket,
                        dev,
                        ino,
                        nlink,
                        allocated,
                        path,
                    } => {
                        stage.record_file(
                            &self.measured_files,
                            &mut totals[bucket],
                            dev,
                            ino,
                            nlink,
                            allocated,
                            || path,
                        );
                    }
                    StagedItem::Other {
                        path,
                        database,
                        is_media_entry,
                    } => {
                        stage.inspect_other_whatsapp(&path, device, database, is_media_entry);
                    }
                    StagedItem::Error(error) => {
                        stage.push_error(error);
                    }
                    StagedItem::Dir {
                        path: directory,
                        zone,
                    } => {
                        let sorted_zone = matches!(zone, Zone::Root | Zone::Message);
                        ordered_children.clear();
                        let visit = apfs_size::visit_dir_bulk(
                            &directory,
                            apfs_size::BulkMode::SizeOnly,
                            buffer,
                            |entry| {
                                let is_media_entry = matches!(zone, Zone::Message)
                                    && entry.name == OsStr::new("Media");
                                let database = if matches!(zone, Zone::Root) {
                                    DATABASE_FILES
                                        .iter()
                                        .position(|name| entry.name == OsStr::new(name))
                                } else {
                                    None
                                };
                                match entry.kind {
                                    apfs_size::EntryKind::Directory => {
                                        if entry.mountpoint || entry.dev != device {
                                            stage.skipped_devices =
                                                stage.skipped_devices.saturating_add(1);
                                            return Ok(());
                                        }
                                        if database.is_some() {
                                            ordered_children.push((
                                                entry.name.to_os_string(),
                                                StagedItem::Error(format!(
                                                    "WhatsApp database is not a regular file: {}",
                                                    directory.join(entry.name).display()
                                                )),
                                            ));
                                            return Ok(());
                                        }
                                        let next_zone = match zone {
                                            Zone::Root if entry.name == OsStr::new("Message") => {
                                                Zone::Message
                                            }
                                            Zone::Message if is_media_entry => {
                                                present[0] = true;
                                                Zone::Media
                                            }
                                            Zone::Media => Zone::Media,
                                            Zone::Root | Zone::Message | Zone::Other => Zone::Other,
                                        };
                                        if !entry.can_skip_empty {
                                            ordered_children.push((
                                                entry.name.to_os_string(),
                                                StagedItem::Dir {
                                                    path: directory.join(entry.name),
                                                    zone: next_zone,
                                                },
                                            ));
                                        }
                                    }
                                    apfs_size::EntryKind::File => {
                                        if entry.dev != device {
                                            stage.skipped_devices =
                                                stage.skipped_devices.saturating_add(1);
                                            return Ok(());
                                        }
                                        if is_media_entry {
                                            ordered_children.push((
                                                entry.name.to_os_string(),
                                                StagedItem::Error(format!(
                                                    "WhatsApp media is not a directory: {}",
                                                    directory.join(entry.name).display()
                                                )),
                                            ));
                                            return Ok(());
                                        }
                                        let bucket = match zone {
                                            Zone::Media => 0,
                                            Zone::Root => match database {
                                                Some(index) => {
                                                    present[index + 1] = true;
                                                    index + 1
                                                }
                                                None => 4,
                                            },
                                            Zone::Message | Zone::Other => 4,
                                        };
                                        if sorted_zone {
                                            ordered_children.push((
                                                entry.name.to_os_string(),
                                                StagedItem::File {
                                                    bucket,
                                                    dev: entry.dev,
                                                    ino: entry.ino,
                                                    nlink: entry.nlink,
                                                    allocated: entry.allocated,
                                                    path: directory.join(entry.name),
                                                },
                                            ));
                                        } else {
                                            stage.record_file(
                                                &self.measured_files,
                                                &mut totals[bucket],
                                                entry.dev,
                                                entry.ino,
                                                entry.nlink,
                                                entry.allocated,
                                                || directory.join(entry.name),
                                            );
                                        }
                                    }
                                    apfs_size::EntryKind::Other => {
                                        ordered_children.push((
                                            entry.name.to_os_string(),
                                            StagedItem::Other {
                                                path: directory.join(entry.name),
                                                database,
                                                is_media_entry,
                                            },
                                        ));
                                    }
                                }
                                Ok::<(), std::convert::Infallible>(())
                            },
                        );
                        match visit {
                            Ok(()) => {}
                            Err(apfs_size::BulkVisitError::Bulk(
                                apfs_size::BulkError::Unsupported,
                            )) => {
                                return false;
                            }
                            Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Io(
                                error,
                            ))) => {
                                stage.push_error(format!(
                                    "cannot read WhatsApp storage {}: {error}",
                                    directory.display()
                                ));
                                continue;
                            }
                            Err(apfs_size::BulkVisitError::Visitor(never)) => match never {},
                        }
                        ordered_children.sort_by(|left, right| right.0.cmp(&left.0));
                        for (_, child) in ordered_children.drain(..) {
                            work.push(child);
                        }
                    }
                }
            }
            true
        });
        if !completed {
            return None;
        }
        self.commit_bulk_stage(stage);
        Some((totals, present))
    }

    fn whatsapp_walkdir(
        &mut self,
        container: &Path,
        device: u64,
        totals: &mut [u64; 5],
        present: &mut [bool; 5],
    ) {
        let mut entries = walk_same_device(container);
        while let Some(result) = entries.next() {
            let entry = match result {
                Ok(entry) => entry,
                Err(error) => {
                    self.error(format!("cannot read WhatsApp storage: {error}"));
                    continue;
                }
            };
            let Some(metadata) = self.metadata(entry.path(), device) else {
                continue;
            };
            let Ok(relative) = entry.path().strip_prefix(container) else {
                self.error(format!(
                    "WhatsApp entry outside container: {}",
                    entry.path().display()
                ));
                continue;
            };
            if relative == Path::new("Message/Media") {
                if !metadata.is_dir() {
                    self.error(format!(
                        "WhatsApp media is not a directory: {}",
                        entry.path().display()
                    ));
                    continue;
                }
                present[0] = true;
            }
            let database = DATABASE_FILES
                .iter()
                .position(|name| relative == Path::new(name));
            if let Some(index) = database {
                if !metadata.is_file() {
                    self.error(format!(
                        "WhatsApp database is not a regular file: {}",
                        entry.path().display()
                    ));
                    if metadata.is_dir() {
                        entries.skip_current_dir();
                    }
                    continue;
                }
                present[index + 1] = true;
            }
            if !metadata.is_file() {
                if !metadata.is_dir() {
                    self.error(format!(
                        "unsupported WhatsApp storage entry: {}",
                        entry.path().display()
                    ));
                }
                continue;
            }
            let bucket = if relative.starts_with("Message/Media") {
                0
            } else {
                database.map_or(4, |index| index + 1)
            };
            self.add_file(&mut totals[bucket], &metadata, entry.path());
        }
    }

    fn screenstudio(
        &mut self,
        root: &Path,
        bundles: &mut Vec<Finding>,
        omitted_count: &mut usize,
        omitted_bytes: &mut u64,
    ) {
        if root.ancestors().any(excluded_directory) {
            self.skipped_directories = self.skipped_directories.saturating_add(1);
            self.error(format!(
                "Screen Studio search root is inside an excluded directory scope: {}",
                root.display()
            ));
            return;
        }
        let Some(device) = self.device(root) else {
            return;
        };
        let mut entries = walk_same_device(root);
        while let Some(result) = entries.next() {
            let entry = match result {
                Ok(entry) => entry,
                Err(error) => {
                    self.error(format!("cannot discover Screen Studio bundles: {error}"));
                    continue;
                }
            };
            let Some(metadata) = self.metadata(entry.path(), device) else {
                continue;
            };
            if metadata.is_dir() && excluded_directory(entry.path()) {
                self.skipped_directories = self.skipped_directories.saturating_add(1);
                entries.skip_current_dir();
                continue;
            }
            if !has_extension(entry.path(), "screenstudio") {
                continue;
            }
            if !metadata.is_dir() {
                self.error(format!(
                    "Screen Studio bundle is not a directory: {}",
                    entry.path().display()
                ));
                continue;
            }
            entries.skip_current_dir();
            if !self
                .measured_bundles
                .insert((metadata.dev(), metadata.ino()))
            {
                continue;
            }
            let bytes = self.bundle_size(entry.path(), device);
            bundles.push(Finding::new(
                "Screen Studio saved project",
                Some(entry.path().to_path_buf()),
                bytes,
                "saved .screenstudio bundle, not an application cache; metadata-only live snapshot; not deletion authority",
                1,
                Action::Info,
            ));
            bundles.sort_by(|left, right| {
                right
                    .size_bytes
                    .cmp(&left.size_bytes)
                    .then_with(|| left.path.cmp(&right.path))
            });
            if bundles.len() > DETAIL_LIMIT
                && let Some(omitted) = bundles.pop()
            {
                *omitted_count = omitted_count.saturating_add(1);
                self.add_bytes(omitted_bytes, omitted.size_bytes, root);
            }
        }
    }

    fn bundle_size(&mut self, root: &Path, device: u64) -> u64 {
        if let Some(bytes) = self.bundle_size_bulk(root, device) {
            return bytes;
        }
        let mut bytes = 0;
        let mut entries = walk_same_device(root);
        while let Some(result) = entries.next() {
            let entry = match result {
                Ok(entry) => entry,
                Err(error) => {
                    self.error(format!("cannot measure Screen Studio bundle: {error}"));
                    continue;
                }
            };
            let Some(metadata) = self.metadata(entry.path(), device) else {
                continue;
            };
            if entry.depth() > 0 && metadata.is_dir() && excluded_directory(entry.path()) {
                self.skipped_directories = self.skipped_directories.saturating_add(1);
                entries.skip_current_dir();
            } else if metadata.is_file() {
                self.add_file(&mut bytes, &metadata, entry.path());
            } else if !metadata.is_dir() {
                self.error(format!(
                    "unsupported Screen Studio storage entry: {}",
                    entry.path().display()
                ));
            }
        }
        bytes
    }

    fn bundle_size_bulk(&mut self, root: &Path, device: u64) -> Option<u64> {
        enum BundleItem {
            Dir(PathBuf),
            Other(PathBuf),
        }

        let mut bytes = 0u64;
        let mut stage = BulkStage::new(self.errors.len());
        let mut pending = vec![BundleItem::Dir(root.to_path_buf())];
        let mut ordered_children: Vec<(std::ffi::OsString, BundleItem)> = Vec::new();
        let completed = crate::safety::with_bulk_buffer(|buffer| {
            while let Some(item) = pending.pop() {
                match item {
                    BundleItem::Other(path) => {
                        stage.inspect_other_bundle(&path, device);
                    }
                    BundleItem::Dir(directory) => {
                        ordered_children.clear();
                        let visit = apfs_size::visit_dir_bulk(
                            &directory,
                            apfs_size::BulkMode::SizeOnly,
                            buffer,
                            |entry| {
                                match entry.kind {
                                    apfs_size::EntryKind::Directory => {
                                        if entry.mountpoint || entry.dev != device {
                                            stage.skipped_devices =
                                                stage.skipped_devices.saturating_add(1);
                                            return Ok(());
                                        }
                                        if excluded_directory(Path::new(entry.name)) {
                                            stage.skipped_directories =
                                                stage.skipped_directories.saturating_add(1);
                                            return Ok(());
                                        }
                                        if !entry.can_skip_empty {
                                            ordered_children.push((
                                                entry.name.to_os_string(),
                                                BundleItem::Dir(directory.join(entry.name)),
                                            ));
                                        }
                                    }
                                    apfs_size::EntryKind::File => {
                                        if entry.dev != device {
                                            stage.skipped_devices =
                                                stage.skipped_devices.saturating_add(1);
                                            return Ok(());
                                        }
                                        stage.record_file(
                                            &self.measured_files,
                                            &mut bytes,
                                            entry.dev,
                                            entry.ino,
                                            entry.nlink,
                                            entry.allocated,
                                            || directory.join(entry.name),
                                        );
                                    }
                                    apfs_size::EntryKind::Other => {
                                        ordered_children.push((
                                            entry.name.to_os_string(),
                                            BundleItem::Other(directory.join(entry.name)),
                                        ));
                                    }
                                }
                                Ok::<(), std::convert::Infallible>(())
                            },
                        );
                        match visit {
                            Ok(()) => {}
                            Err(apfs_size::BulkVisitError::Bulk(
                                apfs_size::BulkError::Unsupported,
                            )) => {
                                return false;
                            }
                            Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Io(
                                error,
                            ))) => {
                                stage.push_error(format!(
                                    "cannot measure Screen Studio bundle {}: {error}",
                                    directory.display()
                                ));
                                continue;
                            }
                            Err(apfs_size::BulkVisitError::Visitor(never)) => match never {},
                        }
                        ordered_children.sort_by(|left, right| right.0.cmp(&left.0));
                        for (_, child) in ordered_children.drain(..) {
                            pending.push(child);
                        }
                    }
                }
            }
            true
        });
        if !completed {
            return None;
        }
        self.commit_bulk_stage(stage);
        Some(bytes)
    }

    fn commit_bulk_stage(&mut self, stage: BulkStage) {
        self.measured_files.extend(stage.measured_files);
        for (dev, ino) in stage.hard_links {
            self.usage.record_hard_link(dev, ino);
        }
        self.skipped_links = self.skipped_links.saturating_add(stage.skipped_links);
        self.skipped_devices = self.skipped_devices.saturating_add(stage.skipped_devices);
        self.skipped_directories = self
            .skipped_directories
            .saturating_add(stage.skipped_directories);
        for error in stage.errors {
            self.error(error);
        }
        self.omitted_errors = self.omitted_errors.saturating_add(stage.omitted_errors);
    }

    fn device(&mut self, path: &Path) -> Option<u64> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => Some(metadata.dev()),
            Ok(_) => {
                self.error(format!(
                    "storage directory changed type: {}",
                    path.display()
                ));
                None
            }
            Err(error) => {
                self.error(format!(
                    "cannot inspect storage directory {}: {error}",
                    path.display()
                ));
                None
            }
        }
    }

    // WalkDir already prunes links and foreign devices. Pruning again at a
    // foreign mount would pop its parent and lose the remaining native siblings.
    fn metadata(&mut self, path: &Path, device: u64) -> Option<std::fs::Metadata> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_symlink() => {
                self.skipped_links = self.skipped_links.saturating_add(1);
                None
            }
            Ok(metadata) if metadata.dev() != device => {
                self.skipped_devices = self.skipped_devices.saturating_add(1);
                None
            }
            Ok(metadata) => Some(metadata),
            Err(error) => {
                self.error(format!(
                    "cannot inspect storage entry {}: {error}",
                    path.display()
                ));
                None
            }
        }
    }

    fn add_file(&mut self, total: &mut u64, metadata: &std::fs::Metadata, path: &Path) {
        // A firmlink can expose a single-link file through several root spellings.
        if !self.measured_files.insert((metadata.dev(), metadata.ino())) {
            return;
        }
        match self.usage.add(metadata, path) {
            Ok(bytes) => self.add_bytes(total, bytes, path),
            Err(error) => self.error(format!("{error:#}")),
        }
    }

    fn add_bytes(&mut self, total: &mut u64, bytes: u64, path: &Path) {
        match total.checked_add(bytes) {
            Some(sum) => *total = sum,
            None => self.error(format!("allocated size overflow under {}", path.display())),
        }
    }
}

fn explicit_root(home: &Path, raw: &str) -> Result<PathBuf, String> {
    if raw.trim().is_empty() {
        return Err("app-storage --root must not be blank".to_owned());
    }
    let expanded = if raw == "~" {
        home.to_path_buf()
    } else if let Some(relative) = raw.strip_prefix("~/") {
        home.join(relative)
    } else {
        PathBuf::from(raw)
    };
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir()
            .map_err(|error| format!("cannot resolve app-storage --root: {error}"))?
            .join(expanded)
    };
    checked_directory(&absolute, None, false)?;
    std::fs::canonicalize(&absolute).map_err(|error| {
        format!(
            "cannot resolve app-storage --root {}: {error}",
            absolute.display()
        )
    })
}

/// Inspect each component before canonicalization could hide a symlink.
fn checked_directory(
    path: &Path,
    home: Option<&Path>,
    missing_ok: bool,
) -> Result<Option<std::fs::Metadata>, String> {
    let mut checked = home.map_or_else(PathBuf::new, Path::to_path_buf);
    let relative = if let Some(home) = home {
        path.strip_prefix(home)
            .map_err(|error| format!("storage path outside home: {error}"))?
    } else {
        path
    };
    let mut last = None;
    for component in relative.components() {
        if component == Component::CurDir {
            continue;
        }
        if component == Component::ParentDir {
            return Err(format!(
                "storage root has a parent component: {}",
                path.display()
            ));
        }
        checked.push(component);
        match std::fs::symlink_metadata(&checked) {
            Ok(metadata) if metadata.is_symlink() => {
                return Err(format!(
                    "refusing symlink in storage root: {}",
                    checked.display()
                ));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(format!(
                    "storage root is not a directory: {}",
                    checked.display()
                ));
            }
            Ok(metadata) => last = Some(metadata),
            Err(error) if missing_ok && error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(error) => {
                return Err(format!(
                    "cannot inspect storage root {}: {error}",
                    checked.display()
                ));
            }
        }
    }
    Ok(last)
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

fn excluded_directory(path: &Path) -> bool {
    let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
    [
        ".git",
        "node_modules",
        "target",
        ".build",
        ".next",
        ".turbo",
        ".venv",
        "venv",
        ".cache",
    ]
    .iter()
    .any(|excluded| name.eq_ignore_ascii_case(excluded))
        || ["app", "framework", "photoslibrary", "xcarchive"]
            .iter()
            .any(|extension| has_extension(path, extension))
}
