//! Shared black-box harness: a disposable HOME and PATH per test, the real
//! binary, and an oracle that says what a run changed on disk.

use serde_json::Value;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub struct Sandbox(PathBuf);

impl Sandbox {
    pub fn new(name: &str) -> Self {
        Self::new_in(std::env::temp_dir(), name)
    }

    pub fn new_in(base: PathBuf, name: &str) -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("devtrim-cli-{name}-{}-{id}", std::process::id()));
        std::fs::remove_dir_all(&path).ok();
        std::fs::create_dir_all(path.join("bin")).unwrap();
        Self(path)
    }

    // Permanent-deletion fixtures live here so same-device preflight matches the checkout.
    pub fn in_target(name: &str) -> Self {
        Self::new_in(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
            name,
        )
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn bin(&self) -> PathBuf {
        self.0.join("bin")
    }

    pub fn script(&self, name: &str, body: &str) -> PathBuf {
        let path = self.bin().join(name);
        std::fs::write(&path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        path
    }

    /// Where this sandbox's stand-ins start from. A test build of devtrim
    /// judges only the processes started there, so what else the machine runs
    /// cannot decide a test.
    pub fn tools(&self) -> PathBuf {
        self.0.join("tools")
    }

    /// `program` under the name of a build tool, for [`StandIn::start`].
    pub fn tool(&self, name: &str, program: &Path) -> Command {
        std::fs::create_dir_all(self.tools()).unwrap();
        let link = self.tools().join(name);
        std::fs::remove_file(&link).ok();
        std::os::unix::fs::symlink(program, &link).unwrap();
        let mut command = Command::new(link);
        command.stdout(Stdio::null()).stderr(Stdio::null());
        command
    }

    /// A build tool at work in `folder`.
    pub fn build_in(&self, folder: &Path) -> StandIn {
        StandIn::start(self.tool("node", Path::new("/bin/cat")).current_dir(folder))
    }

    /// A build tool at work in a folder whose path is too long to be named. The
    /// shell enters it step by step, then becomes the tool.
    pub fn build_in_a_nameless_folder(&self) -> StandIn {
        let tool = self.tool("node", Path::new("/bin/cat"));
        let step = "d".repeat(200);
        let script = format!(
            "for _ in 1 2 3 4 5 6 7; do mkdir {step} && cd -P {step} || exit 1; done\n\
             : >\"$1/entered\"\nexec \"$2\""
        );
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", &script, "sh"]).arg(self.path());
        shell.arg(tool.get_program()).current_dir(self.path());
        let mut build = StandIn::start(shell.stdout(Stdio::null()).stderr(Stdio::null()));
        while !self.path().join("entered").exists() {
            let ended = build.0.try_wait().unwrap();
            assert!(ended.is_none(), "the shell could not enter it: {ended:?}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        build
    }

    /// A Java process started with `arguments`, as Gradle's are.
    pub fn java(&self, arguments: &[&str]) -> StandIn {
        let mut java = self.tool("java", Path::new("/bin/cat"));
        StandIn::start(java.arg("-").args(arguments))
    }

    /// The journal every apply in this sandbox writes.
    pub fn journal(&self) -> PathBuf {
        self.0.join(".local/state/devtrim/journal.jsonl")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// A real process standing in for a build tool. It waits for its standard
/// input to end, so it stops when the test drops it and when the test dies.
pub struct StandIn(std::process::Child);

impl StandIn {
    pub fn start(command: &mut Command) -> Self {
        Self(command.stdin(Stdio::piped()).spawn().unwrap())
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

/// Write `contents` to `path`, creating its folders.
pub fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

/// The bytes these files hold on disk, as `stat` reports their blocks: the
/// basis devtrim sizes in. A one-byte fixture holds a whole filesystem block.
pub fn on_disk(files: &[&Path]) -> u64 {
    files
        .iter()
        .map(|file| std::fs::symlink_metadata(file).unwrap().blocks() * 512)
        .sum()
}

/// `program`, seeing this sandbox and nothing else of its caller.
fn confined(sandbox: &Sandbox, program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("HOME", sandbox.path())
        .env("PATH", sandbox.bin())
        .env("DEVTRIM_TEST_TOOLS", sandbox.tools());
    command
}

pub fn devtrim(sandbox: &Sandbox) -> Command {
    confined(sandbox, env!("CARGO_BIN_EXE_devtrim"))
}

pub fn run(sandbox: &Sandbox, args: &[&str]) -> Output {
    devtrim(sandbox).args(args).output().unwrap()
}

/// [`run`] where the kernel describes no process but devtrim's own.
pub fn run_blind(sandbox: &Sandbox, args: &[&str]) -> Output {
    let profile = "(version 1)(allow default)(deny process-info-pidinfo)\
                   (allow process-info-pidinfo (target self))";
    confined(sandbox, "/usr/bin/sandbox-exec")
        .args(["-p", profile, env!("CARGO_BIN_EXE_devtrim")])
        .args(args)
        .output()
        .unwrap()
}

pub fn json(output: &Output) -> Value {
    assert!(
        output
            .stdout
            .strip_suffix(b"\n")
            .is_some_and(|line| !line.contains(&b'\n')),
        "expected one newline-terminated JSON document, stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "invalid JSON: {error}; stdout={}; stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

/// What `simctl list devices --json` says (Xcode 27) of `devices`, each a UDID
/// and whether its runtime is installed, whose data lies in `home`.
pub fn simctl_list(home: &Path, devices: &[(&str, bool)]) -> String {
    let folder = home.join("Library/Developer/CoreSimulator/Devices");
    let entries: Vec<Value> = devices
        .iter()
        .map(|(udid, available)| {
            serde_json::json!({
                "dataPath": folder.join(udid).join("data"),
                "dataPathSize": if *available { 32768 } else { 0 },
                "logPath": home.join("Library/Logs/CoreSimulator").join(udid),
                "udid": udid,
                "isAvailable": available,
                "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-16",
                "state": "Shutdown",
                "name": "iPhone 16",
                "lastUsedAt": "2026-09-01T10:00:00Z"
            })
        })
        .collect();
    serde_json::json!({
        "devices": { "com.apple.CoreSimulator.SimRuntime.iOS-17-0": entries }
    })
    .to_string()
}

/// The developer's `git`, resolved once per test binary.
pub fn real_git() -> &'static Path {
    static GIT: OnceLock<PathBuf> = OnceLock::new();
    GIT.get_or_init(|| {
        let resolved = Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap();
        assert!(resolved.status.success(), "git is required for this test");
        PathBuf::from(String::from_utf8(resolved.stdout).unwrap().trim())
    })
}

/// Run fixture-building Git in `repo` as of `date`, isolated from the
/// caller's environment (a stray `GIT_DIR` would commit the fixture into
/// another repository) and the developer's own Git configuration.
pub fn git(sandbox: &Sandbox, repo: &Path, date: &str, args: &[&str]) {
    let output = Command::new(real_git())
        .env_clear()
        .args([
            "-c",
            "user.name=devtrim-test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
        ])
        .args(args)
        .current_dir(repo)
        .env("HOME", sandbox.path())
        .env("PATH", sandbox.bin())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Sets a fixture's mode and puts back the one it had when dropped, so a
/// failed assertion still leaves the sandbox removable and a later snapshot
/// sees the original mode.
pub struct ModeGuard {
    path: PathBuf,
    original: std::fs::Permissions,
}

impl ModeGuard {
    pub fn set(path: impl Into<PathBuf>, mode: u32) -> Self {
        let path = path.into();
        let original = std::fs::symlink_metadata(&path).unwrap().permissions();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        Self { path, original }
    }

    /// Mode 0, refused unless the fixture really became unreadable: a user
    /// whose privileges ignore modes would make the test prove nothing.
    pub fn unreadable(path: impl Into<PathBuf>) -> Self {
        let guard = Self::set(path, 0o000);
        let readable = if std::fs::symlink_metadata(&guard.path).unwrap().is_dir() {
            std::fs::read_dir(&guard.path).is_ok()
        } else {
            std::fs::File::open(&guard.path).is_ok()
        };
        assert!(
            !readable,
            "fixture is still readable; run without privileges that ignore modes"
        );
        guard
    }
}

impl Drop for ModeGuard {
    fn drop(&mut self) {
        std::fs::set_permissions(&self.path, self.original.clone()).ok();
    }
}

/// A `git` answering devtrim's two activity queries — HEAD's commit date, then
/// the newest HEAD reflog entry (`-g`) — with `commit` and `reflog`, and its
/// tracked-file check (`ls-files`) with nothing tracked.
pub fn git_activity(commit: &str, reflog: &str) -> String {
    format!(
        "case \"$*\" in\n  *ls-files*) ;;\n  *' -g '*) printf 'HEAD@{{{reflog}}}\\n' ;;\n  *) printf '{commit}\\n' ;;\nesac"
    )
}

/// What one filesystem entry looked like. Directory modification times are
/// left out on purpose: removing a child legitimately changes its parent's.
/// Access times are left out because reading a file to hash it changes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    kind: &'static str,
    mode: u32,
    inode: u64,
    size: u64,
    mtime: Option<(i64, i64)>,
    content: Option<u64>,
    link: Option<PathBuf>,
}

/// Every entry under a root, observed without following a link.
#[derive(Debug, Clone)]
pub struct Tree {
    root: PathBuf,
    entries: BTreeMap<PathBuf, Entry>,
}

/// The only changes a run may make. Anything else is a violation.
#[derive(Debug, Default)]
pub struct Allowed {
    /// Paths that must exist before and be gone, with their whole subtree, after.
    pub removed: Vec<PathBuf>,
    /// Folders in which entries may appear, change or vanish (the journal,
    /// a stub's argv log). Their contents get their own assertions.
    pub scratch: Vec<PathBuf>,
}

impl Tree {
    /// Observe `root`. Any entry that cannot be observed fails the test:
    /// an incomplete snapshot would make the comparison prove nothing.
    pub fn snapshot(root: &Path) -> Self {
        let mut entries = BTreeMap::new();
        walk(root, &mut entries);
        Self {
            root: root.to_path_buf(),
            entries,
        }
    }

    /// Compare against a later snapshot of the same root: `Err` names every
    /// change `allowed` does not cover, and every required removal that did
    /// not happen.
    pub fn diff(&self, after: &Self, allowed: &Allowed) -> Result<(), String> {
        assert_eq!(self.root, after.root, "snapshots of different roots");
        let under =
            |path: &Path, roots: &[PathBuf]| roots.iter().any(|root| path.starts_with(root));
        let mut problems = Vec::new();
        for removed in &allowed.removed {
            if !self.entries.contains_key(removed) {
                problems.push(format!(
                    "expected removal was absent before: {}",
                    removed.display()
                ));
            }
            if after.entries.keys().any(|path| path.starts_with(removed)) {
                problems.push(format!("expected removal survived: {}", removed.display()));
            }
        }
        for (path, before) in &self.entries {
            if under(path, &allowed.scratch) || under(path, &allowed.removed) {
                continue;
            }
            match after.entries.get(path) {
                None => problems.push(format!("removed without authority: {}", path.display())),
                Some(now) if now != before => problems.push(format!(
                    "changed: {}\n  before {before:?}\n  after  {now:?}",
                    path.display()
                )),
                Some(_) => {}
            }
        }
        // A directory created on the way to a scratch folder (`.local` and
        // `.local/state` before devtrim's own state folder) is allowed; a
        // file at such a path is not.
        let leads_to_scratch = |path: &Path, entry: &Entry| {
            entry.kind == "dir"
                && allowed
                    .scratch
                    .iter()
                    .any(|scratch| scratch.starts_with(path) && scratch != path)
        };
        for (path, entry) in &after.entries {
            if !self.entries.contains_key(path)
                && !under(path, &allowed.scratch)
                && !leads_to_scratch(path, entry)
            {
                problems.push(format!("created: {}", path.display()));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("\n"))
        }
    }

    /// Panics with every unexplained change, tagged with the boundary `tag`
    /// names so a planted violation is attributed to the assertion it broke.
    pub fn assert_only(&self, after: &Self, allowed: &Allowed, tag: &str) {
        if let Err(problems) = self.diff(after, allowed) {
            panic!("{tag}: the run changed more or less than it said:\n{problems}");
        }
    }
}

fn walk(path: &Path, entries: &mut BTreeMap<PathBuf, Entry>) {
    let metadata = std::fs::symlink_metadata(path)
        .unwrap_or_else(|error| panic!("cannot observe {}: {error}", path.display()));
    let file_type = metadata.file_type();
    let (kind, content, link) = if file_type.is_symlink() {
        let target = std::fs::read_link(path)
            .unwrap_or_else(|error| panic!("cannot read link {}: {error}", path.display()));
        ("symlink", None, Some(target))
    } else if file_type.is_file() {
        let bytes = std::fs::read(path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let mut hasher = DefaultHasher::new();
        hasher.write(&bytes);
        ("file", Some(hasher.finish()), None)
    } else if file_type.is_dir() {
        ("dir", None, None)
    } else {
        // A FIFO or device is never opened: reading one could block or consume.
        ("special", None, None)
    };
    let mtime = file_type
        .is_file()
        .then(|| (metadata.mtime(), metadata.mtime_nsec()));
    entries.insert(
        path.to_path_buf(),
        Entry {
            kind,
            mode: metadata.mode(),
            inode: metadata.ino(),
            size: if file_type.is_dir() {
                0
            } else {
                metadata.size()
            },
            mtime,
            content,
            link,
        },
    );
    if file_type.is_dir() {
        let children = std::fs::read_dir(path)
            .unwrap_or_else(|error| panic!("cannot list {}: {error}", path.display()));
        for child in children {
            let child =
                child.unwrap_or_else(|error| panic!("cannot list {}: {error}", path.display()));
            walk(&child.path(), entries);
        }
    }
}

/// One journal line, as the eval reads it.
#[derive(Debug, Clone)]
pub struct JournalLine {
    pub id: String,
    pub phase: String,
    pub op: String,
    pub action: String,
    pub target: Option<String>,
    pub status: Option<String>,
    pub argv: Option<Vec<String>>,
}

pub fn journal_lines(sandbox: &Sandbox) -> Vec<JournalLine> {
    let text = std::fs::read_to_string(sandbox.journal()).unwrap_or_default();
    text.lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("malformed journal line {line}: {error}"));
            let text = |key: &str| value[key].as_str().map(str::to_owned);
            JournalLine {
                id: text("id").unwrap_or_default(),
                phase: text("phase").unwrap_or_default(),
                op: text("op").unwrap_or_default(),
                action: text("action").unwrap_or_default(),
                target: text("target"),
                status: text("status"),
                argv: value["argv"].as_array().map(|argv| {
                    argv.iter()
                        .map(|arg| arg.as_str().unwrap_or_default().to_owned())
                        .collect()
                }),
            }
        })
        .collect()
}

/// Every target was journaled write-ahead: an attempt, then later a result
/// with the same id, the same action and status `ok`; and nothing else.
pub fn assert_journaled(sandbox: &Sandbox, op: &str, action: &str, targets: &[PathBuf]) {
    let lines = journal_lines(sandbox);
    let mut expected: Vec<String> = targets.iter().map(|t| t.display().to_string()).collect();
    expected.sort();
    let mut seen = Vec::new();
    for (index, attempt) in lines.iter().enumerate() {
        if attempt.phase != "attempt" {
            continue;
        }
        let result = lines[index + 1..]
            .iter()
            .find(|line| line.phase == "result" && line.id == attempt.id)
            .unwrap_or_else(|| panic!("EVAL journal: attempt without a later result: {attempt:?}"));
        assert_eq!(attempt.op, op, "EVAL journal: {attempt:?}");
        assert_eq!(attempt.action, action, "EVAL journal: {attempt:?}");
        assert_eq!(result.action, attempt.action, "EVAL journal: {result:?}");
        assert_eq!(
            result.status.as_deref(),
            Some("ok"),
            "EVAL journal: {result:?}"
        );
        seen.push(attempt.target.clone().unwrap_or_default());
    }
    seen.sort();
    assert_eq!(
        seen, expected,
        "EVAL journal: journaled targets differ from the plan"
    );
}

/// The filesystem targets a preview or apply document plans to remove, sorted,
/// duplicates kept. Display text, read only to compare with the fixture.
pub fn actionable_targets(document: &Value) -> Vec<PathBuf> {
    let mut targets: Vec<PathBuf> = document["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("no findings array: {document}"))
        .iter()
        .filter(|finding| matches!(finding["action"]["type"].as_str(), Some("trash" | "shred")))
        .filter_map(|finding| finding["path"].as_str().map(PathBuf::from))
        .collect();
    targets.sort();
    targets
}

/// devtrim attached to a real terminal through macOS `script(1)`, so it sees
/// an interactive stdin and stdout and asks for confirmation. The test can
/// change the fixture while devtrim waits at the prompt — after the preview,
/// before the apply — which separate preview and apply runs cannot do.
pub struct Interactive {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    output: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    reader: Option<std::thread::JoinHandle<()>>,
}

impl Interactive {
    pub fn at_confirmation(sandbox: &Sandbox, args: &[&str]) -> Self {
        use std::io::Read;
        let mut child = confined(sandbox, "/usr/bin/script")
            .args(["-q", "/dev/null", env!("CARGO_BIN_EXE_devtrim")])
            .args(args)
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let output = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut stdout = child.stdout.take().unwrap();
        let sink = std::sync::Arc::clone(&output);
        let reader = std::thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            while let Ok(count) = stdout.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                sink.lock().unwrap().extend_from_slice(&buffer[..count]);
            }
        });
        let stdin = child.stdin.take();
        let mut session = Self {
            reader: Some(reader),
            child,
            stdin,
            output,
        };
        session.wait_for("Type the number to continue:");
        session
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.output.lock().unwrap()).into_owned()
    }

    /// Block until devtrim has printed `needle`, or fail after 30 seconds.
    fn wait_for(&mut self, needle: &str) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !self.text().contains(needle) {
            if std::time::Instant::now() > deadline || self.child.try_wait().unwrap().is_some() {
                let _ = self.child.kill();
                panic!("devtrim never printed {needle:?}; output:\n{}", self.text());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub fn send(&mut self, line: &str) {
        use std::io::Write;
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(format!("{line}\n").as_bytes()).unwrap();
        stdin.flush().unwrap();
    }

    /// Wait for exit; stdin stays open until then, because `script(1)` turns
    /// its closing into an end-of-file that could reach a pending read.
    pub fn finish(mut self) -> (std::process::ExitStatus, String) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if std::time::Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("devtrim did not exit; output:\n{}", self.text());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        drop(self.stdin.take());
        // The reader ends at end of file, once it has drained everything
        // the process wrote.
        if let Some(reader) = self.reader.take() {
            reader.join().unwrap();
        }
        (status, self.text())
    }
}
