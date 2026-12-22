//! Bounded external-command execution: every scan and apply subprocess —
//! queries, liveness probes and the typed commands an apply runs — runs under
//! a wall-clock limit (`status` and `uninstall` run their own report-only
//! commands). It must never return partial output as if the command had
//! finished, and a timeout is never an absent program (`NotFound`), so a hung
//! probe cannot read as "nothing running". It also owns the one registry of
//! live command groups, so an interrupted devtrim kills every command it
//! started before it exits.

use std::collections::BTreeSet;
use std::io::{self, Read};
use std::os::fd::AsFd;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};

/// Read-only queries: Git, `simctl`, `docker`, `npm`, `brew`, `go`.
///
/// A margin, not a measurement. On the development machine at load average 300
/// to 950 with about 1,700 processes (2026-10-08) only a system-wide `lsof` was
/// timed (16 s at load 300); no Git, `simctl`, `docker`, `npm`, `brew` or `go` query
/// was. A query that takes milliseconds when idle gets two minutes, which a
/// loaded machine should not exhaust, while a wedged tool still fails the
/// affected repository or category instead of hanging the whole scan.
pub(crate) const QUERY_TIMEOUT: Duration = Duration::from_secs(120);

/// Process-table probes: `pgrep` and `lsof`.
///
/// A system-wide `lsof` took 16 s at load average 300 on the same machine
/// (measured), and load reached about 950. Scaling that linearly gives about
/// 50 s (an extrapolation), so three minutes keeps a margin of more than three
/// times over it; beyond that the probe refuses.
pub(crate) const PROBE_TIMEOUT: Duration = Duration::from_secs(180);

/// Typed maintenance and Docker/simulator commands run at apply, which do real
/// work (`docker builder prune`, `simctl delete unavailable`) rather than
/// answer a query. Killing one mid-run abandons the work, so the bound is only
/// a backstop against a wedged tool.
pub(crate) const MUTATION_TIMEOUT: Duration = Duration::from_secs(900);

/// The most one output stream may hold. The largest measured is a
/// system-wide `lsof -d txt`, 1.8 MB on a machine running hundreds of
/// processes; a large repository's object listing reaches tens of megabytes.
/// Past this the stream is closed, which ends a writer through `SIGPIPE`, and
/// the command fails rather than grow devtrim's memory without bound.
const OUTPUT_LIMIT: u64 = 256 * 1024 * 1024;

/// How long a killed child gets to be reaped before it is reported unreaped.
/// A process stuck in uninterruptible I/O ignores SIGKILL until the I/O ends.
const REAP_GRACE: Duration = Duration::from_secs(5);

const FIRST_POLL: Duration = Duration::from_millis(1);
const MAX_CLOSED_PIPE_POLL: Duration = Duration::from_millis(5);
const LONGEST_POLL: Duration = Duration::from_millis(32);

pub(crate) trait BoundedCommand {
    /// What [`Command::output`] returns, within `limit`.
    ///
    /// Standard input is null and both output streams are captured, as with
    /// `output`. Both streams are drained while the child runs, so a large
    /// listing cannot stall it on a full pipe, and neither may pass
    /// [`OUTPUT_LIMIT`], which fails the call. Past `limit` the child is
    /// killed and reaped and the error is [`io::ErrorKind::TimedOut`], naming
    /// the program and the limit. A program that cannot start keeps its own
    /// error, `NotFound` included.
    ///
    /// The child leads a process group of its own, and a timeout kills that
    /// whole group, so what a tool spawned (`docker`'s buildx plugin, a helper
    /// of `git`) does not outlive the failure that was reported. The terminal's
    /// SIGINT reaches devtrim only, so the group is also registered for
    /// [`exit_on_interrupt`], which kills every live group before devtrim
    /// exits.
    ///
    /// Output still held open by a descendant after the child exited cleanly is
    /// abandoned, not awaited, and the descendant is left alone: it may be
    /// something the command meant to leave running.
    fn output_within(&mut self, limit: Duration) -> io::Result<Output>;
}

impl BoundedCommand for Command {
    fn output_within(&mut self, limit: Duration) -> io::Result<Output> {
        let limit = effective_limit(limit);
        let program = self.get_program().to_string_lossy().into_owned();
        let deadline = Instant::now() + limit;
        let mut child = spawn_registered(
            self.process_group(0)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
        )?;
        let timed_out = |detail: &str| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("{program} timed out after {limit:?}{detail}"),
            )
        };

        let mut stdout = PipeReader::new(child.stdout.take(), format!("{program} stdout"))
            .inspect_err(|_| {
                kill_and_reap(&mut child);
            })?;
        let mut stderr = PipeReader::new(child.stderr.take(), format!("{program} stderr"))
            .inspect_err(|_| {
                kill_and_reap(&mut child);
            })?;

        let mut status: Option<ExitStatus> = None;
        let mut delay = FIRST_POLL;
        let mut yielded_after_close = false;
        let mut chunk = [0u8; 8192];

        loop {
            if status.is_none() {
                match poll_exit(&mut child) {
                    Ok(Some(exit)) => {
                        status = Some(exit);
                        delay = FIRST_POLL;
                    }
                    Ok(None) if Instant::now() >= deadline => {
                        return Err(if kill_and_reap(&mut child) {
                            timed_out(" and was killed")
                        } else {
                            timed_out(" and could not be reaped after being killed")
                        });
                    }
                    Ok(None) => {}
                    Err(error) => {
                        kill_and_reap(&mut child);
                        return Err(error);
                    }
                }
            }

            let stdout_open = stdout.is_open();
            let stderr_open = stderr.is_open();
            if !stdout_open && !stderr_open {
                if let Some(exit) = status {
                    return Ok(Output {
                        status: exit,
                        stdout: stdout.into_result()?,
                        stderr: stderr.into_result()?,
                    });
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if !std::mem::replace(&mut yielded_after_close, true) {
                    delay = FIRST_POLL;
                    thread::yield_now();
                } else {
                    let sleep = delay.min(MAX_CLOSED_PIPE_POLL).min(remaining);
                    thread::sleep(sleep);
                    delay = (delay * 2).min(MAX_CLOSED_PIPE_POLL);
                }
                continue;
            }

            let remaining = deadline.saturating_duration_since(Instant::now());
            if status.is_some() && remaining.is_zero() {
                // The child is gone, but a descendant it left behind can hold a
                // pipe open: abandon the output at the deadline without killing
                // the descendant.
                return Err(timed_out(" while its output was still held open"));
            }

            let wait = if status.is_some() {
                remaining
            } else {
                delay.min(LONGEST_POLL).min(remaining)
            };
            let timeout = duration_to_timespec(wait);
            let (read_stdout, read_stderr) = match (stdout.as_fd(), stderr.as_fd()) {
                (Some(out_fd), Some(err_fd)) => {
                    let mut fds = [
                        PollFd::new(&out_fd, PollFlags::IN),
                        PollFd::new(&err_fd, PollFlags::IN),
                    ];
                    match poll_pipes(&mut fds, &timeout) {
                        Ok(true) => (!fds[0].revents().is_empty(), !fds[1].revents().is_empty()),
                        Ok(false) => (false, false),
                        Err(error) => {
                            if status.is_none() {
                                kill_and_reap(&mut child);
                            }
                            return Err(error);
                        }
                    }
                }
                (Some(out_fd), None) => {
                    let mut fds = [PollFd::new(&out_fd, PollFlags::IN)];
                    match poll_pipes(&mut fds, &timeout) {
                        Ok(true) => (!fds[0].revents().is_empty(), false),
                        Ok(false) => (false, false),
                        Err(error) => {
                            if status.is_none() {
                                kill_and_reap(&mut child);
                            }
                            return Err(error);
                        }
                    }
                }
                (None, Some(err_fd)) => {
                    let mut fds = [PollFd::new(&err_fd, PollFlags::IN)];
                    match poll_pipes(&mut fds, &timeout) {
                        Ok(true) => (false, !fds[0].revents().is_empty()),
                        Ok(false) => (false, false),
                        Err(error) => {
                            if status.is_none() {
                                kill_and_reap(&mut child);
                            }
                            return Err(error);
                        }
                    }
                }
                (None, None) => (false, false),
            };

            if read_stdout {
                stdout.drain_ready(OUTPUT_LIMIT, &mut chunk);
            }
            if read_stderr {
                stderr.drain_ready(OUTPUT_LIMIT, &mut chunk);
            }
            if let Some(error) = stdout.take_error().or_else(|| stderr.take_error()) {
                if status.is_none() {
                    kill_and_reap(&mut child);
                }
                return Err(error);
            }
            if read_stdout || read_stderr {
                delay = FIRST_POLL;
            } else if status.is_none() {
                delay = (delay * 2).min(LONGEST_POLL);
            }
        }
    }
}

fn duration_to_timespec(duration: Duration) -> Timespec {
    let secs = i64::try_from(duration.as_secs()).unwrap_or(i64::MAX);
    let nanos = i64::from(duration.subsec_nanos());
    Timespec {
        tv_sec: secs,
        tv_nsec: nanos,
    }
}

fn poll_pipes(fds: &mut [PollFd<'_>], timeout: &Timespec) -> io::Result<bool> {
    match poll(fds, Some(timeout)) {
        Ok(ready) => Ok(ready > 0),
        Err(errno) if errno == rustix::io::Errno::INTR => Ok(false),
        Err(errno) => Err(io::Error::from(errno)),
    }
}

fn check_output_limit(
    read: io::Result<usize>,
    bytes: &[u8],
    limit: u64,
    stream: &str,
) -> io::Result<usize> {
    match read {
        Ok(_) if bytes.len() as u64 > limit => {
            Err(io::Error::other(format!("{stream} passed {limit} bytes")))
        }
        Ok(count) => Ok(count),
        Err(error) => Err(error),
    }
}

struct PipeReader<R> {
    pipe: Option<R>,
    stream: String,
    bytes: Vec<u8>,
    error: Option<io::Error>,
}

impl<R: Read + AsFd> PipeReader<R> {
    fn new(pipe: Option<R>, stream: String) -> io::Result<Self> {
        if let Some(ref handle) = pipe {
            let flags = fcntl_getfl(handle).map_err(io::Error::from)?;
            fcntl_setfl(handle, flags | OFlags::NONBLOCK).map_err(io::Error::from)?;
        }
        Ok(Self {
            pipe,
            stream,
            bytes: Vec::new(),
            error: None,
        })
    }

    fn is_open(&self) -> bool {
        self.pipe.is_some()
    }

    fn as_fd(&self) -> Option<std::os::fd::BorrowedFd<'_>> {
        self.pipe.as_ref().map(AsFd::as_fd)
    }

    fn take_error(&mut self) -> Option<io::Error> {
        self.error.take()
    }

    fn drain_ready(&mut self, limit: u64, chunk: &mut [u8]) {
        const MAX_CHUNKS_PER_POLL: usize = 16;
        let Some(pipe) = self.pipe.as_mut() else {
            return;
        };
        for _ in 0..MAX_CHUNKS_PER_POLL {
            match pipe.read(chunk) {
                Ok(0) => {
                    self.pipe = None;
                    return;
                }
                Ok(count) => {
                    let allowed = limit
                        .saturating_add(1)
                        .saturating_sub(self.bytes.len() as u64);
                    let take = usize::try_from(allowed).unwrap_or(usize::MAX).min(count);
                    self.bytes.extend_from_slice(&chunk[..take]);
                    if let Err(error) =
                        check_output_limit(Ok(take), &self.bytes, limit, &self.stream)
                    {
                        self.pipe = None;
                        self.error = Some(error);
                        return;
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    return;
                }
                Err(error) => {
                    self.pipe = None;
                    self.error = Some(error);
                    return;
                }
            }
        }
    }

    fn into_result(self) -> io::Result<Vec<u8>> {
        if let Some(error) = self.error {
            return Err(error);
        }
        Ok(self.bytes)
    }
}

#[cfg(test)]
fn read_bounded(pipe: Option<impl Read>, limit: u64, stream: &str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let Some(pipe) = pipe else {
        return Ok(bytes);
    };
    let read = pipe.take(limit.saturating_add(1)).read_to_end(&mut bytes);
    check_output_limit(read, &bytes, limit, stream)?;
    Ok(bytes)
}

/// Explicit lifecycle phase of the process registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegistryPhase {
    /// Normal execution: new commands may begin spawning and register groups.
    Running {
        /// Commands being spawned right now, not yet registered.
        spawning: usize,
    },
    /// Stop signal received: new spawns are refused while in-flight spawns
    /// finish and register before `kill_all` runs.
    Interrupted {
        /// Commands still in flight during [`SPAWN_GRACE`].
        spawning: usize,
    },
    /// All registered groups have been signalled and devtrim is exiting with
    /// the registry lock held.
    Exited,
}

/// The process groups of commands that are running now, and whether devtrim
/// has been interrupted. Every command devtrim runs is registered here, and
/// only [`poll_exit`] reaps one.
///
/// Reaping and removal happen under the registry's lock, as does the kill on
/// interrupt, so a group is never signalled after its leader was reaped: once
/// the leader is gone its process id can name an unrelated process.
struct Registry {
    groups: BTreeSet<i32>,
    phase: RegistryPhase,
}

static LIVE: Mutex<Registry> = Mutex::new(Registry::new());

/// Signalled when a spawn finishes, for [`exit_on_interrupt`] to wait on.
static SPAWNED: Condvar = Condvar::new();

fn live() -> MutexGuard<'static, Registry> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Registry {
    const fn new() -> Self {
        Self {
            groups: BTreeSet::new(),
            phase: RegistryPhase::Running { spawning: 0 },
        }
    }

    fn try_begin_spawn(&mut self) -> io::Result<()> {
        match &mut self.phase {
            RegistryPhase::Running { spawning } => {
                *spawning += 1;
                Ok(())
            }
            RegistryPhase::Interrupted { .. } | RegistryPhase::Exited => Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "devtrim was interrupted",
            )),
        }
    }

    fn finish_spawn(&mut self, group: Option<i32>) -> Result<(), &'static str> {
        match &mut self.phase {
            RegistryPhase::Running { spawning } | RegistryPhase::Interrupted { spawning } => {
                if *spawning == 0 {
                    return Err("cannot finish spawn with no spawn in flight");
                }
                *spawning -= 1;
                if let Some(group) = group {
                    self.groups.insert(group);
                }
                Ok(())
            }
            RegistryPhase::Exited => Err("cannot finish spawn after exit kill"),
        }
    }

    fn unregister(&mut self, group: i32) -> Result<bool, &'static str> {
        match self.phase {
            RegistryPhase::Running { .. } | RegistryPhase::Interrupted { .. } => {
                Ok(self.groups.remove(&group))
            }
            RegistryPhase::Exited => Err("cannot unregister a group after exit kill"),
        }
    }

    fn begin_interrupt(&mut self) -> Result<(), &'static str> {
        match self.phase {
            RegistryPhase::Running { spawning } => {
                self.phase = RegistryPhase::Interrupted { spawning };
                Ok(())
            }
            RegistryPhase::Interrupted { .. } => Ok(()),
            RegistryPhase::Exited => Err("cannot interrupt an already exited registry"),
        }
    }

    fn has_spawning(&self) -> bool {
        match self.phase {
            RegistryPhase::Running { spawning } | RegistryPhase::Interrupted { spawning } => {
                spawning > 0
            }
            RegistryPhase::Exited => false,
        }
    }

    /// Kills every registered group and marks the registry exited. Their
    /// leaders are unreaped, so each id still names the group it was
    /// registered for.
    fn kill_all(&mut self) {
        for group in &self.groups {
            if let Some(group) = rustix::process::Pid::from_raw(*group) {
                rustix::process::kill_process_group(group, rustix::process::Signal::KILL).ok();
            }
        }
        self.phase = RegistryPhase::Exited;
    }
}

/// Spawns `command` and registers its group before anything else can run, so
/// a descendant born at once is already covered. Refuses after an interrupt:
/// devtrim is about to exit and must not start another command.
///
/// The lock is not held across the spawn, so commands still start in parallel.
/// A spawn in flight is counted instead, and [`exit_on_interrupt`] waits for
/// the count to reach zero before it kills, so no group is missed.
fn spawn_registered(command: &mut Command) -> io::Result<Child> {
    {
        let mut registry = live();
        registry.try_begin_spawn()?;
    }
    let spawned = command.spawn();
    let mut registry = live();
    let registered = match spawned {
        Ok(mut child) => match i32::try_from(child.id()) {
            Ok(group) => {
                let _ = registry.finish_spawn(Some(group));
                Ok(child)
            }
            // A group id that does not fit could never be killed on interrupt.
            Err(_) => {
                let _ = registry.finish_spawn(None);
                child.kill().ok();
                child.wait().ok();
                Err(io::Error::other("child process id out of range"))
            }
        },
        Err(error) => {
            let _ = registry.finish_spawn(None);
            Err(error)
        }
    };
    drop(registry);
    SPAWNED.notify_all();
    registered
}

/// `try_wait` that unregisters the group in the same critical section that
/// reaps its leader.
fn poll_exit(child: &mut Child) -> io::Result<Option<ExitStatus>> {
    let mut registry = live();
    let status = child.try_wait()?;
    if status.is_some()
        && let Ok(group) = i32::try_from(child.id())
    {
        let _ = registry.unregister(group);
    }
    Ok(status)
}

/// The signals that stop a run: Ctrl-C, a polite kill, and the terminal
/// closing. A hangup reaches devtrim only, never the commands leading process
/// groups of their own, so its default action would leave them running.
const STOP_SIGNALS: [i32; 3] = [
    signal_hook::consts::SIGINT,
    signal_hook::consts::SIGTERM,
    signal_hook::consts::SIGHUP,
];

/// Kills every command devtrim started when it receives SIGINT, SIGTERM or
/// SIGHUP, then exits with the conventional status: 130, 143 or 129.
///
/// Each command leads a process group of its own, so the terminal's SIGINT
/// never reaches it; without this an interrupted run would leave a `docker`
/// prune or a stuck query running. The kill happens under the registry's lock
/// before the exit, and leaders are left for the kernel to reap. A journal
/// attempt in flight stays unmatched, which `history` reports as interrupted.
///
/// Nothing between the signal and the exit can block on the outside world: no
/// message is written, since a full or unread stderr would stall the write
/// while the run kept deleting. A second signal kills every already-registered
/// group immediately if the registry lock is not held (for example while the
/// first signal is waiting out [`SPAWN_GRACE`]) and exits at once without
/// waiting for the first kill or blocking on the lock.
///
/// Installing the handler replaces a SIGINT that was ignored at startup, as in
/// a background job of a non-interactive shell: such a run now stops on SIGINT.
/// It replaces an ignored SIGHUP the same way, so a run started under `nohup`
/// stops when its terminal closes instead of finishing: stopping is the safe
/// direction, since the attempt in flight is journaled as interrupted and every
/// command is killed. std and rustix offer no safe way to read the earlier
/// disposition, and the crate forbids `unsafe`; a run that must outlive its
/// terminal belongs in `tmux`, `screen` or a launchd job.
///
/// Not installed for the full-screen views, which run in raw mode where Ctrl-C
/// is a key and must restore the terminal before exiting: they install
/// [`forward_interrupts`] instead.
pub(crate) fn exit_on_interrupt() -> io::Result<()> {
    let mut signals = signal_hook::iterator::Signals::new(STOP_SIGNALS)?;
    thread::Builder::new()
        .name("devtrim-interrupt".into())
        .spawn(move || {
            let mut stopping = false;
            for signal in signals.forever() {
                if stopping {
                    let _registry = try_kill_registered();
                    std::process::exit(128 + signal);
                }
                stopping = true;
                // On its own thread, so a second signal is still heard while
                // the kill waits for the lock.
                let stop = thread::Builder::new()
                    .name("devtrim-interrupt-stop".into())
                    .spawn(move || kill_and_exit(signal));
                if stop.is_err() {
                    kill_and_exit(signal);
                }
            }
        })?;
    Ok(())
}

/// How long an interrupt waits for a spawn in flight to register its group.
/// A spawn takes milliseconds, so the bound only keeps a wedged one from
/// delaying the exit.
const SPAWN_GRACE: Duration = Duration::from_secs(2);

/// Kills every registered command group and exits 128 plus `signal`, as
/// [`exit_on_interrupt`] does on a signal.
pub(crate) fn kill_and_exit(signal: i32) -> ! {
    let mut registry = live();
    let _ = registry.begin_interrupt();
    registry = SPAWNED
        .wait_timeout_while(registry, SPAWN_GRACE, |registry| registry.has_spawning())
        .unwrap_or_else(PoisonError::into_inner)
        .0;
    registry.kill_all();
    // The lock stays held: no command can be reaped, registered or started
    // between the kill and the exit.
    std::process::exit(128 + signal)
}

/// Best-effort immediate kill for a second CLI stop signal: if `LIVE` is not
/// currently held (for example while the first signal is waiting out
/// [`SPAWN_GRACE`]), kills every already-registered group and returns the guard
/// so the caller keeps the lock until [`std::process::exit`]. Returns `None`
/// without blocking if another thread holds `LIVE`.
fn try_kill_registered() -> Option<MutexGuard<'static, Registry>> {
    try_kill_registered_in(&LIVE)
}

fn try_kill_registered_in(live_registry: &Mutex<Registry>) -> Option<MutexGuard<'_, Registry>> {
    let mut registry = match live_registry.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    registry.kill_all();
    Some(registry)
}

/// Kills the child's whole process group and waits for the child, for at most
/// [`REAP_GRACE`]. Whether it was reaped: an unreaped child stays a zombie
/// until devtrim exits.
///
/// The group is signalled before the child is reaped: while the leader is
/// unreaped its process id cannot be reused, so the group id still names the
/// group this call created and nothing else.
fn kill_and_reap(child: &mut Child) -> bool {
    let group = i32::try_from(child.id())
        .ok()
        .filter(|id| *id > 1)
        .and_then(rustix::process::Pid::from_raw);
    // Failing to kill means the group is already gone; `try_wait` reaps it.
    if let Some(group) = group {
        rustix::process::kill_process_group(group, rustix::process::Signal::KILL).ok();
    }
    child.kill().ok();
    let deadline = Instant::now() + REAP_GRACE;
    loop {
        match poll_exit(child) {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => thread::sleep(LONGEST_POLL),
            Ok(None) | Err(_) => return false,
        }
    }
}

/// What the full-screen views install in place of [`exit_on_interrupt`]. The
/// terminal is in raw mode and must be restored before devtrim exits, and only
/// the view's own thread writes to it, so a SIGINT, SIGTERM or SIGHUP is recorded for that thread
/// instead of ending the run here: the view restores the terminal and then
/// calls [`kill_and_exit`] with the signal. A second signal kills every
/// command and exits at once, leaving the terminal as it is, so a view that
/// stopped polling cannot keep devtrim or its commands alive.
pub(crate) fn forward_interrupts() -> io::Result<Interrupts> {
    let received = Arc::new(AtomicI32::new(0));
    let recorded = Arc::clone(&received);
    let mut signals = signal_hook::iterator::Signals::new(STOP_SIGNALS)?;
    thread::Builder::new()
        .name("devtrim-interrupt".into())
        .spawn(move || {
            for signal in signals.forever() {
                if recorded.swap(signal, Ordering::SeqCst) != 0 {
                    kill_and_exit(signal);
                }
            }
        })?;
    Ok(Interrupts(received))
}

/// The signal [`forward_interrupts`] recorded for the full-screen view to act on.
pub(crate) struct Interrupts(Arc<AtomicI32>);

impl Interrupts {
    /// The first stop signal received, once one has been.
    pub(crate) fn received(&self) -> Option<i32> {
        Some(self.0.load(Ordering::SeqCst)).filter(|signal| *signal != 0)
    }
}

#[cfg(test)]
thread_local! {
    static TEST_CAP: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

/// Shortens every limit on this thread to `cap` until the guard drops, so a
/// test can make a hung program time out through the production call site
/// without waiting out the real limit. Other threads keep their limits.
#[cfg(test)]
pub(crate) struct LimitCap;

#[cfg(test)]
impl LimitCap {
    pub(crate) fn new(cap: Duration) -> Self {
        TEST_CAP.with(|cell| cell.set(Some(cap)));
        Self
    }
}

#[cfg(test)]
impl Drop for LimitCap {
    fn drop(&mut self) {
        TEST_CAP.with(|cell| cell.set(None));
    }
}

#[cfg(test)]
fn effective_limit(limit: Duration) -> Duration {
    TEST_CAP
        .with(std::cell::Cell::get)
        .map_or(limit, |cap| limit.min(cap))
}

#[cfg(not(test))]
fn effective_limit(limit: Duration) -> Duration {
    limit
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;

    fn temp(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("devtrim-{name}-{}", std::process::id()));
        crate::ops::remove_test_path(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    /// A shell script, for the cases where the shell itself is what the test
    /// needs: capturing its own pid, writing to stderr with an exit code, or
    /// leaving a background process behind.
    fn script(directory: &Path, name: &str, body: &str) -> PathBuf {
        let path = directory.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Runs `body` on a thread and gives up after `wait`, so a regression that
    /// never times out fails the assertion instead of hanging the suite.
    fn within<T: Send + 'static>(
        wait: Duration,
        body: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            sender.send(body()).ok();
        });
        receiver.recv_timeout(wait).ok()
    }

    /// A stream may fill its limit exactly; one byte more fails the call.
    #[test]
    fn a_stream_past_its_limit_fails_and_one_at_it_passes() {
        let read = |bytes: usize| {
            read_bounded(Some(io::Cursor::new(vec![b'x'; bytes])), 10, "test stdout")
        };
        assert_eq!(read(10).unwrap().len(), 10);
        let past = read(11);
        assert!(
            past.as_ref()
                .is_err_and(|error| error.to_string().contains("test stdout passed 10 bytes")),
            "PV process/output-limit: a stream past its limit was kept: {past:?}"
        );
    }

    /// A command that never stops writing fails at the limit, and promptly:
    /// the closed pipe ends it rather than the timeout.
    #[test]
    fn an_endless_writer_fails_at_the_output_limit_before_its_timeout() {
        let result = within(Duration::from_secs(60), || {
            Command::new("/usr/bin/yes").output_within(QUERY_TIMEOUT)
        })
        .expect("an endless writer ran into the timeout instead of the output limit");
        let error = result.unwrap_err();
        assert!(
            error.to_string().contains("/usr/bin/yes stdout passed"),
            "{error}"
        );
    }

    fn alive(pid: &str) -> bool {
        Command::new("/bin/kill")
            .args(["-0", pid])
            .output()
            .unwrap()
            .status
            .success()
    }

    /// Starts a shell script as a registered group leader, as `output_within`
    /// does, with its output discarded.
    fn start_family(directory: &Path, body: &str) -> Child {
        let family = script(directory, "family", body);
        spawn_registered(
            Command::new(family)
                .process_group(0)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null()),
        )
        .unwrap()
    }

    /// Waits for a pid file the script writes. The script's own progress is the
    /// readiness signal: how long a loaded machine takes to start a shell is
    /// not something a test can guess.
    fn pid_from(path: &Path) -> String {
        for _ in 0..3000 {
            if let Ok(pid) = std::fs::read_to_string(path)
                && pid.ends_with('\n')
            {
                return pid.trim().to_owned();
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("the script never wrote {}", path.display());
    }

    fn registered(pid: &str) -> bool {
        let group = pid.parse::<i32>().unwrap();
        live().groups.contains(&group)
    }

    #[test]
    fn a_hung_command_is_killed_reaped_and_reported_as_a_timeout() {
        // The guard and the sleep leave a regression that never times out room
        // to fail here rather than hang. `sleep` starts at once, so the limit
        // depends on no script making progress.
        let result = within(Duration::from_secs(10), || {
            Command::new("/bin/sleep")
                .arg("60")
                .output_within(Duration::from_secs(3))
        })
        .expect("PV process/timeout: the command was never bounded");
        let error = result.unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}");
        let message = error.to_string();
        assert!(
            message.contains("/bin/sleep"),
            "names the command: {message}"
        );
        assert!(message.contains("3s"), "names the limit: {message}");
        // That wording is only used once the leader was reaped.
        assert!(message.contains("and was killed"), "{message}");
    }

    /// `docker builder prune` runs through a buildx plugin child, and a Git
    /// helper is a child too: killing only the command would report the failure
    /// while the work went on. A shell that starts a background `sleep` and
    /// waits for it stands for such a tool, and `kill_and_reap` is what a
    /// timeout runs.
    #[test]
    fn a_timed_out_command_takes_its_descendants_with_it() {
        let directory = temp("process-family");
        let leader_file = directory.join("leader");
        let descendant_file = directory.join("descendant");
        let mut child = start_family(
            &directory,
            &format!(
                "echo $$ > '{}'\nsleep 600 &\necho $! > '{}'\nwait",
                leader_file.display(),
                descendant_file.display()
            ),
        );
        let leader = pid_from(&leader_file);
        let descendant = pid_from(&descendant_file);
        assert!(
            alive(&descendant),
            "control: the child runs before the kill"
        );

        assert!(kill_and_reap(&mut child), "the leader was not reaped");

        // `kill -0` still succeeds on a zombie, so this proves the reap.
        assert!(!alive(&leader), "the leader {leader} was left behind");
        // The killed `sleep` is reparented and reaped by launchd, which can
        // take a moment. The limit is wall-clock, because on a loaded machine
        // each `kill` takes seconds to start, and the `sleep` outlives it.
        let started = Instant::now();
        let mut gone = false;
        while started.elapsed() < Duration::from_secs(15) {
            if !alive(&descendant) {
                gone = true;
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        Command::new("/bin/kill")
            .args(["-9", &descendant])
            .output()
            .ok();
        assert!(
            gone,
            "PV process/descendants: the timed-out command's child {descendant} still runs"
        );
        crate::ops::remove_test_path(directory);
    }

    /// A group is registered from the spawn until its leader is reaped, and no
    /// later: an interrupt that found a reaped leader's id could signal an
    /// unrelated process group that reused it.
    #[test]
    fn a_command_is_registered_while_it_runs_and_unregistered_once_reaped() {
        let directory = temp("process-registry");
        let leader_file = directory.join("leader");
        let mut child = start_family(
            &directory,
            &format!("echo $$ > '{}'\nexec sleep 60", leader_file.display()),
        );
        let leader = pid_from(&leader_file);
        assert!(
            registered(&leader),
            "control: a running command is registered"
        );

        assert!(kill_and_reap(&mut child));
        assert!(
            !registered(&leader),
            "PV process/unregister: a reaped leader's group is still registered"
        );

        let finished_file = directory.join("finished");
        let quick = script(
            &directory,
            "quick",
            &format!("echo $$ > '{}'", finished_file.display()),
        );
        Command::new(quick)
            .output_within(Duration::from_secs(120))
            .unwrap();
        let finished = pid_from(&finished_file);
        assert!(
            !registered(&finished),
            "PV process/unregister: a finished command's group is still registered"
        );
        crate::ops::remove_test_path(directory);
    }

    #[test]
    fn a_command_that_finishes_in_time_returns_everything_it_wrote() {
        let directory = temp("process-finish");
        let quick = script(&directory, "quick", "echo out; echo err >&2; exit 3");

        let output = Command::new(quick)
            .output_within(Duration::from_secs(60))
            .unwrap();
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(output.stdout, b"out\n");
        assert_eq!(output.stderr, b"err\n");

        // 588,895 bytes, far past a pipe's capacity: a reader that waited for
        // the exit before draining would stall the child and report a false
        // timeout.
        let output = Command::new("/usr/bin/seq")
            .args(["1", "100000"])
            .output_within(Duration::from_secs(60))
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), 588_895);
        crate::ops::remove_test_path(directory);
    }

    #[test]
    fn a_missing_program_stays_not_found_and_is_not_a_timeout() {
        let error = Command::new("/nonexistent/devtrim-no-such-program")
            .output_within(Duration::from_secs(60))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn standard_input_is_closed_so_a_command_cannot_wait_on_the_terminal() {
        let output = Command::new("/bin/cat")
            .output_within(Duration::from_secs(60))
            .unwrap();
        assert!(output.status.success());
        assert!(output.stdout.is_empty());
    }

    #[test]
    fn output_held_open_by_a_descendant_is_abandoned_at_the_deadline() {
        let directory = temp("process-descendant");
        // The shell exits at once and its background `sleep` keeps the pipes
        // open far past the limit, so the child is already gone when the
        // deadline passes, and the call always takes the whole limit.
        let abandoned_after = |seconds: u64| {
            let descendant_file = directory.join(format!("descendant-{seconds}"));
            let leaves = script(
                &directory,
                &format!("leaves-{seconds}"),
                &format!(
                    "sleep 120 &\necho $! > '{}'\nexit 0",
                    descendant_file.display()
                ),
            );
            let result = within(Duration::from_secs(90), move || {
                Command::new(leaves).output_within(Duration::from_secs(seconds))
            });
            if let Ok(descendant) = std::fs::read_to_string(&descendant_file) {
                Command::new("/bin/kill")
                    .args(["-9", descendant.trim()])
                    .output()
                    .ok();
            }
            result
                .expect("the descendant held the call past its deadline")
                .unwrap_err()
        };
        let mut error = abandoned_after(2);
        if error.to_string().contains("and was killed") {
            // A loaded machine had not even finished the shell.
            error = abandoned_after(20);
        }

        assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}");
        assert!(
            error.to_string().contains("still held open"),
            "the held-open branch was not reached: {error}"
        );
        crate::ops::remove_test_path(directory);
    }

    #[test]
    fn second_signal_try_kill_kills_registered_groups_and_never_blocks_when_locked() {
        let directory = temp("process-second-signal");
        let leader_file = directory.join("leader");
        let descendant_file = directory.join("descendant");
        let script_path = script(
            &directory,
            "family",
            &format!(
                "echo $$ > '{}'\nsleep 600 &\necho $! > '{}'\nwait",
                leader_file.display(),
                descendant_file.display()
            ),
        );
        let mut child = Command::new(script_path)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let leader = pid_from(&leader_file);
        let descendant = pid_from(&descendant_file);
        let group = i32::try_from(child.id()).unwrap();
        assert!(alive(&leader), "control: leader runs before kill");
        assert!(alive(&descendant), "control: descendant runs before kill");

        let isolated = Mutex::new(Registry {
            groups: BTreeSet::from([group]),
            phase: RegistryPhase::Interrupted { spawning: 1 },
        });

        // When another holder owns the registry lock, a second signal returns
        // immediately without blocking.
        {
            let _held = isolated.lock().unwrap();
            assert!(
                try_kill_registered_in(&isolated).is_none(),
                "must not block or acquire when registry lock is held"
            );
        }

        // When the lock is free (such as during SPAWN_GRACE wait), a second
        // signal kills every already-registered group while holding the lock.
        let guard = try_kill_registered_in(&isolated);
        assert!(
            guard.is_some(),
            "PV process/second-signal-kill: second signal did not acquire unlocked registry"
        );
        drop(guard);

        let started = Instant::now();
        let mut gone = false;
        while started.elapsed() < Duration::from_secs(15) {
            if !alive(&descendant) {
                gone = true;
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if !gone && let Some(pid) = rustix::process::Pid::from_raw(group) {
            rustix::process::kill_process_group(pid, rustix::process::Signal::KILL).ok();
        }
        child.kill().ok();
        child.wait().ok();
        assert!(
            gone,
            "PV process/second-signal-kill: registered child {descendant} survived second-signal kill"
        );
        crate::ops::remove_test_path(directory);
    }

    #[test]
    fn registry_state_machine_enforces_phase_transitions() {
        let mut registry = Registry::new();
        assert!(!registry.has_spawning());
        assert!(registry.finish_spawn(None).is_err());

        registry.try_begin_spawn().unwrap();
        assert!(registry.has_spawning());
        registry.try_begin_spawn().unwrap();
        registry.finish_spawn(Some(101)).unwrap();
        assert!(registry.has_spawning());
        assert!(registry.groups.contains(&101));

        // Interrupting refuses new spawns while permitting the in-flight spawn
        // and reap unregistration to finish.
        registry.begin_interrupt().unwrap();
        assert_eq!(
            registry.try_begin_spawn().unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        registry.finish_spawn(Some(102)).unwrap();
        assert!(!registry.has_spawning());
        assert!(registry.unregister(101).unwrap());
        assert!(!registry.groups.contains(&101));
        assert!(registry.groups.contains(&102));

        // Once killed/exited, all further mutations are refused.
        registry.phase = RegistryPhase::Exited;
        assert!(!registry.has_spawning());
        assert_eq!(
            registry.try_begin_spawn().unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        assert!(registry.finish_spawn(Some(103)).is_err());
        assert!(registry.unregister(102).is_err());
        assert!(registry.begin_interrupt().is_err());
    }
}
