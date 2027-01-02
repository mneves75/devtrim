//! What deleting a file frees on APFS.
//!
//! `st_blocks` counts every block a file uses, including the blocks it shares
//! with its APFS clones (`clonefile(2)`, `cp -c`, Finder's Duplicate, pnpm's
//! store links), so a tree of clones measures as if each held its own copy.
//! APFS reports the part that is the file's alone as
//! `ATTR_CMNEXT_PRIVATESIZE`: "the number of bytes that are not trapped inside
//! a clone or snapshot, and which would be freed immediately if the file were
//! deleted" (getattrlist(2)). This crate reads it through `getattrlist(2)`,
//! batches whole directories through `getattrlistbulk(2)`, counts APFS volume
//! snapshots through `fs_snapshot_list(2)`, inspects volume case-sensitivity
//! capabilities through `getattrlist(2)`, inspects open file-descriptor ACLs
//! through `acl_get_fd_np(3)` — the only `unsafe` FFI calls in devtrim — and
//! names the volume holding a file (`statfs(2)`), so the caller uses the
//! private size only where it is true.

#![deny(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "test assertions fail by panicking"
    )
)]

use std::ffi::OsStr;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// One regular file's blocks, as APFS accounts for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileBlocks {
    /// Every byte allocated to the file (`ATTR_FILE_ALLOCSIZE`), shared or not.
    pub allocated: u64,
    /// The bytes deleting this file frees now (`ATTR_CMNEXT_PRIVATESIZE`).
    pub private: u64,
}

/// Entry type reported by [`visit_dir_bulk`] and [`visit_dir_names`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
    Other,
}

/// Reusable 64 KiB scratch buffer for [`visit_dir_bulk`] and [`visit_dir_names`].
#[derive(Debug)]
pub struct BulkBuffer(Vec<u8>);

impl BulkBuffer {
    /// Allocates one reusable 64 KiB buffer for batched `getattrlistbulk(2)` reads.
    pub fn new() -> Self {
        Self(vec![0u8; BULK_BUFFER_SIZE])
    }
}

impl Default for BulkBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Attribute set requested per entry during [`visit_dir_bulk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkMode {
    /// Common metadata, timestamps, flags, link count, allocated bytes, and APFS private bytes.
    Full,
    /// Identity, link count, and allocated bytes without timestamps, flags, or APFS private bytes.
    SizeOnly,
    /// Common metadata, timestamps, link count, and allocated bytes without flags or APFS private bytes.
    StatsNoPrivate,
    /// [`BulkMode::Full`]'s metadata, with APFS's per-file sharing flag
    /// (`ATTR_CMNEXT_EXT_FLAGS`) in place of its private size, which costs the
    /// kernel about twice as much to compute. A file whose `EF_MAY_SHARE_BLOCKS`
    /// is clear shares no block with another file, so every block of its data
    /// fork (`ATTR_FILE_DATAALLOCSIZE`) is its own: that is its private size,
    /// which counts the data fork alone. Any other regular, uncompressed file
    /// is marked [`BulkEntryRef::private_unknown`] for the caller to read in
    /// [`BulkMode::Full`].
    Unshared,
}

/// One directory entry yielded by [`visit_dir_bulk`], borrowing `name` from the caller's [`BulkBuffer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BulkEntryRef<'a> {
    pub name: &'a OsStr,
    pub kind: EntryKind,
    pub dev: u64,
    pub ino: u64,
    pub nlink: u32,
    pub allocated: u64,
    /// APFS private bytes for an uncompressed regular file in [`BulkMode::Full`],
    /// or in [`BulkMode::Unshared`] for one that shares no block, or `None`
    /// when APFS withholds it or [`BulkMode`] did not request it.
    pub private: Option<u64>,
    /// True only in [`BulkMode::Unshared`], for an uncompressed regular file
    /// whose private size this read could not establish (it may share blocks,
    /// or APFS returned no sharing flag): [`BulkMode::Full`] reads it.
    pub private_unknown: bool,
    pub modified: Option<SystemTime>,
    /// True when a directory entry is a filesystem mount point or autofs trigger
    /// (`DIR_MNTSTATUS_MNTPOINT | DIR_MNTSTATUS_TRIGGER`). `getattrlistbulk(2)`
    /// reports the underlying filesystem's `dev_t` on mount points, so callers
    /// enforcing a single-device boundary must check this flag before descending.
    pub mountpoint: bool,
    /// Number of entries in a directory excluding `.` and `..` (`ATTR_DIR_ENTRYCOUNT`),
    /// when returned by the filesystem.
    pub dir_entry_count: Option<u32>,
    /// True only when the entry is an accessible (`R_OK | X_OK`), empty
    /// (`dir_entry_count == Some(0)`), non-mountpoint, non-firmlink
    /// (`SF_FIRMLINK`) directory; callers still check `entry.dev == parent_dev`
    /// before skipping descent. Unreadable or ACL-denied empty directories
    /// leave this `false` so callers still open them and surface `EACCES`.
    pub can_skip_empty: bool,
}

/// One directory entry yielded by [`visit_dir_names`], borrowing `name` from the caller's [`BulkBuffer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameEntryRef<'a> {
    pub name: &'a OsStr,
    pub kind: EntryKind,
    pub dev: u64,
    /// True when a directory entry is a filesystem mount point or autofs trigger.
    pub mountpoint: bool,
    /// Number of entries in a directory excluding `.` and `..` (`ATTR_DIR_ENTRYCOUNT`),
    /// when returned by the filesystem.
    pub dir_entry_count: Option<u32>,
    /// True only when the entry is an accessible (`R_OK | X_OK`), empty
    /// (`dir_entry_count == Some(0)`), non-mountpoint, non-firmlink
    /// (`SF_FIRMLINK`) directory; callers still check `entry.dev == parent_dev`
    /// before skipping descent.
    pub can_skip_empty: bool,
}

/// Why [`visit_dir_bulk`] or [`visit_dir_names`] could not read a directory.
#[derive(Debug)]
pub enum BulkError {
    /// The platform or filesystem does not support `getattrlistbulk(2)` for
    /// this attribute set; callers should fall back to `readdir` + `lstat`.
    Unsupported,
    /// A real filesystem error (e.g. `EACCES`, `EIO`) that callers must
    /// surface rather than silently dropping.
    Io(std::io::Error),
}

/// Why [`visit_dir_bulk`] stopped early.
#[derive(Debug)]
pub enum BulkVisitError<E> {
    Bulk(BulkError),
    Visitor(E),
}

/// Reads the blocks of the regular file at `path` without following a link.
/// `dev` and `ino` are what the caller's `lstat` returned for it; a different
/// answer means the path changed in between, and the caller keeps its
/// `st_blocks` measure.
///
/// The private size is true only on APFS and only on a volume without
/// snapshots: another file system can still mark it returned (HFS+ answers 0
/// for every file), and a snapshot holds blocks the private size leaves out.
/// The caller checks both first (`volume`).
///
/// `None` when the call fails, the object is not a regular file, or the file
/// is compressed (APFS leaves compressed data out of the private size), and
/// always off macOS.
pub fn file_blocks(path: &Path, dev: u64, ino: u64) -> Option<FileBlocks> {
    #[cfg(target_os = "macos")]
    {
        let parsed = parse(&read_attributes(path)?)?;
        (parsed.dev == dev && parsed.ino == ino).then_some(parsed.blocks)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, dev, ino);
        None
    }
}

/// Visits every entry of `directory` in batched `getattrlistbulk(2)` calls
/// without following symlinks, borrowing entry names from `buffer` with no
/// per-entry heap allocation.
pub fn visit_dir_bulk<E>(
    directory: &Path,
    mode: BulkMode,
    buffer: &mut BulkBuffer,
    visit: impl FnMut(BulkEntryRef<'_>) -> Result<(), E>,
) -> Result<(), BulkVisitError<E>> {
    let layout = match mode {
        BulkMode::Full => BulkLayout::Full,
        BulkMode::SizeOnly => BulkLayout::SizeOnly,
        BulkMode::StatsNoPrivate => BulkLayout::StatsNoPrivate,
        BulkMode::Unshared => BulkLayout::Unshared,
    };
    visit_dir_bulk_layout(directory, layout, buffer, visit)
}

/// Visits every entry name, type, and device of `directory` in batched
/// `getattrlistbulk(2)` calls without following symlinks, omitting file sizes,
/// timestamps, flags, and private sizes.
pub fn visit_dir_names(
    directory: &Path,
    buffer: &mut BulkBuffer,
    mut visit: impl FnMut(NameEntryRef<'_>),
) -> Result<(), BulkError> {
    match visit_dir_bulk_layout(directory, BulkLayout::Names, buffer, |entry| {
        visit(NameEntryRef {
            name: entry.name,
            kind: entry.kind,
            dev: entry.dev,
            mountpoint: entry.mountpoint,
            dir_entry_count: entry.dir_entry_count,
            can_skip_empty: entry.can_skip_empty,
        });
        Ok::<(), std::convert::Infallible>(())
    }) {
        Ok(()) => Ok(()),
        Err(BulkVisitError::Bulk(error)) => Err(error),
        Err(BulkVisitError::Visitor(never)) => match never {},
    }
}

/// The mounted volume holding a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// `statfs(2)` names its file system `apfs`.
    pub apfs: bool,
    /// Its mount point (`f_mntonname`), an absolute path.
    pub mount: std::path::PathBuf,
}

/// The volume holding `path`, which must be on device `dev`. `statfs` follows
/// a link, so its answer counts only when the mount point it names is itself
/// on `dev`; otherwise, and off macOS, `None`.
pub fn volume(path: &Path, dev: u64) -> Option<Volume> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::MetadataExt;

        let statfs = rustix::fs::statfs(path).ok()?;
        let mount = c_string(&statfs.f_mntonname)?;
        let mount = Path::new(std::ffi::OsStr::from_bytes(&mount));
        let on_device = mount.is_absolute() && std::fs::symlink_metadata(mount).ok()?.dev() == dev;
        on_device.then(|| Volume {
            apfs: c_string(&statfs.f_fstypename).is_some_and(|name| name == b"apfs"),
            mount: mount.to_path_buf(),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, dev);
        None
    }
}

/// Counts APFS snapshots on the mounted volume at `mount`, verified to belong
/// to `expected_dev`, using `fs_snapshot_list(2)` directly instead of spawning
/// `diskutil`. Returns `None` off macOS, when `mount` is not absolute, when
/// its open descriptor's device does not match `expected_dev`, or on any
/// kernel or parse error so callers fall back fail-closed.
pub fn volume_snapshot_count(mount: &Path, expected_dev: u64) -> Option<usize> {
    #[cfg(target_os = "macos")]
    {
        volume_snapshot_count_macos(mount, expected_dev)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (mount, expected_dev);
        None
    }
}

/// Probes whether `dir` (following a symlink at `dir`, matching `read_dir`)
/// contains an entry with exact name `name` (without following a symlink at
/// `name`) while opening `dir` once with `O_RDONLY | O_DIRECTORY | O_CLOEXEC`.
///
/// - Returns `Some(true)` when `fstatat(dirfd, name, AT_SYMLINK_NOFOLLOW)`
///   finds the entry in that exact open directory.
/// - Returns `Some(false)` when `fstatat` returns `ENOENT` AND
///   `fgetattrlist(dirfd, ATTR_VOL_INFO | ATTR_VOL_CAPABILITIES)` on the **same
///   open descriptor** confirms `VOL_CAP_FMT_CASE_SENSITIVE` is valid and clear,
///   so no ASCII-case variant exists in that directory without a TOCTOU window
///   between lookup and capability inspection.
/// - Returns `None` off macOS, on execute-only (`0o111`) or unreadable
///   directories, on case-sensitive volumes, or on any unexpected error so
///   callers fall back to `symlink_metadata` / `read_dir` and preserve exact
///   permission and type errors.
pub fn dir_entry_present_or_case_insensitive_absent(dir: &Path, name: &str) -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        probe_dir_entry_case_insensitive_macos(dir, name)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (dir, name);
        None
    }
}

/// Exposes `parse_volume_case_insensitive` for the workspace fuzz target.
#[doc(hidden)]
pub fn parse_volume_case_insensitive_bytes(buffer: &[u8]) -> Option<bool> {
    parse_volume_case_insensitive(buffer)
}

/// Exposes `count_snapshot_batch` for the workspace fuzz target.
#[doc(hidden)]
pub fn count_snapshot_batch_bytes(buffer: &[u8], expected: usize) -> Option<usize> {
    count_snapshot_batch(buffer, expected)
}

/// The bytes of a NUL-terminated `c_char` array, `None` without the NUL.
#[cfg(target_os = "macos")]
fn c_string(chars: &[std::ffi::c_char]) -> Option<Vec<u8>> {
    let end = chars.iter().position(|&char| char == 0)?;
    Some(
        chars[..end]
            .iter()
            .map(|&char| char.to_ne_bytes()[0])
            .collect(),
    )
}

// Constants from the macOS SDK's <sys/attr.h>, <sys/stat.h> and <sys/vnode.h>
// (checked against MacOSX27 SDK and libc 0.2.191; libc lacks ATTR_CMN_ERROR and VREG/VDIR).
// Declared here so `parse` and `parse_bulk_batch` build and test on every target.
const ATTR_BIT_MAP_COUNT: u16 = 5;
const ATTR_CMN_NAME: u32 = 0x0000_0001;
const ATTR_CMN_DEVID: u32 = 0x0000_0002;
const ATTR_CMN_OBJTYPE: u32 = 0x0000_0008;
const ATTR_CMN_MODTIME: u32 = 0x0000_0400;
const ATTR_CMN_FLAGS: u32 = 0x0004_0000;
const ATTR_CMN_USERACCESS: u32 = 0x0020_0000;
const ATTR_CMN_FILEID: u32 = 0x0200_0000;
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
const ATTR_VOL_CAPABILITIES: u32 = 0x0002_0000;
const ATTR_VOL_INFO: u32 = 0x8000_0000;
const VOL_CAP_FMT_CASE_SENSITIVE: u32 = 0x0000_0100;
const ATTR_DIR_ENTRYCOUNT: u32 = 0x0000_0002;
const ATTR_DIR_MOUNTSTATUS: u32 = 0x0000_0004;
const DIR_MNTSTATUS_MNTPOINT: u32 = 0x0000_0001;
const DIR_MNTSTATUS_TRIGGER: u32 = 0x0000_0002;
const USERACCESS_X_OK: u32 = 0x0000_0001;
const USERACCESS_R_OK: u32 = 0x0000_0004;
const ATTR_FILE_LINKCOUNT: u32 = 0x0000_0001;
const ATTR_FILE_ALLOCSIZE: u32 = 0x0000_0004;
const ATTR_FILE_DATAALLOCSIZE: u32 = 0x0000_0400;
const ATTR_CMNEXT_PRIVATESIZE: u32 = 0x0000_0008;
const ATTR_CMNEXT_EXT_FLAGS: u32 = 0x0000_0200;
/// `EF_MAY_SHARE_BLOCKS` in `<sys/stat.h>`: the file may share blocks with another file.
const EF_MAY_SHARE_BLOCKS: u64 = 0x0000_0001;
const FSOPT_NOFOLLOW: u32 = 0x0000_0001;
const FSOPT_PACK_INVAL_ATTRS: u32 = 0x0000_0008;
const FSOPT_ATTR_CMN_EXTENDED: u32 = 0x0000_0020;
/// `VREG` and `VDIR` in `enum vtype`.
const VREG: u32 = 1;
const VDIR: u32 = 2;
const UF_COMPRESSED: u32 = 0x0000_0020;
const SF_FIRMLINK: u32 = 0x0080_0000;
/// `SF_DATALESS` in `<sys/stat.h>`: File Provider / dataless placeholder whose
/// children may not yet be enumerated.
const SF_DATALESS: u32 = 0x4000_0000;

const COMMON: u32 = ATTR_CMN_DEVID | ATTR_CMN_OBJTYPE | ATTR_CMN_FLAGS | ATTR_CMN_FILEID;
const FILE: u32 = ATTR_FILE_LINKCOUNT | ATTR_FILE_ALLOCSIZE;
const FILE_UNSHARED: u32 = FILE | ATTR_FILE_DATAALLOCSIZE;
/// With `FSOPT_ATTR_CMN_EXTENDED` the fork group is read as extended common
/// attributes.
const EXTENDED: u32 = ATTR_CMNEXT_PRIVATESIZE;
/// `FSOPT_PACK_INVAL_ATTRS` gives every requested attribute its slot, so the
/// layout below is fixed and the returned bitmaps say which slots hold values.
#[cfg(target_os = "macos")]
const OPTIONS: u32 = FSOPT_NOFOLLOW | FSOPT_PACK_INVAL_ATTRS | FSOPT_ATTR_CMN_EXTENDED;

// Single-file `getattrlist` buffer layout: a u32 length, the returned
// `attribute_set_t` (common, vol, dir, file, fork), then each value in group
// and bit order, each aligned to 4 bytes, 64-bit values included.
const RETURNED_COMMON: usize = 4;
const RETURNED_VOL: usize = 8;
const RETURNED_DIR: usize = 12;
const RETURNED_FILE: usize = 16;
const RETURNED_EXTENDED: usize = 20;
const VOL_CAPS_FORMAT_CAPS: usize = 24;
const VOL_CAPS_FORMAT_VALID: usize = 40;
const VOL_CAPS_END: usize = 56;
const SNAPSHOT_HEADER_END: usize = 24;
const SNAPSHOT_BUFFER_SIZE: usize = 16 * 1024;
const DEVID: usize = 24; // dev_t (i32)
const OBJTYPE: usize = 28; // fsobj_type_t (u32)
const FLAGS: usize = 32; // u32
const FILEID: usize = 36; // u64
// LINKCOUNT (u32) at 44 is requested to keep the reference layout and unused.
const ALLOCSIZE: usize = 48; // off_t
const PRIVATESIZE: usize = 56; // off_t
const END: usize = 64;
const BUFFER_SIZE: usize = 128;

// Batched `getattrlistbulk` record layouts (with `FSOPT_PACK_INVAL_ATTRS`,
// and `FSOPT_ATTR_CMN_EXTENDED` for `Full`). `ATTR_CMN_ERROR` immediately
// follows `ATTR_CMN_RETURNED_ATTRS` per `getattrlistbulk(2)`; the remaining
// fixed slots appear in strict bit order within each group, aligned to 4 bytes,
// followed by variable-length name bytes. `fileattr` (and `forkattr` in `Full`)
// is packed only for regular files (`VREG`).
const BULK_COMMON: u32 = ATTR_CMN_NAME
    | ATTR_CMN_DEVID
    | ATTR_CMN_OBJTYPE
    | ATTR_CMN_MODTIME
    | ATTR_CMN_FLAGS
    | ATTR_CMN_USERACCESS
    | ATTR_CMN_FILEID
    | ATTR_CMN_ERROR;
const BULK_COMMON_STATS_NO_PRIVATE: u32 = BULK_COMMON;
const BULK_COMMON_SIZE_ONLY: u32 = ATTR_CMN_NAME
    | ATTR_CMN_DEVID
    | ATTR_CMN_OBJTYPE
    | ATTR_CMN_FLAGS
    | ATTR_CMN_USERACCESS
    | ATTR_CMN_FILEID
    | ATTR_CMN_ERROR;
const BULK_COMMON_NAMES: u32 = ATTR_CMN_NAME
    | ATTR_CMN_DEVID
    | ATTR_CMN_OBJTYPE
    | ATTR_CMN_FLAGS
    | ATTR_CMN_USERACCESS
    | ATTR_CMN_ERROR;

const BULK_ERROR: usize = 24; // u32 (immediately after ATTR_CMN_RETURNED_ATTRS)
const BULK_NAME_REF: usize = 28; // attrreference_t (i32 offset, u32 length)
const BULK_DEVID: usize = 36; // dev_t (i32)
const BULK_OBJTYPE: usize = 40; // fsobj_type_t (u32)

// Full and StatsNoPrivate common layout offsets
const BULK_MODTIME_SEC: usize = 44; // timespec.tv_sec (i64 on 64-bit Darwin)
const BULK_FLAGS: usize = 60; // u32
const BULK_USERACCESS: usize = 64; // u32
const BULK_FILEID: usize = 68; // u64
const BULK_COMMON_END: usize = 76;
const BULK_LINKCOUNT: usize = 76; // u32
const BULK_ALLOCSIZE: usize = 80; // off_t (i64)
const BULK_PRIVATESIZE: usize = 88; // off_t (i64)
const BULK_FILE_END: usize = 96;

// Unshared layout offsets (Full's common slots; DATAALLOCSIZE and EXT_FLAGS
// in place of PRIVATESIZE)
const UNSHARED_DATAALLOCSIZE: usize = 88; // off_t (i64)
const UNSHARED_EXT_FLAGS: usize = 96; // u64
const UNSHARED_FILE_END: usize = 104;

// StatsNoPrivate layout offsets (Full's common slots; drops PRIVATESIZE)
const STATS_NO_PRIVATE_FILEID: usize = BULK_FILEID;
const STATS_NO_PRIVATE_COMMON_END: usize = BULK_COMMON_END;
const STATS_NO_PRIVATE_LINKCOUNT: usize = BULK_LINKCOUNT;
const STATS_NO_PRIVATE_ALLOCSIZE: usize = BULK_ALLOCSIZE;
const STATS_NO_PRIVATE_FILE_END: usize = 88;

// SizeOnly layout offsets (drops MODTIME and PRIVATESIZE)
const SIZE_ONLY_FLAGS: usize = 44; // u32
const SIZE_ONLY_USERACCESS: usize = 48; // u32
const SIZE_ONLY_FILEID: usize = 52; // u64
const SIZE_ONLY_COMMON_END: usize = 60;
const SIZE_ONLY_LINKCOUNT: usize = 60; // u32
const SIZE_ONLY_ALLOCSIZE: usize = 64; // off_t (i64)
const SIZE_ONLY_FILE_END: usize = 72;

// Names layout offsets (drops MODTIME, FILEID, fileattr, and PRIVATESIZE)
const NAMES_FLAGS: usize = 44; // u32
const NAMES_USERACCESS: usize = 48; // u32
const NAMES_COMMON_END: usize = 52;

const DIR_ENTRYCOUNT_OFFSET: usize = 0; // u32 after common_end
const DIR_MOUNTSTATUS_OFFSET: usize = 4; // u32 after common_end
const DIR_ATTRS_LEN: usize = 8;

const BULK_BUFFER_SIZE: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BulkLayout {
    Full,
    SizeOnly,
    StatsNoPrivate,
    Unshared,
    Names,
}

struct LayoutSpec {
    file_attr: u32,
    required_common: u32,
    common_end: usize,
    file_end: usize,
    modtime_offset: Option<usize>,
    flags_offset: Option<usize>,
    useraccess_offset: Option<usize>,
    fileid_offset: Option<usize>,
    linkcount_offset: Option<usize>,
    allocsize_offset: Option<usize>,
    privatesize_offset: Option<usize>,
    data_allocsize_offset: Option<usize>,
    ext_flags_offset: Option<usize>,
}

const FULL_SPEC: LayoutSpec = LayoutSpec {
    file_attr: FILE,
    required_common: ATTR_CMN_NAME
        | ATTR_CMN_DEVID
        | ATTR_CMN_OBJTYPE
        | ATTR_CMN_FLAGS
        | ATTR_CMN_FILEID,
    common_end: BULK_COMMON_END,
    file_end: BULK_FILE_END,
    modtime_offset: Some(BULK_MODTIME_SEC),
    flags_offset: Some(BULK_FLAGS),
    useraccess_offset: Some(BULK_USERACCESS),
    fileid_offset: Some(BULK_FILEID),
    linkcount_offset: Some(BULK_LINKCOUNT),
    allocsize_offset: Some(BULK_ALLOCSIZE),
    privatesize_offset: Some(BULK_PRIVATESIZE),
    data_allocsize_offset: None,
    ext_flags_offset: None,
};

const STATS_NO_PRIVATE_SPEC: LayoutSpec = LayoutSpec {
    file_attr: FILE,
    required_common: ATTR_CMN_NAME | ATTR_CMN_DEVID | ATTR_CMN_OBJTYPE | ATTR_CMN_FILEID,
    common_end: STATS_NO_PRIVATE_COMMON_END,
    file_end: STATS_NO_PRIVATE_FILE_END,
    modtime_offset: Some(BULK_MODTIME_SEC),
    flags_offset: Some(BULK_FLAGS),
    useraccess_offset: Some(BULK_USERACCESS),
    fileid_offset: Some(STATS_NO_PRIVATE_FILEID),
    linkcount_offset: Some(STATS_NO_PRIVATE_LINKCOUNT),
    allocsize_offset: Some(STATS_NO_PRIVATE_ALLOCSIZE),
    privatesize_offset: None,
    data_allocsize_offset: None,
    ext_flags_offset: None,
};

const SIZE_ONLY_SPEC: LayoutSpec = LayoutSpec {
    file_attr: FILE,
    required_common: ATTR_CMN_NAME | ATTR_CMN_DEVID | ATTR_CMN_OBJTYPE | ATTR_CMN_FILEID,
    common_end: SIZE_ONLY_COMMON_END,
    file_end: SIZE_ONLY_FILE_END,
    modtime_offset: None,
    flags_offset: Some(SIZE_ONLY_FLAGS),
    useraccess_offset: Some(SIZE_ONLY_USERACCESS),
    fileid_offset: Some(SIZE_ONLY_FILEID),
    linkcount_offset: Some(SIZE_ONLY_LINKCOUNT),
    allocsize_offset: Some(SIZE_ONLY_ALLOCSIZE),
    privatesize_offset: None,
    data_allocsize_offset: None,
    ext_flags_offset: None,
};

const UNSHARED_SPEC: LayoutSpec = LayoutSpec {
    file_attr: FILE_UNSHARED,
    required_common: FULL_SPEC.required_common,
    common_end: BULK_COMMON_END,
    file_end: UNSHARED_FILE_END,
    modtime_offset: Some(BULK_MODTIME_SEC),
    flags_offset: Some(BULK_FLAGS),
    useraccess_offset: Some(BULK_USERACCESS),
    fileid_offset: Some(BULK_FILEID),
    linkcount_offset: Some(BULK_LINKCOUNT),
    allocsize_offset: Some(BULK_ALLOCSIZE),
    privatesize_offset: None,
    data_allocsize_offset: Some(UNSHARED_DATAALLOCSIZE),
    ext_flags_offset: Some(UNSHARED_EXT_FLAGS),
};

const NAMES_SPEC: LayoutSpec = LayoutSpec {
    file_attr: 0,
    required_common: ATTR_CMN_NAME | ATTR_CMN_DEVID | ATTR_CMN_OBJTYPE,
    common_end: NAMES_COMMON_END,
    file_end: NAMES_COMMON_END,
    modtime_offset: None,
    flags_offset: Some(NAMES_FLAGS),
    useraccess_offset: Some(NAMES_USERACCESS),
    fileid_offset: None,
    linkcount_offset: None,
    allocsize_offset: None,
    privatesize_offset: None,
    data_allocsize_offset: None,
    ext_flags_offset: None,
};

impl BulkLayout {
    const fn spec(self) -> &'static LayoutSpec {
        match self {
            Self::Full => &FULL_SPEC,
            Self::SizeOnly => &SIZE_ONLY_SPEC,
            Self::StatsNoPrivate => &STATS_NO_PRIVATE_SPEC,
            Self::Unshared => &UNSHARED_SPEC,
            Self::Names => &NAMES_SPEC,
        }
    }

    #[cfg(target_os = "macos")]
    const fn request(self) -> (libc::attrlist, u64) {
        let (commonattr, fileattr, forkattr, options) = match self {
            Self::Full => (
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON,
                FILE,
                EXTENDED,
                (FSOPT_PACK_INVAL_ATTRS | FSOPT_ATTR_CMN_EXTENDED) as u64,
            ),
            Self::Unshared => (
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON,
                FILE_UNSHARED,
                ATTR_CMNEXT_EXT_FLAGS,
                (FSOPT_PACK_INVAL_ATTRS | FSOPT_ATTR_CMN_EXTENDED) as u64,
            ),
            Self::StatsNoPrivate => (
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_STATS_NO_PRIVATE,
                FILE,
                0,
                FSOPT_PACK_INVAL_ATTRS as u64,
            ),
            Self::SizeOnly => (
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_SIZE_ONLY,
                FILE,
                0,
                FSOPT_PACK_INVAL_ATTRS as u64,
            ),
            Self::Names => (
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_NAMES,
                0,
                0,
                FSOPT_PACK_INVAL_ATTRS as u64,
            ),
        };
        (
            libc::attrlist {
                bitmapcount: ATTR_BIT_MAP_COUNT,
                reserved: 0,
                commonattr,
                volattr: 0,
                dirattr: ATTR_DIR_ENTRYCOUNT | ATTR_DIR_MOUNTSTATUS,
                fileattr,
                forkattr,
            },
            options,
        )
    }
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "getattrlist(2) has no safe wrapper; isolated inside apfs-size"
)]
fn read_attributes(path: &Path) -> Option<[u8; BUFFER_SIZE]> {
    use std::os::unix::ffi::OsStrExt;

    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut request = libc::attrlist {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: ATTR_CMN_RETURNED_ATTRS | COMMON,
        volattr: 0,
        dirattr: 0,
        fileattr: FILE,
        forkattr: EXTENDED,
    };
    let mut buffer = [0u8; BUFFER_SIZE];
    // SAFETY: `path` is a NUL-terminated string that outlives the call;
    // `request` is a valid, initialized `struct attrlist`; `buffer` is writable
    // for exactly the length passed, and the kernel writes at most that many
    // bytes. The call reads attributes only and keeps no pointer after it
    // returns.
    let status = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut request).cast(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            OPTIONS,
        )
    };
    (status == 0).then_some(buffer)
}

#[cfg(not(target_os = "macos"))]
fn visit_dir_bulk_layout<E>(
    directory: &Path,
    layout: BulkLayout,
    buffer: &mut BulkBuffer,
    visit: impl FnMut(BulkEntryRef<'_>) -> Result<(), E>,
) -> Result<(), BulkVisitError<E>> {
    let _ = (directory, layout, &buffer.0, visit);
    Err(BulkVisitError::Bulk(BulkError::Unsupported))
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "getattrlistbulk(2) has no safe wrapper; isolated inside apfs-size"
)]
fn visit_dir_bulk_layout<E>(
    directory: &Path,
    layout: BulkLayout,
    buffer: &mut BulkBuffer,
    mut visit: impl FnMut(BulkEntryRef<'_>) -> Result<(), E>,
) -> Result<(), BulkVisitError<E>> {
    use rustix::fs::{Mode, OFlags, open};
    use std::os::fd::AsRawFd;

    let handle = open(
        directory,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|errno| {
        BulkVisitError::Bulk(BulkError::Io(std::io::Error::from_raw_os_error(
            errno.raw_os_error(),
        )))
    })?;

    let (mut request, options) = layout.request();
    loop {
        // SAFETY: `handle` is an open directory fd that outlives the call;
        // `request` is a valid initialized `struct attrlist`; `buffer.0` is
        // writable for `buffer.0.len()` bytes and the kernel writes at most that
        // many bytes. The call reads directory metadata only and retains no
        // pointer after it returns.
        let count = unsafe {
            libc::getattrlistbulk(
                handle.as_raw_fd(),
                (&raw mut request).cast(),
                buffer.0.as_mut_ptr().cast(),
                buffer.0.len(),
                options,
            )
        };
        if count == 0 {
            return Ok(());
        }
        if count < 0 {
            let error = std::io::Error::last_os_error();
            match error.raw_os_error() {
                Some(libc::EINTR) => continue,
                Some(libc::ENOTSUP | libc::EOPNOTSUPP | libc::EINVAL | libc::ENOSYS) => {
                    return Err(BulkVisitError::Bulk(BulkError::Unsupported));
                }
                _ => return Err(BulkVisitError::Bulk(BulkError::Io(error))),
            }
        }
        let expected =
            usize::try_from(count).map_err(|_| BulkVisitError::Bulk(BulkError::Unsupported))?;
        parse_bulk_batch_with_layout(&buffer.0, expected, layout, &mut visit)?;
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Parsed {
    dev: u64,
    ino: u64,
    blocks: FileBlocks,
}

fn bytes<const N: usize>(buffer: &[u8], offset: usize) -> Option<[u8; N]> {
    buffer.get(offset..offset.checked_add(N)?)?.try_into().ok()
}

fn u32_at(buffer: &[u8], offset: usize) -> Option<u32> {
    bytes(buffer, offset).map(u32::from_ne_bytes)
}

fn i32_at(buffer: &[u8], offset: usize) -> Option<i32> {
    bytes(buffer, offset).map(i32::from_ne_bytes)
}

fn u64_at(buffer: &[u8], offset: usize) -> Option<u64> {
    bytes(buffer, offset).map(u64::from_ne_bytes)
}

fn i64_at(buffer: &[u8], offset: usize) -> Option<i64> {
    bytes(buffer, offset).map(i64::from_ne_bytes)
}

fn size_at(buffer: &[u8], offset: usize) -> Option<u64> {
    i64_at(buffer, offset).and_then(|size| u64::try_from(size).ok())
}

fn system_time_from_timespec(seconds: i64, nanoseconds: i64) -> Option<SystemTime> {
    let nanos = u32::try_from(nanoseconds)
        .ok()
        .filter(|&ns| ns < 1_000_000_000)?;
    if seconds >= 0 {
        UNIX_EPOCH.checked_add(Duration::new(seconds as u64, nanos))
    } else if nanos == 0 {
        UNIX_EPOCH.checked_sub(Duration::new(seconds.unsigned_abs(), 0))
    } else {
        // Negative `tv_sec` with positive `tv_nsec`: `-1s + 200ms = -0.8s`.
        let whole_before = seconds.unsigned_abs().checked_sub(1)?;
        let nanos_before = 1_000_000_000u32.checked_sub(nanos)?;
        UNIX_EPOCH.checked_sub(Duration::new(whole_before, nanos_before))
    }
}

#[cfg(unix)]
fn os_str_from_bytes(raw: &[u8]) -> Result<&OsStr, BulkError> {
    use std::os::unix::ffi::OsStrExt;
    Ok(OsStr::from_bytes(raw))
}

#[cfg(not(unix))]
fn os_str_from_bytes(raw: &[u8]) -> Result<&OsStr, BulkError> {
    std::str::from_utf8(raw)
        .map(OsStr::new)
        .map_err(|_| BulkError::Unsupported)
}

/// Parses `expected` packed `getattrlistbulk` records from `buffer` according
/// to `layout`. Every slice read is bounds-checked; a malformed or unsupported
/// reply triggers a safe fallback (`BulkError::Unsupported`), while a per-entry
/// kernel error (`ATTR_CMN_ERROR`) propagates as `BulkError::Io` so callers
/// fail closed.
fn parse_bulk_batch_with_layout<E>(
    buffer: &[u8],
    expected: usize,
    layout: BulkLayout,
    visit: &mut impl FnMut(BulkEntryRef<'_>) -> Result<(), E>,
) -> Result<(), BulkVisitError<E>> {
    let spec = layout.spec();
    let mut cursor = 0usize;
    for _ in 0..expected {
        let length = u32_at(buffer, cursor)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        if length < spec.common_end {
            return Err(BulkVisitError::Bulk(BulkError::Unsupported));
        }
        let end = cursor
            .checked_add(length)
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let record = buffer
            .get(cursor..end)
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        cursor = end;

        let common =
            u32_at(record, RETURNED_COMMON).ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let dir =
            u32_at(record, RETURNED_DIR).ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let file =
            u32_at(record, RETURNED_FILE).ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let extended = u32_at(record, RETURNED_EXTENDED)
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;

        if common & ATTR_CMN_ERROR != 0 {
            let code =
                u32_at(record, BULK_ERROR).ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
            if code != 0 {
                let errno = i32::try_from(code).unwrap_or(libc_eio());
                return Err(BulkVisitError::Bulk(BulkError::Io(
                    std::io::Error::from_raw_os_error(errno),
                )));
            }
        }
        if common & spec.required_common != spec.required_common {
            return Err(BulkVisitError::Bulk(BulkError::Unsupported));
        }

        let name_offset = i32_at(record, BULK_NAME_REF)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let name_length = u32_at(record, BULK_NAME_REF + 4)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let name_start = BULK_NAME_REF
            .checked_add(name_offset)
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let name_end = name_start
            .checked_add(name_length)
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let raw_name = record
            .get(name_start..name_end)
            .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let nul_pos = raw_name
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(raw_name.len());
        let name_bytes = &raw_name[..nul_pos];
        if name_bytes.is_empty()
            || name_bytes.contains(&b'/')
            || raw_name[nul_pos..].iter().any(|&byte| byte != 0)
        {
            return Err(BulkVisitError::Bulk(BulkError::Unsupported));
        }
        if name_bytes == b"." || name_bytes == b".." {
            continue;
        }
        let name = os_str_from_bytes(name_bytes).map_err(BulkVisitError::Bulk)?;

        let dev_signed =
            i32_at(record, BULK_DEVID).ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let dev = i64::from(dev_signed) as u64;
        let ino = match spec.fileid_offset {
            Some(offset) => {
                u64_at(record, offset).ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?
            }
            None => 0,
        };
        let objtype =
            u32_at(record, BULK_OBJTYPE).ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
        let kind = match objtype {
            VREG => EntryKind::File,
            VDIR => EntryKind::Directory,
            _ => EntryKind::Other,
        };
        let modified = match spec.modtime_offset {
            Some(offset) if common & ATTR_CMN_MODTIME != 0 => {
                let seconds =
                    i64_at(record, offset).ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
                let nanoseconds = i64_at(record, offset + 8)
                    .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
                system_time_from_timespec(seconds, nanoseconds)
            }
            _ => None,
        };

        // Per `getattrlistbulk(2)`, `dirattr` slots are packed immediately after
        // common attributes for `VDIR` records only (never for `VREG`), and
        // `ATTR_DIR_MOUNTSTATUS` is the sole indicator of a mount point because
        // `ATTR_CMN_DEVID` carries the underlying parent filesystem's `dev_t`.
        let mountpoint = if kind == EntryKind::Directory {
            if dir & ATTR_DIR_MOUNTSTATUS == 0 || record.len() < spec.common_end + DIR_ATTRS_LEN {
                return Err(BulkVisitError::Bulk(BulkError::Unsupported));
            }
            let status = u32_at(record, spec.common_end + DIR_MOUNTSTATUS_OFFSET)
                .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
            status & (DIR_MNTSTATUS_MNTPOINT | DIR_MNTSTATUS_TRIGGER) != 0
        } else {
            false
        };
        let (dir_entry_count, can_skip_empty) = if kind == EntryKind::Directory {
            let entry_count = if dir & ATTR_DIR_ENTRYCOUNT != 0 {
                u32_at(record, spec.common_end + DIR_ENTRYCOUNT_OFFSET)
            } else {
                None
            };
            let readable_searchable = spec.useraccess_offset.is_some_and(|offset| {
                common & ATTR_CMN_USERACCESS != 0
                    && u32_at(record, offset).is_some_and(|access| {
                        access & (USERACCESS_R_OK | USERACCESS_X_OK)
                            == (USERACCESS_R_OK | USERACCESS_X_OK)
                    })
            });
            let not_firmlink_or_dataless = spec.flags_offset.is_some_and(|offset| {
                common & ATTR_CMN_FLAGS != 0
                    && u32_at(record, offset)
                        .is_some_and(|flags| flags & (SF_FIRMLINK | SF_DATALESS) == 0)
            });
            let skippable = entry_count == Some(0)
                && readable_searchable
                && !mountpoint
                && not_firmlink_or_dataless;
            (entry_count, skippable)
        } else {
            (None, false)
        };

        let (nlink, allocated, private, private_unknown) = if kind == EntryKind::File
            && let (Some(linkcount_offset), Some(allocsize_offset)) =
                (spec.linkcount_offset, spec.allocsize_offset)
        {
            if dir != 0 || record.len() < spec.file_end || file & spec.file_attr != spec.file_attr {
                return Err(BulkVisitError::Bulk(BulkError::Unsupported));
            }
            let nlink = u32_at(record, linkcount_offset)
                .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
            let allocated = size_at(record, allocsize_offset)
                .ok_or(BulkVisitError::Bulk(BulkError::Unsupported))?;
            let compressed = spec.flags_offset.is_some_and(|offset| {
                common & ATTR_CMN_FLAGS != 0
                    && u32_at(record, offset).is_some_and(|flags| flags & UF_COMPRESSED != 0)
            });
            let (private, private_unknown) = if compressed {
                (None, false)
            } else if let Some(offset) = spec.privatesize_offset {
                let private = if extended & ATTR_CMNEXT_PRIVATESIZE != 0 {
                    size_at(record, offset).filter(|&value| value <= allocated)
                } else {
                    None
                };
                (private, false)
            } else if let (Some(flags_offset), Some(data_offset)) =
                (spec.ext_flags_offset, spec.data_allocsize_offset)
            {
                // A sharing flag APFS did not return, or a data fork larger
                // than the whole allocation, establishes nothing.
                let unshared = extended & ATTR_CMNEXT_EXT_FLAGS != 0
                    && u64_at(record, flags_offset)
                        .is_some_and(|flags| flags & EF_MAY_SHARE_BLOCKS == 0);
                let private = if unshared {
                    size_at(record, data_offset).filter(|&value| value <= allocated)
                } else {
                    None
                };
                (private, private.is_none())
            } else {
                (None, false)
            };
            (nlink, allocated, private, private_unknown)
        } else {
            (0, 0, None, false)
        };

        visit(BulkEntryRef {
            name,
            kind,
            dev,
            ino,
            nlink,
            allocated,
            private,
            private_unknown,
            modified,
            mountpoint,
            dir_entry_count,
            can_skip_empty,
        })
        .map_err(BulkVisitError::Visitor)?;
    }
    Ok(())
}

fn libc_eio() -> i32 {
    #[cfg(target_os = "macos")]
    {
        libc::EIO
    }
    #[cfg(not(target_os = "macos"))]
    {
        5
    }
}

/// Parses a `getattrlist(2)` reply for `ATTR_CMN_RETURNED_ATTRS` +
/// `ATTR_VOL_INFO | ATTR_VOL_CAPABILITIES` and returns `Some(true)` when the
/// volume reports `VOL_CAP_FMT_CASE_SENSITIVE` valid and clear, `Some(false)`
/// when valid and set, or `None` when absent or malformed.
fn parse_volume_case_insensitive(buffer: &[u8]) -> Option<bool> {
    let length = usize::try_from(u32_at(buffer, 0)?).ok()?;
    if length < VOL_CAPS_END {
        return None;
    }
    let buffer = buffer.get(..length)?;
    let returned_vol = u32_at(buffer, RETURNED_VOL)?;
    if returned_vol & ATTR_VOL_CAPABILITIES == 0 {
        return None;
    }
    let valid_format = u32_at(buffer, VOL_CAPS_FORMAT_VALID)?;
    if valid_format & VOL_CAP_FMT_CASE_SENSITIVE == 0 {
        return None;
    }
    let format_capabilities = u32_at(buffer, VOL_CAPS_FORMAT_CAPS)?;
    Some(format_capabilities & VOL_CAP_FMT_CASE_SENSITIVE == 0)
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "fgetattrlist(2) has no safe wrapper; isolated inside apfs-size"
)]
fn probe_dir_entry_case_insensitive_macos(dir: &Path, name: &str) -> Option<bool> {
    use rustix::fs::{AtFlags, Mode, OFlags, open, statat};
    use rustix::io::Errno;
    use std::os::fd::AsRawFd;

    if name.is_empty() || name.contains('/') || name.contains('\0') {
        return None;
    }
    let handle = open(
        dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    match statat(&handle, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => return Some(true),
        Err(Errno::NOENT) => {}
        Err(_) => return None,
    }
    let mut request = libc::attrlist {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: ATTR_CMN_RETURNED_ATTRS,
        volattr: ATTR_VOL_INFO | ATTR_VOL_CAPABILITIES,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut buffer = [0u8; VOL_CAPS_END];
    // SAFETY: `handle` is an open directory descriptor outliving the call;
    // `request` is a valid initialized `struct attrlist`; `buffer` is writable
    // for its exact byte length and the kernel writes at most that many bytes.
    // Queries volume capabilities directly on the same directory vnode probed
    // by `statat` above, eliminating any path-replacement TOCTOU gap.
    let status = unsafe {
        libc::fgetattrlist(
            handle.as_raw_fd(),
            (&raw mut request).cast(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            0,
        )
    };
    if status != 0 {
        return None;
    }
    if parse_volume_case_insensitive(&buffer) == Some(true) {
        Some(false)
    } else {
        None
    }
}

/// Validates and counts `expected` packed `fs_snapshot_list(2)` records.
/// Fails closed (`None`) if any record is truncated, lacks `ATTR_CMN_NAME`,
/// carries a non-zero `ATTR_CMN_ERROR`, or has an invalid, overlapping,
/// unterminated, or non-zero-padded name reference.
fn count_snapshot_batch(buffer: &[u8], expected: usize) -> Option<usize> {
    const ATTR_REFERENCE_SIZE: usize = 8;

    let mut cursor = 0usize;
    for _ in 0..expected {
        let length = usize::try_from(u32_at(buffer, cursor)?).ok()?;
        if length < SNAPSHOT_HEADER_END {
            return None;
        }
        let end = cursor.checked_add(length)?;
        let record = buffer.get(cursor..end)?;
        cursor = end;

        let common = u32_at(record, RETURNED_COMMON)?;
        let name_ref_offset = if common & ATTR_CMN_ERROR != 0 {
            let code = u32_at(record, SNAPSHOT_HEADER_END)?;
            if code != 0 {
                return None;
            }
            SNAPSHOT_HEADER_END + 4
        } else {
            SNAPSHOT_HEADER_END
        };
        if common & ATTR_CMN_NAME == 0 {
            return None;
        }
        let name_offset = usize::try_from(i32_at(record, name_ref_offset)?).ok()?;
        if name_offset < ATTR_REFERENCE_SIZE {
            return None;
        }
        let name_length = usize::try_from(u32_at(record, name_ref_offset + 4)?).ok()?;
        let name_start = name_ref_offset.checked_add(name_offset)?;
        let name_end = name_start.checked_add(name_length)?;
        let raw_name = record.get(name_start..name_end)?;
        let nul_position = raw_name.iter().position(|&byte| byte == 0)?;
        let name_bytes = &raw_name[..nul_position];
        if name_bytes.is_empty()
            || name_bytes.contains(&b'/')
            || raw_name[nul_position..].iter().any(|&byte| byte != 0)
        {
            return None;
        }
    }
    Some(expected)
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "fs_snapshot_list(2) has no safe wrapper; isolated inside apfs-size"
)]
fn volume_snapshot_count_macos(mount: &Path, expected_dev: u64) -> Option<usize> {
    use rustix::fs::{Mode, OFlags, fstat, open};
    use std::os::fd::AsRawFd;

    unsafe extern "C" {
        fn fs_snapshot_list(
            dirfd: libc::c_int,
            name: *mut libc::attrlist,
            attrbuf: *mut libc::c_void,
            bufsize: libc::size_t,
            flags: u32,
        ) -> libc::c_int;
    }

    if !mount.is_absolute() {
        return None;
    }
    let handle = open(
        mount,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let stat = fstat(&handle).ok()?;
    let actual_dev = i64::from(stat.st_dev) as u64;
    if actual_dev != expected_dev {
        return None;
    }

    let mut request = libc::attrlist {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_NAME | ATTR_CMN_ERROR,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut buffer = vec![0u8; SNAPSHOT_BUFFER_SIZE];
    let mut total = 0usize;
    loop {
        // SAFETY: `handle` is an open directory descriptor outliving the call;
        // `request` is a valid initialized `struct attrlist`; `buffer` is
        // writable for `buffer.len()` bytes and the kernel writes at most that
        // many bytes. Read-only snapshot enumeration.
        let count = unsafe {
            fs_snapshot_list(
                handle.as_raw_fd(),
                &raw mut request,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
            )
        };
        if count == 0 {
            return Some(total);
        }
        if count < 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return None;
        }
        let expected = usize::try_from(count).ok()?;
        let parsed = count_snapshot_batch(&buffer, expected)?;
        total = total.checked_add(parsed)?;
    }
}

/// Reads a `getattrlist` reply. Every read is bounds-checked, so no input
/// panics; anything missing or inconsistent is `None`.
fn parse(buffer: &[u8]) -> Option<Parsed> {
    let length = usize::try_from(u32_at(buffer, 0)?).ok()?;
    if length < END {
        return None;
    }
    let buffer = buffer.get(..length)?;
    let common = u32_at(buffer, RETURNED_COMMON)?;
    let file = u32_at(buffer, RETURNED_FILE)?;
    let extended = u32_at(buffer, RETURNED_EXTENDED)?;
    if common & COMMON != COMMON
        || file & ATTR_FILE_ALLOCSIZE == 0
        || extended & ATTR_CMNEXT_PRIVATESIZE == 0
    {
        return None;
    }
    if u32_at(buffer, OBJTYPE)? != VREG || u32_at(buffer, FLAGS)? & UF_COMPRESSED != 0 {
        return None;
    }
    // `st_dev` is a signed `dev_t` that std widens with sign extension.
    let dev = bytes(buffer, DEVID).map(i32::from_ne_bytes)?;
    let allocated = size_at(buffer, ALLOCSIZE)?;
    let private = size_at(buffer, PRIVATESIZE)?;
    if private > allocated {
        return None;
    }
    Some(Parsed {
        dev: i64::from(dev) as u64,
        ino: u64_at(buffer, FILEID)?,
        blocks: FileBlocks { allocated, private },
    })
}

/// Reports whether the object referenced by `descriptor` carries any extended
/// ACL entry other than `ACL_EXTENDED_DENY` (in particular any
/// `ACL_EXTENDED_ALLOW` grant).
///
/// Inspects the open file descriptor directly via `acl_get_fd_np(3)` with no
/// path resolution, so the caller can bind ACL, ownership, mode, and mount
/// checks to the exact same kernel object. Returns `Ok(false)` when no
/// extended ACL is present (`ENOENT`) or when every entry is
/// `ACL_EXTENDED_DENY`. Any read error or unknown tag fails closed.
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "acl_get_fd_np(3) has no safe wrapper; isolated inside apfs-size"
)]
pub fn fd_has_acl_allow<Fd: std::os::fd::AsFd>(descriptor: Fd) -> std::io::Result<bool> {
    use std::ffi::c_void;
    use std::os::fd::AsRawFd;

    const ACL_TYPE_EXTENDED: libc::c_uint = 0x0000_0100;

    unsafe extern "C" {
        fn acl_get_fd_np(fd: libc::c_int, acl_type: libc::c_uint) -> *mut c_void;
    }

    let raw_descriptor = descriptor.as_fd().as_raw_fd();
    let acl = loop {
        // SAFETY: `raw_descriptor` is borrowed from `descriptor` for the
        // duration of this call; `ACL_TYPE_EXTENDED` is the documented macOS
        // extended ACL type. Returns NULL with errno on absence or error.
        let pointer = unsafe { acl_get_fd_np(raw_descriptor, ACL_TYPE_EXTENDED) };
        if !pointer.is_null() {
            break pointer;
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::ENOENT) => return Ok(false),
            _ => return Err(error),
        }
    };
    // SAFETY: `acl` is a non-null `acl_t` returned by `acl_get_fd_np`.
    unsafe { acl_pointer_has_allow(acl) }
}

/// Reports whether the object at `path` (without following a final symlink)
/// carries any extended ACL entry other than `ACL_EXTENDED_DENY`.
///
/// Opens with `O_SYMLINK | O_EVTONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC` (so a FIFO never
/// blocks and a terminal is never acquired) and inspects the descriptor with `fd_has_acl_allow`. On `EINVAL` or
/// `EBADF` from `acl_get_fd_np`, or on `EOPNOTSUPP` (Unix sockets) and `EACCES`
/// (mode-000 entries) from `open`, falls back to `acl_get_link_np` bound to the
/// observed `(dev, ino)` identity before and after the lookup, failing closed
/// if the object changed or vanished.
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "O_SYMLINK|O_EVTONLY|O_NONBLOCK open, fstat, and acl_get_link_np(3) have no safe wrapper; isolated inside apfs-size"
)]
pub fn path_has_acl_allow(path: &std::path::Path) -> std::io::Result<bool> {
    use std::ffi::{CString, c_void};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;

    const ACL_TYPE_EXTENDED: libc::c_uint = 0x0000_0100;

    unsafe extern "C" {
        fn acl_get_link_np(path_p: *const libc::c_char, acl_type: libc::c_uint) -> *mut c_void;
    }

    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path contains an interior NUL byte",
        )
    })?;
    let identity_of = |target: &std::path::Path| -> std::io::Result<(u64, u64)> {
        let meta = std::fs::symlink_metadata(target)?;
        Ok((meta.dev(), meta.ino()))
    };
    let acl_get_link_checked = |expected: (u64, u64)| -> std::io::Result<bool> {
        if identity_of(path)? != expected {
            return Err(std::io::Error::other(
                "path identity changed before ACL check",
            ));
        }
        let acl = loop {
            // SAFETY: `c_path` is a valid NUL-terminated path; `acl_get_link_np`
            // inspects the entry without following a final symlink.
            let pointer = unsafe { acl_get_link_np(c_path.as_ptr(), ACL_TYPE_EXTENDED) };
            if !pointer.is_null() {
                break pointer;
            }
            let link_error = std::io::Error::last_os_error();
            match link_error.raw_os_error() {
                Some(libc::EINTR) => continue,
                Some(libc::ENOENT) => {
                    if identity_of(path)? != expected {
                        return Err(std::io::Error::other(
                            "path identity changed during ACL check",
                        ));
                    }
                    return Ok(false);
                }
                _ => return Err(link_error),
            }
        };
        // SAFETY: `acl` is a non-null `acl_t` returned by `acl_get_link_np`.
        let has_allow = unsafe { acl_pointer_has_allow(acl) }?;
        if identity_of(path)? != expected {
            return Err(std::io::Error::other(
                "path identity changed during ACL check",
            ));
        }
        Ok(has_allow)
    };
    let raw_fd = loop {
        // SAFETY: `c_path` is a valid NUL-terminated path; `O_SYMLINK | O_EVTONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC`
        // opens the entry itself (including symlinks) without following it, blocking on FIFOs, acquiring a tty, or requiring read bits.
        let fd = unsafe {
            libc::open(
                c_path.as_ptr(),
                libc::O_SYMLINK
                    | libc::O_EVTONLY
                    | libc::O_NONBLOCK
                    | libc::O_NOCTTY
                    | libc::O_CLOEXEC,
            )
        };
        if fd >= 0 {
            break fd;
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::EOPNOTSUPP | libc::EACCES) => {
                let expected = identity_of(path)?;
                return acl_get_link_checked(expected);
            }
            _ => return Err(error),
        }
    };
    // SAFETY: `raw_fd` is a newly opened descriptor owned exclusively here.
    let owned_fd = unsafe { OwnedFd::from_raw_fd(raw_fd) };
    match fd_has_acl_allow(&owned_fd) {
        Ok(result) => Ok(result),
        Err(error) if matches!(error.raw_os_error(), Some(libc::EINVAL | libc::EBADF)) => {
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            // SAFETY: `owned_fd` is open and `stat` is writable for `sizeof(libc::stat)`.
            if unsafe { libc::fstat(owned_fd.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // SAFETY: `fstat` succeeded, so `stat` is fully initialized.
            let stat = unsafe { stat.assume_init() };
            let expected = (i64::from(stat.st_dev).cast_unsigned(), stat.st_ino);
            acl_get_link_checked(expected)
        }
        Err(error) => Err(error),
    }
}

/// Non-macOS stub: path-based extended ACL inspection is macOS-only and fails
/// closed elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn path_has_acl_allow(_path: &std::path::Path) -> std::io::Result<bool> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "path ACL inspection is only supported on macOS",
    ))
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "acl_get_entry/acl_get_tag_type/acl_free have no safe wrapper; isolated inside apfs-size"
)]
unsafe fn acl_pointer_has_allow(pointer: *mut std::ffi::c_void) -> std::io::Result<bool> {
    use std::ffi::c_void;

    const ACL_FIRST_ENTRY: libc::c_int = 0;
    const ACL_NEXT_ENTRY: libc::c_int = -1;
    const ACL_EXTENDED_DENY: libc::c_uint = 2;

    unsafe extern "C" {
        fn acl_get_entry(
            acl: *mut c_void,
            entry_id: libc::c_int,
            entry_out: *mut *mut c_void,
        ) -> libc::c_int;
        fn acl_get_tag_type(entry: *mut c_void, tag_out: *mut libc::c_uint) -> libc::c_int;
        fn acl_free(object: *mut c_void) -> libc::c_int;
    }

    struct OwnedAcl(*mut c_void);

    impl Drop for OwnedAcl {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a non-null `acl_t` owned exclusively by this guard.
            unsafe {
                let _ = acl_free(self.0);
            }
        }
    }

    let acl = OwnedAcl(pointer);
    let mut entry_id = ACL_FIRST_ENTRY;
    let mut entry: *mut c_void = std::ptr::null_mut();
    loop {
        // SAFETY: `acl.0` is a valid `acl_t` alive for this function; `entry`
        // is a valid writable out-pointer.
        let status = unsafe { acl_get_entry(acl.0, entry_id, &raw mut entry) };
        if status != 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::EINVAL) {
                return Ok(false);
            }
            return Err(error);
        }
        entry_id = ACL_NEXT_ENTRY;
        let mut tag: libc::c_uint = 0;
        // SAFETY: `entry` was returned by a successful `acl_get_entry` on
        // `acl.0`, which remains alive; `tag` is a valid writable out-pointer.
        if unsafe { acl_get_tag_type(entry, &raw mut tag) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if tag != ACL_EXTENDED_DENY {
            return Ok(true);
        }
    }
}

/// Non-macOS stub: descriptor-based extended ACL inspection is macOS-only and
/// fails closed elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn fd_has_acl_allow<Fd>(_descriptor: Fd) -> std::io::Result<bool> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "descriptor ACL inspection is only supported on macOS",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    /// One directory entry that outlives the buffer it was read into.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct BulkEntry {
        name: OsString,
        kind: EntryKind,
        dev: u64,
        ino: u64,
        nlink: u32,
        allocated: u64,
        private: Option<u64>,
        modified: Option<SystemTime>,
        mountpoint: bool,
    }

    impl From<BulkEntryRef<'_>> for BulkEntry {
        fn from(entry: BulkEntryRef<'_>) -> Self {
            Self {
                name: entry.name.to_os_string(),
                kind: entry.kind,
                dev: entry.dev,
                ino: entry.ino,
                nlink: entry.nlink,
                allocated: entry.allocated,
                private: entry.private,
                modified: entry.modified,
                mountpoint: entry.mountpoint,
            }
        }
    }

    fn read_dir(directory: &Path, mode: BulkMode, buffer: &mut BulkBuffer) -> Vec<BulkEntry> {
        let mut entries = Vec::new();
        visit_dir_bulk(directory, mode, buffer, |entry| {
            entries.push(entry.into());
            Ok::<(), std::convert::Infallible>(())
        })
        .expect("APFS supports getattrlistbulk");
        entries
    }

    struct Reply {
        length: u32,
        common: u32,
        file: u32,
        extended: u32,
        dev: i32,
        objtype: u32,
        flags: u32,
        fileid: u64,
        allocated: i64,
        private: i64,
    }

    impl Default for Reply {
        fn default() -> Self {
            Self {
                length: END as u32,
                common: ATTR_CMN_RETURNED_ATTRS | COMMON,
                file: FILE,
                extended: EXTENDED,
                dev: 16_777_234,
                objtype: VREG,
                flags: 0,
                fileid: 42,
                allocated: 8 << 20,
                private: 4096,
            }
        }
    }

    impl Reply {
        fn encode(&self) -> Vec<u8> {
            let mut buffer = vec![0u8; BUFFER_SIZE];
            let mut put = |offset: usize, value: &[u8]| {
                buffer[offset..offset + value.len()].copy_from_slice(value);
            };
            put(0, &self.length.to_ne_bytes());
            put(RETURNED_COMMON, &self.common.to_ne_bytes());
            put(RETURNED_FILE, &self.file.to_ne_bytes());
            put(RETURNED_EXTENDED, &self.extended.to_ne_bytes());
            put(DEVID, &self.dev.to_ne_bytes());
            put(OBJTYPE, &self.objtype.to_ne_bytes());
            put(FLAGS, &self.flags.to_ne_bytes());
            put(FILEID, &self.fileid.to_ne_bytes());
            put(44, &1u32.to_ne_bytes());
            put(ALLOCSIZE, &self.allocated.to_ne_bytes());
            put(PRIVATESIZE, &self.private.to_ne_bytes());
            buffer
        }
    }

    #[test]
    fn a_complete_reply_gives_private_size() {
        let parsed = parse(&Reply::default().encode()).unwrap();
        assert_eq!(parsed.dev, 16_777_234);
        assert_eq!(parsed.ino, 42);
        assert_eq!(
            parsed.blocks,
            FileBlocks {
                allocated: 8 << 20,
                private: 4096,
            }
        );
    }

    #[test]
    fn a_negative_device_widens_as_std_widens_st_dev() {
        let reply = Reply {
            dev: -2,
            ..Reply::default()
        };
        assert_eq!(parse(&reply.encode()).unwrap().dev, (-2i32) as u64);
        assert_eq!(parse(&reply.encode()).unwrap().dev, u64::MAX - 1);
    }

    type Change = fn(&mut Reply);

    #[test]
    fn missing_or_inconsistent_attributes_give_none() {
        let cases: [(&str, Change); 14] = [
            ("length below the layout", |reply| {
                reply.length = END as u32 - 1;
            }),
            ("length past the buffer", |reply| {
                reply.length = BUFFER_SIZE as u32 + 1;
            }),
            ("no device", |reply| reply.common &= !ATTR_CMN_DEVID),
            ("no type", |reply| reply.common &= !ATTR_CMN_OBJTYPE),
            ("no flags", |reply| reply.common &= !ATTR_CMN_FLAGS),
            ("no file id", |reply| reply.common &= !ATTR_CMN_FILEID),
            ("no allocated size", |reply| {
                reply.file = ATTR_FILE_LINKCOUNT
            }),
            ("no private size", |reply| reply.extended = 0),
            ("a directory", |reply| reply.objtype = 2),
            ("a symlink", |reply| reply.objtype = 5),
            ("compressed", |reply| reply.flags = UF_COMPRESSED | 0x8000),
            ("private above allocated", |reply| {
                reply.private = (8 << 20) + 1;
            }),
            ("negative private", |reply| reply.private = -1),
            ("negative allocated", |reply| {
                (reply.allocated, reply.private) = (-1, 0);
            }),
        ];
        for (name, change) in cases {
            let mut reply = Reply::default();
            change(&mut reply);
            assert_eq!(parse(&reply.encode()), None, "{name}");
        }
    }

    fn parse_bulk_for_test(
        buffer: &[u8],
        expected: usize,
        layout: BulkLayout,
        output: &mut Vec<BulkEntry>,
    ) -> Result<(), BulkError> {
        match parse_bulk_batch_with_layout(buffer, expected, layout, &mut |entry| {
            output.push(entry.into());
            Ok::<(), std::convert::Infallible>(())
        }) {
            Ok(()) => Ok(()),
            Err(BulkVisitError::Bulk(error)) => Err(error),
            Err(BulkVisitError::Visitor(never)) => match never {},
        }
    }

    #[test]
    fn no_input_panics() {
        let full = Reply::default().encode();
        for cut in 0..full.len() {
            let parsed = parse(&full[..cut]);
            assert!(cut >= END || parsed.is_none(), "truncated to {cut}");
        }
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&u32::MAX.to_ne_bytes()), None);
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..20_000 {
            let mut buffer = vec![0u8; (state % 96) as usize];
            for byte in &mut buffer {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                *byte = state as u8;
            }
            if buffer.len() >= 4 {
                buffer[..4].copy_from_slice(&(state as u32 % 100).to_ne_bytes());
            }
            let _ = parse(&buffer);
            for layout in [
                BulkLayout::Full,
                BulkLayout::SizeOnly,
                BulkLayout::StatsNoPrivate,
                BulkLayout::Unshared,
                BulkLayout::Names,
            ] {
                let mut out = Vec::new();
                let _ = parse_bulk_for_test(&buffer, 1, layout, &mut out);
            }
        }
    }

    #[test]
    fn bulk_parser_surfaces_entry_error_and_rejects_malformed_offsets() {
        for (layout, min_length, common_bits) in [
            (
                BulkLayout::Full,
                BULK_FILE_END + 8,
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON,
            ),
            (
                BulkLayout::StatsNoPrivate,
                STATS_NO_PRIVATE_FILE_END + 8,
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_STATS_NO_PRIVATE,
            ),
            (
                BulkLayout::Unshared,
                UNSHARED_FILE_END + 8,
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON,
            ),
            (
                BulkLayout::SizeOnly,
                SIZE_ONLY_FILE_END + 8,
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_SIZE_ONLY,
            ),
            (
                BulkLayout::Names,
                NAMES_COMMON_END + 8,
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_NAMES,
            ),
        ] {
            let mut record = vec![0u8; min_length];
            let total = record.len() as u32;
            record[0..4].copy_from_slice(&total.to_ne_bytes());
            record[RETURNED_COMMON..RETURNED_COMMON + 4]
                .copy_from_slice(&common_bits.to_ne_bytes());
            record[BULK_ERROR..BULK_ERROR + 4].copy_from_slice(&13u32.to_ne_bytes());
            let mut out = Vec::new();
            assert!(matches!(
                parse_bulk_for_test(&record, 1, layout, &mut out),
                Err(BulkError::Io(error)) if error.raw_os_error() == Some(13)
            ));

            // Clear error, plant an out-of-bounds name reference -> Unsupported.
            record[BULK_ERROR..BULK_ERROR + 4].copy_from_slice(&0u32.to_ne_bytes());
            record[BULK_NAME_REF..BULK_NAME_REF + 4].copy_from_slice(&500i32.to_ne_bytes());
            record[BULK_NAME_REF + 4..BULK_NAME_REF + 8].copy_from_slice(&4u32.to_ne_bytes());
            assert!(matches!(
                parse_bulk_for_test(&record, 1, layout, &mut out),
                Err(BulkError::Unsupported)
            ));

            // Valid name pointing to an empty name -> Unsupported.
            let name_offset = (layout.spec().common_end - BULK_NAME_REF) as i32;
            record[BULK_NAME_REF..BULK_NAME_REF + 4].copy_from_slice(&name_offset.to_ne_bytes());
            record[BULK_NAME_REF + 4..BULK_NAME_REF + 8].copy_from_slice(&1u32.to_ne_bytes());
            record[layout.spec().common_end] = 0;
            assert!(matches!(
                parse_bulk_for_test(&record, 1, layout, &mut out),
                Err(BulkError::Unsupported)
            ));
        }

        // Valid Full record whose visitor aborts -> BulkVisitError::Visitor.
        let mut valid = vec![0u8; BULK_FILE_END + 8];
        let total = valid.len() as u32;
        valid[0..4].copy_from_slice(&total.to_ne_bytes());
        valid[RETURNED_COMMON..RETURNED_COMMON + 4]
            .copy_from_slice(&(ATTR_CMN_RETURNED_ATTRS | BULK_COMMON).to_ne_bytes());
        valid[RETURNED_FILE..RETURNED_FILE + 4].copy_from_slice(&FILE.to_ne_bytes());
        let name_offset = (BULK_FILE_END - BULK_NAME_REF) as i32;
        valid[BULK_NAME_REF..BULK_NAME_REF + 4].copy_from_slice(&name_offset.to_ne_bytes());
        valid[BULK_NAME_REF + 4..BULK_NAME_REF + 8].copy_from_slice(&2u32.to_ne_bytes());
        valid[BULK_OBJTYPE..BULK_OBJTYPE + 4].copy_from_slice(&VREG.to_ne_bytes());
        valid[BULK_LINKCOUNT..BULK_LINKCOUNT + 4].copy_from_slice(&1u32.to_ne_bytes());
        valid[BULK_FILE_END] = b'a';
        let aborted = parse_bulk_batch_with_layout(&valid, 1, BulkLayout::Full, &mut |_| {
            Err::<(), &str>("stop")
        });
        assert!(matches!(aborted, Err(BulkVisitError::Visitor("stop"))));
    }

    #[test]
    fn bulk_parser_decodes_mountstatus_and_enforces_hardening() {
        let layouts = [
            (BulkLayout::Full, ATTR_CMN_RETURNED_ATTRS | BULK_COMMON),
            (BulkLayout::Unshared, ATTR_CMN_RETURNED_ATTRS | BULK_COMMON),
            (
                BulkLayout::StatsNoPrivate,
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_STATS_NO_PRIVATE,
            ),
            (
                BulkLayout::SizeOnly,
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_SIZE_ONLY,
            ),
            (
                BulkLayout::Names,
                ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_NAMES,
            ),
        ];

        for (layout, common_bits) in layouts {
            let spec = layout.spec();
            let dir_end = spec.common_end + DIR_ATTRS_LEN;

            // Build a VDIR record for `status` and `dir_bits`.
            let make_dir = |name: &[u8], dir_bits: u32, status: u32| {
                let mut record = vec![0u8; dir_end + name.len()];
                let total = record.len() as u32;
                record[0..4].copy_from_slice(&total.to_ne_bytes());
                record[RETURNED_COMMON..RETURNED_COMMON + 4]
                    .copy_from_slice(&common_bits.to_ne_bytes());
                record[RETURNED_DIR..RETURNED_DIR + 4].copy_from_slice(&dir_bits.to_ne_bytes());
                let name_offset = (dir_end - BULK_NAME_REF) as i32;
                record[BULK_NAME_REF..BULK_NAME_REF + 4]
                    .copy_from_slice(&name_offset.to_ne_bytes());
                record[BULK_NAME_REF + 4..BULK_NAME_REF + 8]
                    .copy_from_slice(&(name.len() as u32).to_ne_bytes());
                record[BULK_OBJTYPE..BULK_OBJTYPE + 4].copy_from_slice(&VDIR.to_ne_bytes());
                record[spec.common_end + DIR_MOUNTSTATUS_OFFSET..dir_end]
                    .copy_from_slice(&status.to_ne_bytes());
                record[dir_end..].copy_from_slice(name);
                record
            };

            for (status, expected_mount) in [
                (0, false),
                (DIR_MNTSTATUS_MNTPOINT, true),
                (DIR_MNTSTATUS_TRIGGER, true),
                (DIR_MNTSTATUS_MNTPOINT | DIR_MNTSTATUS_TRIGGER, true),
            ] {
                let record = make_dir(b"mnt\0", ATTR_DIR_MOUNTSTATUS, status);
                let mut out = Vec::new();
                parse_bulk_for_test(&record, 1, layout, &mut out).unwrap();
                assert_eq!(out.len(), 1);
                assert_eq!(out[0].name, "mnt");
                assert_eq!(out[0].kind, EntryKind::Directory);
                assert_eq!(out[0].mountpoint, expected_mount);
            }

            // VDIR missing ATTR_DIR_MOUNTSTATUS must fall back to Unsupported.
            let missing_dir = make_dir(b"mnt\0", 0, DIR_MNTSTATUS_MNTPOINT);
            let mut out = Vec::new();
            assert!(matches!(
                parse_bulk_for_test(&missing_dir, 1, layout, &mut out),
                Err(BulkError::Unsupported)
            ));

            // Names containing '/' or an embedded NUL followed by bytes are rejected.
            for bad_name in [b"a/b\0".as_slice(), b"a\0b\0".as_slice()] {
                let bad = make_dir(bad_name, ATTR_DIR_MOUNTSTATUS, 0);
                let mut out = Vec::new();
                assert!(matches!(
                    parse_bulk_for_test(&bad, 1, layout, &mut out),
                    Err(BulkError::Unsupported)
                ));
            }

            // VREG carries fileattr at `common_end` with `dirattr == 0`.
            let file_name = b"data.bin\0";
            let mut file_record = vec![0u8; spec.file_end + file_name.len()];
            let total = file_record.len() as u32;
            file_record[0..4].copy_from_slice(&total.to_ne_bytes());
            file_record[RETURNED_COMMON..RETURNED_COMMON + 4]
                .copy_from_slice(&common_bits.to_ne_bytes());
            file_record[RETURNED_FILE..RETURNED_FILE + 4]
                .copy_from_slice(&spec.file_attr.to_ne_bytes());
            let name_offset = (spec.file_end - BULK_NAME_REF) as i32;
            file_record[BULK_NAME_REF..BULK_NAME_REF + 4]
                .copy_from_slice(&name_offset.to_ne_bytes());
            file_record[BULK_NAME_REF + 4..BULK_NAME_REF + 8]
                .copy_from_slice(&(file_name.len() as u32).to_ne_bytes());
            file_record[BULK_OBJTYPE..BULK_OBJTYPE + 4].copy_from_slice(&VREG.to_ne_bytes());
            if let Some(offset) = spec.linkcount_offset {
                file_record[offset..offset + 4].copy_from_slice(&2u32.to_ne_bytes());
            }
            if let Some(offset) = spec.allocsize_offset {
                file_record[offset..offset + 8].copy_from_slice(&4096i64.to_ne_bytes());
            }
            file_record[spec.file_end..].copy_from_slice(file_name);

            let mut out = Vec::new();
            parse_bulk_for_test(&file_record, 1, layout, &mut out).unwrap();
            assert_eq!(out.len(), 1);
            assert_eq!(out[0].kind, EntryKind::File);
            assert!(!out[0].mountpoint);
            if spec.linkcount_offset.is_some() {
                assert_eq!(out[0].nlink, 2);
                assert_eq!(out[0].allocated, 4096);
                // Unexpected non-zero dirattr on VREG would shift fileattr slots -> Unsupported.
                file_record[RETURNED_DIR..RETURNED_DIR + 4]
                    .copy_from_slice(&ATTR_DIR_MOUNTSTATUS.to_ne_bytes());
                let mut shifted = Vec::new();
                assert!(matches!(
                    parse_bulk_for_test(&file_record, 1, layout, &mut shifted),
                    Err(BulkError::Unsupported)
                ));
            }
        }

        // BulkLayout::Full requires ATTR_CMN_FLAGS so UF_COMPRESSED cannot be skipped silently.
        let mut missing_flags = vec![0u8; BULK_FILE_END + 4];
        let total = missing_flags.len() as u32;
        missing_flags[0..4].copy_from_slice(&total.to_ne_bytes());
        let without_flags = (ATTR_CMN_RETURNED_ATTRS | BULK_COMMON) & !ATTR_CMN_FLAGS;
        missing_flags[RETURNED_COMMON..RETURNED_COMMON + 4]
            .copy_from_slice(&without_flags.to_ne_bytes());
        missing_flags[RETURNED_FILE..RETURNED_FILE + 4].copy_from_slice(&FILE.to_ne_bytes());
        let name_offset = (BULK_FILE_END - BULK_NAME_REF) as i32;
        missing_flags[BULK_NAME_REF..BULK_NAME_REF + 4].copy_from_slice(&name_offset.to_ne_bytes());
        missing_flags[BULK_NAME_REF + 4..BULK_NAME_REF + 8].copy_from_slice(&2u32.to_ne_bytes());
        missing_flags[BULK_OBJTYPE..BULK_OBJTYPE + 4].copy_from_slice(&VREG.to_ne_bytes());
        missing_flags[BULK_FILE_END] = b'f';
        let mut out = Vec::new();
        assert!(matches!(
            parse_bulk_for_test(&missing_flags, 1, BulkLayout::Full, &mut out),
            Err(BulkError::Unsupported)
        ));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn constants_match_libc() {
        assert_eq!(ATTR_BIT_MAP_COUNT, libc::ATTR_BIT_MAP_COUNT);
        assert_eq!(ATTR_CMN_NAME, libc::ATTR_CMN_NAME);
        assert_eq!(ATTR_CMN_DEVID, libc::ATTR_CMN_DEVID);
        assert_eq!(ATTR_CMN_OBJTYPE, libc::ATTR_CMN_OBJTYPE);
        assert_eq!(ATTR_CMN_MODTIME, libc::ATTR_CMN_MODTIME);
        assert_eq!(ATTR_CMN_FLAGS, libc::ATTR_CMN_FLAGS);
        assert_eq!(ATTR_CMN_USERACCESS, libc::ATTR_CMN_USERACCESS);
        assert_eq!(ATTR_CMN_FILEID, libc::ATTR_CMN_FILEID);
        assert_eq!(ATTR_CMN_RETURNED_ATTRS, libc::ATTR_CMN_RETURNED_ATTRS);
        assert_eq!(ATTR_DIR_ENTRYCOUNT, libc::ATTR_DIR_ENTRYCOUNT);
        assert_eq!(USERACCESS_R_OK, libc::R_OK as u32);
        assert_eq!(USERACCESS_X_OK, libc::X_OK as u32);
        assert_eq!(ATTR_FILE_LINKCOUNT, libc::ATTR_FILE_LINKCOUNT);
        assert_eq!(ATTR_FILE_ALLOCSIZE, libc::ATTR_FILE_ALLOCSIZE);
        assert_eq!(ATTR_CMNEXT_PRIVATESIZE, libc::ATTR_CMNEXT_PRIVATESIZE);
        assert_eq!(ATTR_FILE_DATAALLOCSIZE, libc::ATTR_FILE_DATAALLOCSIZE);
        assert_eq!(ATTR_CMNEXT_EXT_FLAGS, libc::ATTR_CMNEXT_EXT_FLAGS);
        assert_eq!(FSOPT_NOFOLLOW, libc::FSOPT_NOFOLLOW);
        assert_eq!(FSOPT_PACK_INVAL_ATTRS, libc::FSOPT_PACK_INVAL_ATTRS);
        assert_eq!(FSOPT_ATTR_CMN_EXTENDED, libc::FSOPT_ATTR_CMN_EXTENDED);
        assert_eq!(UF_COMPRESSED, libc::UF_COMPRESSED);
    }

    /// The volume answer counts only for the device it was asked about.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_volume_is_identified_by_its_mount_point_device() {
        use std::os::unix::fs::MetadataExt;

        let directory = std::env::temp_dir();
        let dev = std::fs::symlink_metadata(&directory).unwrap().dev();
        let found = volume(&directory, dev).unwrap();
        assert!(found.apfs);
        assert!(found.mount.is_absolute());
        assert_eq!(std::fs::symlink_metadata(&found.mount).unwrap().dev(), dev);
        assert_eq!(volume(&directory, dev + 1), None);
        assert_eq!(volume(Path::new("/dev/null"), dev), None);
        let devfs = std::fs::symlink_metadata("/dev/null").unwrap().dev();
        assert!(!volume(Path::new("/dev/null"), devfs).unwrap().apfs);
        assert_eq!(c_string(&[97, 98, 0, 99]), Some(b"ab".to_vec()));
        assert_eq!(c_string(&[97, 98]), None);
    }

    /// `Unshared` takes the data fork's allocation as the private size only
    /// when APFS returned the sharing flag and it is clear; every other
    /// uncompressed file is left for `Full`, and a compressed one keeps none.
    #[test]
    fn unshared_layout_reads_the_sharing_flag_and_never_guesses() {
        let record = |ext_returned: bool, ext_flags: u64, data: i64, uflags: u32| {
            let mut record = vec![0u8; UNSHARED_FILE_END + 2];
            let total = record.len() as u32;
            record[0..4].copy_from_slice(&total.to_ne_bytes());
            record[RETURNED_COMMON..RETURNED_COMMON + 4]
                .copy_from_slice(&(ATTR_CMN_RETURNED_ATTRS | BULK_COMMON).to_ne_bytes());
            record[RETURNED_FILE..RETURNED_FILE + 4].copy_from_slice(&FILE_UNSHARED.to_ne_bytes());
            let extended = if ext_returned {
                ATTR_CMNEXT_EXT_FLAGS
            } else {
                0
            };
            record[RETURNED_EXTENDED..RETURNED_EXTENDED + 4]
                .copy_from_slice(&extended.to_ne_bytes());
            let name_offset = (UNSHARED_FILE_END - BULK_NAME_REF) as i32;
            record[BULK_NAME_REF..BULK_NAME_REF + 4].copy_from_slice(&name_offset.to_ne_bytes());
            record[BULK_NAME_REF + 4..BULK_NAME_REF + 8].copy_from_slice(&2u32.to_ne_bytes());
            record[BULK_OBJTYPE..BULK_OBJTYPE + 4].copy_from_slice(&VREG.to_ne_bytes());
            record[BULK_FLAGS..BULK_FLAGS + 4].copy_from_slice(&uflags.to_ne_bytes());
            record[BULK_LINKCOUNT..BULK_LINKCOUNT + 4].copy_from_slice(&1u32.to_ne_bytes());
            record[BULK_ALLOCSIZE..BULK_ALLOCSIZE + 8].copy_from_slice(&8192i64.to_ne_bytes());
            record[UNSHARED_DATAALLOCSIZE..UNSHARED_DATAALLOCSIZE + 8]
                .copy_from_slice(&data.to_ne_bytes());
            record[UNSHARED_EXT_FLAGS..UNSHARED_EXT_FLAGS + 8]
                .copy_from_slice(&ext_flags.to_ne_bytes());
            record[UNSHARED_FILE_END] = b'f';
            record
        };
        let read = |record: Vec<u8>| {
            let mut seen = None;
            parse_bulk_batch_with_layout(&record, 1, BulkLayout::Unshared, &mut |entry| {
                seen = Some((entry.allocated, entry.private, entry.private_unknown));
                Ok::<(), std::convert::Infallible>(())
            })
            .unwrap();
            seen.unwrap()
        };
        // Clear flag: the data fork, not the whole allocation (a resource fork
        // is allocated too, and APFS's private size leaves it out).
        assert_eq!(read(record(true, 0, 4096, 0)), (8192, Some(4096), false));
        // Flags other than EF_MAY_SHARE_BLOCKS do not matter (a sparse file).
        assert_eq!(read(record(true, 0x10, 4096, 0)), (8192, Some(4096), false));
        assert_eq!(read(record(true, 0x41, 4096, 0)), (8192, None, true));
        assert_eq!(read(record(true, 0x1, 4096, 0)), (8192, None, true));
        assert_eq!(read(record(false, 0, 4096, 0)), (8192, None, true));
        assert_eq!(read(record(true, 0, 16384, 0)), (8192, None, true));
        assert_eq!(read(record(true, 0, -1, 0)), (8192, None, true));
        assert_eq!(
            read(record(true, 0, 4096, UF_COMPRESSED)),
            (8192, None, false)
        );
        // The data fork slot needs its file bit, like every other file slot.
        let mut missing = record(true, 0, 4096, 0);
        missing[RETURNED_FILE..RETURNED_FILE + 4].copy_from_slice(&FILE.to_ne_bytes());
        let mut out = Vec::new();
        assert!(matches!(
            parse_bulk_for_test(&missing, 1, BulkLayout::Unshared, &mut out),
            Err(BulkError::Unsupported)
        ));
        // Full never marks a file unknown.
        let mut full = Vec::new();
        parse_bulk_batch_with_layout(
            &record(true, 0x41, 4096, 0)[..],
            1,
            BulkLayout::Full,
            &mut |entry| {
                full.push(entry.private_unknown);
                Ok::<(), std::convert::Infallible>(())
            },
        )
        .unwrap_or(());
        assert!(full.iter().all(|unknown| !unknown));
    }

    /// The kernel's own answers: wherever `Unshared` claims a private size it
    /// equals the one `Full` reads, across the files whose blocks differ from
    /// their data fork or are shared: a resource fork, a large extended
    /// attribute, a sparse file, a compressed file, a clone and its source,
    /// an edited clone, and a hard link.
    #[cfg(target_os = "macos")]
    #[test]
    fn unshared_agrees_with_the_private_size_on_real_files() {
        use std::process::Command;

        let directory =
            std::env::temp_dir().join(format!("apfs-size-unshared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir(&directory).unwrap();
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut noise = |length: usize| {
            (0..length)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    state as u8
                })
                .collect::<Vec<_>>()
        };
        let write = |name: &str, data: &[u8]| {
            let path = directory.join(name);
            std::fs::write(&path, data).unwrap();
            std::fs::File::open(&path).unwrap().sync_all().unwrap();
            path
        };
        let run = |program: &str, args: &[&std::ffi::OsStr]| {
            assert!(
                Command::new(program).args(args).status().unwrap().success(),
                "{program}"
            );
        };

        write("solo", &noise(300_000));
        let forked = write("forked", &noise(10_000));
        std::fs::write(forked.join("..namedfork/rsrc"), noise(300_000)).unwrap();
        let attributed = write("attributed", &noise(10_000));
        let value = noise(200_000)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        run(
            "/usr/bin/xattr",
            &[
                "-wx".as_ref(),
                "org.devtrim.test".as_ref(),
                value.as_ref(),
                attributed.as_os_str(),
            ],
        );
        let sparse = directory.join("sparse");
        {
            use std::io::{Seek, Write};
            let mut file = std::fs::File::create(&sparse).unwrap();
            file.seek(std::io::SeekFrom::Start(50 << 20)).unwrap();
            file.write_all(&noise(100_000)).unwrap();
            file.sync_all().unwrap();
        }
        let source = write("source", &noise(400_000));
        run(
            "/bin/cp",
            &[
                "-c".as_ref(),
                source.as_os_str(),
                directory.join("clone").as_os_str(),
            ],
        );
        let edited = directory.join("edited");
        run(
            "/bin/cp",
            &["-c".as_ref(), source.as_os_str(), edited.as_os_str()],
        );
        {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .open(&edited)
                .unwrap();
            file.write_all(&noise(100_000)).unwrap();
            file.sync_all().unwrap();
        }
        std::fs::hard_link(directory.join("solo"), directory.join("linked")).unwrap();
        let plain = directory.join("plain");
        std::fs::create_dir(&plain).unwrap();
        std::fs::write(plain.join("text"), "compressible line\n".repeat(200_000)).unwrap();
        let compressed = directory.join("compressed");
        run(
            "/usr/bin/ditto",
            &[
                "--noclone".as_ref(),
                "--hfsCompression".as_ref(),
                plain.as_os_str(),
                compressed.as_os_str(),
            ],
        );
        let compressed_text = directory.join("compressed-text");
        std::fs::rename(compressed.join("text"), &compressed_text).unwrap();

        let read = |mode: BulkMode| {
            let mut buffer = BulkBuffer::new();
            let mut entries = std::collections::BTreeMap::new();
            visit_dir_bulk(&directory, mode, &mut buffer, |entry| {
                if entry.kind == EntryKind::File {
                    entries.insert(
                        entry.name.to_string_lossy().into_owned(),
                        (entry.allocated, entry.private, entry.private_unknown),
                    );
                }
                Ok::<(), std::convert::Infallible>(())
            })
            .unwrap();
            entries
        };
        let full = read(BulkMode::Full);
        let unshared = read(BulkMode::Unshared);
        assert_eq!(
            full.keys().collect::<Vec<_>>(),
            unshared.keys().collect::<Vec<_>>()
        );
        for (name, &(allocated, private, unknown)) in &unshared {
            let (full_allocated, full_private, full_unknown) = full[name];
            assert!(!full_unknown, "{name}");
            assert_eq!(allocated, full_allocated, "{name}");
            if !unknown {
                assert_eq!(
                    private, full_private,
                    "PV apfs/unshared-data-fork: {name}: {unshared:?} vs {full:?}"
                );
            }
        }
        // The fixture reaches each branch, so the agreement above is not vacuous.
        let (forked_allocated, forked_private, forked_unknown) = unshared["forked"];
        assert!(
            !forked_unknown && forked_private.is_some_and(|private| private < forked_allocated / 4)
        );
        assert_eq!(unshared["solo"].1, Some(unshared["solo"].0));
        for name in ["source", "clone", "edited"] {
            assert!(unshared[name].2, "{name} shares blocks: {unshared:?}");
        }
        assert_eq!(unshared["compressed-text"].1, None);
        assert!(!unshared["compressed-text"].2);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// The real kernel reply for both `file_blocks` and `visit_dir_bulk`,
    /// proving exact parity with `lstat` across regular files, clones, hard
    /// links, symlinks, and subdirectories.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_real_file_clone_and_bulk_directory_match_lstat() {
        use std::os::unix::fs::MetadataExt;
        use std::process::Command;

        let directory = std::env::temp_dir().join(format!("apfs-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir(&directory).unwrap();
        std::fs::create_dir(directory.join("nested")).unwrap();
        let source = directory.join("source");
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let data = (0..(8usize << 20))
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect::<Vec<_>>();
        std::fs::write(&source, &data).unwrap();
        std::fs::File::open(&source).unwrap().sync_all().unwrap();
        let measure = |path: &Path| {
            let metadata = std::fs::symlink_metadata(path).unwrap();
            (
                metadata.blocks() * 512,
                file_blocks(path, metadata.dev(), metadata.ino()),
                metadata,
            )
        };

        let (blocks, alone, metadata) = measure(&source);
        let alone = alone.expect("APFS reports a private size");
        assert_eq!(alone.allocated, blocks);
        assert_eq!(alone.private, blocks);
        assert_eq!(
            file_blocks(&source, metadata.dev(), metadata.ino() + 1),
            None
        );
        assert_eq!(
            file_blocks(&source, metadata.dev() + 1, metadata.ino()),
            None
        );
        assert_eq!(
            file_blocks(&directory, metadata.dev(), metadata.ino()),
            None
        );

        let clone = directory.join("clone");
        let status = Command::new("/bin/cp")
            .arg("-c")
            .arg(&source)
            .arg(&clone)
            .status()
            .unwrap();
        assert!(status.success());
        let hardlink = directory.join("hardlink");
        std::fs::hard_link(&source, &hardlink).unwrap();
        let link = directory.join("link");
        std::os::unix::fs::symlink(&clone, &link).unwrap();

        let mut buffer = BulkBuffer::default();
        let bulk = read_dir(&directory, BulkMode::Full, &mut buffer);
        assert_eq!(bulk.len(), 5, "{bulk:?}");
        let by_name = |name: &str| {
            bulk.iter()
                .find(|entry| entry.name == name)
                .unwrap_or_else(|| panic!("missing {name} in {bulk:?}"))
        };

        let bulk_source = by_name("source");
        let source_metadata = std::fs::symlink_metadata(&source).unwrap();
        assert_eq!(bulk_source.kind, EntryKind::File);
        assert_eq!(bulk_source.dev, source_metadata.dev());
        assert_eq!(bulk_source.ino, source_metadata.ino());
        assert_eq!(bulk_source.nlink, 2);
        assert_eq!(bulk_source.allocated, source_metadata.blocks() * 512);
        assert_eq!(
            bulk_source.modified,
            Some(source_metadata.modified().unwrap())
        );

        let bulk_clone = by_name("clone");
        let (_, clone_single, clone_metadata) = measure(&clone);
        let clone_single = clone_single.unwrap();
        assert_eq!(bulk_clone.kind, EntryKind::File);
        assert_eq!(bulk_clone.nlink, 1);
        assert_eq!(bulk_clone.allocated, clone_metadata.blocks() * 512);
        assert_eq!(bulk_clone.private, Some(clone_single.private));
        assert!(
            clone_single.private < blocks / 10,
            "clone private {clone_single:?}"
        );

        assert_eq!(by_name("nested").kind, EntryKind::Directory);
        assert!(!by_name("nested").mountpoint);
        assert_eq!(by_name("link").kind, EntryKind::Other);
        assert_eq!(by_name("hardlink").ino, source_metadata.ino());
        assert_eq!(by_name("hardlink").nlink, 2);

        // Verify all streaming modes and `visit_dir_names` match `lstat` while reusing one buffer.
        assert_eq!(read_dir(&directory, BulkMode::Full, &mut buffer), bulk);

        for mode in [BulkMode::SizeOnly, BulkMode::StatsNoPrivate] {
            let visited = read_dir(&directory, mode, &mut buffer);
            assert_eq!(visited.len(), bulk.len());
            for expected in &bulk {
                let actual = visited
                    .iter()
                    .find(|entry| entry.name == expected.name)
                    .unwrap();
                assert_eq!(actual.kind, expected.kind);
                assert_eq!(actual.dev, expected.dev);
                assert_eq!(actual.ino, expected.ino);
                assert_eq!(actual.nlink, expected.nlink);
                assert_eq!(actual.allocated, expected.allocated);
                assert_eq!(actual.private, None);
                assert_eq!(actual.mountpoint, expected.mountpoint);
                match mode {
                    BulkMode::SizeOnly => assert_eq!(actual.modified, None),
                    BulkMode::StatsNoPrivate => assert_eq!(actual.modified, expected.modified),
                    BulkMode::Full | BulkMode::Unshared => {}
                }
            }
        }

        let mut names = Vec::new();
        visit_dir_names(&directory, &mut buffer, |entry| {
            names.push((
                entry.name.to_os_string(),
                entry.kind,
                entry.dev,
                entry.mountpoint,
            ));
        })
        .unwrap();
        assert_eq!(names.len(), bulk.len());
        for expected in &bulk {
            let actual = names
                .iter()
                .find(|(name, _, _, _)| *name == expected.name)
                .unwrap();
            assert_eq!(actual.1, expected.kind);
            assert_eq!(actual.2, expected.dev);
            assert_eq!(actual.3, expected.mountpoint);
        }

        // Verify early visitor cancellation stops cleanly.
        let mut seen = 0usize;
        let stopped = visit_dir_bulk(&directory, BulkMode::SizeOnly, &mut buffer, |_| {
            seen += 1;
            if seen == 2 { Err("halted") } else { Ok(()) }
        });
        assert!(matches!(stopped, Err(BulkVisitError::Visitor("halted"))));
        assert_eq!(seen, 2);

        // Force multiple > 64 KiB `getattrlistbulk` batches in one directory.
        let many = directory.join("nested");
        for index in 0..1000 {
            std::fs::write(many.join(format!("entry-{index:04}.txt")), b"x").unwrap();
        }
        let mut counted = 0usize;
        visit_dir_names(&many, &mut buffer, |_| counted += 1).unwrap();
        assert_eq!(counted, 1000);
        let mut size_only_count = 0usize;
        visit_dir_bulk(&many, BulkMode::SizeOnly, &mut buffer, |entry| {
            assert_eq!(entry.kind, EntryKind::File);
            size_only_count += 1;
            Ok::<(), std::convert::Infallible>(())
        })
        .unwrap();
        assert_eq!(size_only_count, 1000);

        let link_metadata = std::fs::symlink_metadata(&link).unwrap();
        assert_eq!(
            file_blocks(&link, link_metadata.dev(), link_metadata.ino()),
            None
        );

        std::fs::remove_file(&hardlink).unwrap();
        std::fs::remove_file(&source).unwrap();
        let (_, survivor, _) = measure(&clone);
        let survivor = survivor.unwrap();
        assert_eq!(survivor.private, survivor.allocated);
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// Real macOS mount points report the parent's underlying `dev_t` in
    /// `ATTR_CMN_DEVID`, so `mountpoint` must flag every mounted volume whose
    /// `lstat` device differs from its parent directory.
    #[cfg(target_os = "macos")]
    #[test]
    fn bulk_mountpoint_flags_mounted_volumes_under_volumes_dir() {
        use std::os::unix::fs::MetadataExt;

        let mut buffer = BulkBuffer::new();
        let mut checked_mountpoints = 0usize;
        for directory in [
            Path::new("/Volumes"),
            Path::new("/System/Volumes"),
            Path::new("/"),
        ] {
            let Ok(parent_metadata) = std::fs::symlink_metadata(directory) else {
                continue;
            };
            let parent_dev = parent_metadata.dev();
            let mut entries = Vec::new();
            if visit_dir_bulk(directory, BulkMode::SizeOnly, &mut buffer, |entry| {
                entries.push((entry.name.to_os_string(), entry.kind, entry.mountpoint));
                Ok::<(), std::convert::Infallible>(())
            })
            .is_err()
            {
                continue;
            }
            let mut name_entries = Vec::new();
            visit_dir_names(directory, &mut buffer, |entry| {
                name_entries.push((entry.name.to_os_string(), entry.kind, entry.mountpoint));
            })
            .unwrap();
            assert_eq!(entries, name_entries);
            for (name, kind, mountpoint) in entries {
                if kind != EntryKind::Directory {
                    continue;
                }
                if let Ok(metadata) = std::fs::symlink_metadata(directory.join(&name))
                    && metadata.file_type().is_dir()
                    && metadata.dev() != parent_dev
                {
                    assert!(
                        mountpoint,
                        "mounted volume {} reported mountpoint=false",
                        directory.join(&name).display()
                    );
                    checked_mountpoints += 1;
                }
            }
        }
        assert!(
            checked_mountpoints > 0,
            "expected at least one mounted volume under /Volumes, /System/Volumes, or /"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn fd_has_acl_allow_distinguishes_absent_deny_and_allow_entries() {
        use std::os::unix::fs::OpenOptionsExt;
        use std::process::Command;

        let directory = std::env::temp_dir().join(format!(
            "apfs-size-acl-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = Command::new("/bin/chmod").arg("-N").arg(&self.0).status();
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(directory.clone());

        let opened = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&directory)
            .unwrap();
        assert!(!fd_has_acl_allow(&opened).unwrap());

        let chmod = |args: &[&str]| {
            let status = Command::new("/bin/chmod")
                .args(args)
                .arg(&directory)
                .status()
                .unwrap();
            assert!(status.success(), "chmod {args:?} failed");
        };
        chmod(&["+a", "group:everyone deny delete"]);
        assert!(!fd_has_acl_allow(&opened).unwrap());

        chmod(&["+a", "group:everyone allow add_file"]);
        assert!(fd_has_acl_allow(&opened).unwrap());

        chmod(&["-N"]);
        assert!(!fd_has_acl_allow(&opened).unwrap());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn empty_dir_skip_requires_entry_count_zero_access_and_non_firmlink() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        let directory = std::env::temp_dir().join(format!(
            "apfs-size-empty-skip-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let chmod_000 = directory.join("chmod_000");
        let chmod_111 = directory.join("chmod_111");
        let chmod_444 = directory.join("chmod_444");
        let acl_denied = directory.join("acl_denied");
        let accessible_empty = directory.join("accessible_empty");
        let non_empty = directory.join("non_empty");
        for sub in [
            &chmod_000,
            &chmod_111,
            &chmod_444,
            &acl_denied,
            &accessible_empty,
            &non_empty,
        ] {
            std::fs::create_dir(sub).unwrap();
        }
        std::fs::write(non_empty.join("file.txt"), b"hi").unwrap();

        struct Cleanup {
            root: std::path::PathBuf,
            chmod_dirs: Vec<std::path::PathBuf>,
            acl_dir: std::path::PathBuf,
        }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                use std::os::unix::fs::PermissionsExt;
                let _ = Command::new("/bin/chmod")
                    .arg("-N")
                    .arg(&self.acl_dir)
                    .status();
                for dir in &self.chmod_dirs {
                    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755));
                }
                let _ = std::fs::remove_dir_all(&self.root);
            }
        }
        let _cleanup = Cleanup {
            root: directory.clone(),
            chmod_dirs: vec![chmod_000.clone(), chmod_111.clone(), chmod_444.clone()],
            acl_dir: acl_denied.clone(),
        };

        std::fs::set_permissions(&chmod_000, std::fs::Permissions::from_mode(0o000)).unwrap();
        std::fs::set_permissions(&chmod_111, std::fs::Permissions::from_mode(0o111)).unwrap();
        std::fs::set_permissions(&chmod_444, std::fs::Permissions::from_mode(0o444)).unwrap();

        let acl_status = Command::new("/bin/chmod")
            .args(["+a", "group:everyone deny list,search"])
            .arg(&acl_denied)
            .status()
            .unwrap();
        assert!(acl_status.success(), "chmod +a failed");

        let mut buffer = BulkBuffer::new();
        for mode in [
            BulkMode::Full,
            BulkMode::SizeOnly,
            BulkMode::StatsNoPrivate,
            BulkMode::Unshared,
        ] {
            let mut seen = std::collections::BTreeMap::new();
            visit_dir_bulk(&directory, mode, &mut buffer, |entry| {
                seen.insert(
                    entry.name.to_string_lossy().into_owned(),
                    (entry.dir_entry_count, entry.can_skip_empty),
                );
                Ok::<(), std::convert::Infallible>(())
            })
            .unwrap();
            assert_eq!(seen["accessible_empty"], (Some(0), true));
            assert_eq!(seen["non_empty"], (Some(1), false));
            assert_eq!(seen["chmod_000"], (Some(0), false));
            assert_eq!(seen["chmod_111"], (Some(0), false));
            assert_eq!(seen["chmod_444"], (Some(0), false));
            assert_eq!(seen["acl_denied"], (Some(0), false));
        }

        let mut names_seen = std::collections::BTreeMap::new();
        visit_dir_names(&directory, &mut buffer, |entry| {
            names_seen.insert(
                entry.name.to_string_lossy().into_owned(),
                (entry.dir_entry_count, entry.can_skip_empty),
            );
        })
        .unwrap();
        assert_eq!(names_seen["accessible_empty"], (Some(0), true));
        assert_eq!(names_seen["non_empty"], (Some(1), false));
        assert_eq!(names_seen["chmod_000"], (Some(0), false));
        assert_eq!(names_seen["chmod_111"], (Some(0), false));
        assert_eq!(names_seen["chmod_444"], (Some(0), false));
        assert_eq!(names_seen["acl_denied"], (Some(0), false));

        // Opening the unreadable empty dirs still produces PermissionDenied.
        assert!(matches!(
            visit_dir_names(&chmod_000, &mut buffer, |_| {}),
            Err(BulkError::Io(error)) if error.kind() == std::io::ErrorKind::PermissionDenied
        ));
        assert!(matches!(
            visit_dir_names(&acl_denied, &mut buffer, |_| {}),
            Err(BulkError::Io(error)) if error.kind() == std::io::ErrorKind::PermissionDenied
        ));

        // Synthetic VDIR with SF_FIRMLINK or SF_DATALESS must never set can_skip_empty.
        for special_flag in [SF_FIRMLINK, SF_DATALESS] {
            let spec = BulkLayout::Names.spec();
            let dir_end = spec.common_end + DIR_ATTRS_LEN;
            let name = b"firm\0";
            let mut record = vec![0u8; dir_end + name.len()];
            let total = record.len() as u32;
            record[0..4].copy_from_slice(&total.to_ne_bytes());
            record[RETURNED_COMMON..RETURNED_COMMON + 4]
                .copy_from_slice(&(ATTR_CMN_RETURNED_ATTRS | BULK_COMMON_NAMES).to_ne_bytes());
            record[RETURNED_DIR..RETURNED_DIR + 4]
                .copy_from_slice(&(ATTR_DIR_ENTRYCOUNT | ATTR_DIR_MOUNTSTATUS).to_ne_bytes());
            let name_offset = (dir_end - BULK_NAME_REF) as i32;
            record[BULK_NAME_REF..BULK_NAME_REF + 4].copy_from_slice(&name_offset.to_ne_bytes());
            record[BULK_NAME_REF + 4..BULK_NAME_REF + 8]
                .copy_from_slice(&(name.len() as u32).to_ne_bytes());
            record[BULK_OBJTYPE..BULK_OBJTYPE + 4].copy_from_slice(&VDIR.to_ne_bytes());
            record[spec.flags_offset.unwrap()..spec.flags_offset.unwrap() + 4]
                .copy_from_slice(&special_flag.to_ne_bytes());
            record[spec.useraccess_offset.unwrap()..spec.useraccess_offset.unwrap() + 4]
                .copy_from_slice(&(USERACCESS_R_OK | USERACCESS_X_OK).to_ne_bytes());
            record[dir_end..].copy_from_slice(name);
            let mut flag_skip = None;
            parse_bulk_batch_with_layout(&record, 1, BulkLayout::Names, &mut |entry| {
                flag_skip = Some((entry.dir_entry_count, entry.can_skip_empty));
                Ok::<(), std::convert::Infallible>(())
            })
            .unwrap();
            assert_eq!(
                flag_skip,
                Some((Some(0), false)),
                "flag {special_flag:#x} must disable empty-dir skip"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn path_has_acl_allow_matches_files_dirs_symlinks_and_fails_closed() {
        use std::os::unix::fs::symlink;
        use std::process::Command;

        let dir = std::env::temp_dir().join(format!("apfs-size-path-acl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let plain = dir.join("plain");
        let deny_file = dir.join("deny");
        let allow_file = dir.join("allow-file");
        let allow_dir = dir.join("allow-dir");
        let allow_link = dir.join("allow-link");
        let missing = dir.join("missing");

        std::fs::write(&plain, b"x").unwrap();
        std::fs::write(&deny_file, b"x").unwrap();
        std::fs::write(&allow_file, b"x").unwrap();
        std::fs::create_dir(&allow_dir).unwrap();
        symlink(&plain, &allow_link).unwrap();

        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for name in ["deny", "allow-file", "allow-dir", "allow-link"] {
                    let _ = Command::new("/bin/chmod")
                        .args(["-h", "-N"])
                        .arg(self.0.join(name))
                        .status();
                }
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let fifo = dir.join("pipe");
        let sock = dir.join("sock");
        let unreadable = dir.join("unreadable");
        assert!(
            Command::new("/usr/bin/mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        std::fs::write(&unreadable, b"secret").unwrap();
        std::fs::set_permissions(
            &unreadable,
            std::os::unix::fs::PermissionsExt::from_mode(0o000),
        )
        .unwrap();
        struct RestoreMode(std::path::PathBuf);
        impl Drop for RestoreMode {
            fn drop(&mut self) {
                let _ = std::fs::set_permissions(
                    &self.0,
                    std::os::unix::fs::PermissionsExt::from_mode(0o600),
                );
            }
        }
        let _restore = RestoreMode(unreadable.clone());

        assert!(
            Command::new("/bin/chmod")
                .args(["+a", "group:everyone deny delete"])
                .arg(&deny_file)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("/bin/chmod")
                .args(["+a", "group:everyone allow read"])
                .arg(&allow_file)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("/bin/chmod")
                .args(["+a", "group:everyone allow list"])
                .arg(&allow_dir)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("/bin/chmod")
                .args(["-h", "+a", "group:everyone allow read"])
                .arg(&allow_link)
                .status()
                .unwrap()
                .success()
        );

        assert!(!path_has_acl_allow(&plain).unwrap());
        assert!(!path_has_acl_allow(&deny_file).unwrap());
        assert!(path_has_acl_allow(&allow_file).unwrap());
        assert!(path_has_acl_allow(&allow_dir).unwrap());
        assert!(path_has_acl_allow(&allow_link).unwrap());
        assert!(!path_has_acl_allow(&fifo).unwrap());
        assert!(!path_has_acl_allow(&sock).unwrap());
        drop(listener);
        assert!(!path_has_acl_allow(&unreadable).unwrap());
        assert_eq!(
            path_has_acl_allow(&missing).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        for sys_dir in ["/", "/private", "/var", "/tmp"] {
            assert!(
                path_has_acl_allow(std::path::Path::new(sys_dir)).is_ok(),
                "system dir {sys_dir} must inspect cleanly"
            );
        }
    }

    #[test]
    fn parse_volume_case_insensitive_decodes_valid_and_rejects_malformed_buffers() {
        let build = |returned_vol: u32, capabilities: u32, valid: u32| -> [u8; VOL_CAPS_END] {
            let mut buffer = [0u8; VOL_CAPS_END];
            buffer[0..4].copy_from_slice(&(VOL_CAPS_END as u32).to_ne_bytes());
            buffer[RETURNED_VOL..RETURNED_VOL + 4].copy_from_slice(&returned_vol.to_ne_bytes());
            buffer[VOL_CAPS_FORMAT_CAPS..VOL_CAPS_FORMAT_CAPS + 4]
                .copy_from_slice(&capabilities.to_ne_bytes());
            buffer[VOL_CAPS_FORMAT_VALID..VOL_CAPS_FORMAT_VALID + 4]
                .copy_from_slice(&valid.to_ne_bytes());
            buffer
        };
        assert_eq!(
            parse_volume_case_insensitive(&build(
                ATTR_VOL_CAPABILITIES,
                0,
                VOL_CAP_FMT_CASE_SENSITIVE
            )),
            Some(true)
        );
        assert_eq!(
            parse_volume_case_insensitive(&build(
                ATTR_VOL_CAPABILITIES,
                VOL_CAP_FMT_CASE_SENSITIVE,
                VOL_CAP_FMT_CASE_SENSITIVE
            )),
            Some(false)
        );
        assert_eq!(
            parse_volume_case_insensitive(&build(ATTR_VOL_CAPABILITIES, 0, 0)),
            None
        );
        assert_eq!(
            parse_volume_case_insensitive(&build(0, 0, VOL_CAP_FMT_CASE_SENSITIVE)),
            None
        );
        assert_eq!(parse_volume_case_insensitive(&[0u8; 12]), None);
    }

    #[test]
    fn count_snapshot_batch_validates_entries_and_rejects_errors() {
        let build_record = |name: &[u8], error_code: Option<u32>| -> Vec<u8> {
            let common = ATTR_CMN_RETURNED_ATTRS
                | ATTR_CMN_NAME
                | if error_code.is_some() {
                    ATTR_CMN_ERROR
                } else {
                    0
                };
            let name_ref_offset = if error_code.is_some() {
                SNAPSHOT_HEADER_END + 4
            } else {
                SNAPSHOT_HEADER_END
            };
            let name_offset: i32 = 8;
            let name_len = name.len() + 1;
            let total_len = (name_ref_offset + 8 + name_len + 3) & !3;
            let mut record = vec![0u8; total_len];
            record[0..4].copy_from_slice(&(total_len as u32).to_ne_bytes());
            record[RETURNED_COMMON..RETURNED_COMMON + 4].copy_from_slice(&common.to_ne_bytes());
            if let Some(code) = error_code {
                record[SNAPSHOT_HEADER_END..SNAPSHOT_HEADER_END + 4]
                    .copy_from_slice(&code.to_ne_bytes());
            }
            record[name_ref_offset..name_ref_offset + 4]
                .copy_from_slice(&name_offset.to_ne_bytes());
            record[name_ref_offset + 4..name_ref_offset + 8]
                .copy_from_slice(&(name_len as u32).to_ne_bytes());
            record[name_ref_offset + 8..name_ref_offset + 8 + name.len()].copy_from_slice(name);
            record
        };
        let mut batch = build_record(b"snap-a", None);
        batch.extend_from_slice(&build_record(b"snap-b", Some(0)));
        assert_eq!(count_snapshot_batch(&batch, 2), Some(2));

        let failing = build_record(b"snap-err", Some(libc_eio() as u32));
        assert_eq!(count_snapshot_batch(&failing, 1), None);

        let empty_name = build_record(b"", None);
        assert_eq!(count_snapshot_batch(&empty_name, 1), None);

        // Name offset overlapping the 8-byte `attrreference_t` must fail closed.
        let mut overlapping = build_record(b"snap-a", None);
        overlapping[SNAPSHOT_HEADER_END..SNAPSHOT_HEADER_END + 4]
            .copy_from_slice(&4_i32.to_ne_bytes());
        assert_eq!(count_snapshot_batch(&overlapping, 1), None);

        // Missing NUL terminator inside `name_length` must fail closed.
        let mut unterminated = build_record(b"snap-a", None);
        unterminated[SNAPSHOT_HEADER_END + 4..SNAPSHOT_HEADER_END + 8]
            .copy_from_slice(&6_u32.to_ne_bytes());
        assert_eq!(count_snapshot_batch(&unterminated, 1), None);

        // Non-zero byte after the NUL terminator within `name_length` must fail closed.
        let mut bad_padding = build_record(b"snap-a\0x", None);
        bad_padding[SNAPSHOT_HEADER_END + 4..SNAPSHOT_HEADER_END + 8]
            .copy_from_slice(&8_u32.to_ne_bytes());
        assert_eq!(count_snapshot_batch(&bad_padding, 1), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_volume_probes_succeed_on_root_and_tempdir() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        use std::sync::atomic::{AtomicU64, Ordering};

        struct TempDirGuard(std::path::PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
                let _ = std::fs::remove_dir(&self.0);
            }
        }

        let root_dev = std::fs::symlink_metadata("/").unwrap().dev();
        assert!(volume_snapshot_count(Path::new("/"), root_dev).is_some());
        assert_eq!(
            volume_snapshot_count(Path::new("/"), root_dev.wrapping_add(1)),
            None
        );

        // Exclusively create a disposable fixture directory via atomic `mkdir`
        // (never recursively deleting any pre-existing path).
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let temp = std::env::temp_dir();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let probe_dir = loop {
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = temp.join(format!("devtrim-exec-only-{pid}-{nanos}-{seq}"));
            match std::fs::create_dir(&candidate) {
                Ok(()) => break TempDirGuard(candidate),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("failed to create test dir {}: {error}", candidate.display()),
            }
        };

        // Empty readable directory on standard macOS APFS reports `Some(false)`
        // (or `None` on a case-sensitive volume), never `Some(true)`.
        assert_ne!(
            dir_entry_present_or_case_insensitive_absent(&probe_dir.0, ".git"),
            Some(true)
        );
        // Existing child is detected via the same open descriptor.
        let marker = probe_dir.0.join(".git");
        std::fs::create_dir(&marker).unwrap();
        assert_eq!(
            dir_entry_present_or_case_insensitive_absent(&probe_dir.0, ".git"),
            Some(true)
        );
        std::fs::remove_dir(&marker).unwrap();

        // An execute-only directory cannot be read via `O_RDONLY` and must
        // return `None` so callers fall back to `read_dir` and surface EACCES.
        std::fs::set_permissions(&probe_dir.0, std::fs::Permissions::from_mode(0o111)).unwrap();
        let outcome = dir_entry_present_or_case_insensitive_absent(&probe_dir.0, ".git");
        assert_eq!(outcome, None);
    }
}
