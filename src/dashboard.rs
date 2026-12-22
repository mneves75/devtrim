//! Offline inventory only. Category owners supply previews; this view cannot apply them.

use anyhow::{Context, Result, bail};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::hash_map::RandomState;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::process::{BoundedCommand as _, QUERY_TIMEOUT};
use crate::report::{self, Action};
use crate::safety::{Ctx, RootsOrigin};

const MAX_DEPTH: usize = 6;
const MAX_NODES: usize = 10_000;
// A large early subtree must not consume every slot before its root siblings
// are encountered. Those siblings can then be opened or mapped as a new root.
const ROOT_RESERVE: usize = 1_024;
const MAX_ERRORS: usize = 256;
const CSS: &str = include_str!("dashboard/style.css");
const JS: &str = include_str!("dashboard/app.js");
/// Its `rel="expect"` link holds the first paint until the empty `#read` after
/// the script is parsed, so nothing is drawn in another language or before the
/// buttons beside it. Aimed at the script or the body, Chrome paints earlier.
const HTML: &str = include_str!("dashboard/page.html");

#[derive(Serialize)]
struct Node {
    name: String,
    path: String,
    kind: &'static str,
    bytes: u64,
    partial: bool,
    summarized_bytes: u64,
    summarized_entries: u64,
    children: Vec<Node>,
}

impl Node {
    fn new(path: &Path, kind: &'static str) -> Self {
        Self {
            name: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            path: path.display().to_string(),
            kind,
            bytes: 0,
            partial: false,
            summarized_bytes: 0,
            summarized_entries: 0,
            children: Vec::new(),
        }
    }
}

#[derive(Serialize, Default)]
struct Coverage {
    partial: bool,
    issue_count: u64,
    errors: Vec<String>,
    summarized_entries: u64,
    retained_nodes: usize,
    max_depth: usize,
    max_nodes: usize,
}

impl Coverage {
    fn issue(&mut self, message: String) {
        self.partial = true;
        self.issue_count = self.issue_count.saturating_add(1);
        if self.errors.len() < MAX_ERRORS {
            self.errors.push(message);
        }
    }
}

#[derive(Serialize)]
struct Volume {
    capacity_bytes: Option<u64>,
    available_bytes: Option<u64>,
    error: Option<String>,
}

fn volume(root: &Path) -> Volume {
    match crate::volume::free_space(root) {
        Ok(space) => Volume {
            capacity_bytes: Some(space.total),
            available_bytes: Some(space.available),
            error: None,
        },
        Err(error) => Volume {
            capacity_bytes: None,
            available_bytes: None,
            error: Some(format!("{error:#}")),
        },
    }
}

struct BulkUnsupported;

struct BulkChild {
    name: std::ffi::OsString,
    kind: apfs_size::EntryKind,
    dev: u64,
    ino: u64,
    nlink: u32,
    allocated: u64,
    mountpoint: bool,
}

struct DirFrame {
    path: PathBuf,
    child_depth: usize,
    parent_node: usize,
    children: Vec<BulkChild>,
}

fn read_sorted_bulk_children(
    directory: &Path,
    buffer: &mut apfs_size::BulkBuffer,
    nodes: &mut [Node],
    node_index: usize,
    coverage: &mut Coverage,
) -> std::result::Result<Vec<BulkChild>, BulkUnsupported> {
    let mut children = Vec::new();
    let visit =
        apfs_size::visit_dir_bulk(directory, apfs_size::BulkMode::SizeOnly, buffer, |entry| {
            children.push(BulkChild {
                name: entry.name.to_os_string(),
                kind: entry.kind,
                dev: entry.dev,
                ino: entry.ino,
                nlink: entry.nlink,
                allocated: entry.allocated,
                mountpoint: entry.mountpoint,
            });
            Ok::<(), std::convert::Infallible>(())
        });
    match visit {
        Ok(()) => {}
        Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Unsupported)) => {
            return Err(BulkUnsupported);
        }
        Err(apfs_size::BulkVisitError::Bulk(apfs_size::BulkError::Io(error))) => {
            nodes[node_index].partial = true;
            coverage.issue(format!("cannot read {}: {error}", directory.display()));
        }
        Err(apfs_size::BulkVisitError::Visitor(never)) => match never {},
    }
    // Descending order so `pop()` visits children in ascending `file_name` order.
    children.sort_by(|left, right| right.name.cmp(&left.name));
    Ok(children)
}

fn allocate_node_or_summarize(
    retained: bool,
    parent: usize,
    make_path: impl FnOnce() -> PathBuf,
    kind: &'static str,
    nodes: &mut Vec<Node>,
    parents: &mut Vec<usize>,
    coverage: &mut Coverage,
) -> usize {
    if retained {
        nodes.push(Node::new(&make_path(), kind));
        parents.push(parent);
        nodes.len() - 1
    } else {
        nodes[parent].summarized_entries += 1;
        coverage.summarized_entries += 1;
        parent
    }
}

fn add_node_bytes(
    node: &mut Node,
    bytes: u64,
    retained: bool,
    make_path: impl FnOnce() -> PathBuf,
    coverage: &mut Coverage,
) {
    match node.bytes.checked_add(bytes) {
        Some(total) => {
            node.bytes = total;
            if !retained {
                node.summarized_bytes = total;
            }
        }
        None => {
            node.partial = true;
            coverage.issue(format!("cannot size {}", make_path().display()));
        }
    }
}

struct InventoryState<'a> {
    device: u64,
    nodes: &'a mut Vec<Node>,
    parents: &'a mut Vec<usize>,
    usage: &'a mut crate::safety::DiskUsage,
    coverage: &'a mut Coverage,
}

fn is_retained(depth: usize, node_count: usize) -> bool {
    depth <= MAX_DEPTH
        && node_count < MAX_NODES
        && (depth == 1 || node_count < MAX_NODES - ROOT_RESERVE)
}

fn metadata_kind(metadata: &fs::Metadata) -> &'static str {
    if metadata.is_symlink() {
        "symlink"
    } else if metadata.is_dir() {
        "directory"
    } else if metadata.is_file() {
        "file"
    } else {
        "special"
    }
}

fn record_metadata_entry(
    child_path: &Path,
    metadata: &fs::Metadata,
    parent: usize,
    retained: bool,
    state: &mut InventoryState<'_>,
) -> usize {
    let current = allocate_node_or_summarize(
        retained,
        parent,
        || child_path.to_path_buf(),
        metadata_kind(metadata),
        state.nodes,
        state.parents,
        state.coverage,
    );
    if metadata.dev() != state.device {
        state.nodes[current].partial = true;
        state.coverage.issue(format!(
            "foreign filesystem not traversed: {}",
            child_path.display()
        ));
    } else if metadata.is_file() || metadata.is_symlink() {
        match state
            .usage
            .add(metadata, child_path)
            .ok()
            .and_then(|bytes| {
                let total = state.nodes[current].bytes.checked_add(bytes)?;
                Some(total)
            }) {
            Some(total) => {
                state.nodes[current].bytes = total;
                if !retained {
                    state.nodes[current].summarized_bytes = total;
                }
            }
            None => {
                state.nodes[current].partial = true;
                state
                    .coverage
                    .issue(format!("cannot size {}", child_path.display()));
            }
        }
    }
    current
}

fn process_other_entry(
    child_path: &Path,
    parent: usize,
    retained: bool,
    state: &mut InventoryState<'_>,
) {
    let metadata = match fs::symlink_metadata(child_path) {
        Ok(metadata) => metadata,
        Err(error) => {
            state.nodes[parent].partial = true;
            state
                .coverage
                .issue(format!("cannot inspect {}: {error}", child_path.display()));
            return;
        }
    };
    record_metadata_entry(child_path, &metadata, parent, retained, state);
}

fn sort_children(node: &mut Node) {
    node.children.sort_by(|left, right| {
        right
            .bytes
            .cmp(&left.bytes)
            .then_with(|| left.path.cmp(&right.path))
    });
}

fn fold_inventory_nodes(
    mut nodes: Vec<Node>,
    mut parents: Vec<usize>,
    mut coverage: Coverage,
) -> Result<(Node, Coverage)> {
    coverage.retained_nodes = nodes.len();
    // Preorder puts every node after its parent, so popping from the end folds
    // each node into its parent only once all its descendants are folded into
    // it. Memory was already bounded during the walk, by `MAX_NODES`.
    while nodes.len() > 1 {
        if let (Some(mut child), Some(parent)) = (nodes.pop(), parents.pop()) {
            sort_children(&mut child);
            let owner = &mut nodes[parent];
            owner.partial |= child.partial;
            if let Some(bytes) = owner.bytes.checked_add(child.bytes) {
                owner.bytes = bytes;
            } else {
                owner.partial = true;
                coverage.issue(format!("size overflow at {}", owner.path));
            }
            owner.children.push(child);
        }
    }
    let mut root = nodes.pop().context("inventory root missing")?;
    sort_children(&mut root);
    Ok((root, coverage))
}

/// One preorder walk; each measured byte is assigned once, then folded into
/// retained ancestors in reverse order. Omitting visual detail never omits bytes.
fn inventory(root: &Path) -> Result<(Node, Coverage)> {
    let root_metadata =
        fs::symlink_metadata(root).with_context(|| format!("cannot inspect {}", root.display()))?;
    if root_metadata.file_type().is_symlink() {
        return inventory_walkdir(root);
    }
    let device = root_metadata.dev();
    match inventory_bulk(root, device) {
        Ok(result) => Ok(result),
        Err(BulkUnsupported) => inventory_walkdir(root),
    }
}

fn inventory_bulk(
    root: &Path,
    device: u64,
) -> std::result::Result<(Node, Coverage), BulkUnsupported> {
    let mut nodes = vec![Node::new(root, "directory")];
    let mut usage = crate::safety::DiskUsage::default();
    let mut parents = vec![0];
    let mut coverage = Coverage {
        max_depth: MAX_DEPTH,
        max_nodes: MAX_NODES,
        ..Coverage::default()
    };
    let mut buffer = apfs_size::BulkBuffer::new();
    let root_children = read_sorted_bulk_children(root, &mut buffer, &mut nodes, 0, &mut coverage)?;
    let mut stack = vec![DirFrame {
        path: root.to_path_buf(),
        child_depth: 1,
        parent_node: 0,
        children: root_children,
    }];
    let mut state = InventoryState {
        device,
        nodes: &mut nodes,
        parents: &mut parents,
        usage: &mut usage,
        coverage: &mut coverage,
    };

    while let Some(frame) = stack.last_mut() {
        let Some(entry) = frame.children.pop() else {
            stack.pop();
            continue;
        };
        let retained = is_retained(frame.child_depth, state.nodes.len());
        if let Some(child_frame) = visit_bulk_entry(
            entry,
            &frame.path,
            frame.child_depth,
            frame.parent_node,
            retained,
            &mut state,
            &mut buffer,
        )? {
            stack.push(child_frame);
        }
    }

    match fold_inventory_nodes(nodes, parents, coverage) {
        Ok(result) => Ok(result),
        Err(_) => Err(BulkUnsupported),
    }
}

fn visit_bulk_entry(
    entry: BulkChild,
    dir_path: &Path,
    child_depth: usize,
    parent: usize,
    retained: bool,
    state: &mut InventoryState<'_>,
    buffer: &mut apfs_size::BulkBuffer,
) -> std::result::Result<Option<DirFrame>, BulkUnsupported> {
    match entry.kind {
        apfs_size::EntryKind::Other => {
            let child_path = dir_path.join(&entry.name);
            process_other_entry(&child_path, parent, retained, state);
            Ok(None)
        }
        apfs_size::EntryKind::File => {
            let current = allocate_node_or_summarize(
                retained,
                parent,
                || dir_path.join(&entry.name),
                "file",
                state.nodes,
                state.parents,
                state.coverage,
            );
            if entry.dev != state.device {
                state.nodes[current].partial = true;
                state.coverage.issue(format!(
                    "foreign filesystem not traversed: {}",
                    dir_path.join(&entry.name).display()
                ));
            } else {
                let bytes =
                    if entry.nlink > 1 && !state.usage.record_hard_link(entry.dev, entry.ino) {
                        0
                    } else {
                        entry.allocated
                    };
                add_node_bytes(
                    &mut state.nodes[current],
                    bytes,
                    retained,
                    || dir_path.join(&entry.name),
                    state.coverage,
                );
            }
            Ok(None)
        }
        apfs_size::EntryKind::Directory => {
            let child_path = dir_path.join(&entry.name);
            let current = allocate_node_or_summarize(
                retained,
                parent,
                || child_path.clone(),
                "directory",
                state.nodes,
                state.parents,
                state.coverage,
            );
            if entry.mountpoint || entry.dev != state.device {
                state.nodes[current].partial = true;
                state.coverage.issue(format!(
                    "foreign filesystem not traversed: {}",
                    child_path.display()
                ));
                return Ok(None);
            }
            let grandchildren = read_sorted_bulk_children(
                &child_path,
                buffer,
                state.nodes,
                current,
                state.coverage,
            )?;
            Ok((!grandchildren.is_empty()).then_some(DirFrame {
                path: child_path,
                child_depth: child_depth + 1,
                parent_node: current,
                children: grandchildren,
            }))
        }
    }
}

fn inventory_walkdir(root: &Path) -> Result<(Node, Coverage)> {
    let device = fs::metadata(root)
        .with_context(|| format!("cannot inspect {}", root.display()))?
        .dev();
    let mut nodes = vec![Node::new(root, "directory")];
    let mut usage = crate::safety::DiskUsage::default();
    let mut parents = vec![0];
    let mut ancestors = vec![0usize];
    let mut coverage = Coverage {
        max_depth: MAX_DEPTH,
        max_nodes: MAX_NODES,
        ..Coverage::default()
    };
    let mut state = InventoryState {
        device,
        nodes: &mut nodes,
        parents: &mut parents,
        usage: &mut usage,
        coverage: &mut coverage,
    };
    for result in walkdir::WalkDir::new(root)
        .follow_links(false)
        .follow_root_links(false)
        .same_file_system(true)
        .sort_by_file_name()
        .max_open(32)
        .min_depth(1)
    {
        let entry = match result {
            Ok(entry) => entry,
            Err(error) => {
                let parent = ancestors.last().copied().unwrap_or(0);
                state.nodes[parent].partial = true;
                state.coverage.issue(error.to_string());
                continue;
            }
        };
        ancestors.truncate(entry.depth());
        let parent = ancestors.last().copied().unwrap_or(0);
        let metadata = match fs::symlink_metadata(entry.path()) {
            Ok(metadata) => metadata,
            Err(error) => {
                state.nodes[parent].partial = true;
                state.coverage.issue(format!(
                    "cannot inspect {}: {error}",
                    entry.path().display()
                ));
                if entry.file_type().is_dir() {
                    ancestors.push(parent);
                }
                continue;
            }
        };
        let retained = is_retained(entry.depth(), state.nodes.len());
        let current = record_metadata_entry(entry.path(), &metadata, parent, retained, &mut state);
        if entry.file_type().is_dir() {
            ancestors.push(current);
        }
    }
    fold_inventory_nodes(nodes, parents, coverage)
}

#[derive(Serialize)]
struct Recommendation {
    label: String,
    path: String,
    bytes: u64,
    kind: &'static str,
    note: String,
}

#[derive(Serialize)]
struct Category {
    category: &'static str,
    preview_command: Option<String>,
    preview_unavailable: Option<&'static str>,
    findings: Vec<Recommendation>,
}

// Display only: POSIX single quotes, or POSIX.1-2024/zsh/Bash dollar-single
// quotes when controls would otherwise be stripped by the single-line input.
fn shell_argument(value: &str) -> String {
    if !value.chars().any(char::is_control) {
        return format!("'{}'", value.replace('\'', "'\\''"));
    }
    let mut quoted = String::from("$'");
    for character in value.chars() {
        match character {
            // 3-digit octal keeps following digits literal and prevents GNU Bash 3.2
            // interactive history expansion from closing `$'...'` at `\'` or expanding `!`.
            '\'' => quoted.push_str("\\047"),
            '!' => quoted.push_str("\\041"),
            '\\' => quoted.push_str("\\\\"),
            control if control.is_control() => {
                for byte in control.encode_utf8(&mut [0; 4]).bytes() {
                    quoted.push_str(&format!("\\{byte:03o}"));
                }
            }
            other => quoted.push(other),
        }
    }
    quoted.push('\'');
    quoted
}

fn preview_command(
    operation: &dyn crate::ops::Op,
    ctx: &Ctx,
) -> std::result::Result<String, &'static str> {
    let mut command = format!("devtrim clean {}", operation.name());
    if operation.scans_roots() && ctx.roots_origin == RootsOrigin::Flag {
        for root in &ctx.roots {
            // Missing explicit roots can still be relative in Ctx. Anchor them
            // now, rather than changing scope in the operator's later terminal.
            let absolute = std::path::absolute(root).map_err(
                |_| "Preview command unavailable: cannot resolve an absolute scan root.",
            )?;
            let value = absolute.to_str().ok_or(
                "Preview command unavailable: an explicit scan root is not valid UTF-8. Re-run a category preview with the original roots.",
            )?;
            command.push_str(" --root ");
            command.push_str(&shell_argument(value));
        }
    }
    Ok(command)
}

#[derive(Serialize)]
struct Recommendations {
    categories: Vec<Category>,
    errors: Vec<String>,
    diagnostics: Vec<String>,
    roots_note: String,
}

fn recommendations(ctx: &Ctx, root: &Path) -> Recommendations {
    let scan = crate::ops::scan_all(ctx);
    let operations = crate::ops::all();
    let mut categories = Vec::new();
    // `scan_all` builds one section per category of this same registry that
    // scanned, in its order; a category that failed has none.
    for operation in &operations {
        let Some(section) = scan
            .sections
            .iter()
            .find(|section| section.category == operation.name())
        else {
            continue;
        };
        let findings = scan.findings[section.range.clone()]
            .iter()
            .filter_map(|finding| {
                let target = finding.target()?;
                if !target.starts_with(root)
                    || finding.scan_error().is_some()
                    || matches!(finding.action, Action::Command { .. })
                {
                    return None;
                }
                Some(Recommendation {
                    label: finding.label.clone(),
                    path: target.display().to_string(),
                    bytes: finding.size_bytes,
                    // `agents` history and `installers` hold what nothing
                    // regenerates, offered only past `retain_days`: always
                    // reviewed, never a plain preview.
                    kind: if matches!(finding.action, Action::Trash | Action::Shred)
                        && !matches!(section.category, "agents" | "installers")
                    {
                        "preview"
                    } else {
                        "review"
                    },
                    note: finding.note.clone(),
                })
            })
            .collect::<Vec<_>>();
        if !findings.is_empty() {
            let (preview_command, preview_unavailable) =
                match preview_command(operation.as_ref(), ctx) {
                    Ok(command) => (Some(command), None),
                    Err(reason) => (None, Some(reason)),
                };
            categories.push(Category {
                category: section.category,
                preview_command,
                preview_unavailable,
                findings,
            });
        }
    }
    Recommendations {
        categories,
        errors: scan.errors,
        diagnostics: ctx.take_diagnostics(),
        roots_note: ctx.roots_note(),
    }
}

#[derive(Serialize)]
struct Snapshot {
    schema_version: u8,
    operation: &'static str,
    root: String,
    output_file: String,
    generated_unix_seconds: u64,
    inventory: Node,
    coverage: Coverage,
    volume: Volume,
    recommendations: Recommendations,
    errors: Vec<String>,
}

fn output_path(requested: &Path) -> Result<PathBuf> {
    let name = requested
        .file_name()
        .context("output must name a new HTML file")?;
    let parent = requested
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let path = parent
        .canonicalize()
        .with_context(|| format!("cannot resolve output parent {}", parent.display()))?
        .join(name);
    match fs::symlink_metadata(&path) {
        Ok(_) => bail!(
            "output already exists (never overwritten): {}",
            path.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(path),
        Err(error) => {
            Err(error).with_context(|| format!("cannot inspect output {}", path.display()))
        }
    }
}

fn create_output(explicit: Option<&Path>) -> Result<(File, PathBuf)> {
    if let Some(path) = explicit {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .with_context(|| format!("cannot create new output {}", path.display()))?;
        return Ok((file, path.to_path_buf()));
    }
    let directory = std::env::temp_dir()
        .canonicalize()
        .context("cannot resolve temporary directory")?;
    for _ in 0..16 {
        let random = RandomState::new().build_hasher().finish();
        let path = directory.join(format!("devtrim-dashboard-{random:016x}.html"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(file) => return Ok((file, path)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("cannot create output {}", path.display()));
            }
        }
    }
    bail!("cannot reserve a unique temporary dashboard file")
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let bits = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for shift in [18, 12, 6, 0] {
            encoded.push(
                if (shift == 6 && chunk.len() < 2) || (shift == 0 && chunk.len() < 3) {
                    '='
                } else {
                    char::from(ALPHABET[((bits >> shift) & 63) as usize])
                },
            );
        }
    }
    encoded
}

fn escape_script_json(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len());
    let mut last = 0;
    for (index, character) in raw.char_indices() {
        let replacement = match character {
            '&' => "\\u0026",
            '<' => "\\u003c",
            '>' => "\\u003e",
            '\u{2028}' => "\\u2028",
            '\u{2029}' => "\\u2029",
            _ => continue,
        };
        escaped.push_str(&raw[last..index]);
        escaped.push_str(replacement);
        last = index + character.len_utf8();
    }
    escaped.push_str(&raw[last..]);
    escaped
}

fn kind_code(kind: &str) -> &'static str {
    match kind {
        "directory" => "d",
        "file" => "f",
        "symlink" => "l",
        _ => "s",
    }
}

/// Compact embedded-HTML tree node serialized as a positional JSON tuple array
/// to omit repeated `"n"/"k"/"b"/"c"` object keys across up to 10,000 nodes:
/// - `[name, kind]` when normal leaf/empty with `bytes == 0`
/// - `[name, kind, bytes]` when normal leaf/empty with `bytes > 0`
/// - `[name, kind, bytes, children]` when normal node with children
/// - `[name, kind, bytes, partial_0_or_1, summarized_bytes, summarized_entries, children?]`
///   when `partial` or summarized metadata is non-zero.
struct CompactNode<'a>(&'a Node);

impl Serialize for CompactNode<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeSeq as _;

        let node = self.0;
        let has_flags = node.partial || node.summarized_bytes != 0 || node.summarized_entries != 0;
        let children: Vec<CompactNode<'_>> = node.children.iter().map(CompactNode).collect();
        let len = if has_flags {
            if children.is_empty() { 6 } else { 7 }
        } else if !children.is_empty() {
            4
        } else if node.bytes != 0 {
            3
        } else {
            2
        };
        let mut seq = serializer.serialize_seq(Some(len))?;
        seq.serialize_element(&node.name)?;
        seq.serialize_element(kind_code(node.kind))?;
        if len >= 3 {
            seq.serialize_element(&node.bytes)?;
        }
        if has_flags {
            seq.serialize_element(&u8::from(node.partial))?;
            seq.serialize_element(&node.summarized_bytes)?;
            seq.serialize_element(&node.summarized_entries)?;
        }
        if !children.is_empty() {
            seq.serialize_element(&children)?;
        }
        seq.end()
    }
}

#[derive(Serialize)]
struct CompactSnapshot<'a> {
    schema_version: u8,
    operation: &'static str,
    root: &'a str,
    output_file: &'a str,
    generated_unix_seconds: u64,
    inventory: CompactNode<'a>,
    coverage: &'a Coverage,
    volume: &'a Volume,
    recommendations: &'a Recommendations,
    errors: &'a [String],
}

fn html_escape(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len());
    let mut last = 0;
    for (index, character) in raw.char_indices() {
        let replacement = match character {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&#39;",
            _ => continue,
        };
        escaped.push_str(&raw[last..index]);
        escaped.push_str(replacement);
        last = index + character.len_utf8();
    }
    escaped.push_str(&raw[last..]);
    escaped
}

fn render_template(template: &str, replacements: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("__") {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        if let Some(&(token, value)) = replacements
            .iter()
            .find(|&&(token, _)| after.starts_with(token))
        {
            out.push_str(value);
            rest = &after[token.len()..];
        } else {
            out.push_str("__");
            rest = &after[2..];
        }
    }
    out.push_str(rest);
    out
}

// Render before the inventory script arrives so notices never displace the explorer.
fn banner_message(snapshot: &Snapshot) -> String {
    if snapshot.errors.is_empty() {
        return String::new();
    }
    let mut message = String::from(if snapshot.coverage.partial {
        "Map is a partial lower bound."
    } else {
        "Map measurement is complete."
    });
    if snapshot.volume.error.is_some() {
        message.push_str(" Volume data unavailable.");
    }
    let failures = snapshot
        .recommendations
        .errors
        .iter()
        .filter_map(|error| error.split(':').next())
        .collect::<std::collections::BTreeSet<_>>();
    match failures.len() {
        0 => {}
        1 => message.push_str(" 1 cleanup category unavailable."),
        count => message.push_str(&format!(" {count} cleanup categories unavailable.")),
    }
    message
}

fn document(snapshot: &Snapshot) -> Result<String> {
    // Embedded HTML snapshots compact inventory nodes (omitting redundant child
    // paths and zero/false defaults) while `--json` stdout keeps the full shape.
    let compact = CompactSnapshot {
        schema_version: snapshot.schema_version,
        operation: snapshot.operation,
        root: &snapshot.root,
        output_file: &snapshot.output_file,
        generated_unix_seconds: snapshot.generated_unix_seconds,
        inventory: CompactNode(&snapshot.inventory),
        coverage: &snapshot.coverage,
        volume: &snapshot.volume,
        recommendations: &snapshot.recommendations,
        errors: &snapshot.errors,
    };
    // Script data is inert, but its HTML raw-text terminator still needs escaping.
    let raw = serde_json::to_string(&compact)?;
    let data = escape_script_json(&raw);
    let root_html = html_escape(&snapshot.root);
    let current_name_html = html_escape(&snapshot.inventory.name);
    let banner_text = banner_message(snapshot);
    let banner_attrs = if banner_text.is_empty() {
        " hidden"
    } else {
        ""
    };
    let recs_class = if snapshot.recommendations.categories.is_empty() {
        ""
    } else {
        " class=\"has-recs\""
    };
    let policy = format!(
        "default-src 'none'; script-src 'sha256-{}'; style-src 'sha256-{}'; img-src 'none'; connect-src 'none'; font-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'",
        base64(&Sha256::digest(JS.as_bytes())),
        base64(&Sha256::digest(CSS.as_bytes()))
    );
    // Single-pass substitution keeps marker strings inside filenames or data inert.
    Ok(render_template(
        HTML,
        &[
            ("__CSP__", &policy),
            ("__CSS__", CSS),
            ("__ROOT__", &root_html),
            ("__BANNER_ATTRS__", banner_attrs),
            ("__BANNER_TEXT__", &html_escape(&banner_text)),
            ("__DEPTH__", &snapshot.coverage.max_depth.to_string()),
            ("__NODES__", &snapshot.coverage.max_nodes.to_string()),
            (
                "__SUMMARIZED__",
                &snapshot.coverage.summarized_entries.to_string(),
            ),
            ("__CURRENT_NAME__", &current_name_html),
            ("__RECS_CLASS__", recs_class),
            ("__DATA__", &data),
            ("__JS__", JS),
        ],
    ))
}

pub(crate) fn run(
    ctx: &Ctx,
    requested: Option<&Path>,
    output: Option<&Path>,
    no_open: bool,
) -> Result<ExitCode> {
    // Refuse an existing output before either inventory or category probes.
    let output = output.map(output_path).transpose()?;
    let root = requested
        .unwrap_or(&ctx.home)
        .canonicalize()
        .context("cannot resolve dashboard directory")?;
    if !fs::metadata(&root)
        .with_context(|| format!("cannot inspect {}", root.display()))?
        .is_dir()
    {
        bail!("dashboard root is not a directory: {}", root.display());
    }
    let (inventory_result, volume_result, recommendations_result) = std::thread::scope(|scope| {
        let volume_handle = scope.spawn(|| volume(&root));
        let recommendations_handle = scope.spawn(|| recommendations(ctx, &root));
        let inventory_result = inventory(&root);
        let volume_result = volume_handle
            .join()
            .map_err(|_| anyhow::anyhow!("dashboard volume worker panicked"));
        let recommendations_result = recommendations_handle
            .join()
            .map_err(|_| anyhow::anyhow!("dashboard recommendations worker panicked"));
        (inventory_result, volume_result, recommendations_result)
    });
    let (inventory, coverage) = inventory_result?;
    let volume = volume_result?;
    let recommendations = recommendations_result?;
    let mut errors = Vec::new();
    if coverage.partial {
        errors.push(format!(
            "inventory is a partial lower bound ({} issues)",
            coverage.issue_count
        ));
    }
    if let Some(error) = &volume.error {
        errors.push(error.clone());
    }
    errors.extend(recommendations.errors.iter().cloned());
    let (mut file, output_file) = create_output(output.as_deref())?;
    let mut snapshot = Snapshot {
        schema_version: 1,
        operation: "dashboard",
        root: root.display().to_string(),
        output_file: output_file.display().to_string(),
        generated_unix_seconds: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .context("system clock precedes Unix epoch")?
            .as_secs(),
        inventory,
        coverage,
        volume,
        recommendations,
        errors,
    };
    file.write_all(document(&snapshot)?.as_bytes())
        .and_then(|()| file.sync_all())
        .with_context(|| format!("cannot write dashboard {}", output_file.display()))?;
    if !no_open {
        let opened = crate::ops::command_stdout(
            Command::new("open")
                .arg(&output_file)
                .output_within(QUERY_TIMEOUT),
            "open dashboard",
        );
        if let Err(error) = opened {
            snapshot.errors.push(format!(
                "cannot open dashboard; report preserved at {}: {error:#}",
                output_file.display()
            ));
        }
    }
    if ctx.json {
        let mut data = serde_json::to_vec(&snapshot)?;
        data.push(b'\n');
        report::write_stdout(&data)?;
    } else {
        report::write_stdout(
            format!(
                "Dashboard: {}\nSnapshot only; rerun devtrim dashboard to refresh.\n",
                report::terminal_safe(&snapshot.output_file)
            )
            .as_bytes(),
        )?;
        // The scanners' diagnostics stay in the report; its errors also
        // reach the terminal, where `ctx` would only capture them.
        for error in &snapshot.errors {
            eprintln!("warn: {}", report::terminal_safe(error));
        }
    }
    Ok(if snapshot.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}
