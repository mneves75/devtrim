//! Coding-agent caches and stale session history. Filesystem targets remain Trash-first.
//!
//! Caches, standalone packages, and history carry different promises:
//!
//! * A *regenerable* entry is a cache the agent rebuilds on demand, so it is
//!   offered unconditionally at a low danger score. What that claims is only
//!   that the content comes back — not that a running agent will not notice,
//!   because no vendor documents these as removable mid-session. Trash-first
//!   provides *recovery*, not safety, and `--shred` removes even that. The
//!   preview says so rather than leaving the user to infer it.
//! * A *history* entry is a session transcript or a shell snapshot. Nothing
//!   regenerates it. It is therefore offered only after the
//!   configured retention window (`retain_days`) has passed over the whole subtree, and its note
//!   says plainly that the content does not come back.
//! * An older Codex standalone package is reinstallable only after its
//!   installer-owned shape, lock, and current selection are verified.
//!
//! Authentication material (`auth.json`, `.credentials.json`), configuration,
//! memories, skills, agent definitions, installed plugins, and the `.claude.json`
//! backup copies are never in either list and are never traversed as candidates.
//!
//! Two whole trees under `~/.claude` are excluded, and they are the exclusions
//! to know about. `projects` holds auto memory keyed by repository root, beside
//! transcripts the vendor retains at any age when the session came from Claude
//! Desktop — age is not evidence there, and telling the retained ones apart
//! would mean reading transcript contents. `jobs` is the background-session
//! supervisor's live state, with a `pins.json` beside it naming the sessions
//! kept alive while idle. Both cases share one rule: a closed category that has
//! to consult a liveness signal to stay safe has gone one directory too far.
//!
//! Other stores are absent only because they cost more preview than they
//! return, a preview nobody can read being no preview at all. Against the
//! machine this was built on, Codex lane transcripts produced 558 findings for
//! 0.25 GB, its `.tmp` tree 324 for 0.07 GB, the Claude Code file-edit history
//! 123 for 0.10 GB, and the paste cache a comparable count for about 2 MB.

use anyhow::{Context, Result};
use rustix::fs::{FlockOperation, Mode, OFlags, flock, open};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::project::{UnreadFolder, unread_folders_finding};

use super::{
    Action, ApplyOutcome, Finding, Op, apply_filesystem_finding, dir_measure, removal_note,
};
use crate::safety::{Ctx, DeletionEntry, escalate};

pub(crate) struct Agents;

/// Caches an agent rebuilds on demand. Exact paths relative to `$HOME`; nothing
/// is matched by prefix, so a sibling directory can never inherit authority.
///
/// Each entry names the evidence it rests on, because this list is the only
/// thing guarding these paths: there is no age gate behind it and no
/// corroboration signal, only Trash-first.
///
/// Documented by their vendors: `.claude/cache` holds the changelog and model
/// catalogue Claude Code refreshes in the background; Pi's web-search cache
/// self-evicts on a one-hour lifetime with fixed entry and size limits; and
/// OpenCode's own troubleshooting guide prescribes removing its cache as a reset
/// step, with persistent data kept under a different tree.
///
/// Rests on direct inspection only: `.codex/cache`, which no OpenAI
/// documentation describes. Every child observed there was a hash-named JSON
/// catalogue re-fetched from the network (`codex_app_directory`,
/// `codex_apps_server_info`, `codex_apps_tools`, `remote_plugin_catalog`).
/// Codex keeps its model catalogue in `models_cache.json` and plugin bundles in
/// `plugins/cache/`, neither of which is this directory.
///
/// `.claude/downloads` was dropped for having neither: undocumented and empty
/// wherever it could be examined, so nothing could say what it holds.
const REGENERABLE: &[DeletionEntry] = &[
    DeletionEntry {
        label: "Claude Code metadata cache",
        relative: ".claude/cache",
        evidence: "Vendor-documented: the `.claude` directory reference lists \
                   `cache/changelog.md` as refreshed in the background. The \
                   observed siblings (`model-catalog/`, `my-closed-issues.json`) \
                   are re-fetched the same way.",
    },
    DeletionEntry {
        label: "Codex catalog cache",
        relative: ".codex/cache",
        evidence: "Inspection only — no OpenAI documentation describes this \
                   directory. Every child observed was a hash-named JSON \
                   catalogue re-fetched from the network \
                   (`codex_app_directory`, `codex_apps_server_info`, \
                   `codex_apps_tools`, `remote_plugin_catalog`). Codex keeps \
                   its model catalogue in `models_cache.json` and plugin \
                   bundles in `plugins/cache/`, neither of which is this path. \
                   Observation cannot exhaust future contents.",
    },
    DeletionEntry {
        label: "Pi web-search cache",
        relative: ".pi/web-search-cache",
        evidence: "Vendor-documented as a private fetched-content cache with a \
                   one-hour lifetime and fixed 128-entry / 128 MiB limits that \
                   evict oldest-first; it discards itself.",
    },
    DeletionEntry {
        label: "OpenCode cache",
        relative: ".cache/opencode",
        evidence: "OpenCode's troubleshooting guide prescribes removing this \
                   directory as a reset step. Persistent state (auth, sessions, \
                   messages, logs) lives under `~/.local/share/opencode`.",
    },
];

const _: () = assert!(
    crate::safety::evidence_is_present(REGENERABLE),
    "every regenerable agent cache needs evidence for why it may be deleted"
);

/// Every regenerable entry shares one danger score: the cost of removing any of
/// them is a re-fetch. A per-entry column would be a knob with one value.
const REGENERABLE_DANGER: u8 = 2;

/// The standalone installer's root: `install.lock`, `current` and `releases`.
const CODEX_STANDALONE: &str = ".codex/packages/standalone";

/// The prefix of every Codex entry. In an additional Codex home the same entry
/// lives under that home instead of `~/.codex`.
const CODEX_PREFIX: &str = ".codex/";

/// Older Codex standalone packages, a closed authority of its own beside the
/// regenerable and history tiers: only verified direct children strictly older
/// than `current`, never the whole packages tree or a legacy layout.
const CODEX_RELEASES: DeletionEntry = DeletionEntry {
    label: "Codex standalone release",
    relative: ".codex/packages/standalone/releases",
    evidence: "Owner source: OpenAI's standalone installer at commit \
               0a2eb4696c26ac33204bcd255721ab30220a4774 \
               (`scripts/install/install.sh`) writes each release to \
               `releases/<version>-<target>`, points `current` at one, and \
               serializes itself on `install.lock` with macOS `lockf(1)`, \
               which is BSD `flock(2)`. It removes only its own `.staging.*` \
               directories, never an older release. Observed 2026-09-23: six \
               old releases (1.68 GiB) beside `current`; moving them to Trash \
               left the current release, sessions, auth and configuration \
               working. The vendor does not promise removal is safe while an \
               older binary still runs, so a release any process is executing \
               is refused.",
};

const _: () = assert!(
    crate::safety::evidence_is_meaningful(CODEX_RELEASES.evidence),
    "the Codex release authority needs evidence for why it may be deleted"
);

/// Read-only inspection of older Claude Code native binaries under
/// `~/.local/share/claude/versions`, keeping the active `~/.local/bin/claude`
/// target, any version `>= active`, and the newest older rollback version.
///
/// Anthropic's native updater has no lockfile or signed version manifest on
/// disk, so `devtrim` reports superseded versions as read-only `Action::Info`
/// and never deletes them automatically.
const CLAUDE_VERSIONS_RELATIVE: &str = ".local/share/claude/versions";
const CLAUDE_VERSIONS_LABEL: &str = "Claude Code native version";

struct ClaudeVersions {
    root: PathBuf,
    active: PathBuf,
    active_version: [u64; 3],
    newest_rollback: Option<[u64; 3]>,
}

impl ClaudeVersions {
    fn open(home: &Path) -> Result<Option<Self>> {
        let root = home.join(CLAUDE_VERSIONS_RELATIVE);
        match fs::symlink_metadata(&root) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| format!("cannot inspect {}", root.display()));
            }
            Ok(metadata) if !metadata.file_type().is_dir() => {
                anyhow::bail!(
                    "Claude versions root is not a real directory: {}",
                    root.display()
                );
            }
            Ok(_) => {}
        }
        let mut entries = fs::read_dir(&root)
            .with_context(|| format!("cannot read {}", root.display()))?
            .peekable();
        if entries.peek().is_none() {
            return Ok(None);
        }
        let active_link = home.join(".local/bin/claude");
        let link_meta = fs::symlink_metadata(&active_link).with_context(|| {
            format!(
                "cannot verify active Claude binary symlink {}",
                active_link.display()
            )
        })?;
        if !link_meta.file_type().is_symlink() {
            anyhow::bail!(
                "active Claude binary {} is not a symlink into {}",
                active_link.display(),
                root.display()
            );
        }
        let active = active_link.canonicalize().with_context(|| {
            format!(
                "cannot resolve active Claude binary {}",
                active_link.display()
            )
        })?;
        let canonical_root = root
            .canonicalize()
            .with_context(|| format!("cannot resolve {}", root.display()))?;
        if active.parent() != Some(canonical_root.as_path()) {
            anyhow::bail!(
                "active Claude binary {} resolves outside {}",
                active_link.display(),
                root.display()
            );
        }
        let Some(active_version) = claude_binary_version(&active)? else {
            anyhow::bail!(
                "active Claude binary is not a verified semver executable: {}",
                active.display()
            );
        };
        let mut newest_rollback: Option<[u64; 3]> = None;
        for entry in entries {
            let path = entry
                .with_context(|| format!("cannot read {}", root.display()))?
                .path();
            if let Some(version) = claude_binary_version(&path)?
                && version < active_version
            {
                newest_rollback = Some(newest_rollback.map_or(version, |best| best.max(version)));
            }
        }
        Ok(Some(Self {
            root,
            active,
            active_version,
            newest_rollback,
        }))
    }

    fn eligible(&self, path: &Path) -> Result<bool> {
        let Some(rollback) = self.newest_rollback else {
            return Ok(false);
        };
        if path.parent() != Some(self.root.as_path()) {
            return Ok(false);
        }
        let Some(version) = claude_binary_version(path)? else {
            return Ok(false);
        };
        if version >= self.active_version || version >= rollback {
            return Ok(false);
        }
        let canonical = path
            .canonicalize()
            .with_context(|| format!("cannot resolve {}", path.display()))?;
        Ok(canonical != self.active)
    }
}

fn claude_binary_version(path: &Path) -> Result<Option<[u64; 3]>> {
    let metadata =
        fs::symlink_metadata(path).with_context(|| format!("cannot inspect {}", path.display()))?;
    if !metadata.file_type().is_file() || (metadata.permissions().mode() & 0o111) == 0 {
        return Ok(None);
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    let Some(version) = codex_version_core(name) else {
        return Ok(None);
    };
    if name != format!("{}.{}.{}", version[0], version[1], version[2]) {
        return Ok(None);
    }
    Ok(Some(version))
}

// Observed in the official macOS standalone bundle at 0.156.1. New vendor
// resource names need an explicit review before they can authorize deletion.
const CODEX_VOICE_FILES: &[&str] = &[
    "codex-resources/voice/bin/codex-voice-host",
    "codex-resources/voice/plugins/libgstapp.dylib",
    "codex-resources/voice/plugins/libgstaudioconvert.dylib",
    "codex-resources/voice/plugins/libgstaudioresample.dylib",
    "codex-resources/voice/plugins/libgstcoreelements.dylib",
    "codex-resources/voice/plugins/libgstopus.dylib",
    "codex-resources/voice/plugins/libgstrtp.dylib",
    "codex-resources/voice/plugins/libgstrtpmanager.dylib",
    "codex-resources/voice/lib/libffi.8.dylib",
    "codex-resources/voice/lib/libgio-2.0.0.dylib",
    "codex-resources/voice/lib/libglib-2.0.0.dylib",
    "codex-resources/voice/lib/libgmodule-2.0.0.dylib",
    "codex-resources/voice/lib/libgobject-2.0.0.dylib",
    "codex-resources/voice/lib/libgstapp-1.0.0.dylib",
    "codex-resources/voice/lib/libgstaudio-1.0.0.dylib",
    "codex-resources/voice/lib/libgstbase-1.0.0.dylib",
    "codex-resources/voice/lib/libgstnet-1.0.0.dylib",
    "codex-resources/voice/lib/libgstpbutils-1.0.0.dylib",
    "codex-resources/voice/lib/libgstreamer-1.0.0.dylib",
    "codex-resources/voice/lib/libgstrtp-1.0.0.dylib",
    "codex-resources/voice/lib/libgsttag-1.0.0.dylib",
    "codex-resources/voice/lib/libgstvideo-1.0.0.dylib",
    "codex-resources/voice/lib/libintl.8.dylib",
    "codex-resources/voice/lib/libopus.0.dylib",
    "codex-resources/voice/lib/libpcre2-8.0.dylib",
    "codex-resources/voice/lib/libz.1.dylib",
    "codex-resources/voice/runtime.json",
    "codex-resources/voice/NOTICE.md",
    "codex-resources/voice/sources.json",
    "codex-resources/voice/licenses/LGPL-2.1.txt",
    "codex-resources/voice/licenses/Opus.txt",
    "codex-resources/voice/licenses/PCRE2.md",
    "codex-resources/voice/licenses/libffi.txt",
    "codex-resources/voice/licenses/proxy-libintl.txt",
    "codex-resources/voice/licenses/sljit.txt",
    "codex-resources/voice/licenses/zlib.txt",
];

struct CodexReleases {
    root: PathBuf,
    current: PathBuf,
    current_version: [u64; 3],
    _install_lock: File,
}

impl CodexReleases {
    /// The releases of the Codex home `codex` (`~/.codex` or a configured one),
    /// with the installer lock held until this value drops. Which releases a
    /// process executes is asked separately: once per preview, and again at
    /// each release an apply reaches.
    fn open(codex: &Path) -> Result<Option<Self>> {
        let standalone = in_codex_home(codex, CODEX_STANDALONE);
        let root = in_codex_home(codex, CODEX_RELEASES.relative);
        match fs::symlink_metadata(&root) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| format!("cannot inspect {}", root.display()));
            }
            Ok(metadata) if !metadata.file_type().is_dir() => {
                anyhow::bail!(
                    "Codex releases root is not a real directory: {}",
                    root.display()
                );
            }
            Ok(_) => {}
        }
        if !fs::symlink_metadata(&standalone)
            .with_context(|| format!("cannot inspect {}", standalone.display()))?
            .file_type()
            .is_dir()
        {
            anyhow::bail!(
                "Codex standalone root is not a real directory: {}",
                standalone.display()
            );
        }

        // The installer holds this file while replacing releases and `current`.
        // Keep a compatible advisory lock through the entire scan or apply.
        let lock_path = standalone.join("install.lock");
        let lock_metadata = fs::symlink_metadata(&lock_path).with_context(|| {
            format!(
                "cannot inspect Codex installer lock {}",
                lock_path.display()
            )
        })?;
        if !lock_metadata.file_type().is_file() {
            anyhow::bail!(
                "Codex installer lock is not a real file: {}",
                lock_path.display()
            );
        }
        let install_lock = File::open(&lock_path)
            .with_context(|| format!("cannot open Codex installer lock {}", lock_path.display()))?;
        let opened = install_lock.metadata().with_context(|| {
            format!(
                "cannot inspect Codex installer lock {}",
                lock_path.display()
            )
        })?;
        if (lock_metadata.dev(), lock_metadata.ino()) != (opened.dev(), opened.ino()) {
            anyhow::bail!(
                "Codex installer lock changed while opening: {}",
                lock_path.display()
            );
        }
        flock(&install_lock, FlockOperation::NonBlockingLockShared).with_context(|| {
            format!(
                "Codex installer may be active; cannot lock {}",
                lock_path.display()
            )
        })?;
        // A lock on a file already replaced at that name excludes no installer.
        let locked = fs::symlink_metadata(&lock_path).with_context(|| {
            format!(
                "cannot recheck Codex installer lock {}",
                lock_path.display()
            )
        })?;
        if (locked.dev(), locked.ino()) != (opened.dev(), opened.ino()) {
            anyhow::bail!(
                "Codex installer lock was replaced while locking: {}",
                lock_path.display()
            );
        }
        // The installer can fall back to a directory lock when neither lockf
        // nor flock exists. Even a stale directory is ambiguous to us.
        let directory_lock = standalone.join("install.lock.d");
        match fs::symlink_metadata(&directory_lock) {
            Ok(_) => anyhow::bail!(
                "Codex installer directory lock exists: {}",
                directory_lock.display()
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("cannot inspect {}", directory_lock.display()));
            }
        }

        let current_link = standalone.join("current");
        if !fs::symlink_metadata(&current_link)
            .with_context(|| format!("cannot inspect {}", current_link.display()))?
            .file_type()
            .is_symlink()
        {
            anyhow::bail!(
                "Codex current release is not a symlink: {}",
                current_link.display()
            );
        }
        let current = current_link.canonicalize().with_context(|| {
            format!(
                "cannot resolve Codex current release {}",
                current_link.display()
            )
        })?;
        let canonical_root = root
            .canonicalize()
            .with_context(|| format!("cannot resolve {}", root.display()))?;
        if current.parent() != Some(canonical_root.as_path()) {
            anyhow::bail!(
                "Codex current release is outside verified standalone packages: {}",
                current_link.display()
            );
        }
        let Some(current_version) = codex_package_version(&current)? else {
            anyhow::bail!(
                "Codex current release is not a verified package: {}",
                current.display()
            );
        };
        Ok(Some(Self {
            root,
            current,
            current_version,
            _install_lock: install_lock,
        }))
    }

    /// A verified package strictly older than `current`. Whether a process
    /// still runs it is [`executes`]'s separate question.
    fn eligible(&self, path: &Path) -> Result<bool> {
        if path.parent() != Some(self.root.as_path())
            || !codex_package_version(path)?.is_some_and(|version| version < self.current_version)
        {
            return Ok(false);
        }
        let canonical = path
            .canonicalize()
            .with_context(|| format!("cannot resolve {}", path.display()))?;
        Ok(canonical != self.current)
    }
}

/// Whether any of `mappings` lies inside the directory `path`, failing closed
/// when `lsof` emits an unresolved mount fallback on `path`'s volume and
/// matching alternate firmlink, symlink, or case spellings by `(dev, ino)`
/// identity.
fn executes(mappings: &[crate::safety::MappedExecutable], path: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;

    let canonical = path
        .canonicalize()
        .with_context(|| format!("cannot resolve {}", path.display()))?;
    let wanted =
        fs::metadata(&canonical).with_context(|| format!("cannot inspect {}", path.display()))?;
    let wanted_identity = (wanted.dev(), wanted.ino());
    let same_volume = mappings
        .iter()
        .filter(|mapped| mapped.dev == wanted.dev())
        .collect::<Vec<_>>();
    if !same_volume.is_empty() {
        let fallback = format!(
            " ({})",
            crate::safety::volume_mount_source(&canonical)?.to_string_lossy()
        );
        if let Some(mapped) = same_volume.iter().find(|mapped| {
            mapped
                .path
                .as_os_str()
                .as_encoded_bytes()
                .ends_with(fallback.as_bytes())
        }) {
            anyhow::bail!(
                "lsof could not name an executing file on this volume (`{}`), so whether it lies in {} is unknown",
                mapped.path.display(),
                path.display()
            );
        }
    }
    if same_volume
        .iter()
        .any(|mapped| mapped.path.starts_with(path) || mapped.path.starts_with(&canonical))
    {
        return Ok(true);
    }
    executed_by_identity(wanted_identity, &same_volume)
}

/// Whether a mapped executable lies in `wanted` under another spelling: the
/// kernel can name it through a link, a case variant on APFS, or through the
/// `/System/Volumes/Data` firmlink that `realpath` keeps as given. Each mapped
/// path's release directory candidate — the path up to the component after each
/// `releases` in it — is looked up and compared with `wanted` by device and
/// inode. One that no longer exists names no folder; any other failure refuses.
fn executed_by_identity(
    wanted: (u64, u64),
    mappings: &[&crate::safety::MappedExecutable],
) -> Result<bool> {
    super::xcode::matches_folder_child_identity(
        wanted,
        mappings.iter().map(|mapped| mapped.path.as_path()),
        "releases",
        "an executing file",
    )
}

fn codex_package_version(path: &Path) -> Result<Option<[u64; 3]>> {
    let metadata =
        fs::symlink_metadata(path).with_context(|| format!("cannot inspect {}", path.display()))?;
    if !metadata.file_type().is_dir() {
        return Ok(None);
    }
    let Some(manifest) = codex_json_file(&path.join("codex-package.json"), 4096)? else {
        return Ok(None);
    };
    let Some(version) = manifest["version"].as_str() else {
        return Ok(None);
    };
    let Some(target) = manifest["target"].as_str() else {
        return Ok(None);
    };
    let version_core = codex_version_core(version);
    let expected_name = format!("{version}-{target}");
    if version_core.is_none()
        || !matches!(target, "aarch64-apple-darwin" | "x86_64-apple-darwin")
        || path.file_name().and_then(|name| name.to_str()) != Some(expected_name.as_str())
        || manifest["layoutVersion"] != 1
        || manifest["variant"] != "codex"
        || manifest["entrypoint"] != "bin/codex"
        || manifest["resourcesDir"] != "codex-resources"
        || manifest["pathDir"] != "codex-path"
    {
        return Ok(None);
    }
    for directory in ["bin", "codex-resources", "codex-path"] {
        if !codex_entry_metadata(&path.join(directory))?
            .is_some_and(|metadata| metadata.file_type().is_dir())
        {
            return Ok(None);
        }
    }
    if !codex_executable(&path.join("bin/codex"))?
        || !codex_executable(&path.join("bin/codex-code-mode-host"))?
        || !codex_executable(&path.join("codex-path/rg"))?
        || !codex_dir_entries_known(&path.join("bin"), &["codex", "codex-code-mode-host"])?
        || !codex_dir_entries_known(&path.join("codex-path"), &["rg"])?
        || !codex_resources_known(path, version, target)?
        || !codex_entry_metadata(&path.join("codex"))?
            .is_some_and(|metadata| metadata.file_type().is_symlink())
        || fs::read_link(path.join("codex"))
            .with_context(|| format!("cannot read link {}", path.join("codex").display()))?
            != Path::new("bin/codex")
    {
        return Ok(None);
    }
    for entry in fs::read_dir(path).with_context(|| format!("cannot read {}", path.display()))? {
        let name = entry
            .with_context(|| format!("cannot read {}", path.display()))?
            .file_name();
        if ![
            "bin",
            "codex",
            "codex-package.json",
            "codex-path",
            "codex-resources",
        ]
        .iter()
        .any(|expected| name == *expected)
        {
            return Ok(None);
        }
    }
    Ok(version_core)
}

fn codex_entry_metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("cannot inspect {}", path.display())),
    }
}

/// Open a regular file, or `None` for a symlink, a missing path, or any other
/// file type. `NONBLOCK` keeps a FIFO planted at a vendor file name from
/// stalling the whole preview on an open that waits for a writer; it has no
/// effect on reading a regular file.
fn codex_regular_file(path: &Path) -> Result<Option<File>> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let fd = match open(path, flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::LOOP) => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("cannot open {}", path.display())),
    };
    let file = File::from(fd);
    let metadata = file
        .metadata()
        .with_context(|| format!("cannot inspect {}", path.display()))?;
    Ok(metadata.file_type().is_file().then_some(file))
}

fn codex_json_file(path: &Path, max_bytes: u64) -> Result<Option<serde_json::Value>> {
    let Some(file) = codex_regular_file(path)? else {
        return Ok(None);
    };
    if file
        .metadata()
        .with_context(|| format!("cannot inspect {}", path.display()))?
        .len()
        > max_bytes
    {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("cannot read {}", path.display()))?;
    if bytes.len() as u64 > max_bytes {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&bytes).with_context(|| {
        format!("cannot parse {}", path.display())
    })?))
}

fn codex_executable(path: &Path) -> Result<bool> {
    Ok(codex_entry_metadata(path)?.is_some_and(|metadata| {
        metadata.file_type().is_file()
            && metadata.len() > 0
            && metadata.permissions().mode() & 0o111 == 0o111
    }))
}

fn codex_dir_entries_known(path: &Path, names: &[&str]) -> Result<bool> {
    for entry in fs::read_dir(path).with_context(|| format!("cannot read {}", path.display()))? {
        let name = entry
            .with_context(|| format!("cannot read {}", path.display()))?
            .file_name();
        if !names.iter().any(|expected| name == *expected) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn codex_resources_known(release: &Path, version: &str, target: &str) -> Result<bool> {
    let resources = release.join("codex-resources");
    let voice = resources.join("voice");
    let mut expected = HashSet::new();
    let Some(metadata) = codex_entry_metadata(&voice)? else {
        return Ok(false);
    };
    if !metadata.file_type().is_dir() {
        return Ok(false);
    }
    let Some(manifest) = codex_json_file(&voice.join("manifest.json"), 64 * 1024)? else {
        return Ok(false);
    };
    let Some(files) = manifest["sha256"].as_object() else {
        return Ok(false);
    };
    if manifest["schemaVersion"] != 1
        || manifest["appVersion"] != version
        || manifest["appTarget"] != target
        || manifest["voiceTarget"] != target
        || !files.contains_key("bin/codex")
    {
        return Ok(false);
    }
    for (name, digest) in files {
        let Some(digest) = digest.as_str() else {
            return Ok(false);
        };
        if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Ok(false);
        }
        if name != "bin/codex" && !CODEX_VOICE_FILES.contains(&name.as_str()) {
            return Ok(false);
        }
        let relative = Path::new(name);
        if !relative
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
            || !codex_digest_matches(&release.join(relative), digest)?
        {
            return Ok(false);
        }
        if name != "bin/codex" {
            expected.insert(relative.to_path_buf());
        }
    }
    expected.insert(PathBuf::from("codex-resources/voice/manifest.json"));
    let zsh = resources.join("zsh");
    if let Some(metadata) = codex_entry_metadata(&zsh)? {
        if !metadata.file_type().is_dir() || !codex_executable(&zsh.join("bin/zsh"))? {
            return Ok(false);
        }
        expected.insert(PathBuf::from("codex-resources/zsh/bin/zsh"));
    }
    let mut directories = vec![resources];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory)
            .with_context(|| format!("cannot read {}", directory.display()))?
        {
            let entry = entry.with_context(|| format!("cannot read {}", directory.display()))?;
            let path = entry.path();
            let relative = path
                .strip_prefix(release)
                .with_context(|| format!("{} is outside {}", path.display(), release.display()))?;
            let file_type = entry
                .file_type()
                .with_context(|| format!("cannot inspect {}", path.display()))?;
            if file_type.is_dir() && expected.iter().any(|file| file.starts_with(relative)) {
                directories.push(path);
            } else if file_type.is_file() && expected.remove(relative) {
                continue;
            } else {
                return Ok(false);
            }
        }
    }
    Ok(expected.is_empty())
}

fn codex_digest_matches(path: &Path, expected: &str) -> Result<bool> {
    let Some(mut file) = codex_regular_file(path)? else {
        return Ok(false);
    };
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let read = file
            .read(&mut buffer)
            .with_context(|| format!("cannot read {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    Ok(expected.len() == 64
        && digest.iter().enumerate().all(|(index, byte)| {
            u8::from_str_radix(&expected[index * 2..index * 2 + 2], 16)
                .is_ok_and(|expected_byte| expected_byte == *byte)
        }))
}

/// The `major.minor.patch` core of a Codex release version, or `None` for any
/// spelling that is not exactly one. A number is ASCII digits with no leading
/// zero, so `0.0156.0` cannot pass for `0.156.0`; a prerelease is only the
/// `alpha`/`beta` forms the installer publishes, and its core is compared
/// without it, which keeps a same-core prerelease out of every older-than test.
pub(crate) fn codex_version_core(version: &str) -> Option<[u64; 3]> {
    fn canonical_number(part: &str) -> bool {
        !part.is_empty()
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'))
    }
    let (core, prerelease) = match version.split_once('-') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (version, ""),
    };
    let parts: Vec<_> = core.split('.').collect();
    if parts.len() != 3 || !parts.iter().all(|part| canonical_number(part)) {
        return None;
    }
    let core = [
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ];
    if prerelease.is_empty() {
        return Some(core);
    }
    let fields: Vec<_> = prerelease.split('.').collect();
    let valid_prerelease = match fields.as_slice() {
        ["alpha"] | ["beta"] => true,
        ["alpha", number] | ["beta", number] => canonical_number(number),
        ["alpha", first, second] => canonical_number(first) && canonical_number(second),
        _ => false,
    };
    valid_prerelease.then_some(core)
}

/// A store whose children are per-session history rather than cache.
struct HistoryRoot {
    label: &'static str,
    /// Exact path relative to `$HOME`.
    relative: &'static str,
    /// Levels below `relative` at which one child becomes one finding. Codex
    /// nests sessions as `<year>/<month>/<day>`, so waiting for a whole year to
    /// go stale would never offer the current one.
    depth: usize,
    /// Why this root's children may be offered once stale, and the source that
    /// establishes it. Required for the same reason as [`DeletionEntry`]: a
    /// root added without evidence must not compile.
    evidence: &'static str,
}

const HISTORY: &[HistoryRoot] = &[
    // A shell snapshot is written once per session and sourced by every later
    // shell call in that session; nothing rewrites it if it disappears. It is
    // therefore history, not cache.
    //
    // The age gate is the right signal here, and not for the reason it was
    // wrong for `jobs`: Claude Code sweeps this directory itself once an entry
    // passes its own `cleanupPeriodDays` retention, so age is the vendor's own
    // criterion here and devtrim only reaches the same conclusion sooner when
    // the configured window is shorter, with every finding stating the age it
    // used. `jobs` had no such sweep and did have a liveness file beside it,
    // which is what made age the wrong signal there.
    HistoryRoot {
        label: "Claude Code shell snapshots",
        relative: ".claude/shell-snapshots",
        depth: 1,
        evidence: "Vendor-documented: one snapshot per session, applied by the \
                   Bash tool to each command, and swept by Claude Code's own \
                   `cleanupPeriodDays` retention since v2.1.117 — so age is the \
                   vendor's own criterion here. Not rewritten if removed \
                   mid-session.",
    },
    HistoryRoot {
        label: "Codex shell snapshots",
        relative: ".codex/shell_snapshots",
        depth: 1,
        evidence: "Per-session `<session-id>.<nanos>.sh` captures. Removing stale \
                   ones is desirable: openai/codex#30971 documents that they \
                   can retain exported secrets in plaintext. devtrim never \
                   reads their contents.",
    },
    HistoryRoot {
        label: "Codex session transcripts",
        relative: ".codex/sessions",
        depth: 3,
        evidence: "Rollout transcripts nested `<year>/<month>/<day>`, confirmed on \
                   disk and in openai/codex#24948. Conversation history, not \
                   cache: offered only past the retention window, and the note \
                   says it does not come back.",
    },
    HistoryRoot {
        label: "Codex archived sessions",
        relative: ".codex/archived_sessions",
        depth: 1,
        evidence: "Rollout transcripts rolled off from `sessions/`, flat on this \
                   installation; Codex rescans them to rebuild its session \
                   index. Conversation history, not cache — same age gate and \
                   same note as `sessions/`.",
    },
];

const _: () = {
    let mut index = 0;
    while index < HISTORY.len() {
        assert!(
            crate::safety::evidence_is_meaningful(HISTORY[index].evidence),
            "every history root needs evidence for why its children may be deleted"
        );
        index += 1;
    }
};

const DAY: u64 = 60 * 60 * 24;

impl Op for Agents {
    fn name(&self) -> &'static str {
        "agents"
    }

    fn scan(
        &self,
        ctx: &Ctx,
        observations: &super::project::ScanObservations,
    ) -> Result<Vec<Finding>> {
        self.scan_with_mappings(ctx, observations, &crate::safety::executable_mappings)
    }

    fn apply(&self, findings: &[Finding], ctx: &Ctx) -> Result<ApplyOutcome> {
        self.apply_with_mappings(findings, ctx, &crate::safety::executable_mappings)
    }
}

impl Agents {
    /// [`Op::scan`] with the executable-mapping probe supplied, so a test
    /// decides what runs instead of every process on the host. Production
    /// passes only [`crate::safety::executable_mappings`].
    fn scan_with_mappings(
        &self,
        ctx: &Ctx,
        _observations: &super::project::ScanObservations,
        mappings: &dyn Fn() -> Result<Vec<crate::safety::MappedExecutable>>,
    ) -> Result<Vec<Finding>> {
        let mut findings = Vec::new();
        // A configuration that cannot be judged withholds only the homes it
        // adds; `~/.codex` and every other entry are still judged.
        let extra = match crate::safety::configured_codex_homes(&ctx.home) {
            Ok(extra) => extra,
            Err(error) => {
                findings.push(super::project::unjudged_finding(
                    "additional Codex homes",
                    &ctx.home.join(".config/devtrim.toml"),
                    &error,
                ));
                Vec::new()
            }
        };
        // A folder that cannot be read or measured offers nothing and is named
        // in one error finding (S8); every other entry is still judged.
        let mut unread = Vec::new();
        for entry in REGENERABLE {
            for (path, suffix) in placements(entry.relative, &ctx.home, &extra) {
                let size = match dir_measure(&path) {
                    Ok(size) => size,
                    Err(error) => {
                        unread.push(UnreadFolder::new(&path, &error));
                        continue;
                    }
                };
                if size.allocated > 0 {
                    findings.push(
                        Finding::sized(
                            format!("{}{suffix}", entry.label),
                            Some(path),
                            size,
                            "rebuilt on demand; cleanup may interrupt an active session, so close agents first",
                            escalate(REGENERABLE_DANGER, size.allocated),
                            Action::Trash,
                        )
                        .with_rebuild(
                            crate::report::RebuildCost::Redownload,
                            "re-fetched automatically by agent",
                        ),
                    );
                }
            }
        }
        for codex in codex_homes(&ctx.home, &extra) {
            findings.extend(self.release_findings(ctx, &codex, mappings));
        }
        findings.extend(self.claude_version_findings(ctx));
        for root in HISTORY {
            for (base, suffix) in placements(root.relative, &ctx.home, &extra) {
                let mut candidates = Vec::new();
                collect_at_depth(&base, root.depth, &mut candidates, &mut unread);
                candidates.sort();
                for path in candidates {
                    let details = history_details(&path, &ctx.home, &extra, ctx.retain_days);
                    let Some((age, size)) = (match details {
                        Ok(details) => details,
                        Err(error) => {
                            unread.push(UnreadFolder::new(&path, &error));
                            continue;
                        }
                    }) else {
                        continue;
                    };
                    if size.allocated == 0 {
                        continue;
                    }
                    findings.push(
                        Finding::sized(
                            format!("{}{suffix}: {}", root.label, relative_display(&path, &base)),
                            Some(path),
                            size,
                            format!(
                                "untouched for {age} days; agent history is not regenerable and cannot be re-downloaded"
                            ),
                            escalate(6, size.allocated),
                            Action::Trash,
                        )
                        .with_rebuild(
                            crate::report::RebuildCost::Irreplaceable,
                            "session history does not come back",
                        ),
                    );
                }
            }
        }
        if !unread.is_empty() {
            findings.push(unread_folders_finding("agent caches and history", &unread));
        }
        Ok(findings)
    }

    /// The obsolete standalone releases of one Codex home, or the one error
    /// finding that withholds them.
    fn release_findings(
        &self,
        ctx: &Ctx,
        codex: &Path,
        mappings: &dyn Fn() -> Result<Vec<crate::safety::MappedExecutable>>,
    ) -> Vec<Finding> {
        let suffix = codex_home_suffix(codex, &ctx.home);
        let release_findings = (|| -> Result<Vec<Finding>> {
            let Some(releases) = CodexReleases::open(codex)? else {
                return Ok(Vec::new());
            };
            // Read while the lock is held: the installer cannot move `current`
            // underneath this answer, and a failed probe refuses release cleanup.
            let in_use =
                mappings().context("cannot tell which Codex releases running processes execute")?;
            let mut release_findings = Vec::new();
            let entries = fs::read_dir(&releases.root)
                .with_context(|| format!("cannot read {}", releases.root.display()))?;
            for entry in entries {
                let path = entry
                    .with_context(|| format!("cannot read {}", releases.root.display()))?
                    .path();
                if !releases.eligible(&path)? {
                    continue;
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if executes(&in_use, &path)? {
                    ctx.diagnostic(
                        "info",
                        format!(
                            "{}{suffix} {name} is still executing in a running process; close it to reclaim the release",
                            CODEX_RELEASES.label
                        ),
                    );
                    continue;
                }
                let size = dir_measure(&path)?;
                if size.allocated == 0 {
                    continue;
                }
                release_findings.push(
                    Finding::sized(
                        format!("{}{suffix} {name}", CODEX_RELEASES.label),
                        Some(path),
                        size,
                        "reinstallable previous release; close Codex first; Trash does not free disk space until purged",
                        escalate(3, size.allocated),
                        Action::Trash,
                    )
                    .with_rebuild(crate::report::RebuildCost::None, "reinstallable Codex release"),
                );
            }
            Ok(release_findings)
        })();
        match release_findings {
            Ok(releases) => releases,
            Err(error) => vec![super::project::error_finding(
                format!("Codex standalone releases unavailable{suffix}"),
                format!("Codex release cleanup refused: {error:#}"),
            )],
        }
    }

    /// Read-only report of superseded Claude Code native binaries strictly
    /// older than both the active `~/.local/bin/claude` target and the newest
    /// rollback version. Never creates deletion authority because Anthropic's
    /// native updater has no lockfile or signed version manifest on disk.
    fn claude_version_findings(&self, ctx: &Ctx) -> Vec<Finding> {
        let version_findings = (|| -> Result<Vec<Finding>> {
            let Some(versions) = ClaudeVersions::open(&ctx.home)? else {
                return Ok(Vec::new());
            };
            let mut found = Vec::new();
            let mut entries = fs::read_dir(&versions.root)
                .with_context(|| format!("cannot read {}", versions.root.display()))?
                .map(|entry| {
                    entry
                        .with_context(|| format!("cannot read {}", versions.root.display()))
                        .map(|entry| entry.path())
                })
                .collect::<Result<Vec<_>>>()?;
            entries.sort();
            for path in entries {
                if !versions.eligible(&path)? {
                    continue;
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let size = dir_measure(&path)?;
                if size.allocated == 0 {
                    continue;
                }
                found.push(
                    Finding::sized(
                        format!("{CLAUDE_VERSIONS_LABEL} {name}"),
                        Some(path),
                        size,
                        "report-only: superseded Claude Code binary (Anthropic's native updater has no lockfile or signed manifest, so devtrim never deletes it automatically; remove manually if unused)",
                        1,
                        Action::Info,
                    )
                    .with_rebuild(crate::report::RebuildCost::None, "claude install <version>"),
                );
            }
            Ok(found)
        })();
        match version_findings {
            Ok(found) => found,
            Err(error) => vec![super::project::error_finding(
                "Claude Code native versions unavailable".to_owned(),
                format!("Claude Code version inspection refused: {error:#}"),
            )],
        }
    }

    /// [`Op::apply`] with the probe supplied; see [`Self::scan_with_mappings`].
    fn apply_with_mappings(
        &self,
        findings: &[Finding],
        ctx: &Ctx,
        mappings: &dyn Fn() -> Result<Vec<crate::safety::MappedExecutable>>,
    ) -> Result<ApplyOutcome> {
        let mut outcome = ApplyOutcome::new(self.name());
        // Read again, never taken from the preview. A configuration that
        // cannot be read refuses only the findings in the homes it adds.
        let extra = match crate::safety::configured_codex_homes(&ctx.home) {
            Ok(extra) => extra,
            Err(error) => {
                outcome.fail(error.context(
                    "cannot read `codex_homes`; findings in additional Codex homes are refused",
                ));
                Vec::new()
            }
        };
        // Each Codex home with a release in the plan is opened once, and its
        // installer lock is held for the whole apply.
        let mut releases = Vec::new();
        for codex in codex_homes(&ctx.home, &extra) {
            if findings.iter().filter_map(Finding::target).any(|target| {
                codex_release_home(target, &ctx.home, &extra).as_ref() == Some(&codex)
            }) {
                let opened = CodexReleases::open(&codex);
                releases.push((codex, opened));
            }
        }
        for finding in findings {
            if !matches!(finding.action, Action::Trash | Action::Shred) {
                continue;
            }
            let result = (|| -> Result<()> {
                let target = finding
                    .target()
                    .ok_or_else(|| anyhow::anyhow!("agent finding missing internal target"))?;
                let release_home = codex_release_home(target, &ctx.home, &extra);
                let opened = releases
                    .iter()
                    .find(|(codex, _)| Some(codex) == release_home.as_ref())
                    .map(|(_, opened)| opened);
                let release_context = match opened {
                    Some(Ok(Some(releases))) => Some(releases),
                    Some(Err(error)) => {
                        anyhow::bail!("Codex release cannot be removed while its installer is active or unverifiable: {error:#}");
                    }
                    _ => None,
                };
                authorize(target, ctx, &extra, release_context, mappings)?;
                apply_filesystem_finding(self.name(), finding, ctx)
            })()
            .with_context(|| format!("failed to remove {}", finding.label));
            // One refused finding must not abandon the rest of the previewed
            // plan. The age gate is re-read at apply, so a session resumed
            // between preview and apply is an ordinary, expected refusal — and
            // the documented promise is that such a session falls out of the
            // plan, not that it takes every later finding with it. Each failure
            // is still recorded, so the run reports nonzero.
            if let Err(error) = result {
                outcome.fail(error);
                continue;
            }
            outcome.record(finding, removal_note(finding, &finding.label));
        }
        Ok(outcome)
    }
}

/// The scanner is never deletion authority: apply reasserts the full shape of
/// whichever tier the target claims, including the age gate, before the sink
/// sees it.
///
/// The two refusals are reported separately. A target outside both lists is a
/// forged or stale plan; a target inside a history root that no longer passes
/// the gate is the ordinary case of a session resumed between preview and
/// apply, and saying "outside its authorized namespace" would misdescribe it.
fn authorize(
    target: &Path,
    ctx: &Ctx,
    extra: &[PathBuf],
    releases: Option<&CodexReleases>,
    mappings: &dyn Fn() -> Result<Vec<crate::safety::MappedExecutable>>,
) -> Result<()> {
    if is_regenerable_target(target, &ctx.home, extra) {
        return Ok(());
    }
    if codex_release_home(target, &ctx.home, extra).is_some() {
        let Some(releases) = releases else {
            anyhow::bail!(
                "Codex release authority was not verified for {}",
                target.display()
            );
        };
        if !releases.eligible(target)? {
            anyhow::bail!(
                "Codex release is no longer a verified obsolete package: {}",
                target.display()
            );
        }
        // Probed again at this finding, not once for the whole plan: an agent
        // can start a helper from this release while earlier findings apply.
        let mappings =
            mappings().context("cannot recheck which processes execute this Codex release")?;
        if executes(&mappings, target)? {
            anyhow::bail!(
                "Codex release is still executing in a running process: {}",
                target.display()
            );
        }
        return Ok(());
    }
    if !is_history_child(target, &ctx.home, extra) {
        anyhow::bail!(
            "agent target is outside its authorized namespace: {}",
            target.display()
        );
    }
    if history_details(target, &ctx.home, extra, ctx.retain_days)?.is_some() {
        return Ok(());
    }
    anyhow::bail!(
        "agent history no longer meets its preview shape — it became active or is now a symlink; refusing {}",
        target.display()
    )
}

/// Every Codex home this run judges: `~/.codex`, then each `codex_homes` entry
/// `safety::configured_codex_homes` accepted. Codex keeps all its state under
/// one home, `CODEX_HOME`, by default `~/.codex` ("the root for Codex state,
/// including config, auth, logs, sessions, skills, and standalone package
/// metadata": ChatGPT Learn, "Environment variables",
/// learn.chatgpt.com/docs/config-file/environment-variables, read 2026-10-16),
/// and the standalone installer writes to `${CODEX_HOME:-$HOME/.codex}/packages/standalone`
/// (`scripts/install/install.sh:19-20` at the commit `CODEX_RELEASES` cites),
/// so each listed home is judged by every Codex entry exactly as `~/.codex`
/// is. A home is only ever named in the configuration, never inferred.
fn codex_homes(home: &Path, extra: &[PathBuf]) -> Vec<PathBuf> {
    std::iter::once(home.join(".codex"))
        .chain(extra.iter().cloned())
        .collect()
}

/// A `.codex/` entry inside the Codex home `codex`.
fn in_codex_home(codex: &Path, relative: &str) -> PathBuf {
    codex.join(relative.strip_prefix(CODEX_PREFIX).unwrap_or(relative))
}

/// What a finding's label adds for an additional Codex home: nothing for
/// `~/.codex`, so two homes never show two findings under one label.
fn codex_home_suffix(codex: &Path, home: &Path) -> String {
    if codex == home.join(".codex") {
        return String::new();
    }
    match codex.strip_prefix(home) {
        Ok(relative) => format!(" (~/{})", relative.display()),
        Err(_) => format!(" ({})", codex.display()),
    }
}

/// Where an entry relative to `$HOME` lives, with the label suffix of each
/// place: under the home folder, and for a Codex entry also in each
/// additional Codex home.
fn placements(relative: &str, home: &Path, extra: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut found = vec![(home.join(relative), String::new())];
    if relative.starts_with(CODEX_PREFIX) {
        found.extend(extra.iter().map(|codex| {
            (
                in_codex_home(codex, relative),
                codex_home_suffix(codex, home),
            )
        }));
    }
    found
}

/// The Codex home whose standalone releases folder holds `path` directly.
fn codex_release_home(path: &Path, home: &Path, extra: &[PathBuf]) -> Option<PathBuf> {
    codex_homes(home, extra).into_iter().find(|codex| {
        path.parent() == Some(in_codex_home(codex, CODEX_RELEASES.relative).as_path())
    })
}

fn is_regenerable_target(path: &Path, home: &Path, extra: &[PathBuf]) -> bool {
    REGENERABLE.iter().any(|entry| {
        placements(entry.relative, home, extra)
            .iter()
            .any(|(candidate, _)| path == candidate)
    })
}

/// Age in days and allocated size for an eligible history child, or `None` when
/// the path is not a direct child of a configured root at its configured depth,
/// is a symlink, has the wrong file type, or is still inside the retention window.
fn history_details(
    path: &Path,
    home: &Path,
    extra: &[PathBuf],
    retain_days: u32,
) -> Result<Option<(u64, crate::safety::Size)>> {
    if !is_history_child(path, home, extra) {
        return Ok(None);
    }
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot inspect {}", path.display()));
        }
    };
    // A symlink is refused outright: following one would delete a tree outside
    // the authorized root while every path check above still passed.
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Ok(None);
    }
    // Every root holds either one directory or one loose file per session, so
    // both are candidates; anything else — a socket, a device node — is not.
    if !file_type.is_dir() && !file_type.is_file() {
        return Ok(None);
    }
    let (size, newest) = crate::safety::dir_stats(path)?;
    // No timestamp means a file in this subtree would not say when it changed,
    // so its staleness is unknown and the gate fails closed.
    let Some(newest) = newest else {
        return Ok(None);
    };
    let Ok(elapsed) = SystemTime::now().duration_since(newest) else {
        return Ok(None);
    };
    let age = elapsed.as_secs() / DAY;
    Ok((age >= u64::from(retain_days)).then_some((age, size)))
}

/// Whether this path is a child of a configured root at exactly that root's depth.
///
/// Matching is structural rather than by prefix: the path must be `root` plus
/// exactly `depth` normal components, so neither a shallower ancestor (the root
/// itself) nor a deeper descendant can borrow the root's authority.
fn is_history_child(path: &Path, home: &Path, extra: &[PathBuf]) -> bool {
    HISTORY.iter().any(|root| {
        placements(root.relative, home, extra)
            .iter()
            .any(|(base, _)| {
                let Ok(relative) = path.strip_prefix(base) else {
                    return false;
                };
                relative.components().count() == root.depth
                    && relative
                        .components()
                        .all(|component| matches!(component, std::path::Component::Normal(_)))
            })
    })
}

fn relative_display(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The entries exactly `depth` levels below `base`.
///
/// Traversal refuses to descend through a symlink, so a link planted inside an
/// authorized root cannot widen the candidate set to a foreign tree. A folder
/// that cannot be read is recorded in `unread` and its subtree is not entered,
/// so one sealed folder never hides its siblings.
fn collect_at_depth(
    base: &Path,
    depth: usize,
    found: &mut Vec<PathBuf>,
    unread: &mut Vec<UnreadFolder>,
) {
    let entries = match std::fs::read_dir(base) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            let error =
                anyhow::Error::from(error).context(format!("cannot read {}", base.display()));
            unread.push(UnreadFolder::new(base, &error));
            return;
        }
    };
    for entry in entries {
        let inspected = entry
            .with_context(|| format!("cannot enumerate {}", base.display()))
            .and_then(|entry| {
                let path = entry.path();
                let file_type = entry
                    .file_type()
                    .with_context(|| format!("cannot inspect {}", path.display()))?;
                Ok((path, file_type))
            });
        let (path, file_type) = match inspected {
            Ok(inspected) => inspected,
            Err(error) => {
                unread.push(UnreadFolder::new(base, &error));
                return;
            }
        };
        if file_type.is_symlink() {
            continue;
        }
        if depth == 1 {
            if file_type.is_dir() || file_type.is_file() {
                found.push(path);
            }
        } else if file_type.is_dir() {
            collect_at_depth(&path, depth - 1, found, unread);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::project::ScanObservations;
    use std::cell::Cell;
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    fn test_ctx(home: PathBuf) -> Ctx {
        Ctx::for_test(home)
    }

    fn write_aged(path: &Path, contents: &str, days: u64) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, contents).unwrap();
        let stale = SystemTime::now() - Duration::from_secs(DAY * days);
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(stale)
            .unwrap();
    }

    fn write_codex_release(home: &Path, version: &str) -> PathBuf {
        let release = home.join(format!(
            ".codex/packages/standalone/releases/{version}-aarch64-apple-darwin"
        ));
        std::fs::create_dir_all(release.join("bin")).unwrap();
        std::fs::create_dir_all(release.join("codex-resources")).unwrap();
        std::fs::create_dir_all(release.join("codex-path")).unwrap();
        for binary in ["bin/codex", "bin/codex-code-mode-host", "codex-path/rg"] {
            let path = release.join(binary);
            std::fs::write(&path, "binary").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        symlink("bin/codex", release.join("codex")).unwrap();
        let voice = release.join("codex-resources/voice");
        std::fs::create_dir_all(&voice).unwrap();
        std::fs::write(voice.join("runtime.json"), "{}").unwrap();
        std::fs::write(
            voice.join("manifest.json"),
            serde_json::json!({
                "schemaVersion": 1,
                "appVersion": version,
                "appTarget": "aarch64-apple-darwin",
                "voiceTarget": "aarch64-apple-darwin",
                "sha256": {
                    "bin/codex": "9a3a45d01531a20e89ac6ae10b0b0beb0492acd7216a368aa062d1a5fecaf9cd",
                    "codex-resources/voice/runtime.json": "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"
                }
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            release.join("codex-package.json"),
            format!(
                r#"{{"layoutVersion":1,"version":"{version}","target":"aarch64-apple-darwin","variant":"codex","entrypoint":"bin/codex","resourcesDir":"codex-resources","pathDir":"codex-path"}}"#
            ),
        )
        .unwrap();
        release
    }

    #[test]
    fn codex_releases_fail_closed_without_a_valid_current_link_or_install_lock() {
        let home = tempfile::Builder::new()
            .prefix("devtrim-codex-current")
            .tempdir()
            .unwrap();
        let home = home.path();
        let old = write_codex_release(home, "0.155.1");
        let current = write_codex_release(home, "0.156.1");
        let standalone = home.join(".codex/packages/standalone");
        let cache = home.join(".codex/cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("catalog.json"), "{}").unwrap();
        let ctx = test_ctx(home.to_path_buf());

        let blocked = |ctx: &Ctx| {
            let findings = Agents
                .scan_with_mappings(ctx, &ScanObservations::default(), &idle)
                .unwrap();
            assert!(
                findings.iter().any(|finding| {
                    finding.label == "Codex standalone releases unavailable"
                        && finding.action == Action::Info
                }),
                "PV agents/codex-current-executable: invalid current must refuse release cleanup"
            );
            assert!(
                !findings
                    .iter()
                    .any(|finding| finding.target() == Some(old.as_path()))
            );
            assert!(
                findings
                    .iter()
                    .any(|finding| finding.target() == Some(cache.as_path()))
            );
        };
        blocked(&ctx);
        std::fs::write(standalone.join("install.lock"), "").unwrap();
        blocked(&ctx);
        let outside = home.join("outside");
        std::fs::create_dir(&outside).unwrap();
        let foreign = outside.join(current.file_name().unwrap());
        std::fs::rename(&current, &foreign).unwrap();
        symlink(&foreign, standalone.join("current")).unwrap();
        blocked(&ctx);
        std::fs::remove_file(standalone.join("current")).unwrap();
        std::fs::rename(&foreign, &current).unwrap();
        symlink(&current, standalone.join("current")).unwrap();
        std::fs::remove_file(current.join("bin/codex-code-mode-host")).unwrap();
        blocked(&ctx);
        std::fs::write(current.join("bin/codex-code-mode-host"), "binary").unwrap();
        std::fs::set_permissions(
            current.join("bin/codex-code-mode-host"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::fs::set_permissions(
            current.join("bin/codex"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        blocked(&ctx);
        std::fs::set_permissions(
            current.join("bin/codex"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::fs::set_permissions(
            current.join("bin/codex"),
            std::fs::Permissions::from_mode(0o001),
        )
        .unwrap();
        blocked(&ctx);
        std::fs::set_permissions(
            current.join("bin/codex"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::fs::write(current.join("bin/codex"), "").unwrap();
        blocked(&ctx);
        std::fs::write(current.join("bin/codex"), "binary").unwrap();
        std::fs::create_dir(standalone.join("install.lock.d")).unwrap();
        blocked(&ctx);
        std::fs::remove_dir(standalone.join("install.lock.d")).unwrap();
        let manifest = old.join("codex-package.json");
        let contents = std::fs::read(&manifest).unwrap();
        std::fs::write(&manifest, "{").unwrap();
        blocked(&ctx);
        std::fs::write(&manifest, contents).unwrap();
        let malformed_current = write_codex_release(home, "0.156.1-");
        std::fs::remove_file(standalone.join("current")).unwrap();
        symlink(&malformed_current, standalone.join("current")).unwrap();
        blocked(&ctx);
        std::fs::remove_file(standalone.join("current")).unwrap();
        symlink(&current, standalone.join("current")).unwrap();
        let findings = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &idle)
            .unwrap();
        assert!(
            findings
                .iter()
                .any(|finding| finding.target() == Some(old.as_path()))
        );
    }

    #[test]
    fn busy_codex_installer_refuses_only_release_apply() {
        let fixture = crate::ops::TestFixture::new("devtrim-codex-busy");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(&home).unwrap();
        let old = write_codex_release(&home, "0.155.1");
        let current = write_codex_release(&home, "0.156.1");
        let standalone = home.join(".codex/packages/standalone");
        let lock_path = standalone.join("install.lock");
        std::fs::write(&lock_path, "").unwrap();
        symlink(&current, standalone.join("current")).unwrap();
        let cache = home.join(".codex/cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("catalog.json"), "{}").unwrap();
        let ctx = test_ctx(home.clone());
        let mut findings = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &idle)
            .unwrap();
        findings.retain(|finding| {
            finding.target() == Some(old.as_path()) || finding.target() == Some(cache.as_path())
        });
        assert_eq!(findings.len(), 2);
        for finding in &mut findings {
            finding.action = Action::Shred;
        }
        let lock = File::open(&lock_path).unwrap();
        hold_installer_lock(&lock);

        let outcome = Agents.apply_with_mappings(&findings, &ctx, &idle).unwrap();
        assert_eq!(outcome.summary.items_touched, 1);
        assert_eq!(outcome.errors.len(), 1);
        assert!(
            outcome.errors[0].contains("installer is active or unverifiable"),
            "{:?}",
            outcome.errors
        );
        assert!(!cache.exists(), "unrelated cache still applies");
        assert!(old.exists(), "busy release must survive");
        drop(lock);
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn codex_release_apply_refuses_a_version_promoted_after_preview() {
        let fixture = crate::ops::TestFixture::new("devtrim-codex-promoted");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(&home).unwrap();
        let old = write_codex_release(&home, "0.154.0");
        let promoted = write_codex_release(&home, "0.155.1");
        let current = write_codex_release(&home, "0.156.1");
        let standalone = home.join(".codex/packages/standalone");
        std::fs::write(standalone.join("install.lock"), "").unwrap();
        symlink(&current, standalone.join("current")).unwrap();
        let ctx = test_ctx(home.clone());
        let mut findings = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &idle)
            .unwrap();
        findings.retain(|finding| {
            finding.target() == Some(promoted.as_path()) || finding.target() == Some(old.as_path())
        });
        assert_eq!(
            findings.len(),
            2,
            "both versions must be eligible before the promotion"
        );
        for finding in &mut findings {
            finding.action = Action::Shred;
        }
        std::fs::remove_file(standalone.join("current")).unwrap();
        symlink(&promoted, standalone.join("current")).unwrap();

        let outcome = Agents.apply_with_mappings(&findings, &ctx, &idle).unwrap();
        assert_eq!(
            outcome.summary.items_touched, 1,
            "the still-obsolete control should be removed"
        );
        assert_eq!(outcome.errors.len(), 1);
        assert!(outcome.errors[0].contains("no longer a verified obsolete package"));
        assert!(promoted.exists(), "new current release must survive");
        assert!(!old.exists(), "still-obsolete control must be removed");
        crate::ops::remove_test_path(home);
    }

    /// Take the installer's exclusive lock the way the installer does, waiting
    /// out a moment of contention. A process another test spawns from this
    /// binary can briefly share a reference to a lock a scan just released, and
    /// that is the fixture's problem, not the behaviour under test.
    fn hold_installer_lock(lock: &File) {
        for _ in 0..200 {
            match flock(lock, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => return,
                Err(rustix::io::Errno::WOULDBLOCK) => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(error) => panic!("cannot take the fixture installer lock: {error}"),
            }
        }
        panic!("the fixture installer lock stayed contended for five seconds");
    }

    /// A standalone home with `0.155.1` obsolete beside a `0.156.1` current.
    fn codex_home(prefix: &str) -> (crate::ops::TestFixture, PathBuf, PathBuf) {
        let fixture = crate::ops::TestFixture::new(&format!("devtrim-codex-{prefix}"));
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(&home).unwrap();
        let old = write_codex_release(&home, "0.155.1");
        let current = write_codex_release(&home, "0.156.1");
        let standalone = home.join(CODEX_STANDALONE);
        std::fs::write(standalone.join("install.lock"), "").unwrap();
        symlink(&current, standalone.join("current")).unwrap();
        (fixture, home, old)
    }

    /// Idles when re-invoked from inside a fixture release; see `execute_from`.
    /// It runs until the test kills it, or exits once its parent is gone: a
    /// fixed lifetime ended it mid-test on a busy host, where each system-wide
    /// `lsof` takes tens of seconds, and apply then rightly removed a release
    /// nothing executed any more.
    #[test]
    #[ignore = "re-invoked as a child process by execute_from"]
    fn codex_release_resident_child() {
        let parent = std::os::unix::process::parent_id();
        while std::os::unix::process::parent_id() == parent {
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Runs a real program from inside `release`, as an agent started before an
    /// upgrade keeps doing. `codex-path/rg` is checked for shape, not digest.
    /// The program is a copy of this test binary: macOS kills a copied Apple
    /// platform binary such as `/bin/sleep` on launch.
    fn execute_from(release: &Path) -> std::process::Child {
        let program = release.join("codex-path/rg");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let child = std::process::Command::new(&program)
            .arg("--exact")
            .arg("ops::agents::tests::codex_release_resident_child")
            .arg("--ignored")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // lsof sees the mapping only once exec has replaced the forked image. A
        // probe the busy host makes refuse is only another poll here; the test
        // itself asserts what a refusal does.
        let canonical = release.canonicalize().unwrap();
        for _ in 0..100 {
            if crate::safety::executable_mappings().is_ok_and(|mappings| {
                mappings
                    .iter()
                    .any(|mapped| mapped.path.starts_with(&canonical))
            }) {
                return child;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut child = child;
        child.kill().unwrap();
        child.wait().unwrap();
        panic!("control: lsof never reported the program running from the release");
    }

    /// No process executes anything: the probe for fixtures that do not test
    /// liveness, so the host's own processes cannot decide their outcome.
    fn idle() -> Result<Vec<crate::safety::MappedExecutable>> {
        Ok(Vec::new())
    }

    /// One folder that cannot be read offers nothing and is named in one
    /// error finding; every other cache and history entry is still judged.
    #[test]
    fn an_unreadable_history_folder_withholds_only_itself() {
        let fixture = crate::ops::TestFixture::new("devtrim-agents-unread");
        std::fs::create_dir_all(fixture.path()).unwrap();
        let home = fixture.path().canonicalize().unwrap();
        let stale = home.join(".codex/sessions/2025/01/01");
        write_aged(&stale.join("rollout.jsonl"), "{}", 100);
        let locked = crate::ops::Unreadable::new(&home.join(".codex/sessions/2025/01/02"), 0o000);
        let sealed_month = crate::ops::Unreadable::new(&home.join(".codex/sessions/2024"), 0o000);
        write_aged(&home.join(".claude/cache/catalog.json"), "{}", 1);
        let sealed_cache = crate::ops::Unreadable::new(&home.join(".codex/cache/sealed"), 0o000);

        let findings = Agents
            .scan_with_mappings(&test_ctx(home.clone()), &ScanObservations::default(), &idle)
            .unwrap();

        drop((locked, sealed_month, sealed_cache));
        let mut offered = findings
            .iter()
            .filter_map(Finding::target)
            .collect::<Vec<_>>();
        offered.sort();
        assert_eq!(
            offered,
            vec![home.join(".claude/cache").as_path(), stale.as_path()]
        );
        let errors = findings
            .iter()
            .filter_map(Finding::scan_error)
            .collect::<Vec<_>>();
        assert_eq!(errors.len(), 1, "{findings:?}");
        for named in ["2025/01/02", ".codex/sessions/2024", ".codex/cache"] {
            assert!(errors[0].contains(named), "{named} missing: {errors:?}");
        }
    }

    /// A probe that reports the release's `codex-path/rg` mapped while
    /// `running` is set, as `lsof` reports a program started from it.
    fn mapping_while(
        running: &Cell<bool>,
        release: &Path,
    ) -> impl Fn() -> Result<Vec<crate::safety::MappedExecutable>> {
        use std::os::unix::fs::MetadataExt;

        let canonical = release.canonicalize().unwrap();
        let dev = std::fs::metadata(&canonical).unwrap().dev();
        let program = canonical.join("codex-path/rg");
        move || {
            Ok(if running.get() {
                vec![
                    crate::safety::MappedExecutable {
                        dev,
                        path: PathBuf::from("/usr/lib/dyld"),
                    },
                    crate::safety::MappedExecutable {
                        dev,
                        path: program.clone(),
                    },
                ]
            } else {
                vec![crate::safety::MappedExecutable {
                    dev,
                    path: PathBuf::from("/usr/lib/dyld"),
                }]
            })
        }
    }

    #[test]
    fn a_release_a_process_still_executes_is_neither_offered_nor_removed() {
        let (_fixture, home, old) = codex_home("running");
        let mut ctx = test_ctx(home.clone());
        ctx.diagnostic_output = crate::safety::DiagnosticOutput::Capture;
        let running = Cell::new(false);
        let probe = mapping_while(&running, &old);
        let offered = |ctx: &Ctx| {
            Agents
                .scan_with_mappings(ctx, &ScanObservations::default(), &probe)
                .unwrap()
                .into_iter()
                .filter(|finding| finding.target() == Some(old.as_path()))
                .collect::<Vec<_>>()
        };
        // Previewed while idle, the release is offered: the positive control.
        let mut plan = offered(&ctx);
        assert_eq!(
            plan.len(),
            1,
            "control: an idle obsolete release is offered"
        );
        plan[0].action = Action::Shred;

        running.set(true);
        let hidden = offered(&ctx);
        let outcome = Agents.apply_with_mappings(&plan, &ctx, &probe).unwrap();

        assert!(
            hidden.is_empty(),
            "PV agents/codex-running-release: a running release was offered"
        );
        assert!(
            ctx.take_diagnostics()
                .iter()
                .any(|message| message.contains("still executing in a running process")),
        );
        assert_eq!(
            outcome.summary.items_touched, 0,
            "PV agents/codex-running-release: a running release was removed"
        );
        assert_eq!(
            outcome.errors.len(),
            1,
            "PV agents/codex-running-release: {:?}",
            outcome.errors
        );
        assert!(
            outcome.errors[0].contains("still executing in a running process"),
            "PV agents/codex-running-release: {:?}",
            outcome.errors
        );
        assert!(
            old.exists(),
            "PV agents/codex-running-release: a running release must survive apply"
        );
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn apply_rechecks_liveness_at_each_release_not_once_per_plan() {
        let (_fixture, home, old) = codex_home("late-start");
        let ctx = test_ctx(home.clone());
        let running = Cell::new(false);
        let probe = mapping_while(&running, &old);
        // Opened while nothing runs from the release, as apply opens it before
        // working through earlier findings.
        let releases = CodexReleases::open(&home.join(".codex")).unwrap().unwrap();
        assert!(
            !executes(&probe().unwrap(), &old).unwrap(),
            "control: idle snapshot"
        );

        running.set(true);
        let error = authorize(&old, &ctx, &[], Some(&releases), &probe).expect_err(
            "PV agents/codex-running-release: a release started after the snapshot was authorized",
        );
        assert!(
            format!("{error:#}").contains("still executing in a running process"),
            "PV agents/codex-running-release: {error:#}"
        );
        running.set(false);
        assert!(
            authorize(&old, &ctx, &[], Some(&releases), &probe).is_ok(),
            "control: idle again"
        );
        drop(releases);
        crate::ops::remove_test_path(home);
    }

    /// Apply runs the system-wide probe once per release, at that release;
    /// opening the installer lock asks for nothing apply would not read.
    #[test]
    fn apply_probes_once_for_a_one_release_plan() {
        let (_fixture, home, old) = codex_home("probe-count");
        let ctx = test_ctx(home.clone());
        let calls = Cell::new(0usize);
        let probe = || {
            calls.set(calls.get() + 1);
            Ok(vec![crate::safety::MappedExecutable {
                dev: 0,
                path: PathBuf::from("/usr/lib/dyld"),
            }])
        };
        let mut plan = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &probe)
            .unwrap();
        plan.retain(|finding| finding.target() == Some(old.as_path()));
        assert_eq!(plan.len(), 1, "control: the idle release is offered");
        assert_eq!(calls.get(), 1, "the preview probes once");
        plan[0].action = Action::Shred;

        calls.set(0);
        let outcome = Agents.apply_with_mappings(&plan, &ctx, &probe).unwrap();
        assert_eq!(outcome.summary.items_touched, 1, "{:?}", outcome.errors);
        assert_eq!(calls.get(), 1, "apply probed more than once per release");
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn a_failed_mapping_probe_refuses_release_preview_and_apply() {
        let (_fixture, home, old) = codex_home("probe-failed");
        let ctx = test_ctx(home.clone());
        let failing = Cell::new(false);
        let probe = || {
            if failing.get() {
                anyhow::bail!("lsof reported a mapped path that is not absolute")
            }
            Ok(Vec::new())
        };
        let mut plan = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &probe)
            .unwrap();
        plan.retain(|finding| finding.target() == Some(old.as_path()));
        assert_eq!(plan.len(), 1, "control: a working probe offers the release");

        failing.set(true);
        let findings = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &probe)
            .unwrap();
        assert!(
            !findings
                .iter()
                .any(|finding| finding.target() == Some(old.as_path())),
            "a failed probe offered a release"
        );
        assert!(
            findings.iter().any(|finding| finding
                .scan_error()
                .is_some_and(|error| error.contains("cannot tell which Codex releases"))),
            "a failed probe must surface as a scan error"
        );
        let outcome = Agents.apply_with_mappings(&plan, &ctx, &probe).unwrap();
        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1, "{:?}", outcome.errors);
        assert!(old.exists(), "a failed probe removed a release");
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn a_mount_fallback_mapping_refuses_on_same_volume_and_ignores_other_volumes() {
        use std::os::unix::fs::MetadataExt;

        let (_fixture, home, old) = codex_home("mount-fallback");
        let ctx = test_ctx(home.clone());
        let canonical = old.canonicalize().unwrap();
        let wanted_dev = std::fs::metadata(&canonical).unwrap().dev();
        let mount_source = crate::safety::volume_mount_source(&canonical)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let fallback_path = PathBuf::from(format!("/System/Volumes/Data ({mount_source})"));

        // Mount fallback on a different device must not refuse cleanup.
        let foreign_probe = || {
            Ok(vec![crate::safety::MappedExecutable {
                dev: wanted_dev.wrapping_add(1),
                path: fallback_path.clone(),
            }])
        };
        let mut plan = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &foreign_probe)
            .unwrap();
        plan.retain(|finding| finding.target() == Some(old.as_path()));
        assert_eq!(
            plan.len(),
            1,
            "mount fallback on another device must not withhold the release"
        );
        plan[0].action = Action::Shred;

        // Mount fallback on the release's own device must refuse both scan and apply.
        let same_volume_probe = || {
            Ok(vec![crate::safety::MappedExecutable {
                dev: wanted_dev,
                path: fallback_path.clone(),
            }])
        };
        let findings = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &same_volume_probe)
            .unwrap();
        assert!(
            !findings
                .iter()
                .any(|finding| finding.target() == Some(old.as_path())),
            "mount fallback on target volume offered the release"
        );
        assert!(
            findings.iter().any(|finding| finding
                .scan_error()
                .is_some_and(|error| error.contains("could not name an executing file"))),
            "mount fallback on target volume must surface as a scan error: {findings:?}"
        );
        let outcome = Agents
            .apply_with_mappings(&plan, &ctx, &same_volume_probe)
            .unwrap();
        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1, "{:?}", outcome.errors);
        assert!(
            outcome.errors[0].contains("could not name an executing file"),
            "{:?}",
            outcome.errors
        );
        assert!(
            old.exists(),
            "mount fallback on target volume must survive apply"
        );
        crate::ops::remove_test_path(home);
    }

    #[test]
    fn a_non_canonical_mapping_spelling_is_matched_by_identity_at_scan_and_apply() {
        use std::os::unix::fs::MetadataExt;

        let (_fixture, home, old) = codex_home("identity-spelling");
        let ctx = test_ctx(home.clone());
        let canonical = old.canonicalize().unwrap();
        let wanted_dev = std::fs::metadata(&canonical).unwrap().dev();
        let wanted_ino = std::fs::metadata(&canonical).unwrap().ino();

        // Build alternate spellings that resolve to the exact same `(dev, ino)`:
        // 1. Symlink alias to `home`.
        let alias_fixture = crate::ops::TestFixture::new("devtrim-codex-alias");
        std::fs::create_dir_all(alias_fixture.path()).unwrap();
        let alias_home = alias_fixture.path().join("home-link");
        symlink(&home, &alias_home).unwrap();
        let release_name = old.file_name().unwrap();
        let symlink_program = alias_home
            .join(CODEX_RELEASES.relative)
            .join(release_name)
            .join("codex-path/rg");

        let mut spellings = vec![("symlink", symlink_program)];

        // 2. Case-variant spelling (`.CODEX` / `RELEASES`) when the volume is case-insensitive.
        let case_release = home
            .join(".CODEX/packages/standalone/RELEASES")
            .join(release_name);
        if std::fs::metadata(&case_release)
            .is_ok_and(|metadata| (metadata.dev(), metadata.ino()) == (wanted_dev, wanted_ino))
        {
            spellings.push(("case-variant", case_release.join("codex-path/rg")));
        }

        // 3. `/System/Volumes/Data` firmlink spelling when present on macOS.
        if let Ok(stripped) = canonical.strip_prefix("/") {
            let firmlink_release = PathBuf::from("/System/Volumes/Data").join(stripped);
            if std::fs::metadata(&firmlink_release)
                .is_ok_and(|metadata| (metadata.dev(), metadata.ino()) == (wanted_dev, wanted_ino))
            {
                spellings.push(("firmlink", firmlink_release.join("codex-path/rg")));
            }
        }

        // Preview while idle so we have an actionable plan to attempt apply against.
        let mut plan = Agents
            .scan_with_mappings(&ctx, &ScanObservations::default(), &idle)
            .unwrap();
        plan.retain(|finding| finding.target() == Some(old.as_path()));
        assert_eq!(plan.len(), 1, "control: idle release is offered");
        plan[0].action = Action::Shred;

        for (label, mapped_program) in spellings {
            let probe = || {
                Ok(vec![crate::safety::MappedExecutable {
                    dev: wanted_dev,
                    path: mapped_program.clone(),
                }])
            };
            let findings = Agents
                .scan_with_mappings(&ctx, &ScanObservations::default(), &probe)
                .unwrap();
            assert!(
                !findings
                    .iter()
                    .any(|finding| finding.target() == Some(old.as_path())),
                "{label} spelling offered an executing release"
            );
            let outcome = Agents.apply_with_mappings(&plan, &ctx, &probe).unwrap();
            assert_eq!(
                outcome.summary.items_touched, 0,
                "{label} spelling removed an executing release"
            );
            assert!(
                outcome.errors.len() == 1
                    && outcome.errors[0].contains("still executing in a running process"),
                "{label}: {:?}",
                outcome.errors
            );
            assert!(
                old.exists(),
                "{label} spelling must leave the release intact"
            );
        }
        crate::ops::remove_test_path(home);
    }

    /// What the production paths attach to a failed executable-mapping probe:
    /// the only failure [`a_release_a_real_process_executes_is_refused_through_lsof`]
    /// attributes to the host and retries.
    const PROBE_REFUSALS: [&str; 2] = [
        "cannot tell which Codex releases running processes execute",
        "cannot recheck which processes execute this Codex release",
    ];

    /// One run of the real chain in a fresh fixture. `Err` carries the probe's
    /// refusals; every other failure panics at once.
    fn refused_through_lsof(attempt: usize) -> std::result::Result<(), Vec<String>> {
        let (_fixture, home, old) = codex_home(&format!("live-{attempt}"));
        let mut ctx = test_ctx(home.clone());
        ctx.diagnostic_output = crate::safety::DiagnosticOutput::Capture;
        let refusals = |messages: &[String]| -> Vec<String> {
            messages
                .iter()
                .filter(|message| {
                    PROBE_REFUSALS
                        .iter()
                        .any(|refusal| message.contains(refusal))
                })
                .cloned()
                .collect()
        };
        let scan = |ctx: &Ctx| {
            let findings = Agents.scan(ctx, &ScanObservations::default()).unwrap();
            let errors: Vec<String> = findings
                .iter()
                .filter_map(Finding::scan_error)
                .map(str::to_owned)
                .collect();
            (findings, errors)
        };
        let (idle, idle_errors) = scan(&ctx);
        if !refusals(&idle_errors).is_empty() {
            return Err(refusals(&idle_errors));
        }
        let mut plan: Vec<_> = idle
            .iter()
            .filter(|finding| finding.target() == Some(old.as_path()))
            .cloned()
            .collect();
        assert_eq!(
            plan.len(),
            1,
            "control: an idle obsolete release is offered; scan errors: {idle_errors:?}"
        );
        plan[0].action = Action::Shred;

        let mut running = execute_from(&old);
        let (busy, busy_errors) = scan(&ctx);
        let outcome = Agents.apply(&plan, &ctx);
        let still_running = running.try_wait().unwrap().is_none();
        running.kill().unwrap();
        running.wait().unwrap();
        let outcome = outcome.unwrap();
        let mut host = refusals(&busy_errors);
        host.extend(refusals(&outcome.errors));
        if !host.is_empty() {
            return Err(host);
        }

        assert!(
            still_running,
            "control: the program executing from the release exited before apply finished"
        );
        assert!(
            !busy
                .iter()
                .any(|finding| finding.target() == Some(old.as_path())),
            "a running release was offered"
        );
        assert!(
            ctx.take_diagnostics()
                .iter()
                .any(|message| message.contains("still executing in a running process")),
            "scan errors: {busy_errors:?}"
        );
        assert_eq!(
            outcome.summary.items_touched, 0,
            "a running release was removed"
        );
        assert!(
            outcome.errors.len() == 1
                && outcome.errors[0].contains("still executing in a running process"),
            "{:?}",
            outcome.errors
        );
        assert!(old.exists(), "a running release must survive apply");
        crate::ops::remove_test_path(home);
        Ok(())
    }

    /// The whole chain against the real system: a copied program executing
    /// from the release, the system-wide `lsof` probe, and the production
    /// entry points. It depends on the host, so the planted-violation gate
    /// relies on the deterministic tests above instead. A busy host makes the
    /// probe refuse now and then (about one run in 200 under load), which only
    /// ever withholds a release, so that refusal alone is retried in a fresh
    /// fixture; any other failure, and three refusals in a row, fail the test.
    #[test]
    fn a_release_a_real_process_executes_is_refused_through_lsof() {
        let mut host_refusals = Vec::new();
        for attempt in 0..3 {
            match refused_through_lsof(attempt) {
                Ok(()) => return,
                Err(refusals) => host_refusals.push(refusals),
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        panic!("the executable-mapping probe refused every attempt: {host_refusals:?}");
    }

    #[test]
    fn a_tampered_main_executable_is_not_a_vendor_package() {
        let (_fixture, home, old) = codex_home("tampered");
        let tampered = write_codex_release(&home, "0.154.0");
        std::fs::write(tampered.join("bin/codex"), "not the vendor binary").unwrap();

        let findings = Agents
            .scan_with_mappings(&test_ctx(home.clone()), &ScanObservations::default(), &idle)
            .unwrap();
        let targets: Vec<_> = findings.iter().filter_map(Finding::target).collect();
        assert!(
            targets.contains(&old.as_path()),
            "control: untampered release"
        );
        assert!(
            !targets.contains(&tampered.as_path()),
            "a main executable that fails its manifest digest was offered"
        );
        crate::ops::remove_test_path(home);
    }

    /// The const assertion above rejects empty and ASCII-whitespace evidence
    /// while compiling, so those cases never reach a test — the crate does not
    /// build at all. What is left for a test is the gap that assertion cannot
    /// see: `is_ascii_whitespace` accepts non-ASCII blanks such as U+00A0, which
    /// `str::trim` strips. That is the only case these loops can catch. Both
    /// are proven separately — `evidence/agents-regenerable` for `REGENERABLE`
    /// and `evidence/agents-history` for `HISTORY`. Each plant is visible only
    /// to the loop over its own list, so a loop without its own case could be
    /// deleted silently; the distinct markers keep the gate's attribution
    /// honest about which one actually fired.
    #[test]
    fn every_agent_entry_carries_evidence() {
        for entry in REGENERABLE {
            assert!(
                !entry.evidence.trim().is_empty(),
                "PV evidence/agents-regenerable: missing deletion evidence: {}",
                entry.relative
            );
        }
        for root in HISTORY {
            assert!(
                !root.evidence.trim().is_empty(),
                "PV evidence/agents-history: missing deletion evidence: {}",
                root.relative
            );
        }
        assert!(
            !CODEX_RELEASES.evidence.trim().is_empty(),
            "PV evidence/agents-codex-releases: missing deletion evidence: {}",
            CODEX_RELEASES.relative
        );
    }

    /// History is not regenerable, so the project window never decides it: a
    /// one-day `active_days` with the default retention keeps a five-day-old
    /// transcript, and only `retain_days` offers it.
    #[test]
    fn history_follows_the_retention_window_not_the_project_window() {
        let home = tempfile::Builder::new()
            .prefix("devtrim-agents-retention")
            .tempdir()
            .unwrap();
        let home = home.path();
        let transcript = home.join(".codex/archived_sessions/five-days.jsonl");
        write_aged(&transcript, "recent history", 5);
        let mut ctx = test_ctx(home.to_path_buf());
        ctx.active_days = 1;
        ctx.retain_days = 30;

        let findings = Agents.scan(&ctx, &ScanObservations::default()).unwrap();
        assert!(
            !findings
                .iter()
                .any(|finding| finding.target() == Some(transcript.as_path())),
            "PV agents/retention-window: a short project window exposed history"
        );

        ctx.retain_days = 3;
        let findings = Agents.scan(&ctx, &ScanObservations::default()).unwrap();
        assert!(
            findings
                .iter()
                .any(|finding| finding.target() == Some(transcript.as_path())),
            "positive control: history older than retain_days is offered"
        );
    }

    /// SECURITY.md states as a non-negotiable boundary that `~/.claude/projects`
    /// and `~/.claude/jobs` are not cleanup roots, so nothing beneath either can
    /// become a target. Both were roots at some point during development and
    /// both were retired after review found live or unjudgeable data inside, so
    /// the boundary needs to be executable rather than prose: re-adding either
    /// path to a list must fail here. The structural half catches it at the
    /// list, the behavioural half at the scan, and the `.codex` fixture is the
    /// control proving the scan was capable of returning something.
    #[test]
    fn the_retired_claude_trees_can_never_become_roots_again() {
        for retired in [".claude/projects", ".claude/jobs"] {
            assert!(
                !REGENERABLE
                    .iter()
                    .any(|entry| entry.relative.starts_with(retired)),
                "{retired} must never be a regenerable entry"
            );
            assert!(
                !HISTORY
                    .iter()
                    .any(|root| root.relative.starts_with(retired)),
                "{retired} must never be a history root"
            );
        }

        let home = tempfile::Builder::new()
            .prefix("devtrim-agents-retired")
            .tempdir()
            .unwrap();
        let home = home.path();
        let session = "24bb0c93-fbb9-49b7-99b0-7a97be87baeb";
        write_aged(
            &home.join(format!(".claude/projects/-repo/{session}.jsonl")),
            "old",
            400,
        );
        write_aged(
            &home.join(".claude/projects/-repo/memory/MEMORY.md"),
            "durable fact",
            400,
        );
        write_aged(&home.join(".claude/jobs/pins.json"), "[]", 400);
        write_aged(&home.join(".claude/jobs/abc123/state.json"), "{}", 400);
        let control = home.join(format!(".codex/archived_sessions/rollout-{session}.jsonl"));
        write_aged(&control, "old", 400);

        let findings = Agents
            .scan(&test_ctx(home.to_path_buf()), &ScanObservations::default())
            .unwrap();
        let targets: Vec<_> = findings.iter().filter_map(Finding::target).collect();

        assert!(
            targets.contains(&control.as_path()),
            "control: a stale transcript under a live root must still be offered"
        );
        // Both directions matter. A target *beneath* a retired tree deletes part
        // of it; a target that is an *ancestor* of one — a `.claude` entry, say —
        // deletes the whole thing while never starting with the retired path.
        for retired in [home.join(".claude/projects"), home.join(".claude/jobs")] {
            for target in &targets {
                assert!(
                    !target.starts_with(&retired) && !retired.starts_with(target),
                    "{} must not be reachable through {}",
                    retired.display(),
                    target.display()
                );
            }
        }

        // Scanning cannot delete, so survival has to be proven against apply —
        // and the refusal has to name the retired tree. A memory file is a
        // regular file with an ordinary Trash action, so neither the file-type
        // gate nor the action check can stand in for the boundary; only the
        // namespace check can refuse it.
        let memory = home.join(".claude/projects/-repo/memory/MEMORY.md");
        let outcome = Agents
            .apply(
                &[Finding::new(
                    "forged",
                    Some(memory.clone()),
                    4,
                    "test",
                    6,
                    Action::Trash,
                )],
                &test_ctx(home.to_path_buf()),
            )
            .unwrap();
        // Reason first, counts after: a mutation that removes `authorize` must
        // fail HERE, not on a downstream refusal or a survival assertion that
        // happens to hold for an unrelated reason. Keyed on the reason phrase
        // rather than on `.claude/projects`, which is a substring of the forged
        // target path and would be satisfied by any refusal echoing it.
        assert!(
            outcome
                .errors
                .first()
                .is_some_and(|error| error.contains("outside its authorized namespace")),
            "PV agents/apply-namespace: expected namespace refusal, got {:?}",
            outcome.errors
        );
        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1);
        assert_eq!(std::fs::read_to_string(&memory).unwrap(), "durable fact");
    }

    /// Positive control for the apply-time boundary. The forged targets are
    /// exactly the shapes a compromised or buggy preview could produce: a path
    /// outside every root, the root itself, and a descendant below the
    /// configured depth.
    #[test]
    fn apply_refuses_forged_targets_and_preserves_them() {
        // The deletion sink refuses anything under `/private/var`, so the
        // positive control needs a home the global protection list allows.
        let fixture = crate::ops::TestFixture::new("devtrim-agents-forged");
        let home = fixture.path().to_path_buf();
        std::fs::create_dir_all(&home).unwrap();
        let home = home.canonicalize().unwrap();
        write_aged(&home.join(".ssh/id_ed25519"), "PRIVATE KEY", 400);
        write_aged(
            &home.join(
                ".codex/archived_sessions/rollout-24bb0c93-fbb9-49b7-99b0-7a97be87baeb.jsonl",
            ),
            "old",
            400,
        );
        write_aged(
            &home.join(".codex/archived_sessions/nested/rollout-24bb0c93-fbb9-49b7-99b0-7a97be87baeb.jsonl"),
            "old",
            400,
        );
        // A Codex home no `codex_homes` names is never inferred from its name.
        write_aged(&home.join(".codex-other/cache/catalog.json"), "x", 400);
        write_aged(
            &home.join(".codex-other/archived_sessions/rollout-old.jsonl"),
            "old",
            400,
        );
        let ctx = test_ctx(home.clone());

        for forged in [
            home.join(".ssh"),
            home.join(".codex"),
            home.join(".codex-other/cache"),
            home.join(".codex-other/archived_sessions/rollout-old.jsonl"),
            home.join(".codex/archived_sessions"),
            home.join(".codex/archived_sessions/nested/rollout-24bb0c93-fbb9-49b7-99b0-7a97be87baeb.jsonl"),
        ] {
            let finding = Finding::new("forged", Some(forged.clone()), 4, "test", 9, Action::Shred);
            let outcome = Agents.apply(&[finding], &ctx).unwrap();
            assert_eq!(outcome.summary.items_touched, 0, "{}", forged.display());
            assert_eq!(outcome.errors.len(), 1, "{}", forged.display());
            assert!(forged.exists(), "{}", forged.display());
        }
        assert_eq!(
            std::fs::read_to_string(home.join(".ssh/id_ed25519")).unwrap(),
            "PRIVATE KEY"
        );

        // Positive control: the authorized shape at the same depth is accepted,
        // proving the refusals above are the boundary and not a vacuous pass.
        let authorized = home
            .join(".codex/archived_sessions/rollout-24bb0c93-fbb9-49b7-99b0-7a97be87baeb.jsonl");
        let finding = Finding::new(
            "authorized",
            Some(authorized.clone()),
            4,
            "test",
            6,
            Action::Shred,
        );
        let outcome = Agents.apply(&[finding], &ctx).unwrap();
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert_eq!(outcome.summary.items_touched, 1);
        assert!(!authorized.exists());
        crate::ops::remove_test_path(home);
    }

    /// Apply reasserts age, not just shape. A transcript appended to after
    /// preview keeps its inode and generation, so the sink's identity check
    /// cannot see the change; only re-reading the timestamp can.
    #[test]
    fn history_that_stopped_being_stale_after_preview_is_refused() {
        let home = tempfile::Builder::new()
            .prefix("devtrim-agents-touched")
            .tempdir()
            .unwrap();
        let home = home.path();
        let session = home.join(".codex/sessions/2020/01/02");
        write_aged(&session.join("rollout.jsonl"), "old", 400);
        assert!(history_details(&session, home, &[], 30).unwrap().is_some());

        std::fs::write(session.join("rollout.jsonl"), "resumed").unwrap();

        assert!(
            history_details(&session, home, &[], 30).unwrap().is_none(),
            "a resumed session must fall out of the plan"
        );
    }

    /// A symlink planted inside a live root must be refused because it is a
    /// symlink, not because it happens to sit somewhere unscanned. The link is
    /// therefore placed under `.codex/archived_sessions` — a root that is
    /// actually traversed — and an ordinary stale file beside it is the positive
    /// control: if the scan returned nothing at all, the refusal would prove
    /// nothing about symlinks.
    #[test]
    fn a_symlinked_history_child_is_refused() {
        let home = tempfile::Builder::new()
            .prefix("devtrim-agents-symlink")
            .tempdir()
            .unwrap();
        let home = home.path();
        // The link must resolve to a *regular file*. Pointed at a directory it
        // would also trip the wrong-file-type check, so removing the symlink
        // branch would leave this test green while a symlink to a stale file
        // outside the root was followed and offered.
        let outside = home.join("outside");
        let payload = outside.join("payload");
        write_aged(&payload, "keep", 400);
        let root = home.join(".codex/archived_sessions");
        let genuine = root.join("rollout-24bb0c93-fbb9-49b7-99b0-7a97be87baeb.jsonl");
        write_aged(&genuine, "old", 400);
        let link = root.join("rollout-linked.jsonl");
        std::os::unix::fs::symlink(&payload, &link).unwrap();
        // Age the link itself, not just its target: a fresh link inode would let
        // the age gate refuse it, so deleting the symlink check could leave this
        // test green while a stale symlink out of the root was followed.
        let stale = rustix::fs::Timespec {
            tv_sec: i64::try_from(
                (SystemTime::now() - Duration::from_secs(DAY * 400))
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_secs(),
            )
            .unwrap(),
            tv_nsec: 0,
        };
        rustix::fs::utimensat(
            rustix::fs::CWD,
            &link,
            &rustix::fs::Timestamps {
                last_access: stale,
                last_modification: stale,
            },
            rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
        )
        .unwrap();

        assert!(
            is_history_child(&link, home, &[]),
            "the fixture must be scanned"
        );
        assert!(
            history_details(&link, home, &[], 30).unwrap().is_none(),
            "PV agents/history-symlink: a symlink must not be eligible"
        );

        let ctx = test_ctx(home.to_path_buf());
        let findings = Agents.scan(&ctx, &ScanObservations::default()).unwrap();
        let targets: Vec<_> = findings.iter().filter_map(Finding::target).collect();
        assert!(
            targets.contains(&genuine.as_path()),
            "positive control: the real stale transcript must be offered"
        );
        assert!(!targets.contains(&link.as_path()));

        // Apply is the boundary that matters: a forged finding naming the link
        // must be refused rather than followed out of the root.
        let outcome = Agents
            .apply(
                &[Finding::new(
                    "forged",
                    Some(link.clone()),
                    4,
                    "test",
                    6,
                    Action::Shred,
                )],
                &ctx,
            )
            .unwrap();
        assert_eq!(outcome.summary.items_touched, 0);
        assert_eq!(outcome.errors.len(), 1);
        assert!(
            outcome.errors[0].contains("symlink"),
            "the refusal must name the symlink, not some incidental check: {}",
            outcome.errors[0]
        );
        assert_eq!(std::fs::read_to_string(&payload).unwrap(), "keep");
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    }
}
