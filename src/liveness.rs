//! Whether a folder is in use, judged by what this user's running processes
//! hold. [`processes`] asks the kernel; whatever it cannot tell refuses, so no
//! caller can read a missing answer as "nothing is running".

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read as _};
use std::os::unix::ffi::OsStringExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
pub(crate) use processes::Held;
use processes::{ArgBuffer, CommandLineRef, Process};
use rustix::fs::{Mode, OFlags};

/// How long the kernel may take to answer one question. Every file mapped into
/// 2,000 processes took 2 s to list at a load average of 700, and the folders
/// of build tools 0.3 s. Only a folder on a dead network mount takes longer.
const LIMIT: Duration = Duration::from_secs(60);

/// How long to wait for one process that does not answer. It cannot while its
/// program is being loaded: an Android emulator took 8 s at a load average of
/// 700, and most programs under 0.3 s.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long to wait for a process to say how it was started. The kernel reads
/// that from the process's own memory, and for one that was swapped out it can
/// fail for longer than [`PATIENCE`]. What such a process holds is still told.
const HESITATION: Duration = Duration::from_secs(1);

/// Build tools and coding agents, by the names their processes go by. `swift
/// build` runs as `swift-package` and compiles through `swift-frontend`;
/// `rust-analyzer` keeps a workspace's `target` busy through its own checks.
const BUILD_TOOLS: [&str; 24] = [
    "Python",
    "bun",
    "cargo",
    "claude",
    "cmake",
    "codex",
    "deno",
    "go",
    "gradle",
    "java",
    "make",
    "ninja",
    "node",
    "npm",
    "pnpm",
    "rust-analyzer",
    "rustc",
    "swift",
    "swift-build",
    "swift-frontend",
    "swift-package",
    "swiftc",
    "xcodebuild",
    "yarn",
];

/// Processes that write DerivedData: command-line builds, the two services
/// Xcode builds through, and Xcode itself, whose indexer writes there.
const XCODE: [&str; 4] = ["SWBBuildService", "XCBBuildService", "Xcode", "xcodebuild"];

/// The folders this user's build tools and coding agents work in. A build
/// another user runs is not seen: the kernel describes it to that user alone.
pub(crate) fn build_folders() -> Result<Vec<Held>> {
    let held = held_by(
        |program, started| names(program, started).any(is_build_tool),
        |process, _| Ok(vec![process.folder()?]),
    )?;
    Ok(held.unwrap_or_default())
}

/// What Xcode's processes hold, or `None` when none runs.
pub(crate) fn xcode_files() -> Result<Option<Vec<Held>>> {
    held_by(
        |program, started| names(program, started).any(|name| XCODE.contains(&name)),
        |process, _| process.files(),
    )
}

/// Whether a Gradle daemon, client or wrapper runs. Its start scripts pass
/// `-Dorg.gradle.appname`, and a daemon's main class is in `org.gradle`. The
/// wrapper's jar can also be started without its script, and names neither.
pub(crate) fn gradle_runs() -> Result<bool> {
    let folders = held_by(
        |program, started| {
            let java = names(program, started).any(|name| name == "java");
            names_gradle(started) || (java && started_jar(started).is_some())
        },
        held_by_gradle,
    );
    let folders = folders.context("cannot tell whether Gradle is running")?;
    Ok(folders.is_some_and(|folders| !folders.is_empty()))
}

/// The folder a Gradle process works in, or none when it is another program. One
/// that does not say how it was started may be either.
fn held_by_gradle(
    process: &Process,
    started: Option<&CommandLineRef<'_>>,
) -> io::Result<Vec<Held>> {
    let Some(started) = started else {
        return Err(io::Error::other("it does not say how it was started"));
    };
    let folder = process.folder()?;
    let runs = match started_jar(started) {
        Some(jar) if !names_gradle(started) => is_gradle_wrapper(&folder, jar)?,
        _ => true,
    };
    Ok(if runs { vec![folder] } else { Vec::new() })
}

pub(crate) fn names_gradle_args<'a>(mut arguments: impl Iterator<Item = &'a OsStr>) -> bool {
    arguments.any(|argument| {
        argument.to_string_lossy().contains("org.gradle.")
            || Path::new(argument)
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("gradle-wrapper.jar"))
    })
}

fn names_gradle(started: &CommandLineRef<'_>) -> bool {
    names_gradle_args(started.arguments())
}

/// Options the `java` launcher reads as consuming the next argument as a value.
const JVM_VALUE_OPTIONS: &[&str] = &[
    "-cp",
    "-classpath",
    "--class-path",
    "-p",
    "--module-path",
    "--upgrade-module-path",
    "--add-modules",
    "--limit-modules",
    "--add-reads",
    "--add-exports",
    "--add-opens",
    "--patch-module",
    "--describe-module",
    "-d",
    "--source",
    "--enable-native-access",
];

/// Long `java` launcher options that take no following argument. Unlisted
/// `--option` tokens without `=` fail closed by skipping one non-flag token
/// so a newly added JDK value option never hides `-jar <renamed-wrapper.jar>`.
const JVM_BOOLEAN_LONG_OPTIONS: &[&str] = &[
    "--enable-preview",
    "--dry-run",
    "--show-version",
    "--validate-modules",
    "--list-modules",
    "--show-module-resolution",
    "--help",
    "--help-extra",
    "--version",
    "--disable-@files",
];

/// The jar a process was started from with `java -jar`, stopping before the
/// main class, `--`, or `-m`/`--module` so application `-jar` arguments are
/// never mistaken for a JVM launch flag (D-48). When an unexpanded `@argfile`
/// appears before `--disable-@files` (standalone or as an option value), falls
/// back to scanning the remaining arguments for a visible `-jar <jar>`.
pub(crate) fn started_jar_args<'a>(arguments: impl Iterator<Item = &'a OsStr>) -> Option<&'a Path> {
    let find_visible_jar = |remaining: &mut dyn Iterator<Item = &'a OsStr>| -> Option<&'a Path> {
        while let Some(next) = remaining.next() {
            if next == "-jar" {
                return remaining.next().map(Path::new);
            }
        }
        None
    };
    let mut arguments = arguments.peekable();
    let _program = arguments.next()?;
    let mut argfiles_disabled = false;
    while let Some(argument) = arguments.next() {
        let Some(text) = argument.to_str() else {
            let bytes = argument.as_encoded_bytes();
            if bytes.starts_with(b"-") {
                continue;
            }
            if !argfiles_disabled && bytes.starts_with(b"@") {
                return find_visible_jar(&mut arguments);
            }
            return None;
        };
        if text == "-jar" {
            return arguments.next().map(Path::new);
        }
        if text == "--disable-@files" {
            argfiles_disabled = true;
            continue;
        }
        if text == "--" || text == "-m" || text == "--module" || text.starts_with("--module=") {
            return None;
        }
        if JVM_VALUE_OPTIONS.contains(&text) {
            let value = arguments.next()?;
            if !argfiles_disabled && value.as_encoded_bytes().starts_with(b"@") {
                return find_visible_jar(&mut arguments);
            }
            continue;
        }
        if text.starts_with("--")
            && !text.contains('=')
            && !JVM_BOOLEAN_LONG_OPTIONS.contains(&text)
        {
            if let Some(next) = arguments.peek() {
                let bytes = next.as_encoded_bytes();
                if !bytes.starts_with(b"-") && (argfiles_disabled || !bytes.starts_with(b"@")) {
                    arguments.next();
                }
            }
            continue;
        }
        if text.starts_with('-') {
            continue;
        }
        if !argfiles_disabled && text.starts_with('@') {
            return find_visible_jar(&mut arguments);
        }
        return None;
    }
    None
}

fn started_jar<'a>(started: &'a CommandLineRef<'_>) -> Option<&'a Path> {
    started_jar_args(started.arguments())
}

/// Whether `jar`, started from `folder`, is Gradle's wrapper under a name of the
/// project's choosing. One that cannot be read may be, and asking again changes
/// nothing.
fn is_gradle_wrapper(folder: &Held, jar: &Path) -> io::Result<bool> {
    let jar = match folder {
        Held::Named(folder) => folder.join(jar),
        Held::Unnamed { .. } => jar.to_path_buf(),
    };
    holds_wrapper(&jar).map_err(|error| {
        let unknown = format!("whether {} is Gradle's is unknown: {error}", jar.display());
        io::Error::new(io::ErrorKind::InvalidData, unknown)
    })
}

/// The wrapper's main class. A jar names what it holds in plain text.
const WRAPPER_MAIN: &[u8] = b"org/gradle/wrapper/GradleWrapperMain.class";

/// More than any wrapper takes: 43 to 62 KB from Gradle 2.0 to 9.2.
const MAX_WRAPPER: u64 = 1024 * 1024;

fn holds_wrapper(jar: &Path) -> io::Result<bool> {
    if jar.is_relative() {
        return Err(io::Error::other(
            "the folder it was started from has no name",
        ));
    }
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(rustix::fs::open(jar, flags, Mode::empty())?);
    let about = file.metadata()?;
    if !about.is_file() {
        return Err(io::Error::other("it is not a regular file"));
    }
    if about.len() > MAX_WRAPPER {
        return Ok(false);
    }
    let mut bytes = Vec::new();
    file.take(MAX_WRAPPER).read_to_end(&mut bytes)?;
    let mut names = bytes.windows(WRAPPER_MAIN.len());
    Ok(names.any(|name| name == WRAPPER_MAIN))
}

/// Every file mapped into a process of this user: the program each runs and
/// the libraries it loaded.
pub(crate) fn mapped_files() -> Result<Vec<Held>> {
    #[cfg(debug_assertions)]
    let filter_tools = std::env::var_os("DEVTRIM_TEST_TOOLS").is_some();
    #[cfg(not(debug_assertions))]
    let filter_tools = false;
    let held = if filter_tools {
        held_by(|_, _| true, |process, _| process.mapped())?
    } else {
        held_without_cmdline(|process| process.mapped())?
    };
    Ok(held.unwrap_or_default())
}

/// Where in `folder` each of `held` lies, an empty path for `folder` itself.
///
/// The kernel gives an open folder the name it gives what a process holds,
/// whichever way either was reached: through a link, in another case or through
/// the `/System/Volumes/Data` firmlink. What it cannot name may lie anywhere on
/// its volume, so on `folder`'s it refuses.
pub(crate) fn inside<'a>(held: &'a [Held], folder: &Path) -> Result<Vec<&'a Path>> {
    if held.is_empty() {
        return Ok(Vec::new());
    }
    let (name, volume) = kernel_name(folder).with_context(|| {
        format!(
            "cannot read {} to compare it with running processes",
            folder.display()
        )
    })?;
    let mut inside = Vec::new();
    for held in held {
        match held {
            Held::Named(path) => inside.extend(path.strip_prefix(&name)),
            Held::Unnamed { device } if *device == volume => bail!(
                "a running process holds a file on this volume that has no name, so whether it lies in {} is unknown",
                folder.display()
            ),
            Held::Unnamed { .. } => {}
        }
    }
    Ok(inside)
}

/// The name the kernel gives `folder` now, and the device it lies on.
fn kernel_name(folder: &Path) -> io::Result<(PathBuf, u64)> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let opened = File::from(rustix::fs::open(folder, flags, Mode::empty())?);
    let device = opened.metadata()?.dev();
    let name = rustix::fs::getpath(&opened)?.into_bytes();
    Ok((OsString::from_vec(name).into(), device))
}

/// The names a process goes by: its program's own, and the last part of the
/// path and of the name it was started with. A link starts `python3.13` as
/// `python`, and a running `node` can call itself `next-server`, so all count.
fn names<'a>(program: &'a OsStr, started: &'a CommandLineRef<'_>) -> impl Iterator<Item = &'a str> {
    let called = started.arguments().next().map(Path::new);
    let given = [Some(started.path()), called];
    let given = given.into_iter().flatten().filter_map(Path::file_name);
    given.chain([program]).filter_map(OsStr::to_str)
}

fn is_build_tool(name: &str) -> bool {
    BUILD_TOOLS.contains(&name) || name.starts_with("python") || is_version(name)
}

/// Claude Code's program is named by its version, such as `2.1.294` or
/// `2.2.0-beta.1`.
pub(crate) fn is_version(name: &str) -> bool {
    let numbers = match name.split_once('-') {
        Some((_, "")) => return false,
        Some((numbers, _)) => numbers,
        None => name,
    };
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    numbers.split('.').count() == 3 && numbers.split('.').all(is_number)
}

/// What the processes `picks` chooses hold, as `question` asks each, or `None`
/// when it chooses none.
fn held_by(
    picks: fn(&OsStr, &CommandLineRef<'_>) -> bool,
    question: fn(&Process, Option<&CommandLineRef<'_>>) -> io::Result<Vec<Held>>,
) -> Result<Option<Vec<Held>>> {
    let user = rustix::process::geteuid().as_raw();
    within(LIMIT, move || {
        let mut scratch = ArgBuffer::new();
        let ask = |id, waited| {
            let Some(process) = Process::read(id)? else {
                return Ok(Answer::Exited);
            };
            let picks = |started: &CommandLineRef<'_>| picks(&process.name, started);
            judged(
                process.read_command_line(&mut scratch),
                waited,
                picks,
                |started| question(&process, started),
            )
        };
        gather(
            PATIENCE,
            || processes::running_as(user),
            processes::version,
            ask,
        )
    })
}

fn held_without_cmdline(
    question: fn(&Process) -> io::Result<Vec<Held>>,
) -> Result<Option<Vec<Held>>> {
    let user = rustix::process::geteuid().as_raw();
    within(LIMIT, move || {
        let ask = |id, _waited| {
            let Some(process) = Process::read(id)? else {
                return Ok(Answer::Exited);
            };
            Ok(Answer::Holds(question(&process)?))
        };
        gather(
            PATIENCE,
            || processes::running_as(user),
            processes::version,
            ask,
        )
    })
}

/// What one process on the list turned out to be.
#[derive(Debug)]
enum Answer {
    Exited,
    Other,
    Holds(Vec<Held>),
}

/// What a process counts as, given how it was `started`. One that has not said
/// so after [`HESITATION`] may be what is looked for, so it counts as that.
fn judged<'a>(
    started: io::Result<CommandLineRef<'a>>,
    waited: Duration,
    picks: impl Fn(&CommandLineRef<'_>) -> bool,
    question: impl Fn(Option<&CommandLineRef<'_>>) -> io::Result<Vec<Held>>,
) -> io::Result<Answer> {
    let started = match started {
        Err(error) if waited < HESITATION => return Err(error),
        started => started.ok(),
    };
    if counts(started.as_ref()) && started.as_ref().is_none_or(picks) {
        question(started.as_ref()).map(Answer::Holds)
    } else {
        Ok(Answer::Other)
    }
}

/// Asks every process on the list and collects what they hold.
///
/// A build moves on while it is being read: a process starts the next step and
/// exits, or itself becomes another program under the same id. So the list is
/// read again, asking only the programs that have not answered, until a reading
/// finds none and nobody newly gone. Every program on that last list had answered
/// before it was read and was still running after, so the answers together are
/// true of one moment. A program is told by its `version` from before it was
/// asked. A process that was gone and is listed again waits for its parent to
/// collect it, or is a new one given the same id, so it is asked once more.
fn gather(
    patience: Duration,
    list: impl Fn() -> io::Result<Vec<i32>>,
    version: impl Fn(i32) -> Option<i32>,
    mut ask: impl FnMut(i32, Duration) -> io::Result<Answer>,
) -> Result<Option<Vec<Held>>> {
    let mut answered = HashSet::new();
    let mut gone = HashSet::new();
    let mut held: Option<Vec<Held>> = None;
    loop {
        let mut moved_on = false;
        for id in list()? {
            let program = version(id).map(|version| (id, version));
            if program.is_some_and(|program| answered.contains(&program)) {
                continue;
            }
            match settled(id, patience, &list, &mut ask)? {
                Answer::Exited => {
                    moved_on |= gone.insert(id);
                    continue;
                }
                Answer::Other => {}
                Answer::Holds(files) => held.get_or_insert_default().extend(files),
            }
            moved_on |= program.is_some_and(|program| answered.insert(program));
        }
        if !moved_on {
            return Ok(held);
        }
    }
}

/// The answer of process `id` once it gives one. It gives none while it starts
/// a program or exits, which is soon over, nor once it runs as another user, as
/// `sudo` and `ps` do from their start: that one has left the list. A sandbox
/// that forbids the question forbids it for good, and a file that does not tell
/// what the process is will not tell later either.
fn settled(
    id: i32,
    patience: Duration,
    list: impl Fn() -> io::Result<Vec<i32>>,
    mut ask: impl FnMut(i32, Duration) -> io::Result<Answer>,
) -> Result<Answer> {
    let asked = Instant::now();
    loop {
        let error = match ask(id, asked.elapsed()) {
            Ok(answer) => return Ok(answer),
            Err(error) => error,
        };
        if !list()?.contains(&id) {
            return Ok(Answer::Exited);
        }
        let for_good = [io::ErrorKind::PermissionDenied, io::ErrorKind::InvalidData];
        if for_good.contains(&error.kind()) || asked.elapsed() >= patience {
            bail!("cannot read process {id}: {error}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A test names the folder it starts its stand-ins for build tools from, and
/// only those count, so what else the machine runs cannot decide its outcome.
/// A release build has no such switch.
#[cfg(debug_assertions)]
fn counts(started: Option<&CommandLineRef<'_>>) -> bool {
    std::env::var_os("DEVTRIM_TEST_TOOLS")
        .is_none_or(|tools| started.is_some_and(|started| started.path().starts_with(tools)))
}

#[cfg(not(debug_assertions))]
fn counts(_: Option<&CommandLineRef<'_>>) -> bool {
    true
}

/// Runs `ask` on a thread of its own and stops waiting for it after `limit`:
/// nothing can call back a thread the kernel holds for a dead network mount.
fn within<T: Send + 'static>(
    limit: Duration,
    ask: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let (sender, answer) = mpsc::channel();
    std::thread::Builder::new()
        .spawn(move || sender.send(ask()))
        .context("cannot start reading the running processes")?;
    let Ok(answer) = answer.recv_timeout(limit) else {
        bail!("the running processes were not read within {limit:?}");
    };
    answer
}

/// What a process holds when it works in, or has open, `path`.
#[cfg(test)]
pub(crate) fn held(path: &Path) -> Held {
    Held::Named(path.canonicalize().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::cmp::Ordering;
    use std::io::Write as _;
    use std::os::unix::fs::symlink;
    use std::os::unix::process::CommandExt as _;
    use std::process::{Child, Command, Stdio};

    use crate::ops::TestFixture;

    /// `cat` under another name, running until this test drops it or dies:
    /// either closes its standard input.
    struct StandIn(Child);

    impl StandIn {
        fn start(command: &mut Command) -> Self {
            Self(command.stdin(Stdio::piped()).spawn().unwrap())
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            self.0.kill().ok();
            self.0.wait().ok();
        }
    }

    /// An empty folder to work in, and one where `cat` goes by any name.
    fn folders(name: &str) -> (TestFixture, PathBuf, PathBuf) {
        let fixture = TestFixture::new(name);
        std::fs::create_dir_all(fixture.path()).unwrap();
        let root = fixture.path().canonicalize().unwrap();
        let tools = root.join("tools");
        std::fs::create_dir(&tools).unwrap();
        (fixture, root, tools)
    }

    /// These tests see every process on the machine. One in a folder without a
    /// name, as another test may start, says nothing about theirs.
    fn named_build_folders() -> Vec<Held> {
        let mut held = build_folders().unwrap();
        held.retain(|held| matches!(held, Held::Named(_)));
        held
    }

    #[test]
    fn the_folder_of_each_build_tool_is_found_and_of_no_other_program() {
        let (_fixture, root, tools) = folders("liveness-names");
        let names = [
            ("cargo", true),
            ("rust-analyzer", true),
            ("swift-package", true),
            ("python3.13", true),
            ("claude", true),
            ("2.1.999", true),
            ("2.2.0-beta.1", true),
            ("codex", true),
            ("claudette", false),
            ("codex-code-mode", false),
            ("swift-format", false),
            ("1.2.3.4", false),
            ("2.1", false),
        ];
        let mut running = Vec::new();
        for (name, _) in names {
            let folder = root.join(name);
            std::fs::create_dir(&folder).unwrap();
            symlink("/bin/cat", tools.join(name)).unwrap();
            running.push(StandIn::start(
                Command::new(tools.join(name)).current_dir(folder),
            ));
        }
        // A program can call itself something else than its file is called.
        let renamed = root.join("renamed");
        std::fs::create_dir(&renamed).unwrap();
        running.push(StandIn::start(
            Command::new("/bin/cat").arg0("node").current_dir(&renamed),
        ));

        let held = named_build_folders();

        let in_use = |name: &str| !inside(&held, &root.join(name)).unwrap().is_empty();
        for (name, expected) in names {
            assert_eq!(in_use(name), expected, "PV liveness/build-tools: {name}");
        }
        assert!(in_use("renamed"), "PV liveness/build-tools: a renamed node");
    }

    #[test]
    fn a_folder_in_use_is_found_under_every_spelling() {
        let (_fixture, root, tools) = folders("liveness-spelling");
        let project = root.join("Project");
        std::fs::create_dir(&project).unwrap();
        let link = root.join("link");
        symlink(&project, &link).unwrap();
        symlink("/bin/cat", tools.join("cargo")).unwrap();
        let _running = StandIn::start(Command::new(tools.join("cargo")).current_dir(&link));
        let in_use = |folder: &Path| !inside(&named_build_folders(), folder).unwrap().is_empty();

        let firmlink = Path::new("/System/Volumes/Data").join(project.strip_prefix("/").unwrap());
        for spelling in [&project, &link, &root.join("pROJECT"), &firmlink] {
            // Another case or the firmlink names nothing on some volumes.
            if spelling.exists() {
                assert!(
                    in_use(spelling),
                    "PV liveness/spelling: {}",
                    spelling.display()
                );
            }
        }
        let moved = root.join("moved");
        std::fs::rename(&project, &moved).unwrap();
        assert!(
            in_use(&moved),
            "PV liveness/spelling: a folder moved while in use"
        );
        assert!(
            !in_use(&tools),
            "control: nothing works in the folder beside it"
        );
    }

    /// This build may move on to its next step before any look at the list or at a
    /// process, and every way it can is tried. The step it leaves exits or `stays`
    /// as another program, and the shell that started it, process 1, may itself
    /// become the second step.
    #[test]
    fn a_build_that_moves_from_process_to_process_is_never_missed() {
        const LOOKS: u32 = 14;
        const SHELL: i32 = 1;
        const SECOND: i32 = 101;
        let ways = [(false, false), (false, true), (true, false), (true, true)];
        for ((becomes, stays), moves) in ways
            .into_iter()
            .flat_map(|way| (0_u32..1 << LOOKS).map(move |moves| (way, moves)))
        {
            let (step, look) = (Cell::new(100), Cell::new(0));
            let pass = || {
                let now = moves.checked_shr(look.get()).unwrap_or(0) & 1;
                step.set(step.get() + now.cast_signed());
                look.set(look.get() + 1);
            };
            // The shell is 0, a step 1 and what it leaves behind 2; none has exited.
            let program = |id| {
                let its_step = match id {
                    SHELL if becomes => SECOND,
                    SHELL => i32::MAX,
                    SECOND if becomes => return None,
                    id => id,
                };
                match step.get().cmp(&its_step) {
                    Ordering::Less => (id == SHELL).then_some(0),
                    Ordering::Equal => Some(1),
                    Ordering::Greater => stays.then_some(2),
                }
            };
            let list = || {
                pass();
                let ids = std::iter::once(SHELL).chain(100..=step.get());
                Ok(ids.filter(|id| program(*id).is_some()).collect())
            };
            let version = |id| {
                pass();
                program(id)
            };
            let ask = |id, _| {
                pass();
                Ok(match program(id) {
                    Some(1) => Answer::Holds(vec![Held::Named("/build".into())]),
                    Some(_) => Answer::Other,
                    None => Answer::Exited,
                })
            };
            let missed = gather(PATIENCE, list, version, ask).unwrap().is_none();
            assert!(
                !(missed && becomes),
                "PV liveness/same-id: missed in the shell's own process when it moves as {moves:b}"
            );
            assert!(
                !missed,
                "PV liveness/moving-build: missed when it moves as {moves:b}, last bit first"
            );
        }
    }

    #[test]
    fn a_build_given_the_id_of_a_process_that_exited_is_asked() {
        let asked = Cell::new(0);
        let reused = gather(
            PATIENCE,
            || Ok(vec![7]),
            |_| None,
            |_, _| {
                Ok(match asked.replace(asked.get() + 1) {
                    0 => Answer::Exited,
                    _ => Answer::Holds(vec![Held::Named("/build".into())]),
                })
            },
        );
        assert!(matches!(reused, Ok(Some(_))), "PV liveness/reused-id");
    }

    #[test]
    #[ignore = "helper process for a_program_that_becomes_a_build_is_asked_again"]
    fn becomes_cat_after_a_line() {
        if std::env::var_os("DEVTRIM_TEST_BECOMES_CAT").is_some() {
            io::stdin().read_line(&mut String::new()).unwrap();
            panic!("{}", Command::new("/bin/cat").exec());
        }
    }

    /// A real process, with the numbers macOS gives its programs. It becomes the
    /// build once it has been asked.
    #[test]
    fn a_program_that_becomes_a_build_is_asked_again() {
        let program = StandIn::start(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "liveness::tests::becomes_cat_after_a_line"])
                .args(["--ignored", "--nocapture"])
                .env("DEVTRIM_TEST_BECOMES_CAT", "1")
                .stdout(Stdio::null()),
        );
        let program_id = i32::try_from(program.0.id()).unwrap();
        let is_build =
            || matches!(Process::read(program_id), Ok(Some(process)) if process.name == "cat");
        let ask = |_, _| {
            if is_build() {
                return Ok(Answer::Holds(vec![Held::Named("/build".into())]));
            }
            let mut input = program.0.stdin.as_ref().unwrap();
            input.write_all(b"\n").unwrap();
            let told = Instant::now();
            while !is_build() {
                assert!(told.elapsed() < PATIENCE, "it never became the build");
            }
            Ok(Answer::Other)
        };
        let held = gather(PATIENCE, || Ok(vec![program_id]), processes::version, ask);
        assert!(
            matches!(held, Ok(Some(_))),
            "PV processes/version: {held:?}"
        );
    }

    #[test]
    fn a_process_that_does_not_say_what_it_is_keeps_the_folder_it_works_in() {
        let silent = || Err(io::Error::from_raw_os_error(5));
        let late = judged(
            silent(),
            HESITATION,
            |_| false,
            |_| Ok(vec![Held::Named("/project".into())]),
        );
        assert!(
            matches!(&late, Ok(Answer::Holds(held)) if held.len() == 1),
            "PV liveness/silent-process: {late:?}"
        );
        assert!(
            judged(
                silent(),
                Duration::ZERO,
                |_| false,
                |_| { Ok(vec![Held::Named("/project".into())]) }
            )
            .is_err(),
            "it may only be starting, so it is asked again first"
        );
        assert!(
            judged(
                silent(),
                HESITATION,
                |_| false,
                |_| silent().map(|_: CommandLineRef<'_>| vec![])
            )
            .is_err(),
            "what it holds is unknown too"
        );
        let this = i32::try_from(std::process::id()).unwrap();
        let this = Process::read(this).unwrap().unwrap();
        assert!(
            held_by_gradle(&this, None).is_err(),
            "PV liveness/silent-gradle: whether it is Gradle cannot be told"
        );
    }

    #[test]
    fn a_reading_that_never_ends_refuses() {
        let stuck = within(Duration::from_millis(30), || {
            std::thread::sleep(Duration::from_secs(5));
            Ok(())
        });
        let error = stuck.expect_err("PV liveness/probe-timeout");
        assert!(error.to_string().contains("were not read within"));
    }

    #[test]
    fn a_process_that_does_not_answer_is_waited_for_while_it_is_this_users() {
        let loading = || Err(io::ErrorKind::InvalidInput.into());
        let refused = || Err(io::ErrorKind::PermissionDenied.into());
        let build = || Ok(Answer::Holds(vec![Held::Named("/build".into())]));
        let asked = Cell::new(0);

        let late = gather(
            PATIENCE,
            || Ok(vec![7]),
            |_| None,
            |_, _| match asked.replace(asked.get() + 1) {
                0..3 => loading(),
                _ => build(),
            },
        );
        assert!(
            matches!(late, Ok(Some(_))),
            "PV liveness/late-answer: a build that was still starting: {late:?}"
        );

        // As `sudo` does, this one is root's by the time it is asked.
        let listed = Cell::new(vec![7]);
        let left = gather(PATIENCE, || Ok(listed.take()), |_| None, |_, _| refused());
        assert!(
            matches!(left, Ok(None)),
            "PV liveness/another-users: it is not this user's to ask"
        );

        let never = gather(
            Duration::from_millis(30),
            || Ok(vec![7]),
            |_| None,
            |_, _| loading(),
        );
        assert!(
            never.is_err(),
            "PV liveness/never-answers: what it holds is unknown"
        );

        asked.set(0);
        let forbidden = gather(
            Duration::from_millis(30),
            || Ok(vec![7]),
            |_| None,
            |_, _| {
                asked.set(asked.get() + 1);
                refused()
            },
        );
        assert!(
            forbidden.is_err() && asked.get() == 1,
            "PV liveness/refused-answer: waiting changes nothing in a sandbox"
        );
    }

    #[test]
    fn an_exited_process_nobody_collects_does_not_refuse() {
        let mut exited = Command::new("/usr/bin/true")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = exited.stdout.take().unwrap();
        output.read_to_end(&mut Vec::new()).unwrap();

        let answer = build_folders();

        exited.wait().unwrap();
        assert!(answer.is_ok(), "PV liveness/uncollected: {answer:?}");
    }

    #[test]
    fn started_jar_stops_at_main_class_module_and_option_values() {
        let check = |args: &[&str]| {
            started_jar_args(args.iter().copied().map(OsStr::new))
                .map(|path| path.to_string_lossy().into_owned())
        };
        assert_eq!(
            check(&["java", "MyMain", "-jar", "nonexistent.jar"]),
            None,
            "PV liveness/started-jar-boundary: -jar after main class is an app arg"
        );
        assert_eq!(
            check(&["java", "-cp", "-jar", "MyMain"]),
            None,
            "-jar consumed as -cp value is not a JVM flag"
        );
        assert_eq!(
            check(&["java", "-m", "mod/Main", "-jar", "app.jar"]),
            None,
            "-jar after -m is an app arg"
        );
        assert_eq!(
            check(&["java", "--", "-jar", "app.jar"]),
            None,
            "-jar after -- is not a JVM flag"
        );
        assert_eq!(
            check(&["java", "-Xmx256m", "-Dfoo=bar", "-jar", "custom.jar", "-v"]),
            Some("custom.jar".to_owned())
        );
        assert_eq!(
            check(&["java", "@opts", "-jar", "custom.jar"]),
            Some("custom.jar".to_owned())
        );
        assert_eq!(
            check(&["java", "@opts", "ALL-UNNAMED", "-jar", "custom.jar"]),
            Some("custom.jar".to_owned()),
            "@argfile may end in a value-taking option; keep scanning visible -jar"
        );
        assert_eq!(
            check(&["java", "-cp", "@opts", "ALL-UNNAMED", "-jar", "custom.jar"]),
            Some("custom.jar".to_owned()),
            "@argfile consumed as an option value may still leave an open value option"
        );
        assert_eq!(
            check(&["java", "@opts", "-cp", "-jar", "custom.jar"]),
            Some("custom.jar".to_owned()),
            "after @argfile, visible -jar remains scanned conservatively"
        );
        assert_eq!(
            check(&[
                "java",
                "--disable-@files",
                "--future-opt",
                "@val",
                "-jar",
                "custom.jar"
            ]),
            Some("custom.jar".to_owned()),
            "with --disable-@files, @val may be the value of an unlisted --long-option"
        );
        assert_eq!(
            check(&["java", "--disable-@files", "app.Main", "-jar", "absent.jar"]),
            None,
            "--disable-@files is a boolean JVM option"
        );
        assert_eq!(
            check(&["java", "--disable-@files", "@opts", "-jar", "absent.jar"]),
            None,
            "with --disable-@files, @opts is the main class"
        );
        assert_eq!(
            check(&["java", "-cp", "lib/*", "-jar", "custom.jar"]),
            Some("custom.jar".to_owned())
        );
        assert_eq!(
            check(&[
                "java",
                "--enable-native-access",
                "ALL-UNNAMED",
                "-jar",
                "wrapper.jar"
            ]),
            Some("wrapper.jar".to_owned())
        );
        assert_eq!(
            check(&["java", "--future-option", "VAL", "-jar", "wrapper.jar"]),
            Some("wrapper.jar".to_owned())
        );
        assert_eq!(
            check(&["java", "--future-option", "-jar", "wrapper.jar"]),
            Some("wrapper.jar".to_owned())
        );
        assert_eq!(
            check(&["java", "--enable-preview", "app.Main", "-jar", "absent.jar"]),
            None,
            "PV liveness/started-jar-boundary: -jar after boolean option and main class is an app arg"
        );
        assert_eq!(check(&["java", "-jar"]), None);
        assert_eq!(check(&[]), None);
    }
}
