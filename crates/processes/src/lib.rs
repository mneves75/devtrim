//! What the running processes of a Mac hold: the folder each works in, the
//! files it has open and the files mapped into it.
//!
//! The kernel answers through `libproc` and `sysctl(3)` in milliseconds, where
//! starting `pgrep` and `lsof` takes seconds on a busy machine. It names a held
//! file as `fcntl(F_GETPATH)` names an open one, so the two can be compared.
//! Every call here only reads. One about a folder also reads that folder's
//! attributes, so a dead network mount can hold it: the caller sets the limit.

#![deny(unsafe_code)]
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, reason = "test assertions fail by panicking")
)]

use std::ffi::{OsStr, OsString, c_char, c_int, c_void};
use std::io;
use std::mem::MaybeUninit;
use std::ops::Range;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

// `sys/proc_info.h`, where the `libc` crate leaves them out.
const PROC_UID_ONLY: u32 = 4;
const PROC_PIDFDVNODEPATHINFO: c_int = 2;
const PROC_PIDUNIQIDENTIFIERINFO: c_int = 17;
/// `PROC_PIDREGIONPATHINFO` for file-backed mappings alone. The public header
/// leaves it out, but `lsof` asks it: walking every mapping takes 20 times the
/// processor time.
const PROC_PIDREGIONPATHINFO2: c_int = 22;

/// The most an argument block can hold (`ARG_MAX`, `sys/syslimits.h`). The longest
/// command line macOS 27 starts leaves 20 bytes of it free, so none is cut.
const ARG_MAX: usize = 1024 * 1024;

/// The shortest path that may have lost its front. The kernel has room for
/// 1,023 bytes and leaves out folders from the top until the rest fits, which
/// still starts with a slash. One name takes up to 765 bytes.
const MAY_BE_CUT: usize = 1023 - 765;

/// A running process, told from a later one given its id by when it started.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Process {
    pub id: i32,
    started: (u64, u64),
    /// The file name of its program, up to 31 bytes of it.
    pub name: OsString,
}

/// How a process was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    /// The path as it was given, so a link here keeps its own name: a virtual
    /// environment's `python` is a process named `python3.13`.
    pub path: PathBuf,
    /// Its arguments, the name it was called by first.
    pub arguments: Vec<OsString>,
}

/// Reusable scratch buffer for `KERN_PROCARGS2` reads across many processes.
/// Avoids allocating and zero-filling a fresh `ARG_MAX` buffer per process.
pub struct ArgBuffer {
    buffer: Box<[MaybeUninit<u8>]>,
    ranges: Vec<Range<usize>>,
}

impl ArgBuffer {
    pub fn new() -> Self {
        Self {
            buffer: Box::new_uninit_slice(ARG_MAX),
            ranges: Vec::new(),
        }
    }
}

impl Default for ArgBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Zero-allocation borrowed view of a parsed `KERN_PROCARGS2` command line.
pub struct CommandLineRef<'a> {
    bytes: &'a [u8],
    path: Range<usize>,
    arguments: &'a [Range<usize>],
}

impl<'a> CommandLineRef<'a> {
    pub fn path(&self) -> &'a Path {
        Path::new(OsStr::from_bytes(&self.bytes[self.path.clone()]))
    }

    pub fn arguments(&self) -> impl Iterator<Item = &'a OsStr> + '_ {
        self.arguments
            .iter()
            .map(|range| OsStr::from_bytes(&self.bytes[range.clone()]))
    }
}

/// A file or folder a process holds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Held {
    /// The name it has now, or had when it was deleted.
    Named(PathBuf),
    /// One the kernel cannot name, on this device, numbered as `std` does.
    Unnamed { device: u64 },
}

/// The ids of the processes that run as `user`, among them those that have
/// exited and wait for their parent. The kernel describes no others: `ps`, which
/// runs as root whoever starts it, is not one of its starter's.
pub fn running_as(user: u32) -> io::Result<Vec<i32>> {
    #[allow(unsafe_code, reason = "proc_listpids(3) is a C call")]
    // SAFETY: writes process ids into at most `size` bytes of `buffer`.
    list(4096, |buffer, size| unsafe {
        libc::proc_listpids(PROC_UID_ONLY, user, buffer, size)
    })
}

/// Which start of a program process `id` is at. The kernel numbers every start on
/// the Mac, so another number means another process or that this one became
/// another program. `None` when it does not say.
pub fn version(id: i32) -> Option<i32> {
    ask::<Identity>(id, PROC_PIDUNIQIDENTIFIERINFO, 0)
        .ok()
        .map(|identity| identity.version)
}

/// An error about a process may only mean that it is exiting or starting
/// another program, which is over a moment later.
impl Process {
    /// The process `id`, or `None` when nothing runs under it.
    pub fn read(id: i32) -> io::Result<Option<Self>> {
        let info: Option<libc::proc_bsdinfo> =
            unless(libc::ESRCH, ask(id, libc::PROC_PIDTBSDINFO, 0))?;
        Ok(info.map(|info| Self {
            id,
            started: (info.pbi_start_tvsec, info.pbi_start_tvusec),
            // The longer name is empty when the kernel has registered none.
            name: match info.pbi_name[0] {
                0 => text(&info.pbi_comm),
                _ => text(&info.pbi_name),
            },
        }))
    }

    /// `answer`, unless this process has exited: another may have its id by now.
    fn own<T>(&self, answer: T) -> io::Result<T> {
        match Self::read(self.id)? {
            Some(now) if now.started == self.started => Ok(answer),
            _ => Err(io::Error::from_raw_os_error(libc::ESRCH)),
        }
    }

    /// How it was started.
    pub fn command_line(&self) -> io::Result<CommandLine> {
        let mut scratch = ArgBuffer::new();
        let view = self.read_command_line(&mut scratch)?;
        Ok(CommandLine {
            path: view.path().to_path_buf(),
            arguments: view.arguments().map(OsStr::to_os_string).collect(),
        })
    }

    /// Reads how this process was started into `scratch` without allocating
    /// per process in steady state.
    pub fn read_command_line<'a>(
        &self,
        scratch: &'a mut ArgBuffer,
    ) -> io::Result<CommandLineRef<'a>> {
        let size = argument_block_into(self.id, &mut scratch.buffer)?;
        self.own(())?;
        #[allow(unsafe_code, reason = "sysctl initialized the first `size` bytes")]
        // SAFETY: `argument_block_into` succeeded and verified `size <= scratch.buffer.len()`.
        let bytes =
            unsafe { std::slice::from_raw_parts(scratch.buffer.as_ptr().cast::<u8>(), size) };
        let path = parse_command_line_ranges(bytes, &mut scratch.ranges)?;
        Ok(CommandLineRef {
            bytes,
            path,
            arguments: &scratch.ranges,
        })
    }

    /// The folder it works in.
    pub fn folder(&self) -> io::Result<Held> {
        let folders: libc::proc_vnodepathinfo = ask(self.id, libc::PROC_PIDVNODEPATHINFO, 0)?;
        let folder = held(&folders.pvi_cdir)
            .ok_or_else(|| io::Error::other("the kernel names no folder for it"))?;
        self.own(folder)
    }

    /// Every file mapped into it: its program and each library it loaded.
    pub fn mapped(&self) -> io::Result<Vec<Held>> {
        let mut files = Vec::new();
        let mut address = 0;
        // Asking past the last mapping is an invalid argument. A file on a disk
        // that was ejected by force is passed over, and does not end the list.
        while let Some(region) = unless(
            libc::EINVAL,
            ask::<Region>(self.id, PROC_PIDREGIONPATHINFO2, address),
        )? {
            files.extend(held(&region.file));
            let end = region.start.checked_add(region.size);
            address = end
                .filter(|end| *end > address)
                .ok_or_else(|| io::Error::other("the kernel lists its mapped files in no order"))?;
        }
        if files.is_empty() {
            return Err(io::Error::other("the kernel names no program for it"));
        }
        self.own(files)
    }

    /// Its folder, every file it has open and every file mapped into it.
    pub fn files(&self) -> io::Result<Vec<Held>> {
        let mut files = self.mapped()?;
        files.push(self.folder()?);
        for [descriptor, kind] in descriptors(self.id)? {
            if kind == libc::PROX_FDTYPE_VNODE {
                // One closed since the list was read is a bad descriptor.
                let open = unless(libc::EBADF, open_file(self.id, descriptor))?;
                files.extend(open.and_then(|open| held(&open.file)));
            }
        }
        self.own(files)
    }
}

/// The C structs the kernel fills in. All are integers, so any bytes are one.
trait Answer: Copy {}
impl Answer for libc::proc_bsdinfo {}
impl Answer for libc::proc_vnodepathinfo {}
impl Answer for Region {}
impl Answer for OpenFile {}
impl Answer for Identity {}

/// `struct proc_regionwithpathinfo`: `proc_regioninfo`, whose first 80 bytes
/// describe the mapping, then the file.
#[derive(Clone, Copy)]
#[repr(C)]
struct Region {
    _state: [u64; 10],
    start: u64,
    size: u64,
    file: libc::vnode_info_path,
}

/// `struct vnode_fdinfowithpath`: `proc_fileinfo`'s 24 bytes, then the file.
#[derive(Clone, Copy)]
#[repr(C)]
struct OpenFile {
    _state: [u64; 3],
    file: libc::vnode_info_path,
}

/// `struct proc_uniqidentifierinfo`: the program's UUID and the numbers of the
/// process and its parent, then the version, the parent's and what is reserved.
#[derive(Clone, Copy)]
#[repr(C)]
struct Identity {
    _numbers: [u64; 4],
    version: i32,
    _parent: i32,
    _reserved: [u64; 2],
}

/// One answer of a fixed size, or the error the call left.
#[allow(unsafe_code, reason = "reads the struct a C call filled in")]
fn answer<T: Answer>(call: impl FnOnce(*mut c_void, c_int) -> c_int) -> io::Result<T> {
    let mut answer = MaybeUninit::<T>::zeroed();
    let size = size_of::<T>() as c_int;
    match call(answer.as_mut_ptr().cast(), size) {
        // SAFETY: zeroed bytes are a `T`, and so is whatever was written over them.
        written if written == size => Ok(unsafe { answer.assume_init() }),
        written if written > 0 => Err(io::Error::other("the kernel gave a short answer")),
        _ => Err(io::Error::last_os_error()),
    }
}

/// A list the kernel cuts short when it does not fit, so one that fills its
/// room is asked for again with twice as much. None of the lists asked for here
/// is ever empty, and an empty one is how the calls report an error.
fn list<T: Clone + Default>(
    mut room: usize,
    call: impl Fn(*mut c_void, c_int) -> c_int,
) -> io::Result<Vec<T>> {
    loop {
        let mut items = vec![T::default(); room];
        let size = size_of_val(items.as_slice()) as c_int;
        let written = usize::try_from(call(items.as_mut_ptr().cast(), size)).unwrap_or(0);
        if written == 0 {
            return Err(io::Error::last_os_error());
        }
        if written < size_of_val(items.as_slice()) {
            if !written.is_multiple_of(size_of::<T>()) {
                return Err(io::Error::other("the kernel gave a short answer"));
            }
            items.truncate(written / size_of::<T>());
            return Ok(items);
        }
        room *= 2;
    }
}

#[allow(unsafe_code, reason = "proc_pidinfo(3) is a C call")]
fn ask<T: Answer>(id: i32, question: c_int, argument: u64) -> io::Result<T> {
    // SAFETY: writes at most `size` bytes into `buffer`.
    answer(|buffer, size| unsafe { libc::proc_pidinfo(id, question, argument, buffer, size) })
}

/// Each open descriptor and what kind it is (`struct proc_fdinfo`).
#[allow(unsafe_code, reason = "proc_pidinfo(3) is a C call")]
fn descriptors(id: i32) -> io::Result<Vec<[c_int; 2]>> {
    // SAFETY: writes pairs of integers into at most `size` bytes of `buffer`.
    list(1024, |buffer, size| unsafe {
        libc::proc_pidinfo(id, libc::PROC_PIDLISTFDS, 0, buffer, size)
    })
}

#[allow(unsafe_code, reason = "proc_pidfdinfo(3) is a C call")]
fn open_file(id: i32, descriptor: c_int) -> io::Result<OpenFile> {
    // SAFETY: writes at most `size` bytes into `buffer`.
    answer(|buffer, size| unsafe {
        libc::proc_pidfdinfo(id, descriptor, PROC_PIDFDVNODEPATHINFO, buffer, size)
    })
}

#[allow(unsafe_code, reason = "sysctl(3) is a C call")]
fn argument_block_into(id: i32, block: &mut [MaybeUninit<u8>]) -> io::Result<usize> {
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, id];
    let mut size = block.len();
    // SAFETY: writes at most `size` bytes into `block`, then how many into `size`.
    let status = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            name.len() as u32,
            block.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    if size > block.len() {
        return Err(io::Error::other("the kernel overran the argument buffer"));
    }
    Ok(size)
}

/// Parses a `KERN_PROCARGS2` block into a `path` byte range and `ranges` for
/// each argument, allocating only when `ranges` needs to grow.
fn parse_command_line_ranges(
    block: &[u8],
    ranges: &mut Vec<Range<usize>>,
) -> io::Result<Range<usize>> {
    ranges.clear();
    let short = || io::Error::other("the kernel gave a short command line");
    let (count_bytes, strings) = block.split_first_chunk().ok_or_else(short)?;
    let count = usize::try_from(c_int::from_ne_bytes(*count_bytes)).map_err(|_| short())?;
    let base = count_bytes.len();
    let Some(position) = strings.iter().position(|byte| *byte == 0) else {
        return Err(short());
    };
    let path_end = base + position;
    let mut cursor = path_end + 1;
    let path = base..path_end;
    while cursor < block.len() && block[cursor] == 0 {
        cursor += 1;
    }
    while ranges.len() < count && cursor < block.len() {
        let rest = &block[cursor..];
        let Some(position) = rest.iter().position(|byte| *byte == 0) else {
            return Err(short());
        };
        let end = cursor + position;
        ranges.push(cursor..end);
        cursor = end + 1;
    }
    if ranges.len() < count {
        return Err(short());
    }
    Ok(path)
}

/// A `KERN_PROCARGS2` block: how many arguments there are, the path, padding,
/// each argument, then the environment, every string ended by a zero byte. The
/// process can overwrite all but the count. A block with fewer strings than it
/// counts was cut short, and what it lacks may be what is looked for.
pub fn parse_command_line(block: &[u8]) -> io::Result<CommandLine> {
    let mut ranges = Vec::new();
    let path = parse_command_line_ranges(block, &mut ranges)?;
    Ok(CommandLine {
        path: PathBuf::from(OsString::from_vec(block[path].to_vec())),
        arguments: ranges
            .into_iter()
            .map(|range| OsString::from_vec(block[range].to_vec()))
            .collect(),
    })
}

/// `None` for the one error that only says there is nothing to tell.
fn unless<T>(expected: c_int, answer: io::Result<T>) -> io::Result<Option<T>> {
    match answer {
        Err(error) if error.raw_os_error() == Some(expected) => Ok(None),
        answer => answer.map(Some),
    }
}

/// The file or folder a kernel answer describes. `None` when it describes none,
/// as no file has inode 0, or a deleted file, which lies in no folder, by what
/// may be only the end of its old name.
///
/// A short name that leads nowhere is still believed: a deleted folder keeps its
/// links, so it looks the same, and agents often sit in one.
fn held(info: &libc::vnode_info_path) -> Option<Held> {
    let status = &info.vip_vi.vi_stat;
    let device = status.vst_dev.cast_signed() as u64;
    let path = PathBuf::from(text(info.vip_path.as_flattened()));
    let leads_there = || {
        std::fs::symlink_metadata(&path)
            .is_ok_and(|found| (found.dev(), found.ino()) == (device, status.vst_ino))
    };
    match path.as_os_str().len() {
        1..MAY_BE_CUT => Some(Held::Named(path)),
        MAY_BE_CUT.. if leads_there() => Some(Held::Named(path)),
        _ if status.vst_ino == 0 || status.vst_nlink == 0 => None,
        _ => Some(Held::Unnamed { device }),
    }
}

/// A C string: everything before the first zero byte.
fn text(characters: &[c_char]) -> OsString {
    let bytes = characters.iter().map(|character| character.cast_unsigned());
    OsString::from_vec(bytes.take_while(|byte| *byte != 0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    /// A real process, ended and reaped when the test ends.
    struct Running(Child, tempfile::TempDir);

    impl Drop for Running {
        fn drop(&mut self) {
            self.0.kill().ok();
            self.0.wait().ok();
        }
    }

    /// `cat` started through a link called `name`, in a folder of its own. It
    /// waits for input that never comes, so it cannot outlive the test.
    fn running(name: &str) -> (Running, Process) {
        let folder = tempfile::tempdir().unwrap();
        symlink("/bin/cat", folder.path().join(name)).unwrap();
        let child = Command::new(folder.path().join(name))
            .args(["-", "--flag"])
            .current_dir(folder.path())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let id = i32::try_from(child.id()).unwrap();
        (Running(child, folder), Process::read(id).unwrap().unwrap())
    }

    fn this_user() -> u32 {
        std::fs::metadata(std::env::temp_dir()).unwrap().uid()
    }

    #[test]
    fn a_process_is_listed_with_its_name_folder_arguments_and_program() {
        let (child, process) = running("python");
        let listed = running_as(this_user()).unwrap();
        assert!(listed.contains(&process.id));
        // The kernel describes no process of another user, such as root's first.
        assert!(!listed.contains(&1), "PV processes/this-user-only");
        let folder = child.1.path().canonicalize().unwrap();
        assert_eq!(process.folder().unwrap(), Held::Named(folder));

        // Started through a link, it is registered under its program's name.
        assert_eq!(process.name, "cat");
        let started = process.command_line().unwrap();
        assert_eq!(started.path, child.1.path().join("python"));
        assert_eq!(started.arguments[1..], ["-", "--flag"]);
        let program = Held::Named("/bin/cat".into());
        assert!(process.mapped().unwrap().contains(&program));
    }

    #[test]
    fn a_folder_is_named_as_it_is_now_or_was_when_deleted() {
        let (child, process) = running("node");
        let before = child.1.path().canonicalize().unwrap();
        let after = before.with_extension("renamed");
        std::fs::rename(&before, &after).unwrap();
        assert_eq!(process.folder().unwrap(), Held::Named(after.clone()));
        std::fs::remove_dir_all(&after).unwrap();
        assert_eq!(process.folder().unwrap(), Held::Named(after));
    }

    /// Eight folders of 200 bytes, entered one by one, as no call takes a path
    /// this long. The kernel names the last five or so, from the root.
    #[test]
    fn a_folder_too_deep_to_name_has_no_name() {
        let folder = tempfile::tempdir().unwrap();
        let descend = "for _ in 1 2 3 4 5 6 7 8; do mkdir $0 && cd -P $0 || exit 1; done; exec cat";
        let child = Command::new("/bin/sh")
            .args(["-c", descend, &"d".repeat(200)])
            .current_dir(folder.path())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let id = i32::try_from(child.id()).unwrap();
        let _child = Running(child, folder);
        let there = loop {
            let process = Process::read(id).unwrap().unwrap();
            if process.name == "cat" {
                break process.folder().unwrap();
            }
        };
        assert!(
            matches!(there, Held::Unnamed { .. }),
            "PV processes/cut-name: {there:?}"
        );
    }

    /// Its old name is long enough to have lost its front.
    #[test]
    fn a_deleted_file_without_a_whole_name_is_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().canonicalize().unwrap().join("f".repeat(255));
        let _open = std::fs::File::create(&path).unwrap();
        let this = Process::read(i32::try_from(std::process::id()).unwrap());
        let this = this.unwrap().unwrap();
        assert!(this.files().unwrap().contains(&Held::Named(path.clone())));
        std::fs::remove_file(&path).unwrap();
        let files = this.files().unwrap();
        assert!(
            !files
                .iter()
                .any(|held| matches!(held, Held::Unnamed { .. })),
            "PV processes/deleted-file"
        );
    }

    #[test]
    fn an_exited_process_answers_nothing_even_when_its_id_is_reused() {
        let (mut child, process) = running("node");
        let answers = |process: &Process| {
            [
                process.folder().is_ok(),
                process.command_line().is_ok(),
                process.files().is_ok(),
            ]
        };
        // The same id, started at another time.
        let earlier = Process {
            started: (process.started.0 - 1, process.started.1),
            ..process.clone()
        };
        assert_eq!(
            (answers(&process), answers(&earlier)),
            ([true; 3], [false; 3]),
            "PV processes/reused-id"
        );

        // Until its parent asks, an exited process stays listed.
        child.0.kill().unwrap();
        while Process::read(process.id).unwrap().is_some() {}
        assert_eq!(answers(&process), [false; 3]);
        assert!(running_as(this_user()).unwrap().contains(&process.id));
        child.0.wait().unwrap();
        assert!(!running_as(this_user()).unwrap().contains(&process.id));
    }

    #[test]
    fn files_are_the_open_and_the_mapped_ones() {
        let this = Process::read(i32::try_from(std::process::id()).unwrap());
        let this = this.unwrap().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().canonicalize().unwrap().join("open");
        let holds = |path: &Path| this.files().unwrap().contains(&Held::Named(path.into()));
        let open = std::fs::File::create(&path).unwrap();
        assert!(holds(&path), "an open file");
        drop(open);
        assert!(!holds(&path), "a closed file");
        assert!(holds(&std::env::current_exe().unwrap()), "a mapped file");
        assert!(holds(&std::env::current_dir().unwrap()), "the folder");
    }

    #[test]
    fn a_list_that_fills_its_room_is_asked_for_again() {
        let source: Vec<c_int> = (1..=100).collect();
        let copy = |buffer: *mut c_void, size: c_int| {
            let count = (size as usize / size_of::<c_int>()).min(source.len());
            #[allow(unsafe_code, reason = "writes as the kernel does")]
            // SAFETY: `count` integers fit both sides, which do not overlap.
            unsafe {
                std::ptr::copy_nonoverlapping(source.as_ptr(), buffer.cast(), count);
            }
            (count * size_of::<c_int>()) as c_int
        };
        // Exactly full may be cut short, so it is not trusted either.
        for room in [3, 100] {
            assert_eq!(
                list::<c_int>(room, copy).unwrap(),
                source,
                "PV processes/cut-list: room for {room}"
            );
        }
        assert!(list::<c_int>(8, |_, _| 0).is_err());
        for written in [1, 6] {
            assert!(
                list::<c_int>(8, |_, _| written).is_err(),
                "PV processes/partial-record: {written} bytes"
            );
        }
    }

    #[test]
    fn a_command_line_stops_at_its_count_and_refuses_a_block_cut_short() {
        let block = |count: c_int, strings: &[u8]| [&count.to_ne_bytes(), strings].concat();
        let parsed = |count, strings| {
            let started = parse_command_line(&block(count, strings)).unwrap();
            (started.path.into_os_string(), started.arguments)
        };
        let path = OsString::from("/bin/x");
        let both = vec![OsString::from("x"), "-v".into()];
        assert_eq!(
            parsed(2, b"/bin/x\0\0\0\0x\0-v\0HOME=/\0"),
            (path.clone(), both)
        );
        assert_eq!(parsed(0, b"/bin/x\0"), (path, vec![]));
        for cut in [
            block(9, b"/bin/x\0\0x\0-v"),
            block(-1, b"/bin/x\0x\0"),
            block(1, b"/bin/x"),
            b"\x01".to_vec(),
        ] {
            assert!(
                parse_command_line(&cut).is_err(),
                "PV processes/cut-command-line: {cut:?}"
            );
        }
    }

    #[test]
    fn an_unterminated_path_or_last_argument_is_refused() {
        let block = |count: c_int, strings: &[u8]| [&count.to_ne_bytes(), strings].concat();
        for unterminated in [block(0, b"/bin/java"), block(2, b"/bin/java\0java\0-jar")] {
            assert!(
                parse_command_line(&unterminated).is_err(),
                "PV processes/unterminated-cmdline: {unterminated:?}"
            );
        }
    }
}
