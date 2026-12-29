//! Write-ahead apply journal and read-only history rendering.

use anyhow::{Context, Result};
use rustix::fs::{Mode, OFlags, fchmod, mkdirat, open, openat, renameat};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::{File, Permissions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::ops::project::{iso_from_epoch_days, unix_secs};
use crate::safety::{Ctx, FlockGuard};

const MAX_JOURNAL_BYTES: u64 = 10 * 1024 * 1024;
const MAX_JOURNAL_RECORD_BYTES: usize = 64 * 1024;
const HISTORY_READ_CHUNK_BYTES: usize = 8 * 1024;
const KEEP_ROTATED: usize = 3;
// A resource ceiling, not a claim about retained size: rotation runs before an
// apply, so a generation overshoots by what one apply writes, and a complete
// snapshot larger than this refuses rather than reads unbounded input.
const MAX_COMPLETE_HISTORY_BYTES: usize =
    (KEEP_ROTATED + 1) * (MAX_JOURNAL_BYTES as usize + MAX_JOURNAL_RECORD_BYTES + 1);
const HISTORY_LOCK_RACE_RETRIES: usize = 3;
static JOURNAL_ID_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// What identifies an item devtrim moved to the Trash once it is there: its
/// device, inode and birth time, which a move into the Trash on the same
/// volume keeps — Finder's and `NSFileManager`'s moves alike — while it renames
/// the item at will. APFS assigns inode numbers from a counter that only grows
/// (Apple File System Reference, `apfs_next_obj_id`), and the birth time tells
/// apart even a reused number.
#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize, PartialEq, Eq, Hash)]
pub(crate) struct TrashedIdentity {
    pub dev: u64,
    pub ino: u64,
    pub birth_secs: i64,
    pub birth_nanos: i64,
}

/// When a Trash entry last changed status, read through a descriptor devtrim
/// held across its own move, just after it. Device, inode and birth time name
/// the object, not the move: an item restored and trashed again still carries
/// them. Every rename sets the status-change time, to the nanosecond on APFS,
/// and nothing devtrim does changes it after the move (measured with
/// `NSFileManager` on an APFS image, a file and a folder alike), so an entry
/// whose time still equals the one recorded is the one devtrim put there and
/// has not left the Trash since. It is recorded only for a folder or a
/// singly linked file on APFS: a hard link shares the time with its other
/// names, and HFS+ keeps it to the second.
#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize, PartialEq, Eq, Hash)]
pub(crate) struct EntryChanged {
    pub secs: i64,
    pub nanos: i64,
}

impl EntryChanged {
    /// The time a Trash entry shows now, or nothing for a file with other
    /// names, whose time any of them could have set.
    pub(crate) fn of(metadata: &std::fs::Metadata) -> Option<Self> {
        use std::os::unix::fs::MetadataExt as _;
        (metadata.is_dir() || metadata.nlink() == 1).then(|| Self {
            secs: metadata.ctime(),
            nanos: metadata.ctime_nsec(),
        })
    }
}

impl TrashedIdentity {
    /// The identity of the item at `path` itself, never what a link names.
    /// Unknown where the platform keeps no birth time.
    #[cfg(test)]
    pub(crate) fn of(path: &Path) -> Option<Self> {
        Self::from_metadata(&std::fs::symlink_metadata(path).ok()?)
    }

    /// The identity one `symlink_metadata` observation shows, so a caller
    /// judging the same item twice can bind both judgments to that one read.
    pub(crate) fn from_metadata(metadata: &std::fs::Metadata) -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::MetadataExt as _;
            Some(Self {
                dev: metadata.st_dev(),
                ino: metadata.st_ino(),
                birth_secs: metadata.st_birthtime(),
                birth_nanos: metadata.st_birthtime_nsec(),
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = metadata;
            None
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
pub(crate) struct JournalRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub ts: u64,
    pub phase: String,
    pub op: String,
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_lossy: Option<bool>,
    pub size_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argv: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The moved item's identity, on a `trash` record only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<TrashedIdentity>,
    /// When the Trash entry the move left last changed, on the successful
    /// result of a `trash` record only: [`EntryChanged`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_entry_changed: Option<EntryChanged>,
    /// The exact target, kept in memory only so the apply JSON can tell this
    /// record's item from another whose name reads the same as text; `target`
    /// is that text, which is lossy for a name that is not UTF-8.
    #[serde(skip)]
    pub exact_target: Option<std::path::PathBuf>,
}

impl JournalRecord {
    pub(crate) fn filesystem_attempt(
        op: &str,
        action: &str,
        target: &Path,
        size_bytes: u64,
    ) -> Self {
        Self {
            id: Some(next_record_id()),
            ts: unix_secs(),
            phase: "attempt".into(),
            op: op.into(),
            action: action.into(),
            target: Some(target.to_string_lossy().into_owned()),
            target_lossy: target.to_str().is_none().then_some(true),
            size_bytes,
            argv: None,
            status: None,
            error: None,
            identity: None,
            trash_entry_changed: None,
            exact_target: Some(target.to_path_buf()),
        }
    }

    /// Records what the item will be recognized by once in the Trash.
    pub(crate) fn with_trashed_identity(mut self, identity: Option<TrashedIdentity>) -> Self {
        self.identity = identity;
        self
    }

    pub(crate) fn command_attempt(
        op: &str,
        program: &str,
        args: &[String],
        size_bytes: u64,
    ) -> Self {
        let mut argv = Vec::with_capacity(args.len().saturating_add(1));
        argv.push(program.to_string());
        argv.extend_from_slice(args);
        Self {
            id: Some(next_record_id()),
            ts: unix_secs(),
            phase: "attempt".into(),
            op: op.into(),
            action: "command".into(),
            target: None,
            target_lossy: None,
            size_bytes,
            argv: Some(argv),
            status: None,
            error: None,
            identity: None,
            trash_entry_changed: None,
            exact_target: None,
        }
    }

    pub(crate) fn result<T>(attempt: &Self, result: &Result<T>) -> Self {
        let mut record = attempt.clone();
        record.ts = unix_secs();
        record.phase = "result".into();
        match result {
            Ok(_) => record.status = Some("ok".into()),
            Err(error) => {
                record.status = Some("error".into());
                record.error = Some(error_excerpt(format!("{error:#}")));
            }
        }
        record
    }
}

/// The most of a failure message a result record keeps. JSON escapes a
/// control character in six bytes, so even a message of nothing else fits
/// well inside `MAX_JOURNAL_RECORD_BYTES` beside the record's paths.
const MAX_JOURNAL_ERROR_BYTES: usize = 8 * 1024;

/// A failure message cut to `MAX_JOURNAL_ERROR_BYTES` at a character
/// boundary, saying how much was left out. Without the cut, a command's long
/// stderr made the result record too large to write, and history reported a
/// finished command as interrupted.
fn error_excerpt(message: String) -> String {
    if message.len() <= MAX_JOURNAL_ERROR_BYTES {
        return message;
    }
    let mut end = MAX_JOURNAL_ERROR_BYTES;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}... ({} bytes omitted)",
        &message[..end],
        message.len() - end
    )
}

#[derive(Debug)]
pub(crate) struct History {
    pub entries: Vec<JournalRecord>,
    pub errors: Vec<String>,
    /// Older entries exist beyond the requested limit. Without it an apply of
    /// more items than the limit reads as if its oldest items never ran.
    pub truncated: bool,
}

/// The refusal [`begin`] returns once the operator asked an apply to stop:
/// raised before anything is opened, created or written, so the finding it
/// refuses leaves no journal record and its target is never touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ApplyStopped;

impl std::fmt::Display for ApplyStopped {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("stopped by you before this item was attempted")
    }
}

impl std::error::Error for ApplyStopped {}

/// The attempt in progress, as the working screen names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CurrentItem {
    pub op: String,
    /// The target path, or the command line of a typed command.
    pub subject: String,
    pub command: bool,
}

/// How far one apply has gone, shared between the apply worker and the
/// screen. Every attempt passes [`begin`] and [`JournalAttempt::finish`], so
/// those two update it and nothing else needs to; it also carries the stop
/// request `begin` honours. It changes no journal record.
#[derive(Debug, Default)]
pub(crate) struct ApplyMonitor {
    pub total_findings: usize,
    pub total_bytes: u64,
    finished: std::sync::atomic::AtomicUsize,
    bytes_finished: AtomicU64,
    stop: std::sync::atomic::AtomicBool,
    stopped: std::sync::atomic::AtomicUsize,
    /// Set by [`admit`] for the one attempt it lets through, and taken by the
    /// next [`begin`] or cleared when the admission drops.
    admitted: std::sync::atomic::AtomicBool,
    current: std::sync::Mutex<Option<CurrentItem>>,
    /// Bumped on every change, so the screen redraws only when there is news.
    version: AtomicU64,
    /// Tests only: request a stop once this many attempts have finished, from
    /// inside the finish itself.
    #[cfg(test)]
    stop_after: Option<usize>,
}

impl ApplyMonitor {
    pub(crate) fn new(total_findings: usize, total_bytes: u64) -> Self {
        Self {
            total_findings,
            total_bytes,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn stopping_after(total_findings: usize, total_bytes: u64, finished: usize) -> Self {
        Self {
            stop_after: Some(finished),
            ..Self::new(total_findings, total_bytes)
        }
    }

    #[cfg(test)]
    pub(crate) fn set_current_for_test(&self, item: CurrentItem) {
        *self
            .current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(item);
    }

    pub(crate) fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    pub(crate) fn stop_requested(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Attempts with a result, whatever it was.
    pub(crate) fn finished(&self) -> usize {
        self.finished.load(Ordering::SeqCst)
    }

    /// Bytes of the attempts that succeeded.
    pub(crate) fn bytes_finished(&self) -> u64 {
        self.bytes_finished.load(Ordering::SeqCst)
    }

    /// Attempts `begin` refused because a stop was requested.
    pub(crate) fn stopped(&self) -> usize {
        self.stopped.load(Ordering::SeqCst)
    }

    pub(crate) fn current(&self) -> Option<CurrentItem> {
        self.current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    fn began(&self, record: &JournalRecord) {
        let item = CurrentItem {
            op: record.op.clone(),
            subject: record
                .target
                .clone()
                .or_else(|| record.argv.as_ref().map(|argv| argv.join(" ")))
                .unwrap_or_default(),
            command: record.argv.is_some(),
        };
        *self
            .current
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(item);
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    fn ended(&self, size_bytes: u64, succeeded: bool) {
        if succeeded {
            self.bytes_finished.fetch_add(size_bytes, Ordering::SeqCst);
        }
        let _finished = self.finished.fetch_add(1, Ordering::SeqCst) + 1;
        #[cfg(test)]
        if self.stop_after == Some(_finished) {
            self.stop.store(true, Ordering::SeqCst);
        }
        self.version.fetch_add(1, Ordering::SeqCst);
    }
}

#[must_use = "dropping a journal attempt leaves it recorded as interrupted"]
pub(crate) struct JournalAttempt {
    record: JournalRecord,
    location: JournalLocation,
    rotation_lock: FlockGuard,
}

/// Refuses with [`ApplyStopped`] once a stop was requested, counting the
/// refusal.
fn refuse_if_stopped(ctx: &Ctx) -> Result<()> {
    if let Some(monitor) = ctx.apply_monitor()
        && monitor.stop_requested()
    {
        monitor.stopped.fetch_add(1, Ordering::SeqCst);
        monitor.version.fetch_add(1, Ordering::SeqCst);
        return Err(ApplyStopped.into());
    }
    Ok(())
}

/// The stop decision for an attempt that must write before its [`begin`]:
/// taking uv's cache lock creates `<cache>/.lock`. It refuses as `begin` does
/// once a stop was requested; otherwise the next `begin` honours it, so a stop
/// arriving between the two cannot refuse an attempt whose preparation has
/// already changed something. It admits that one `begin` only, and nothing
/// once it drops, so an attempt that fails before `begin` lets no later one
/// past a stop.
#[must_use = "an admission dropped at once admits nothing"]
pub(crate) struct Admission(Option<std::sync::Arc<ApplyMonitor>>);

impl Drop for Admission {
    fn drop(&mut self) {
        if let Some(monitor) = &self.0 {
            monitor.admitted.store(false, Ordering::SeqCst);
        }
    }
}

pub(crate) fn admit(ctx: &Ctx) -> Result<Admission> {
    refuse_if_stopped(ctx)?;
    let monitor = ctx.apply_monitor();
    if let Some(monitor) = &monitor {
        monitor.admitted.store(true, Ordering::SeqCst);
    }
    Ok(Admission(monitor))
}

pub(crate) fn begin(ctx: &Ctx, record: JournalRecord) -> Result<JournalAttempt> {
    // First, before the journal folder, its lock or its file is opened or
    // created: a stopped apply refuses every later attempt with nothing
    // written and nothing touched, whichever category loop asked, unless
    // `admit` already decided for this one.
    let admitted = ctx
        .apply_monitor()
        .is_some_and(|monitor| monitor.admitted.swap(false, Ordering::SeqCst));
    if !admitted {
        refuse_if_stopped(ctx)?;
    }
    if record.phase != "attempt" || !valid_record(&record) {
        anyhow::bail!("refusing invalid apply journal attempt");
    }
    let location = JournalLocation::open(&ctx.journal_path, ParentMode::Create)?
        .ok_or_else(|| anyhow::anyhow!("journal parent unexpectedly disappeared"))?;
    let rotation_lock = acquire_apply_lock(&location)?;
    append_at(&location, &record)
        .with_context(|| format!("cannot write apply journal: {}", ctx.journal_path.display()))?;
    if let Some(monitor) = ctx.apply_monitor() {
        monitor.began(&record);
    }
    Ok(JournalAttempt {
        record,
        location,
        rotation_lock,
    })
}

impl JournalAttempt {
    pub(crate) fn finish<T>(self, ctx: &Ctx, result: Result<T>) -> Result<T> {
        self.finish_trashed(ctx, result, None)
    }

    /// [`Self::finish`] for a Trash move, recording on its result when the
    /// entry the move left in the Trash last changed.
    pub(crate) fn finish_trashed<T>(
        self,
        ctx: &Ctx,
        result: Result<T>,
        changed: Option<EntryChanged>,
    ) -> Result<T> {
        let mut attempt = self.record.clone();
        // A record the reader would call malformed refuses every later narrowed
        // purge, so the time goes only where it may: a successful move whose
        // identity was recorded.
        attempt.trash_entry_changed =
            changed.filter(|_| result.is_ok() && attempt.identity.is_some());
        let finished = finish_record_at(ctx, &self.location, &attempt, result);
        drop(self.rotation_lock);
        finished
    }
}

#[cfg(test)]
fn finish_record<T>(ctx: &Ctx, attempt: &JournalRecord, result: Result<T>) -> Result<T> {
    let location = match JournalLocation::open(&ctx.journal_path, ParentMode::Create) {
        Ok(Some(location)) => location,
        Ok(None) => {
            return preserve_operation_result(
                ctx,
                result,
                anyhow::anyhow!("journal parent unexpectedly disappeared"),
            );
        }
        Err(error) => return preserve_operation_result(ctx, result, error.into()),
    };
    finish_record_at(ctx, &location, attempt, result)
}

fn finish_record_at<T>(
    ctx: &Ctx,
    location: &JournalLocation,
    attempt: &JournalRecord,
    result: Result<T>,
) -> Result<T> {
    let record = JournalRecord::result(attempt, &result);
    let appended = append_at(location, &record);
    // Counted before the early return below: the operation's own result is
    // what finished, whether or not its record could be written.
    if let Some(monitor) = ctx.apply_monitor() {
        monitor.ended(attempt.size_bytes, result.is_ok());
    }
    ctx.record_apply_result(record);
    if let Err(journal_error) = appended {
        return preserve_operation_result(ctx, result, journal_error);
    }
    result
}

fn preserve_operation_result<T>(
    ctx: &Ctx,
    result: Result<T>,
    journal_error: anyhow::Error,
) -> Result<T> {
    // The mutation already happened, so the summary must stay truthful even
    // when the result record cannot be written; the attempt line remains and
    // history reports the operation as interrupted.
    match result {
        Ok(value) => {
            // Carried into the apply outcome's errors: the mutation stays
            // counted, the JSON errors array is non-empty, and the process
            // exits nonzero.
            ctx.record_journal_error(format!(
                "apply succeeded but the journal result could not be written: {journal_error:#}"
            ));
            Ok(value)
        }
        Err(operation_error) => Err(operation_error.context(format!(
            "journal result could not be written: {journal_error:#}"
        ))),
    }
}

#[cfg(test)]
fn append_to_path(path: &Path, record: &JournalRecord) -> Result<()> {
    let location = JournalLocation::open(path, ParentMode::Create)?
        .ok_or_else(|| anyhow::anyhow!("journal parent unexpectedly disappeared"))?;
    append_at(&location, record)
}

fn append_at(location: &JournalLocation, record: &JournalRecord) -> Result<()> {
    let mut line = serde_json::to_vec(record)?;
    if line.len() > MAX_JOURNAL_RECORD_BYTES {
        anyhow::bail!("apply journal record exceeds {MAX_JOURNAL_RECORD_BYTES} byte limit");
    }
    line.push(b'\n');
    let mut guard = FlockGuard::lock_exclusive(open_journal_file(location)?)?;
    let file = guard.file_mut();
    // A write cut short (ENOSPC is likely on the disk this tool is cleaning)
    // leaves a line with no terminator. Appending straight onto it would fuse
    // this record with that fragment, and `history` would discard both.
    let length = file.metadata()?.len();
    if length > 0 {
        let mut last = [0u8; 1];
        std::os::unix::fs::FileExt::read_exact_at(file, &mut last, length - 1)?;
        if last != *b"\n" {
            line.insert(0, b'\n');
        }
    }
    write_journal_line(file, &line)?;
    sync_journal_file(file)?;
    Ok(())
}

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum WriteFault {
    PartialWriteEnospc(usize),
    SyncDataIoError,
}

#[cfg(test)]
std::thread_local! {
    static NEXT_WRITE_FAULT: std::cell::Cell<Option<WriteFault>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
#[must_use = "dropping the fault guard clears any unconsumed fault"]
pub(crate) struct WriteFaultGuard;

#[cfg(test)]
impl Drop for WriteFaultGuard {
    fn drop(&mut self) {
        NEXT_WRITE_FAULT.with(|slot| slot.set(None));
    }
}

#[cfg(test)]
pub(crate) fn inject_next_write_fault(fault: WriteFault) -> WriteFaultGuard {
    NEXT_WRITE_FAULT.with(|slot| slot.set(Some(fault)));
    WriteFaultGuard
}

#[cfg(not(test))]
fn write_journal_line(file: &mut File, line: &[u8]) -> io::Result<()> {
    file.write_all(line)
}

#[cfg(test)]
fn write_journal_line(file: &mut File, line: &[u8]) -> io::Result<()> {
    let fault = NEXT_WRITE_FAULT.with(|slot| slot.take());
    if let Some(WriteFault::PartialWriteEnospc(prefix)) = fault {
        let written = prefix.min(line.len());
        file.write_all(&line[..written])?;
        return Err(io::Error::new(
            io::ErrorKind::StorageFull,
            "injected ENOSPC during journal write",
        ));
    }
    if let Some(other) = fault {
        NEXT_WRITE_FAULT.with(|slot| slot.set(Some(other)));
    }
    file.write_all(line)
}

#[cfg(not(test))]
fn sync_journal_file(file: &File) -> io::Result<()> {
    file.sync_data()
}

#[cfg(test)]
fn sync_journal_file(file: &File) -> io::Result<()> {
    file.sync_data()?;
    let fault = NEXT_WRITE_FAULT.with(|slot| slot.take());
    if matches!(fault, Some(WriteFault::SyncDataIoError)) {
        return Err(io::Error::other("injected sync_data I/O error"));
    }
    if let Some(other) = fault {
        NEXT_WRITE_FAULT.with(|slot| slot.set(Some(other)));
    }
    Ok(())
}

fn open_journal_file(location: &JournalLocation) -> io::Result<File> {
    let file = open_regular_at(
        &location.parent,
        &location.leaf,
        OFlags::RDWR | OFlags::APPEND | OFlags::CREATE,
        Mode::from(0o600),
    )?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    Ok(file)
}

/// Opens the journal, its folder and its lock exactly as `begin` will, writing
/// no record, so an apply that could not journal its first attempt is refused
/// before it starts rather than after the operation has begun.
///
/// Rotation happens here and nowhere else: an apply is the only writer, so a
/// read-only command never renames the evidence it may be about to read, and
/// no apply is split across generations.
pub(crate) fn check_writable(ctx: &Ctx) -> Result<()> {
    match rotate_if_needed(&ctx.journal_path) {
        Ok(warnings) => {
            for warning in warnings {
                ctx.diagnostic("warn", warning);
            }
        }
        Err(error) => ctx.diagnostic("warn", format!("cannot rotate apply journal: {error:#}")),
    }
    let location = JournalLocation::open(&ctx.journal_path, ParentMode::Create)
        .with_context(|| format!("cannot open apply journal: {}", ctx.journal_path.display()))?
        .ok_or_else(|| anyhow::anyhow!("journal parent unexpectedly disappeared"))?;
    drop(acquire_apply_lock(&location)?);
    open_journal_file(&location)
        .with_context(|| format!("cannot write apply journal: {}", ctx.journal_path.display()))?;
    Ok(())
}

#[derive(Clone, Copy)]
enum ParentMode {
    Create,
    Existing,
}

struct JournalLocation {
    parent: File,
    leaf: OsString,
    path: PathBuf,
}

/// The journal's folder is made private (`0o700`) only when the current user
/// owns it, so a folder another user owns is never chmodded or written.
fn require_own_parent(owner: u32, euid: u32) -> io::Result<()> {
    if owner == euid {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "refusing to chmod or write journal in a directory owned by another user",
        ))
    }
}

impl JournalLocation {
    fn open(path: &Path, mode: ParentMode) -> io::Result<Option<Self>> {
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "journal path must be absolute",
            ));
        }
        let leaf = match path.components().next_back() {
            Some(Component::Normal(leaf)) => leaf.to_os_string(),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "journal path must end in a file name",
                ));
            }
        };
        let parent_path = path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "journal path has no parent")
        })?;
        let mut parent =
            File::from(open("/", directory_open_flags(), Mode::empty()).map_err(io::Error::from)?);
        let mut opened_component = false;
        for component in parent_path.components() {
            match component {
                Component::RootDir => continue,
                Component::Normal(name) => {
                    let next = match open_directory_at(&parent, name) {
                        Ok(next) => next,
                        Err(error)
                            if error.kind() == io::ErrorKind::NotFound
                                && matches!(mode, ParentMode::Create) =>
                        {
                            match mkdirat(&parent, name, Mode::from(0o700)) {
                                Ok(()) => {}
                                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                                Err(error) => return Err(error.into()),
                            }
                            open_directory_at(&parent, name)?
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                        Err(error) => return Err(error),
                    };
                    parent = next;
                    opened_component = true;
                }
                Component::CurDir | Component::ParentDir | Component::Prefix(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "journal path contains an unsupported component",
                    ));
                }
            }
        }
        if matches!(mode, ParentMode::Create) && opened_component {
            let status = rustix::fs::fstat(&parent).map_err(io::Error::from)?;
            require_own_parent(status.st_uid, rustix::process::geteuid().as_raw())?;
            fchmod(&parent, Mode::from(0o700)).map_err(io::Error::from)?;
        }
        Ok(Some(Self {
            parent,
            leaf,
            path: path.to_path_buf(),
        }))
    }

    fn rotated_leaf(&self, index: usize) -> OsString {
        let mut leaf = self.leaf.clone();
        leaf.push(format!(".{index}"));
        leaf
    }
}

fn directory_open_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC
}

fn open_directory_at(parent: &File, name: &OsStr) -> io::Result<File> {
    openat(parent, name, directory_open_flags(), Mode::empty())
        .map(File::from)
        .map_err(io::Error::from)
}

pub(crate) fn rotate_if_needed(path: &Path) -> Result<Vec<String>> {
    let mut warnings = Vec::new();
    let location = match JournalLocation::open(path, ParentMode::Existing)? {
        Some(location) => location,
        None => return Ok(warnings),
    };
    if journal_is_oversized(&location, &mut warnings) != Some(true) {
        return Ok(warnings);
    }

    // The lock file intentionally persists; flock ownership follows this fd.
    let _lock = match try_acquire_rotation_lock(&location) {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            warnings.push("journal rotation skipped: journal.lock is already held".into());
            return Ok(warnings);
        }
        Err(error) => {
            warnings.push(format!(
                "journal rotation skipped: cannot acquire {}: {error}",
                location.path.with_file_name("journal.lock").display()
            ));
            return Ok(warnings);
        }
    };
    if journal_is_oversized(&location, &mut warnings) != Some(true) {
        return Ok(warnings);
    }

    for index in (1..KEEP_ROTATED).rev() {
        let source = location.rotated_leaf(index);
        let destination = location.rotated_leaf(index + 1);
        if !rename_rotation_source(&location, &source, &destination, &mut warnings) {
            return Ok(warnings);
        }
    }
    let destination = location.rotated_leaf(1);
    let source = location.leaf.clone();
    rename_rotation_source(&location, &source, &destination, &mut warnings);
    Ok(warnings)
}

fn journal_is_oversized(location: &JournalLocation, warnings: &mut Vec<String>) -> Option<bool> {
    match open_regular_at(
        &location.parent,
        &location.leaf,
        OFlags::RDONLY,
        Mode::empty(),
    ) {
        Ok(file) => match file.metadata() {
            Ok(metadata) => Some(metadata.len() > MAX_JOURNAL_BYTES),
            Err(error) => {
                warnings.push(format!(
                    "cannot inspect apply journal for rotation at {}: {error}",
                    location.path.display()
                ));
                None
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(false),
        Err(error) => {
            warnings.push(format!(
                "cannot inspect apply journal for rotation at {}: {error}",
                location.path.display()
            ));
            None
        }
    }
}

fn rename_rotation_source(
    location: &JournalLocation,
    source: &OsStr,
    destination: &OsStr,
    warnings: &mut Vec<String>,
) -> bool {
    let source_path = location.path.with_file_name(source);
    let destination_path = location.path.with_file_name(destination);
    match open_regular_at(&location.parent, source, OFlags::RDONLY, Mode::empty()) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return true,
        Err(error) => {
            warnings.push(format!(
                "journal rotation stopped while inspecting {}: {error}",
                source_path.display()
            ));
            return false;
        }
    }
    match open_regular_at(&location.parent, destination, OFlags::RDONLY, Mode::empty()) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            warnings.push(format!(
                "journal rotation stopped while inspecting {}: {error}",
                destination_path.display()
            ));
            return false;
        }
    }
    if let Err(error) = renameat(&location.parent, source, &location.parent, destination) {
        warnings.push(format!(
            "journal rotation stopped while renaming {} to {}: {error}",
            source_path.display(),
            destination_path.display()
        ));
        return false;
    }
    true
}

#[cfg(test)]
fn rotated_path(path: &Path, index: usize) -> PathBuf {
    let mut rotated = path.as_os_str().to_os_string();
    rotated.push(format!(".{index}"));
    PathBuf::from(rotated)
}

fn open_journal_lock(location: &JournalLocation, create: bool) -> io::Result<File> {
    let flags = if create {
        OFlags::RDWR | OFlags::CREATE
    } else {
        OFlags::RDONLY
    };
    open_regular_at(
        &location.parent,
        OsStr::new("journal.lock"),
        flags,
        Mode::from(0o600),
    )
}

fn open_regular_at(parent: &File, leaf: &OsStr, flags: OFlags, mode: Mode) -> io::Result<File> {
    let open_file = || {
        openat(
            parent,
            leaf,
            flags | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            mode,
        )
        .map_err(io::Error::from)
    };
    let fd = match open_file() {
        Ok(fd) => fd,
        Err(error) if flags.contains(OFlags::CREATE) && error.kind() == io::ErrorKind::NotFound => {
            // Darwin can transiently report ENOENT when processes race to
            // create the same leaf. Retry only on the anchored parent fd;
            // a removed parent remains unavailable and still fails closed.
            std::thread::yield_now();
            open_file()?
        }
        Err(error) => return Err(error),
    };
    let file = File::from(fd);
    // Judged on the open handle before any caller chmods, locks or appends:
    // a second link or another owner means the leaf is someone else's file.
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "journal path is not a regular file",
        ));
    }
    if metadata.nlink() != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "journal path must have exactly one hard link",
        ));
    }
    if metadata.uid() != rustix::process::geteuid().as_raw() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "journal path is not owned by the current user",
        ));
    }
    Ok(file)
}

fn try_acquire_rotation_lock(location: &JournalLocation) -> io::Result<Option<FlockGuard>> {
    let file = open_journal_lock(location, true)?;
    FlockGuard::try_lock_exclusive(file)
}

fn acquire_apply_lock(location: &JournalLocation) -> Result<FlockGuard> {
    let lock_path = location.path.with_file_name("journal.lock");
    let file = open_journal_lock(location, true)
        .with_context(|| format!("cannot open apply journal lock: {}", lock_path.display()))?;
    file.set_permissions(Permissions::from_mode(0o600))
        .with_context(|| format!("cannot secure apply journal lock: {}", lock_path.display()))?;
    FlockGuard::lock_shared(file)
        .with_context(|| format!("cannot lock apply journal: {}", lock_path.display()))
}

fn acquire_history_lock(location: &JournalLocation) -> Result<Option<FlockGuard>> {
    let lock_path = location.path.with_file_name("journal.lock");
    let file = match open_journal_lock(location, false) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| {
                format!(
                    "cannot open apply journal history lock: {}",
                    lock_path.display()
                )
            });
        }
    };
    FlockGuard::lock_exclusive(file)
        .with_context(|| format!("cannot lock apply journal history: {}", lock_path.display()))
        .map(Some)
}

pub(crate) fn read_history(path: &Path, limit: usize) -> Result<History> {
    // One entry past the limit is read only to learn whether older ones exist.
    let limit = limit.clamp(1, 1000);
    let mut history = read_history_snapshot(path, HistoryScope::Tail(limit + 1))?;
    if history.entries.len() > limit {
        history.entries.truncate(limit);
        history.truncated = true;
    }
    Ok(history)
}

/// Read every retained generation, or refuse the entire ownership history.
pub(crate) fn read_complete_history(path: &Path) -> Result<History> {
    read_history_snapshot(path, HistoryScope::Complete)
}

#[derive(Clone, Copy)]
enum HistoryScope {
    Tail(usize),
    Complete,
}

fn read_history_snapshot(path: &Path, scope: HistoryScope) -> Result<History> {
    let Some(location) = JournalLocation::open(path, ParentMode::Existing)? else {
        return Ok(History {
            entries: Vec::new(),
            errors: Vec::new(),
            truncated: false,
        });
    };

    let (history_lock, files) = {
        let mut snapshot = None;
        for attempt in 0..=HISTORY_LOCK_RACE_RETRIES {
            if let Some(lock) = acquire_history_lock(&location)? {
                snapshot = Some((Some(lock), open_history_snapshot(&location)?));
                break;
            }

            let files = open_history_snapshot(&location)?;
            match open_journal_lock(&location, false) {
                Ok(lock) => {
                    drop(lock);
                    if attempt == HISTORY_LOCK_RACE_RETRIES {
                        anyhow::bail!(
                            "apply journal changed while history opened a read-only snapshot"
                        );
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    snapshot = Some((None, files));
                    break;
                }
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!(
                            "cannot inspect apply journal history lock: {}",
                            location.path.with_file_name("journal.lock").display()
                        )
                    });
                }
            }
        }
        snapshot.ok_or_else(|| anyhow::anyhow!("cannot stabilize apply journal history"))?
    };
    let history = parse_history_snapshot(files, scope);
    drop(history_lock);
    history
}

struct HistoryFile {
    display_path: PathBuf,
    file: FlockGuard,
    snapshot_len: u64,
}

fn open_history_snapshot(location: &JournalLocation) -> Result<Vec<HistoryFile>> {
    let mut files = Vec::new();
    for index in 0..=KEEP_ROTATED {
        let leaf = if index == 0 {
            location.leaf.clone()
        } else {
            location.rotated_leaf(index)
        };
        let history_path = location.path.with_file_name(&leaf);
        match open_regular_at(&location.parent, &leaf, OFlags::RDONLY, Mode::empty()) {
            Ok(file) => {
                let guard = FlockGuard::lock_shared(file).with_context(|| {
                    format!("cannot lock apply journal: {}", history_path.display())
                })?;
                let metadata = guard.file().metadata().with_context(|| {
                    format!("cannot inspect apply journal: {}", history_path.display())
                })?;
                let snapshot_len = metadata.len();
                files.push(HistoryFile {
                    display_path: history_path,
                    file: guard,
                    snapshot_len,
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("cannot read apply journal: {}", history_path.display())
                });
            }
        }
    }
    Ok(files)
}

fn parse_history_snapshot(files: Vec<HistoryFile>, scope: HistoryScope) -> Result<History> {
    let (limit, max_scanned_bytes) = match scope {
        HistoryScope::Tail(limit) => (
            Some(limit),
            limit
                .saturating_mul(2)
                .saturating_add(1)
                .saturating_mul(MAX_JOURNAL_RECORD_BYTES.saturating_add(1)),
        ),
        HistoryScope::Complete => {
            let total = files.iter().try_fold(0_u64, |total, file| {
                total
                    .checked_add(file.snapshot_len)
                    .ok_or_else(|| anyhow::anyhow!("complete apply journal snapshot size overflow"))
            })?;
            if total > MAX_COMPLETE_HISTORY_BYTES as u64 {
                anyhow::bail!(
                    "complete apply journal history exceeds the bounded {MAX_COMPLETE_HISTORY_BYTES} byte snapshot; nothing is offered"
                );
            }
            (None, MAX_COMPLETE_HISTORY_BYTES)
        }
    };
    let mut scan_budget = max_scanned_bytes;
    let mut malformed = 0usize;
    let mut entries = Vec::with_capacity(limit.unwrap_or(0));
    let mut fully_scanned = true;
    let mut pending_results = HashMap::new();
    for history_file in files {
        if history_limit_reached(&entries, limit) {
            break;
        }
        if scan_budget == 0 && history_file.snapshot_len != 0 {
            fully_scanned = false;
            break;
        }
        if !scan_history_generation(
            history_file,
            limit,
            &mut scan_budget,
            &mut entries,
            &mut malformed,
            &mut pending_results,
        )? {
            fully_scanned = false;
            break;
        }
    }
    if !history_limit_reached(&entries, limit) && !fully_scanned {
        anyhow::bail!(
            "apply journal history exceeds the bounded {max_scanned_bytes} byte tail scan after {malformed} malformed line(s)"
        );
    }
    if matches!(scope, HistoryScope::Complete) && malformed != 0 {
        anyhow::bail!(
            "complete apply journal history contains {malformed} malformed line(s); nothing is offered"
        );
    }
    let errors = if malformed == 0 {
        Vec::new()
    } else {
        vec![format!(
            "skipped {malformed} malformed apply journal line(s)"
        )]
    };
    Ok(History {
        entries,
        errors,
        truncated: false,
    })
}

fn history_limit_reached(entries: &[JournalRecord], limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| entries.len() >= limit)
}

fn scan_history_generation(
    mut history_file: HistoryFile,
    limit: Option<usize>,
    scan_budget: &mut usize,
    entries: &mut Vec<JournalRecord>,
    malformed: &mut usize,
    pending_results: &mut HashMap<AttemptKey, usize>,
) -> Result<bool> {
    let mut position = history_file.snapshot_len;
    let mut block = vec![0_u8; HISTORY_READ_CHUNK_BYTES];
    let mut reversed_line = Vec::with_capacity(1024);
    let mut at_file_end = true;
    while position != 0 && !history_limit_reached(entries, limit) {
        if *scan_budget == 0 {
            return Ok(false);
        }
        let read_len = usize::try_from(position.min(HISTORY_READ_CHUNK_BYTES as u64))
            .unwrap_or(HISTORY_READ_CHUNK_BYTES)
            .min(*scan_budget);
        let start = position.saturating_sub(read_len as u64);
        history_file
            .file
            .file_mut()
            .seek(SeekFrom::Start(start))
            .with_context(|| {
                format!(
                    "cannot seek apply journal: {}",
                    history_file.display_path.display()
                )
            })?;
        history_file
            .file
            .file_mut()
            .read_exact(&mut block[..read_len])
            .with_context(|| {
                format!(
                    "cannot read apply journal: {}",
                    history_file.display_path.display()
                )
            })?;
        position = start;
        *scan_budget = scan_budget.saturating_sub(read_len);

        for &byte in block[..read_len].iter().rev() {
            if at_file_end && byte == b'\n' {
                at_file_end = false;
                continue;
            }
            at_file_end = false;
            if byte == b'\n' {
                process_reversed_history_line(
                    &mut reversed_line,
                    &history_file.display_path,
                    pending_results,
                    entries,
                    malformed,
                )?;
                if history_limit_reached(entries, limit) {
                    return Ok(true);
                }
            } else {
                reversed_line.push(byte);
                if reversed_line.len() > MAX_JOURNAL_RECORD_BYTES.saturating_add(1) {
                    anyhow::bail!(
                        "journal line exceeds {MAX_JOURNAL_RECORD_BYTES} byte limit at {}",
                        history_file.display_path.display()
                    );
                }
            }
        }
    }

    if position == 0 && history_file.snapshot_len != 0 && !history_limit_reached(entries, limit) {
        process_reversed_history_line(
            &mut reversed_line,
            &history_file.display_path,
            pending_results,
            entries,
            malformed,
        )?;
    }
    Ok(position == 0)
}

fn process_reversed_history_line(
    reversed_line: &mut Vec<u8>,
    display_path: &Path,
    pending_results: &mut HashMap<AttemptKey, usize>,
    entries: &mut Vec<JournalRecord>,
    malformed: &mut usize,
) -> Result<()> {
    reversed_line.reverse();
    if reversed_line.last() == Some(&b'\r') {
        reversed_line.pop();
    }
    if reversed_line.len() > MAX_JOURNAL_RECORD_BYTES {
        anyhow::bail!(
            "journal line exceeds {MAX_JOURNAL_RECORD_BYTES} byte limit at {}",
            display_path.display()
        );
    }
    match serde_json::from_slice::<JournalRecord>(reversed_line) {
        Ok(mut record) if valid_record(&record) => {
            let key = AttemptKey::from(&record);
            if record.phase == "result" {
                let count = pending_results.entry(key).or_default();
                *count = count.saturating_add(1);
                entries.push(record);
            } else if let Some(count) = pending_results.get_mut(&key) {
                *count -= 1;
                if *count == 0 {
                    pending_results.remove(&key);
                }
            } else {
                record.status = Some("interrupted".into());
                entries.push(record);
            }
        }
        Ok(_) | Err(_) => *malformed = malformed.saturating_add(1),
    }
    reversed_line.clear();
    Ok(())
}

fn valid_record(record: &JournalRecord) -> bool {
    let id_valid = record.id.as_deref().is_none_or(|id| {
        !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    });
    if !id_valid {
        return false;
    }
    if record.identity.is_some() && record.action != "trash" {
        return false;
    }
    if record.trash_entry_changed.is_some()
        && (record.identity.is_none() || record.status.as_deref() != Some("ok"))
    {
        return false;
    }
    let action_valid = match record.action.as_str() {
        "trash" | "shred" => record.target.is_some() && record.argv.is_none(),
        "command" => {
            record.target.is_none()
                && record
                    .argv
                    .as_ref()
                    .is_some_and(|arguments| !arguments.is_empty())
        }
        _ => false,
    };
    if !action_valid {
        return false;
    }
    match record.phase.as_str() {
        "attempt" => record.status.is_none() && record.error.is_none(),
        "result" => match record.status.as_deref() {
            Some("ok") => record.error.is_none(),
            Some("error") => record.error.is_some(),
            _ => false,
        },
        _ => false,
    }
}

#[derive(Debug, Hash, PartialEq, Eq)]
enum AttemptKey {
    Id(String),
    Legacy {
        op: String,
        action: String,
        target: Option<String>,
        target_lossy: Option<bool>,
        size_bytes: u64,
        argv: Option<Vec<String>>,
    },
}

impl From<&JournalRecord> for AttemptKey {
    fn from(record: &JournalRecord) -> Self {
        if let Some(id) = &record.id {
            return Self::Id(id.clone());
        }
        Self::Legacy {
            op: record.op.clone(),
            action: record.action.clone(),
            target: record.target.clone(),
            target_lossy: record.target_lossy,
            size_bytes: record.size_bytes,
            argv: record.argv.clone(),
        }
    }
}

pub(crate) fn print_human(history: &History) -> std::io::Result<()> {
    let mut output = String::new();
    if history.entries.is_empty() {
        output.push_str("no apply history\n");
        return crate::report::write_stdout(output.as_bytes());
    }
    for entry in &history.entries {
        let timestamp = format_utc_timestamp(entry.ts);
        let subject = entry.target.clone().unwrap_or_else(|| {
            entry
                .argv
                .as_ref()
                .map(|argv| argv.join(" "))
                .unwrap_or_else(|| "-".into())
        });
        let status = entry.status.as_deref().unwrap_or("interrupted");
        output.push_str(&format!(
            "{}  {}  {}  {}  {}\n",
            timestamp,
            crate::report::terminal_safe(&entry.op),
            crate::report::terminal_safe(&entry.action),
            crate::report::terminal_safe(&subject),
            crate::report::terminal_safe(status)
        ));
        if let Some(error) = &entry.error {
            output.push_str(&format!("    {}\n", crate::report::terminal_safe(error)));
        }
    }
    if history.truncated {
        output.push_str(&format!(
            "showing the newest {} entries; older entries exist (devtrim history --limit <n>, up to 1000)\n",
            history.entries.len()
        ));
    }
    crate::report::write_stdout(output.as_bytes())
}

fn format_utc_timestamp(ts: u64) -> String {
    let seconds_per_day = 86_400;
    let day_seconds = ts % seconds_per_day;
    let hours = day_seconds / 3_600;
    let minutes = day_seconds % 3_600 / 60;
    let seconds = day_seconds % 60;
    format!(
        "{} {hours:02}:{minutes:02}:{seconds:02}",
        iso_from_epoch_days(ts / seconds_per_day)
    )
}

#[derive(serde::Serialize)]
struct HistoryResponse<'a> {
    operation: &'static str,
    entries: &'a [JournalRecord],
    truncated: bool,
    errors: &'a [String],
}

pub(crate) fn print_json(history: &History) -> std::io::Result<()> {
    let response = HistoryResponse {
        operation: "history",
        entries: &history.entries,
        truncated: history.truncated,
        errors: &history.errors,
    };
    let output = serde_json::to_vec(&response).unwrap_or_else(|_| {
        br#"{"operation":"history","entries":[],"errors":["serialization failed"]}"#.to_vec()
    });
    crate::report::write_json_line(output)
}

fn next_record_id() -> String {
    use std::hash::{BuildHasher, Hasher};

    let sequence = JOURNAL_ID_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let random = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!(
        "{nanos:032x}-{:08x}-{random:016x}-{sequence:016x}",
        std::process::id()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::{Seek, SeekFrom};
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    fn temp(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("devtrim-journal-{name}-{}", std::process::id()));
        crate::ops::remove_test_path(&path);
        std::fs::create_dir_all(&path).unwrap();
        path.canonicalize().unwrap()
    }

    fn write_oversized(path: &Path) {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(path)
            .unwrap();
        file.write_all(b"oversized current journal").unwrap();
        file.set_len(MAX_JOURNAL_BYTES + 1).unwrap();
    }

    #[test]
    fn new_attempts_have_unique_ids_and_results_keep_them() {
        let first =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);
        let second =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);
        let result = JournalRecord::result(&first, &Ok(()));

        assert!(first.id.as_ref().is_some_and(|id| !id.is_empty()));
        assert_ne!(first.id, second.id);
        assert_eq!(result.id, first.id);
    }

    // The apply's preflight refuses a journal unwritable from the start, so
    // only this test reaches the attempt record's own refusal: the journal
    // can still stop accepting writes after the preflight, mid-plan.
    #[test]
    fn an_attempt_that_cannot_be_journaled_is_an_error() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("unwritable-attempt");
        let path = root.join("journal.jsonl");
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();
        let ctx = Ctx {
            journal_path: path.clone(),
            ..Ctx::for_test(root.clone())
        };
        let record =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);

        let error = begin(&ctx, record).err();
        assert!(
            error.is_some_and(|error| format!("{error:#}").contains("cannot write apply journal")),
            "PV eval/write-ahead: an attempt that cannot be journaled must refuse its mutation"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        crate::ops::remove_test_path(&root);
    }

    #[test]
    fn journal_paths_never_follow_symlinks() {
        let root = temp("nofollow");
        let path = root.join("journal.jsonl");
        let lock_path = root.join("journal.lock");
        let target = root.join("unrelated-file");
        std::fs::write(&target, "unchanged").unwrap();
        let ctx = Ctx {
            journal_path: path.clone(),
            ..Ctx::for_test(root.clone())
        };

        symlink(&target, &path).unwrap();
        let record =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);
        assert!(begin(&ctx, record).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "unchanged");
        crate::ops::remove_test_path(&path);

        crate::ops::remove_test_path(&lock_path);
        symlink(&target, &lock_path).unwrap();
        let record =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);
        assert!(begin(&ctx, record).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "unchanged");
        crate::ops::remove_test_path(&lock_path);

        symlink(&target, &path).unwrap();
        assert!(read_history(&path, 20).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "unchanged");
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn the_shared_opener_refuses_a_leaf_another_user_owns() {
        let root = temp("foreign-owner");
        std::fs::write(root.join("journal.jsonl"), "").unwrap();
        let parent = File::open(&root).unwrap();
        assert!(
            open_regular_at(
                &parent,
                OsStr::new("journal.jsonl"),
                OFlags::RDONLY,
                Mode::empty()
            )
            .is_ok(),
            "positive control: an owned single-link leaf opens"
        );

        let euid = rustix::process::geteuid();
        // Read only for metadata: a root-owned system binary, or for root a
        // fresh private file handed to another user.
        let (foreign_parent, leaf) = if euid.is_root() {
            let other = root.join("other-user");
            std::fs::write(&other, "").unwrap();
            std::os::unix::fs::chown(&other, Some(1), Some(1)).unwrap();
            (root.clone(), "other-user")
        } else {
            (PathBuf::from("/usr/bin"), "true")
        };
        let metadata = File::open(foreign_parent.join(leaf))
            .unwrap()
            .metadata()
            .unwrap();
        assert!(
            metadata.is_file() && metadata.nlink() == 1 && metadata.uid() != euid.as_raw(),
            "the fixture must differ from an owned leaf only by its owner"
        );

        let parent = File::open(&foreign_parent).unwrap();
        let error = open_regular_at(&parent, OsStr::new(leaf), OFlags::RDONLY, Mode::empty())
            .expect_err("PV journal/foreign-owner: the opener accepted another user's leaf");
        assert_eq!(
            error.kind(),
            io::ErrorKind::PermissionDenied,
            "PV journal/foreign-owner: refused for another reason: {error}"
        );

        // ParentMode::Create refuses to chmod a parent another user owns. The
        // rule is tested on its own: a real foreign folder (`/private/tmp`)
        // would be chmodded as root, and as any other user the chmod fails
        // anyway, which would hide a missing check.
        assert!(
            require_own_parent(euid.as_raw(), euid.as_raw()).is_ok(),
            "positive control: an owned parent is accepted"
        );
        let owner_error = require_own_parent(euid.as_raw().wrapping_add(1), euid.as_raw())
            .expect_err("a foreign-owned journal parent was accepted");
        assert_eq!(owner_error.kind(), io::ErrorKind::PermissionDenied);
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn a_record_after_a_truncated_line_starts_on_its_own_line() {
        let root = temp("truncated-tail");
        let path = root.join("journal.jsonl");
        std::fs::write(&path, b"{\"phase\":\"attem").unwrap();
        let location = JournalLocation::open(&path, ParentMode::Existing)
            .unwrap()
            .unwrap();
        let record =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);

        append_at(&location, &record).unwrap();

        let contents = std::fs::read_to_string(&path).unwrap();
        let lines = contents.lines().collect::<Vec<_>>();
        assert_eq!(
            lines.len(),
            2,
            "the record fused with the fragment: {contents:?}"
        );
        assert_eq!(lines[0], "{\"phase\":\"attem");
        assert!(serde_json::from_str::<serde_json::Value>(lines[1]).is_ok());
        append_at(&location, &record).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap().lines().count(),
            3,
            "positive control: a terminated tail gains no blank line"
        );
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn journal_parent_components_never_follow_symlinks() {
        let root = temp("nofollow-parent");
        let actual_state = root.join("actual/devtrim");
        std::fs::create_dir_all(&actual_state).unwrap();
        std::fs::set_permissions(&actual_state, std::fs::Permissions::from_mode(0o755)).unwrap();
        let alias = root.join("state-alias");
        symlink(root.join("actual"), &alias).unwrap();
        let path = alias.join("devtrim/journal.jsonl");
        let ctx = Ctx {
            journal_path: path.clone(),
            ..Ctx::for_test(root.clone())
        };
        let record =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);

        assert!(begin(&ctx, record).is_err());
        assert!(read_history(&path, 20).is_err());
        assert!(!actual_state.join("journal.jsonl").exists());
        assert!(!actual_state.join("journal.lock").exists());
        assert_eq!(
            std::fs::metadata(&actual_state)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn orphan_attempt_is_interrupted_and_malformed_lines_are_aggregated() {
        let root = temp("history");
        let path = root.join("journal.jsonl");
        let attempt =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);
        append_to_path(&path, &attempt).unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"not-json\n{\"phase\":\"result\"}\n")
            .unwrap();

        let history = read_history(&path, 20).unwrap();

        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].status.as_deref(), Some("interrupted"));
        assert_eq!(history.errors.len(), 1);
        assert!(history.errors[0].contains("2 malformed"));
        crate::ops::remove_test_path(root);
    }

    /// A failure whose message is longer than a record may be (a command's
    /// whole stderr) is still journaled, its message cut to a bounded excerpt,
    /// so the attempt never reads as interrupted.
    #[test]
    fn a_long_failure_message_is_journaled_as_an_excerpt() {
        let attempt =
            JournalRecord::filesystem_attempt("docker", "command", Path::new("/tmp/x"), 0);
        let error: Result<()> = Err(anyhow::anyhow!("{}", "\u{1}".repeat(200 * 1024)));
        let record = JournalRecord::result(&attempt, &error);
        let line = serde_json::to_vec(&record).unwrap();
        assert!(
            line.len() <= MAX_JOURNAL_RECORD_BYTES,
            "PV journal/bounded-error: {} bytes",
            line.len()
        );
        assert!(record.error.as_deref().unwrap().contains("bytes omitted"));
        let short: Result<()> = Err(anyhow::anyhow!("short"));
        assert_eq!(
            JournalRecord::result(&attempt, &short).error.as_deref(),
            Some("short")
        );
    }

    #[test]
    fn finish_keeps_successful_result_when_journal_write_fails() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("finish-unwritable");
        let path = root.join("journal.jsonl");
        let attempt =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);
        append_to_path(&path, &attempt).unwrap();
        let ctx = Ctx {
            journal_path: path.clone(),
            ..Ctx::for_test(root.clone())
        };
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();

        // The deletion already happened; the summary must stay truthful.
        let preserved = finish_record(&ctx, &attempt, Ok("trashed".to_string()));
        assert_eq!(preserved.unwrap(), "trashed");
        assert!(
            ctx.take_journal_errors()
                .iter()
                .any(|message| message.contains("journal result could not be written"))
        );

        // A failed operation keeps its own error, with the journal failure attached.
        let failed = finish_record::<()>(&ctx, &attempt, Err(anyhow::anyhow!("removal failed")));
        let message = format!("{:#}", failed.unwrap_err());
        assert!(message.contains("removal failed"));
        assert!(message.contains("journal result could not be written"));

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn rotation_shifts_files_and_clobbers_the_oldest_generation() {
        let root = temp("rotation-shift");
        let path = root.join("journal.jsonl");
        write_oversized(&path);
        std::fs::write(rotated_path(&path, 1), "generation one").unwrap();
        std::fs::write(rotated_path(&path, 2), "generation two").unwrap();
        std::fs::write(rotated_path(&path, 3), "old generation three").unwrap();

        let warnings = rotate_if_needed(&path).unwrap();

        assert!(warnings.is_empty());
        assert!(!path.exists());
        assert_eq!(
            std::fs::metadata(rotated_path(&path, 1)).unwrap().len(),
            MAX_JOURNAL_BYTES + 1
        );
        assert_eq!(
            std::fs::read_to_string(rotated_path(&path, 2)).unwrap(),
            "generation one"
        );
        assert_eq!(
            std::fs::read_to_string(rotated_path(&path, 3)).unwrap(),
            "generation two"
        );
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn attempt_guard_keeps_a_pair_in_one_rotation_generation() {
        let root = temp("guarded-rotation");
        let path = root.join("journal.jsonl");
        let mut oversized = File::create(&path).unwrap();
        oversized.set_len(MAX_JOURNAL_BYTES + 1).unwrap();
        oversized.seek(SeekFrom::End(0)).unwrap();
        oversized.write_all(b"\n").unwrap();
        drop(oversized);
        let ctx = Ctx {
            journal_path: path.clone(),
            ..Ctx::for_test(root.clone())
        };
        let record =
            JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/cache"), 4);
        let attempt = begin(&ctx, record).unwrap();
        let expected_id = attempt.record.id.clone();

        let warnings = rotate_if_needed(&path).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("already held"));
        assert!(path.exists());
        assert!(!rotated_path(&path, 1).exists());

        attempt.finish(&ctx, Ok(())).unwrap();
        let warnings = rotate_if_needed(&path).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!path.exists());

        let mut rotated = File::open(rotated_path(&path, 1)).unwrap();
        let len = rotated.metadata().unwrap().len();
        rotated
            .seek(SeekFrom::Start(len.saturating_sub(4096)))
            .unwrap();
        let mut tail = String::new();
        rotated.read_to_string(&mut tail).unwrap();
        let records = tail
            .lines()
            .filter_map(|line| serde_json::from_str::<JournalRecord>(line).ok())
            .collect::<Vec<_>>();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].phase, "attempt");
        assert_eq!(records[1].phase, "result");
        assert_eq!(records[0].id, expected_id);
        assert_eq!(records[1].id, expected_id);
        crate::ops::remove_test_path(root);
    }

    fn append_writer_records(path: &Path, writer: &str) {
        let ctx = Ctx {
            journal_path: path.to_path_buf(),
            ..Ctx::for_test(path.parent().unwrap().to_path_buf())
        };
        for sequence in 0..50 {
            let target = PathBuf::from(format!("/tmp/writer-{writer}-{sequence}"));
            let record = JournalRecord::filesystem_attempt("caches", "trash", &target, 4);
            let attempt = begin(&ctx, record).unwrap_or_else(|error| {
                panic!(
                    "writer {writer} pid {} attempt {sequence} begin at {} failed: {error:#}; parent_exists={}; journal_exists={}",
                    std::process::id(),
                    path.display(),
                    path.parent().is_some_and(Path::exists),
                    path.exists()
                )
            });
            std::thread::yield_now();
            attempt.finish(&ctx, Ok(())).unwrap_or_else(|error| {
                panic!(
                    "writer {writer} pid {} result {sequence} finish at {} failed: {error:#}; parent_exists={}; journal_exists={}",
                    std::process::id(),
                    path.display(),
                    path.parent().is_some_and(Path::exists),
                    path.exists()
                )
            });
        }
    }

    #[test]
    #[ignore = "helper process for concurrent_writers_preserve_every_record"]
    fn concurrent_writer_child() {
        let Some(path) = std::env::var_os("DEVTRIM_TEST_JOURNAL_PATH") else {
            return;
        };
        append_writer_records(&PathBuf::from(path), "child");
    }

    #[test]
    fn concurrent_writers_preserve_every_record() {
        let root = tempfile::Builder::new()
            .prefix("devtrim-journal-concurrent-writers-")
            .tempdir()
            .unwrap();
        let path = root.path().canonicalize().unwrap().join("journal.jsonl");
        let executable = std::env::current_exe().unwrap();
        let child = std::process::Command::new(&executable)
            .arg("--exact")
            .arg("journal::tests::concurrent_writer_child")
            .arg("--ignored")
            .arg("--nocapture")
            .env("DEVTRIM_TEST_JOURNAL_PATH", &path)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        append_writer_records(&path, "parent");
        let child_output = child.wait_with_output().unwrap();
        assert!(
            child_output.status.success(),
            "child writer failed with {}\nstdout:\n{}\nstderr:\n{}",
            child_output.status,
            String::from_utf8_lossy(&child_output.stdout),
            String::from_utf8_lossy(&child_output.stderr)
        );

        let contents = std::fs::read_to_string(&path).unwrap();
        let lines = contents.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 200);
        assert!(
            lines
                .iter()
                .all(|line| serde_json::from_str::<JournalRecord>(line).is_ok())
        );
        let history = read_history(&path, 1000).unwrap();
        assert!(history.errors.is_empty());
        assert_eq!(history.entries.len(), 100);
        assert!(
            history
                .entries
                .iter()
                .all(|record| record.status.as_deref() == Some("ok"))
        );
    }

    /// A stop request refuses the attempt before anything is opened, created
    /// or written: the journal's folder does not even come into being.
    #[test]
    fn a_stopped_apply_refuses_an_attempt_before_touching_the_journal() {
        let root = temp("stop-before-anything");
        let folder = root.join("state");
        let ctx = Ctx {
            journal_path: folder.join("journal.jsonl"),
            ..Ctx::for_test(root.clone())
        };
        let monitor = std::sync::Arc::new(ApplyMonitor::new(2, 8));
        monitor.request_stop();
        ctx.with_apply_monitor(monitor.clone(), || {
            for record in [
                JournalRecord::filesystem_attempt("caches", "shred", Path::new("/tmp/a"), 4),
                JournalRecord::command_attempt("docker", "docker", &["image".into()], 4),
            ] {
                let error = begin(&ctx, record)
                    .err()
                    .expect("PV journal-stop/before-open: a stopped apply journaled an attempt");
                assert!(error.downcast_ref::<ApplyStopped>().is_some(), "{error:#}");
            }
        });
        assert!(
            !folder.exists(),
            "PV journal-stop/before-open: the refusal created the journal folder"
        );
        assert_eq!(monitor.stopped(), 2);
        assert_eq!(monitor.finished(), 0);
        // Cleared on the way out, so the next apply is never refused by it.
        assert!(ctx.apply_monitor().is_none());
        assert!(
            begin(
                &ctx,
                JournalRecord::filesystem_attempt("caches", "shred", Path::new("/tmp/a"), 4)
            )
            .is_ok()
        );
        crate::ops::remove_test_path(root);
    }

    /// One admission lets one `begin` past a stop, however long it is held:
    /// the bounded model never runs two begins under one admission, since no
    /// caller does, so this is where a second one is refused.
    #[test]
    fn one_admission_lets_one_attempt_past_a_stop() {
        let root = temp("stop-admission");
        let ctx = Ctx::for_test(root.clone());
        let monitor = std::sync::Arc::new(ApplyMonitor::new(2, 8));
        let record =
            || JournalRecord::filesystem_attempt("caches", "trash", Path::new("/tmp/uv"), 4);
        ctx.with_apply_monitor(monitor.clone(), || {
            let admission = admit(&ctx).unwrap();
            monitor.request_stop();
            begin(&ctx, record()).unwrap().finish(&ctx, Ok(())).unwrap();
            let error = begin(&ctx, record())
                .err()
                .expect("PV journal-stop/one-admission: one admission let two attempts through");
            assert!(error.downcast_ref::<ApplyStopped>().is_some(), "{error:#}");
            drop(admission);
        });
        assert_eq!((monitor.finished(), monitor.stopped()), (1, 1));
        crate::ops::remove_test_path(root);
    }

    /// Watching an apply changes no byte it journals; only the result's own
    /// timestamp, taken when it finishes, may differ between the two runs.
    #[test]
    fn a_monitor_leaves_the_journal_unchanged() {
        let attempt =
            JournalRecord::filesystem_attempt("caches", "shred", Path::new("/tmp/cache"), 4096);
        let command = JournalRecord::command_attempt(
            "docker",
            "docker",
            &["image".into(), "prune".into()],
            9,
        );
        let journal = |watched: bool| {
            let root = temp(if watched { "monitor-on" } else { "monitor-off" });
            let ctx = Ctx::for_test(root.clone());
            let monitor = std::sync::Arc::new(ApplyMonitor::new(2, 4105));
            let run = || {
                begin(&ctx, attempt.clone())
                    .unwrap()
                    .finish(&ctx, Ok(()))
                    .unwrap();
                let failed: Result<()> = Err(anyhow::anyhow!("docker failed"));
                begin(&ctx, command.clone())
                    .unwrap()
                    .finish(&ctx, failed)
                    .unwrap_err();
            };
            if watched {
                ctx.with_apply_monitor(monitor.clone(), run);
                assert_eq!(monitor.finished(), 2);
                assert_eq!(
                    monitor.bytes_finished(),
                    4096,
                    "only the success counts its bytes"
                );
            } else {
                run();
            }
            let text = std::fs::read_to_string(&ctx.journal_path).unwrap();
            crate::ops::remove_test_path(root);
            text.lines()
                .map(|line| {
                    let mut value: serde_json::Value = serde_json::from_str(line).unwrap();
                    value["ts"] = serde_json::Value::Null;
                    value.to_string()
                })
                .collect::<Vec<_>>()
        };
        let without = journal(false);
        assert_eq!(without.len(), 4);
        assert_eq!(journal(true), without);
    }

    /// A bounded model of the stop protocol, driven through the real `admit`,
    /// `begin` and `finish` against a real journal: every plan of one to three
    /// attempts, with the stop arriving before each step in turn. The stop
    /// comes from another thread, so between any two steps is where it lands.
    mod stop_model {
        use super::*;

        #[derive(Clone, Copy, Debug)]
        enum Attempt {
            Plain,
            Uv,
            /// uv's lock is created, then taking it fails before `begin`.
            UvFails,
        }

        #[derive(Clone, Copy, Debug)]
        enum Order {
            Admitted,
            /// cf7962b's parent: check the stop, write the lock, then `begin`.
            CheckThenWrite,
        }

        #[derive(Clone, Copy, Debug)]
        enum Step {
            Admit,
            CheckStop,
            WriteLock,
            Begin,
            Finish,
            FailPreparation,
        }

        fn steps(attempt: Attempt, order: Order) -> &'static [Step] {
            use Step::*;
            match (attempt, order) {
                (Attempt::Plain, _) => &[Begin, Finish],
                (Attempt::Uv, Order::Admitted) => &[Admit, WriteLock, Begin, Finish],
                (Attempt::Uv, Order::CheckThenWrite) => &[CheckStop, WriteLock, Begin, Finish],
                (Attempt::UvFails, Order::Admitted) => &[Admit, WriteLock, FailPreparation],
                (Attempt::UvFails, Order::CheckThenWrite) => {
                    &[CheckStop, WriteLock, FailPreparation]
                }
            }
        }

        #[derive(Clone, Copy, PartialEq)]
        enum Outcome {
            Done,
            Stopped,
            Failed,
        }

        /// Runs one interleaving; a broken invariant returns its trace.
        fn run(root: &Path, plan: &[Attempt], order: Order, stop_at: usize) -> Option<String> {
            let ctx = Ctx::for_test(root.to_path_buf());
            let monitor = std::sync::Arc::new(ApplyMonitor::new(plan.len(), 0));
            let mut trace = Vec::new();
            let mut step_index = 0;
            let mut outcomes = Vec::new();
            let mut began_after_stop = Vec::new();
            ctx.with_apply_monitor(monitor.clone(), || {
                for (index, &attempt) in plan.iter().enumerate() {
                    let cache = root.join(format!("cache{index}"));
                    let mut admission = None;
                    let mut admitted_before_stop = false;
                    let mut journaled = None;
                    let mut outcome = Outcome::Done;
                    for &step in steps(attempt, order) {
                        if step_index == stop_at {
                            monitor.request_stop();
                            trace.push("STOP".to_owned());
                        }
                        step_index += 1;
                        let refused = match step {
                            Step::Admit => admit(&ctx).map(|granted| {
                                admitted_before_stop = !monitor.stop_requested();
                                admission = Some(granted);
                            }),
                            Step::CheckStop => refuse_if_stopped(&ctx),
                            Step::WriteLock => {
                                std::fs::create_dir_all(&cache).unwrap();
                                std::fs::write(cache.join(".lock"), b"").unwrap();
                                Ok(())
                            }
                            Step::Begin => {
                                let record =
                                    JournalRecord::filesystem_attempt("caches", "trash", &cache, 4);
                                begin(&ctx, record).map(|attempt| {
                                    if monitor.stop_requested() {
                                        began_after_stop.push((index, admitted_before_stop));
                                    }
                                    journaled = Some(attempt);
                                })
                            }
                            Step::Finish => {
                                journaled.take().unwrap().finish(&ctx, Ok(())).unwrap();
                                Ok(())
                            }
                            Step::FailPreparation => {
                                drop(admission.take());
                                outcome = Outcome::Failed;
                                Ok(())
                            }
                        };
                        trace.push(format!("{attempt:?}#{index} {step:?}"));
                        if let Err(error) = refused {
                            assert!(error.downcast_ref::<ApplyStopped>().is_some(), "{error:#}");
                            trace.push("  refused: stopped".to_owned());
                            outcome = Outcome::Stopped;
                            break;
                        }
                    }
                    outcomes.push(outcome);
                }
            });
            let journal = std::fs::read_to_string(&ctx.journal_path).unwrap_or_default();
            let recorded = |index: usize| {
                let target = root.join(format!("cache{index}"));
                journal.lines().any(|line| {
                    let value: serde_json::Value = serde_json::from_str(line).unwrap();
                    value["phase"] == "attempt"
                        && value["target"] == serde_json::json!(target.to_string_lossy())
                })
            };
            let broken =
                |why: String| Some(format!("{why}\n  plan {plan:?}\n  {}", trace.join("\n  ")));
            for (index, &outcome) in outcomes.iter().enumerate() {
                let lock = root.join(format!("cache{index}/.lock")).exists();
                if lock && !recorded(index) && outcome == Outcome::Stopped {
                    return broken(format!(
                        "attempt {index} wrote uv's lock, then was refused as stopped: no journal record"
                    ));
                }
            }
            if let Some((index, _)) = began_after_stop.iter().find(|(_, admitted)| !admitted) {
                return broken(format!(
                    "attempt {index} began after the stop without an admission before it"
                ));
            }
            if began_after_stop.len() > 1 {
                return broken("more than one attempt began after the stop".to_owned());
            }
            let stopped = outcomes.iter().filter(|&&o| o == Outcome::Stopped).count();
            let done = outcomes.iter().filter(|&&o| o == Outcome::Done).count();
            if monitor.stopped() != stopped || monitor.finished() != done {
                return broken(format!(
                    "monitor counted {} stopped and {} finished, the plan saw {stopped} and {done}",
                    monitor.stopped(),
                    monitor.finished()
                ));
            }
            if journal.lines().count() != 2 * done {
                return broken(format!(
                    "{} journal lines for {done} finished attempts",
                    journal.lines().count()
                ));
            }
            None
        }

        fn plans() -> Vec<Vec<Attempt>> {
            let kinds = [Attempt::Plain, Attempt::Uv, Attempt::UvFails];
            let mut plans: Vec<Vec<Attempt>> = kinds.iter().map(|&kind| vec![kind]).collect();
            let mut last = plans.clone();
            for _ in 1..3 {
                last = last
                    .iter()
                    .flat_map(|plan| {
                        kinds
                            .iter()
                            .map(move |&kind| [plan.clone(), vec![kind]].concat())
                    })
                    .collect();
                plans.extend(last.iter().cloned());
            }
            plans
        }

        fn first_violation(name: &str, order: Order) -> (usize, Option<String>) {
            let root = temp(name);
            let mut runs = 0;
            let mut violation = None;
            'plans: for (number, plan) in plans().iter().enumerate() {
                let length: usize = plan.iter().map(|&a| steps(a, order).len()).sum();
                for stop_at in 0..=length {
                    let folder = root.join(format!("{number}-{stop_at}"));
                    std::fs::create_dir_all(&folder).unwrap();
                    runs += 1;
                    violation = run(&folder, plan, order, stop_at);
                    if violation.is_some() {
                        break 'plans;
                    }
                }
            }
            crate::ops::remove_test_path(root);
            (runs, violation)
        }

        /// Replays D-07 (cf7962b): the order before the fix must break the
        /// model, so the model is known to see the bug it guards against.
        #[test]
        fn the_stop_protocol_holds_in_every_bounded_interleaving() {
            let (runs, violation) = first_violation("model-admitted", Order::Admitted);
            if let Some(trace) = violation {
                panic!("PV journal-stop/model: {trace}");
            }
            assert_eq!(
                runs, 345,
                "12 + 63 + 270 interleavings for plans of 1, 2 and 3 attempts"
            );
            let (_, replay) = first_violation("model-check-then-write", Order::CheckThenWrite);
            let trace =
                replay.expect("the pre-cf7962b order passed the model, so it cannot see D-07");
            assert!(
                trace.contains("wrote uv's lock, then was refused as stopped"),
                "{trace}"
            );
            eprintln!("D-07 replayed:\n{trace}");
        }
    }

    /// Live conformance suite binding `formal/JournalWAL.tla` (`J1`–`J3`, `J6`, `J7`)
    /// directly to `begin`, `JournalAttempt::finish`, `rotate_if_needed`,
    /// `read_history`, and `read_complete_history`.
    mod wal_conformance {
        use super::*;
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        fn pair_in_one_generation(generations: &[Vec<JournalRecord>]) -> Option<String> {
            for (generation, records) in generations.iter().enumerate() {
                for (index, record) in records.iter().enumerate() {
                    if record.phase == "result" {
                        let matched = records[..index]
                            .iter()
                            .any(|earlier| earlier.phase == "attempt" && earlier.id == record.id);
                        if !matched {
                            return Some(format!(
                                "generation {generation} contains orphaned result {:?}",
                                record.id
                            ));
                        }
                    }
                }
            }
            None
        }

        fn read_generations(path: &Path) -> Vec<Vec<JournalRecord>> {
            (0..=KEEP_ROTATED)
                .map(|generation| {
                    let file_path = if generation == 0 {
                        path.to_path_buf()
                    } else {
                        rotated_path(path, generation)
                    };
                    std::fs::read_to_string(file_path)
                        .unwrap_or_default()
                        .lines()
                        .filter_map(|line| serde_json::from_str::<JournalRecord>(line).ok())
                        .collect()
                })
                .collect()
        }

        #[test]
        fn j1_j2_j3_j6_j7_conform_to_journal_wal_model() {
            // J1: attempt write faults (ENOSPC partial write and sync failure)
            // refuse before any mutation step can run.
            for fault in [
                WriteFault::PartialWriteEnospc(16),
                WriteFault::SyncDataIoError,
            ] {
                let root = temp("wal-j1");
                let ctx = Ctx::for_test(root.clone());
                let mut mutated = false;
                let record =
                    JournalRecord::filesystem_attempt("caches", "shred", &root.join("item"), 10);
                {
                    let _guard = inject_next_write_fault(fault);
                    let attempt = begin(&ctx, record);
                    assert!(attempt.is_err(), "fault {fault:?} must refuse begin");
                    if attempt.is_ok() {
                        mutated = true;
                    }
                }
                assert!(!mutated, "J1 violated under {fault:?}");
                crate::ops::remove_test_path(root);
            }

            // J2: rotation skips while an attempt is live and keeps the pair
            // intact in `.1` once the attempt finishes.
            let root = temp("wal-j2");
            let path = root.join("journal.jsonl");
            let mut oversized = File::create(&path).unwrap();
            oversized.set_len(MAX_JOURNAL_BYTES + 1).unwrap();
            oversized.seek(SeekFrom::End(0)).unwrap();
            oversized.write_all(b"\n").unwrap();
            drop(oversized);
            let ctx = Ctx {
                journal_path: path.clone(),
                ..Ctx::for_test(root.clone())
            };
            let record =
                JournalRecord::filesystem_attempt("caches", "trash", &root.join("item"), 4);
            let attempt = begin(&ctx, record).unwrap();
            let warnings = rotate_if_needed(&path).unwrap();
            assert!(
                warnings.iter().any(|w| w.contains("already held")),
                "J2: expected rotation skipped while locked, got {warnings:?}"
            );
            attempt.finish(&ctx, Ok(())).unwrap();
            let warnings = rotate_if_needed(&path).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(pair_in_one_generation(&read_generations(&path)), None);
            crate::ops::remove_test_path(root);

            // J3: a concurrent history reader blocks until finish and never
            // sees a live attempt as interrupted; dropping an attempt without
            // finish (crash) IS reported as interrupted.
            let root = temp("wal-j3");
            let path = root.join("journal.jsonl");
            let ctx = Ctx {
                journal_path: path.clone(),
                ..Ctx::for_test(root.clone())
            };
            let record =
                JournalRecord::filesystem_attempt("caches", "trash", &root.join("item"), 4);
            let attempt = begin(&ctx, record).unwrap();

            let (started_tx, started_rx) = mpsc::channel();
            let (done_tx, done_rx) = mpsc::channel();
            let reader_path = path.clone();
            let reader = std::thread::spawn(move || {
                started_tx.send(()).unwrap();
                let history = read_history(&reader_path, 20).unwrap();
                let complete = read_complete_history(&reader_path).unwrap();
                done_tx.send((history, complete)).unwrap();
            });
            started_rx.recv().unwrap();
            assert!(
                done_rx.recv_timeout(Duration::from_millis(120)).is_err(),
                "J3: history reader did not wait on journal.lock"
            );

            attempt.finish(&ctx, Ok(())).unwrap();
            let (history, complete) = done_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            reader.join().unwrap();
            assert!(
                history
                    .entries
                    .iter()
                    .all(|entry| entry.status.as_deref() != Some("interrupted")),
                "J3: live attempt appeared interrupted: {:?}",
                history.entries
            );
            assert!(
                complete
                    .entries
                    .iter()
                    .any(|record| record.status.as_deref() == Some("ok"))
            );

            // Crash control: dropping an attempt without finish DOES surface as interrupted.
            let crash_record =
                JournalRecord::filesystem_attempt("caches", "trash", &root.join("crashed"), 4);
            let crashed = begin(&ctx, crash_record).unwrap();
            drop(crashed);
            let after_crash = read_history(&path, 20).unwrap();
            assert!(
                after_crash
                    .entries
                    .iter()
                    .any(|entry| entry.status.as_deref() == Some("interrupted")),
                "control: dropped attempt must read as interrupted"
            );
            crate::ops::remove_test_path(root);

            // J6 + J7: result write fault preserves Ok(value), records a journal
            // error, leaves a torn tail recovered on the next write, and keeps
            // a clean newline-terminated tail free of blank lines.
            let root = temp("wal-j6-j7");
            let path = root.join("journal.jsonl");
            let ctx = Ctx {
                journal_path: path.clone(),
                ..Ctx::for_test(root.clone())
            };
            let first =
                JournalRecord::filesystem_attempt("caches", "shred", &root.join("first"), 4);
            let attempt = begin(&ctx, first).unwrap();
            let preserved = {
                let _guard = inject_next_write_fault(WriteFault::PartialWriteEnospc(12));
                attempt.finish(&ctx, Ok("deleted"))
            };
            assert_eq!(preserved.unwrap(), "deleted");
            assert!(
                ctx.take_journal_errors()
                    .iter()
                    .any(|error| error.contains("journal result could not be written"))
            );
            let next =
                JournalRecord::filesystem_attempt("caches", "shred", &root.join("second"), 4);
            let second = begin(&ctx, next).unwrap();
            second.finish(&ctx, Ok(())).unwrap();
            let contents = std::fs::read_to_string(&path).unwrap();
            let lines: Vec<&str> = contents.lines().collect();
            assert_eq!(
                lines.len(),
                4,
                "torn result + newline + attempt + result: {contents:?}"
            );
            assert!(serde_json::from_str::<JournalRecord>(lines[2]).is_ok());
            assert!(serde_json::from_str::<JournalRecord>(lines[3]).is_ok());
            crate::ops::remove_test_path(root);

            // Negative control (JournalWAL_MutantEarlyUnlock): dropping the
            // rotation lock before writing the result allows rotation to split
            // an attempt/result pair across generations, which our checker catches.
            let root = temp("wal-mutant-early-unlock");
            let path = root.join("journal.jsonl");
            let mut oversized = File::create(&path).unwrap();
            oversized.set_len(MAX_JOURNAL_BYTES + 1).unwrap();
            oversized.seek(SeekFrom::End(0)).unwrap();
            oversized.write_all(b"\n").unwrap();
            drop(oversized);
            let ctx = Ctx {
                journal_path: path.clone(),
                ..Ctx::for_test(root.clone())
            };
            let started = Instant::now();
            let mut attempt = begin(
                &ctx,
                JournalRecord::filesystem_attempt("caches", "trash", &root.join("split"), 4),
            )
            .unwrap();
            let split_record = JournalRecord::result(&attempt.record, &Ok::<(), anyhow::Error>(()));
            drop(attempt.rotation_lock);
            // Re-open location after dropping lock to simulate an unlocked writer.
            let warnings = rotate_if_needed(&path).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            attempt.location = JournalLocation::open(&path, ParentMode::Create)
                .unwrap()
                .unwrap();
            append_at(&attempt.location, &split_record).unwrap();
            let split = pair_in_one_generation(&read_generations(&path));
            assert!(
                split.is_some(),
                "negative control failed: early unlock did not split pair within {:?}",
                started.elapsed()
            );
            crate::ops::remove_test_path(root);
        }
    }
}
