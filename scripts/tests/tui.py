#!/usr/bin/env python3
"""Exercise the real TUI in an isolated, sized PTY.

The flows: menu/help/quit with terminal restoration; the type-ahead
boundary — keys typed before a plan is displayed must never approve it;
selection narrowing a plan; the project purge view applying through the
real node-modules and artifacts owners; the detail pane at the minimum
size, where a long path cannot fit and the pane must say what it hides;
a scan blocked on a probe that does not answer, which must keep the screen
alive and stop promptly on a key or a signal; an apply blocked the same
way, which must refuse a quit key yet stop on SIGTERM; and `x` asking an
apply blocked between targets to stop, which must finish the current one
and leave every later target untouched.
"""

import argparse
from concurrent.futures import ProcessPoolExecutor
import errno
import fcntl
import json
import multiprocessing
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import traceback


ESCAPE = re.compile(
    r"\x1b\[([0-?]*)[ -/]*([@-~])"  # CSI: parameters and final byte
    r"|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)"  # OSC
    r"|\x1b[ -/]*[0-~]"  # any other escape
)


def render_screen(output, rows, columns):
    """The visible grid rebuilt from the cursor moves, clears and text the
    crossterm backend emits, one string per row. Ratatui repaints only the
    cells that changed, so the byte stream alone cannot say what is on screen.
    Every character takes one cell; the fixtures are ASCII and box drawing."""
    grid = [[" "] * columns for _ in range(rows)]
    row = column = 0

    def put(text):
        nonlocal row, column
        for character in text:
            if character == "\r":
                column = 0
            elif character == "\n":
                row = min(row + 1, rows - 1)
            elif character >= " ":
                if row < rows and column < columns:
                    grid[row][column] = character
                column += 1

    text = bytes(output).decode("utf-8", errors="replace")
    position = 0
    for match in ESCAPE.finditer(text):
        put(text[position:match.start()])
        position = match.end()
        parameters, final = match.group(1), match.group(2)
        if final in ("H", "f"):
            numbers = [int(value) if value else 1 for value in parameters.split(";")]
            row = numbers[0] - 1
            column = numbers[1] - 1 if len(numbers) > 1 else 0
        elif final == "J" and parameters in ("2", "3"):
            grid = [[" "] * columns for _ in range(rows)]
        elif final in ("J", "K") and parameters in ("", "0") and 0 <= row < rows:
            grid[row][column:] = [" "] * max(columns - column, 0)
            if final == "J":
                grid[row + 1:] = [[" "] * columns for _ in range(rows - row - 1)]
    put(text[position:])
    return ["".join(cells) for cells in grid]


def screen_text(lines):
    """Rows joined without their border cells and padding, so a path wrapped
    across rows of a bordered pane reads back whole."""
    return "".join(line[1:-1].rstrip() for line in lines)


class Session:
    """One devtrim TUI process attached to its own PTY and disposable home."""

    def __init__(self, binary, home, rows=40, columns=120, arguments=()):
        for name in ("bin", "config", "state", "cache"):
            (home / name).mkdir(exist_ok=True)
        self.environment = {
            "HOME": str(home),
            "PATH": str(home / "bin"),
            "XDG_CONFIG_HOME": str(home / "config"),
            "XDG_STATE_HOME": str(home / "state"),
            "XDG_CACHE_HOME": str(home / "cache"),
            "TERM": "xterm-256color",
            "LANG": "en_US.UTF-8",
        }
        self.binary = binary
        self.arguments = [str(argument) for argument in arguments]
        self.home = home
        self.rows = rows
        self.columns = columns
        self.output = bytearray()
        self.process = None
        # A bound on a hang, never a wait: a loaded machine can take most of
        # 15 s to scan before the first screen, so every session gets 60 s.
        self.deadline = time.monotonic() + 60

    def __enter__(self):
        self.master, self.slave = pty.openpty()
        fcntl.ioctl(
            self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", self.rows, self.columns, 0, 0)
        )
        self.original = termios.tcgetattr(self.slave)
        slave = self.slave

        def attach_terminal():
            fcntl.ioctl(slave, termios.TIOCSCTTY, 0)

        self.process = subprocess.Popen(
            [str(self.binary), *self.arguments], stdin=self.slave, stdout=self.slave, stderr=self.slave,
            cwd=self.home, env=self.environment, start_new_session=True,
            preexec_fn=attach_terminal,
        )
        return self

    def __exit__(self, *_):
        # The terminal closes first: macOS keeps a killed process exiting until
        # its unread output is taken, and nothing reads it any more.
        os.close(self.master)
        os.close(self.slave)
        if self.process is not None and self.process.poll() is None:
            self.process.kill()
            self.process.wait()

    def read_output(self):
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise AssertionError("timed out waiting for TUI")
        if select.select([self.master], [], [], min(remaining, 0.1))[0]:
            try:
                chunk = os.read(self.master, 65536)
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                chunk = b""
            self.output.extend(chunk)
            if not chunk:
                return False
        if len(self.output) > 2_000_000:
            raise AssertionError("TUI exceeded output bound")
        return True

    def send(self, keys):
        os.write(self.master, keys)

    def ready_for_keys(self):
        """Waits until the TUI takes keys again. It discards input still
        queued when it draws a result, by design, so keys sent the moment a
        plan appears can be lost. `?` is safe to resend: it opens the key
        reference, which no key passes through, and a lost `?` does nothing.
        Once the reference shows, `?` closes it and the screen takes keys."""
        marker = "Nothing is applied without an explicit, separate approval."
        for _ in range(10):
            self.send(b"?")
            if self.shows_within(marker, 2.0):
                # A slow first `?` and its resend would open and close it.
                if not self.shows_within_steady(marker, 0.5):
                    continue
                break
        else:
            raise AssertionError("the TUI never took a key: its key reference did not open")
        self.send(b"?")
        self.wait_for_screen_without(marker)

    def shows_within(self, text, seconds):
        """Whether `text` is on the rebuilt screen within `seconds`."""
        until = min(self.deadline, time.monotonic() + seconds)
        while time.monotonic() < until:
            self.read_output()
            if text in screen_text(render_screen(self.output, self.rows, self.columns)):
                return True
            if self.process.poll() is not None:
                raise AssertionError(f"TUI exited before showing {text!r}")
        return False

    def shows_within_steady(self, text, seconds):
        """Whether `text` stays on the rebuilt screen for `seconds`."""
        until = min(self.deadline, time.monotonic() + seconds)
        while time.monotonic() < until:
            self.read_output()
            if text not in screen_text(render_screen(self.output, self.rows, self.columns)):
                return False
        return True

    def wait_for(self, text):
        start = len(self.output)
        while True:
            try:
                self.read_output()
            except AssertionError as error:
                screen = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b" ", self.output[-1200:])
                tail = " ".join(screen.decode(errors="replace").split())
                raise AssertionError(f"waiting for {text!r}: {error}; last output: {tail}") from error
            rendered = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", self.output[start:])
            if b"".join(text.encode().split()) in b"".join(rendered.split()):
                return
            if self.process.poll() is not None:
                raise AssertionError(f"TUI exited before rendering {text!r}")

    def wait_for_screen(self, *texts):
        """Waits until every text is visible at once on the rebuilt screen,
        unlike `wait_for`, which matches text drawn after the call."""
        while True:
            try:
                self.read_output()
            except AssertionError as error:
                screen = "\n".join(render_screen(self.output, self.rows, self.columns))
                raise AssertionError(f"waiting for {texts!r} on screen: {error}\n{screen}") from error
            visible = screen_text(render_screen(self.output, self.rows, self.columns))
            if all(text in visible for text in texts):
                return
            if self.process.poll() is not None:
                raise AssertionError(f"TUI exited before showing {texts!r}")

    def wait_for_screen_without(self, text):
        """Waits until `text` is gone from the rebuilt screen, as an overlay's
        text is once the overlay closes."""
        while True:
            try:
                self.read_output()
            except AssertionError as error:
                screen = "\n".join(render_screen(self.output, self.rows, self.columns))
                raise AssertionError(f"waiting for {text!r} to leave the screen: {error}\n{screen}") from error
            if text not in screen_text(render_screen(self.output, self.rows, self.columns)):
                return
            if self.process.poll() is not None:
                raise AssertionError(f"TUI exited while still showing {text!r}")

    def settle(self, seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            self.read_output()

    def quit(self, expected_status=0):
        # A `q` sent as a result is drawn is discarded with the rest of the
        # queued input, so it is resent until the TUI exits; quitting twice
        # is still quitting.
        resend = 0.0
        while self.process.poll() is None:
            if time.monotonic() >= resend:
                self.send(b"q")
                resend = time.monotonic() + 2.0
            self.read_output()
        # Drain the final terminal-restoration sequence after process exit.
        while select.select([self.master], [], [], 0)[0]:
            if not self.read_output():
                break
        if self.process.returncode != expected_status:
            raise AssertionError(
                f"PV tui/scan-error: TUI exited with status {self.process.returncode},"
                f" expected {expected_status}"
            )


def verify_scan_error_exit(binary):
    """A visible per-repository error must survive into the process status;
    the same category with a valid Git answer is the exit-zero control."""
    for failed in (False, True):
        with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
            home = Path(directory).resolve()
            project = home / "dev" / "fixture"
            (project / ".git").mkdir(parents=True)
            (project / "node_modules").mkdir()
            (project / "node_modules" / "index.js").write_text("fixture")
            (project / "package.json").write_text("{}")
            (home / "bin").mkdir()
            write_script(home / "bin" / "pgrep", "exit 1")
            write_script(
                home / "bin" / "git",
                "printf 'synthetic-git-failure\\n' >&2; exit 1" if failed else
                "case \"$*\" in *ls-files*) ;; *' -g '*) printf 'HEAD@{2020-01-01}\\n' ;;"
                " *) printf '2020-01-01\\n' ;; esac",
            )
            with Session(binary, home) as session:
                session.wait_for("Scan everything")
                session.send(b"3")
                session.wait_for_screen("synthetic-git-failure" if failed else "Review every finding")
                session.ready_for_keys()
                session.settle(0.25)
                if failed:
                    session.send(b"a")
                    session.wait_for_screen("This result has no actionable findings.")
                session.quit(expected_status=1 if failed else 0)
                if termios.tcgetattr(session.master) != session.original:
                    raise AssertionError("PV tui/scan-error: terminal was not restored")


def verify_a_session_ends_with_unread_output():
    """Leaving a session must not wait for output nobody will read."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-") as directory:
        script = ["-c", "while :; do echo unread; done"]
        with Session("/bin/sh", Path(directory), arguments=script) as session:
            while b"unread" not in session.output:
                session.read_output()
            signal.alarm(10)
    signal.alarm(0)


def verify_menu(binary):
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-") as directory:
        with Session(binary, Path(directory).resolve()) as session:
            # `wait_for` first: a binary that never renders must fail with the
            # explanation release-policy.sh requires.
            session.wait_for("Scan everything")
            # The volume's free space is on the first screen, before any key:
            # statvfs reads the real disk even under the disposable home.
            session.wait_for_screen("Scan everything", " free of ", "% used")
            # The snapshot answer arrives from a worker and is drawn with no
            # key pressed; its wording depends on the machine.
            session.wait_for_screen_without("checking snapshots")
            if b"\x1b[?1049h" not in session.output:
                raise AssertionError("TUI did not enter alternate screen")
            session.send(b"?")
            session.wait_for("Esc quits the menu; ? this reference")
            session.send(b"\x1b")
            # The overlay is gone and the menu beneath it intact. Only the cells
            # the overlay covered are redrawn, so this reads the screen rather
            # than waiting for new output.
            session.wait_for_screen_without("Esc quits the menu; ? this reference")
            session.wait_for_screen("Scan everything", "Enter open")
            session.quit()
            if termios.tcgetattr(session.master) != session.original:
                raise AssertionError("TUI did not restore terminal attributes")
            if b"\x1b[?1049l" not in session.output or b"\x1b[?25h" not in session.output:
                raise AssertionError("TUI did not restore screen and cursor")


def verify_type_ahead(binary):
    """`2sa0⏎` selects caches, toggles SHRED, opens the critical confirmation
    and types its 0 GB answer. Written in one burst, everything after `2` is
    queued while the scan blocks the loop and must be discarded. The same keys
    typed after the results render are the positive control that the burst
    would otherwise have permanently deleted the cache."""
    # The system temporary directory resolves under the protected /private/var,
    # so an apply there is refused; the build directory is a writable user path.
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        cache = home / ".cache" / "uv"
        cache.mkdir(parents=True)
        (cache / "blob").write_bytes(b"x")
        with Session(binary, home) as session:
            session.wait_for("Scan everything")
            session.send(b"2sa0\r")
            session.wait_for_screen("Review every finding")
            session.ready_for_keys()
            session.settle(1.0)
            if not cache.exists():
                raise AssertionError("type-ahead approved a plan before it was displayed")
            if b"permanentlydeleted" in b"".join(session.output.split()):
                raise AssertionError("type-ahead reached the apply summary")
            session.send(b"sa0\r")
            session.wait_for_screen("permanently deleted uv package cache")
            if cache.exists():
                raise AssertionError("positive control: the same keys after preview did not apply")
            session.quit()


def verify_paste_and_modified_keys_never_approve(binary):
    """On the typed confirmation, a pasted answer and Alt-modified keys (sent as
    `ESC` then the key) must not approve: the TUI turns bracketed paste on, so
    a paste arrives as one paste event no screen acts on, and a key with a
    modifier other than Shift is ignored. The same answer typed afterwards is
    the positive control that it would have deleted the cache."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        cache = home / ".cache" / "uv"
        cache.mkdir(parents=True)
        (cache / "blob").write_bytes(b"x")
        with Session(binary, home) as session:
            session.wait_for("Scan everything")
            if b"\x1b[?2004h" not in session.output:
                raise AssertionError("PV tui/bracketed-paste: bracketed paste was not enabled")
            session.send(b"2")
            session.wait_for_screen("Review every finding")
            session.ready_for_keys()
            session.send(b"sa")
            session.wait_for_screen("This plan:")
            session.send(b"\x1b[200~0\r\x1b[201~")
            session.send(b"\x1b0\x1b\r")
            session.settle(1.0)
            if not cache.exists():
                raise AssertionError("PV tui/bracketed-paste: a paste or Alt key approved the plan")
            session.send(b"0\r")
            session.wait_for_screen("permanently deleted uv package cache")
            if cache.exists():
                raise AssertionError("positive control: the typed answer did not apply")
            session.quit()
            if b"\x1b[?2004l" not in session.output:
                raise AssertionError("bracketed paste was not turned off at exit")


def verify_selection(binary):
    """Space leaves the highlighted cache out of the plan, so the approval covers
    only the other one. The cache left out surviving is the proof that selection
    narrowed the plan; the other cache disappearing is the positive control that
    the same approval did apply."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        kept = home / ".cache" / "uv"
        removed = home / ".cache" / "node" / "corepack"
        for cache in (kept, removed):
            cache.mkdir(parents=True)
            (cache / "blob").write_bytes(b"x")
        with Session(binary, home) as session:
            session.wait_for("Scan everything")
            session.send(b"2")
            session.wait_for_screen("Review every finding")
            session.ready_for_keys()
            session.send(b" ")
            # Ratatui redraws only changed cells, so the title's "2 of 2" turning
            # into "1 of 2" emits one character; the detail line is drawn whole.
            session.wait_for("Left out of this plan")
            session.send(b"sa0\r")
            session.wait_for_screen("permanently deleted Corepack package-manager cache")
            if not kept.exists():
                raise AssertionError("a cache left out of the plan was deleted")
            if removed.exists():
                raise AssertionError("positive control: the selected cache was not deleted")
            session.quit()


def verify_action_keys_explain_themselves(binary):
    """No action key passes in silence. In the read-only scan, `A` names the
    menu entry that acts on the highlighted cache; the starting status, which
    says only that the result is read-only, is the control the new line
    replaces. In the caches view the footer names what `A` does next: "A none"
    with everything selected, then "A all" once `A` has left everything out."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        # No build or Xcode process runs, so every category scans cleanly and
        # the session can end with status 0.
        (home / "bin").mkdir()
        write_script(home / "bin" / "pgrep", "exit 1")
        for name in ("uv", "node/corepack"):
            cache = home / ".cache" / name
            cache.mkdir(parents=True)
            (cache / "blob").write_bytes(b"x")
        with Session(binary, home) as session:
            session.wait_for("Scan everything")
            session.send(b"1")
            session.wait_for_screen("Reclaimable: ", "v report")
            session.ready_for_keys()
            session.send(b"v")
            session.wait_for_screen("Read-only result", "uv package cache")
            session.send(b"A")
            session.wait_for_screen("Read-only scan. To act on it: b, then 2 (caches).")
            session.send(b"b2")
            session.wait_for_screen("2/2 selected", "A none")
            session.ready_for_keys()
            session.send(b"A")
            session.wait_for_screen(
                "0/2 selected", "A all", "Every item is left out; A selects them all again."
            )
            session.quit()


def verify_scan_lands_on_the_home(binary):
    """Scan everything ends on the home: the highlight on the largest category
    that moves to the Trash, a failed category named on its row and in the
    status, and the full report one key away with its error rows. The stubbed
    `docker` fails; the caches category is the only one offering anything, so
    the highlight has exactly one right answer, and the run exits nonzero."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        (home / "bin").mkdir()
        write_script(home / "bin" / "pgrep", "exit 1")
        write_script(
            home / "bin" / "docker",
            "echo 'Cannot connect to the Docker daemon at unix:///nowhere' >&2\nexit 1",
        )
        cache = home / ".cache" / "uv"
        cache.mkdir(parents=True)
        (cache / "blob").write_bytes(b"x" * 300_000)
        with Session(binary, home) as session:
            session.wait_for("Scan everything")
            session.send(b"1")
            session.wait_for_screen(
                "Reclaimable: ", "1 failed", "docker failed to scan: v shows why; 1 scans again."
            )
            lines = render_screen(session.output, session.rows, session.columns)
            highlighted = [line for line in lines if line.startswith("▶ ")]
            if len(highlighted) != 1 or not highlighted[0].startswith("▶ 2  Caches"):
                raise AssertionError(f"the highlight is not on Caches: {highlighted}")
            docker = [line for line in lines if "  Docker " in line]
            if len(docker) != 1 or " failed " not in docker[0] or not docker[0].rstrip().endswith("PERMANENT"):
                raise AssertionError(f"the Docker row does not say it failed: {docker}")
            session.ready_for_keys()
            session.send(b"v")
            session.wait_for_screen("READ-ONLY", "docker failed to scan: error rows say why; r retries.")
            session.send(b"b")
            # The status describes the highlighted row: back keeps it on Caches.
            session.wait_for_screen("Regenerable package and model download caches.", "v report")
            session.quit(expected_status=1)


def write_script(path, body):
    path.write_text(f"#!/bin/sh\nset -eu\n{body}\n")
    path.chmod(0o755)


def stale_project(home, pgrep="exit 1"):
    """A stale repository offering a `target` and a `node_modules`, two
    directory names deep, so its paths wrap in the detail pane and, at 64×18,
    the detail view must scroll to reach the project line wherever the
    checkout lives."""
    (home / "bin").mkdir()
    # By default no build process is running; the repository's history is
    # old, and it tracks nothing under either directory.
    write_script(home / "bin" / "pgrep", pgrep)
    write_script(
        home / "bin" / "git",
        "case \"$*\" in\n  *ls-files*) ;;\n  *' -g '*) printf 'HEAD@{2020-01-01}\\n' ;;\n"
        "  *) printf '2020-01-01\\n' ;;\nesac",
    )
    name = "-".join(["a-project-whose-directory-name-wraps"] * 4)
    project = home / "dev" / name / name
    (project / ".git").mkdir(parents=True)
    (project / "Cargo.toml").write_text('[package]\nname = "fixture"\n')
    (project / "target" / "debug").mkdir(parents=True)
    # Several blocks: sizes are bytes on disk, and a one-block `target` would
    # tie the one-block `node_modules` and lose its place first in the plan.
    (project / "target" / "debug" / "out").write_bytes(b"x" * 16384)
    (project / "package.json").write_text("{}\n")
    (project / "node_modules" / "pkg").mkdir(parents=True)
    (project / "node_modules" / "pkg" / "index.js").write_bytes(b"x")
    return project


def verify_purge(binary):
    """The project purge view runs the real node-modules and artifacts owners.
    A stale repository offers its `target` and its `node_modules`; leaving the
    second out with Space must remove only the first. The surviving
    `node_modules` proves the selection held through both categories' apply;
    the removed `target` is the positive control that the approval applied.
    The detail pane grows to show the highlighted path whole, which the row,
    keeping only its end, cannot."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        project = stale_project(home)
        with Session(binary, home) as session:
            session.wait_for("Scan everything")
            session.send(b"p")
            session.wait_for_screen("Review every finding")
            session.ready_for_keys()
            # The larger `target` is first; move to `node_modules` and leave it out.
            session.send(b"j ")
            session.wait_for_screen("Left out of this plan", str(project / "node_modules"))
            session.send(b"sa0\r")
            # The note names the full path, which can wrap; the headline cannot.
            session.wait_for_screen("purge: 1 item(s)")
            if (project / "target").exists():
                raise AssertionError("positive control: the selected target was not removed")
            if not (project / "node_modules" / "pkg" / "index.js").exists():
                raise AssertionError("a node_modules left out of the plan was removed")
            session.quit()


def verify_minimum_size(binary):
    """At the minimum 64×18 the same long path cannot fit in the detail pane.
    The pane must still show the selection state and say how many lines it
    hides, never cut them silently, and Enter must show them: the view scrolls
    to the finding's last line, the project, and Esc returns to the results."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        project = stale_project(home)
        with Session(binary, home, rows=18, columns=64) as session:
            session.wait_for("Scan everything")
            session.send(b"p")
            session.wait_for_screen("Review every finding")
            session.ready_for_keys()
            session.send(b"j ")
            session.wait_for_screen("Left out of this plan", "more line(s); Enter shows all")
            session.send(b"\r")
            session.wait_for_screen(
                "Esc/b back", "Details · lines 1-", str(project / "node_modules")
            )
            visible = screen_text(render_screen(session.output, session.rows, session.columns))
            if f"project: {project}" in visible:
                raise AssertionError("the project line must need scrolling to prove the view scrolls")
            session.send(b"G")
            session.wait_for_screen(f"project: {project}")
            session.send(b"\x1b")
            session.wait_for_screen("Left out of this plan", "more line(s); Enter shows all")
            session.quit()


def alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    return True


def kill_if_alive(pid):
    """Kills `pid` unless it is already gone: devtrim kills the probes it
    started, and one can be reaped between a check and the signal."""
    try:
        os.kill(pid, signal.SIGKILL)
    except ProcessLookupError:
        pass


def elapsed_on_screen(session):
    """The working screen's clock, in whole seconds, once it is drawn."""
    while True:
        visible = screen_text(render_screen(session.output, session.rows, session.columns))
        found = re.search(r"(\d+) s elapsed", visible)
        if found:
            return int(found.group(1))
        session.read_output()


def verify_slow_scan_stops(binary):
    """A liveness probe that does not answer must not freeze the TUI. The
    stubbed `pgrep` records its pid and sleeps for two minutes. With no key
    pressed the working screen's clock must move; then each way of stopping
    must end the run promptly with the terminal restored and the probe killed:
    q and Ctrl+C typed during the scan exit 130, as SIGINT does, and SIGTERM
    exits 143. The probe still running just before the stop is the positive
    control that the scan was blocked on it. Returns the seconds each stop
    took, measured from the key or signal to the exit."""
    stops = (
        ("q", b"q", 130),
        ("ctrl-c", b"\x03", 130),
        ("sigint", signal.SIGINT, 130),
        ("sigterm", signal.SIGTERM, 143),
    )
    timings = {}
    for name, stop, expected in stops:
        with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
            home = Path(directory).resolve()
            marker = home / "pgrep.pid"
            stale_project(home, pgrep=f"echo $$ > '{marker}'\nexec /bin/sleep 120")
            probe = None
            try:
                with Session(binary, home, rows=18, columns=64) as session:
                    # A loaded machine starts devtrim and the stub slowly.
                    session.deadline = time.monotonic() + 90
                    session.wait_for("Scan everything")
                    session.send(b"3")
                    session.wait_for_screen("Scanning node_modules")
                    while not marker.exists() or not marker.read_text().endswith("\n"):
                        session.read_output()
                    probe = int(marker.read_text())
                    first = elapsed_on_screen(session)
                    while elapsed_on_screen(session) == first:
                        session.read_output()
                    if not alive(probe):
                        raise AssertionError("positive control: the stubbed probe is not running")
                    mark = len(session.output)
                    started = time.monotonic()
                    if isinstance(stop, bytes):
                        session.send(stop)
                    else:
                        session.process.send_signal(stop)
                    while session.process.poll() is None:
                        session.read_output()
                    timings[name] = round(time.monotonic() - started, 2)
                    while select.select([session.master], [], [], 0)[0]:
                        if not session.read_output():
                            break
                    if session.process.returncode != expected:
                        raise AssertionError(
                            f"{name} during a scan exited {session.process.returncode},"
                            f" expected {expected}"
                        )
                    # Generous for a machine at load 100; the report states the measured time.
                    if timings[name] > 10:
                        raise AssertionError(f"{name} took {timings[name]} s to stop the scan")
                    restored = session.output[mark:]
                    if termios.tcgetattr(session.master) != session.original:
                        raise AssertionError(f"{name}: terminal attributes were not restored")
                    if b"\x1b[?1049l" not in restored or b"\x1b[?25h" not in restored:
                        raise AssertionError(f"{name}: screen and cursor were not restored")
                # The killed probe is reaped once devtrim is gone; a loaded
                # machine can take a while, so the bound is wall-clock.
                gone_by = time.monotonic() + 60
                while alive(probe) and time.monotonic() < gone_by:
                    time.sleep(0.1)
                if alive(probe):
                    raise AssertionError(f"{name}: the probe the scan started still runs")
            finally:
                if probe is not None and alive(probe):
                    kill_if_alive(probe)
    return timings


def verify_blocked_apply_refuses_quit(binary):
    """Quitting mid-apply could leave a target half removed, so q and Ctrl+C
    are refused until an apply returns, while SIGTERM still stops it. The
    stubbed `pgrep` answers the scan at once, then blocks the apply's own
    liveness preflight, which runs before anything is removed. Both keys must
    leave devtrim running with the refusal on screen; SIGTERM must then exit
    143 with the terminal restored and the probe killed. The probe running is
    the positive control that the apply was blocked on it, and the
    `node_modules` surviving shows the stop came before any removal."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        scanned = home / "pgrep.scanned"
        marker = home / "pgrep.pid"
        project = stale_project(
            home,
            pgrep=(
                f"if [ ! -e '{scanned}' ]; then : > '{scanned}'; exit 1; fi\n"
                f"echo $$ > '{marker}'\nexec /bin/sleep 120"
            ),
        )
        probe = None
        try:
            with Session(binary, home, rows=18, columns=64) as session:
                session.deadline = time.monotonic() + 90
                session.wait_for("Scan everything")
                session.send(b"3")
                session.wait_for_screen("Review every finding")
                session.ready_for_keys()
                session.send(b"a")
                session.wait_for_screen("y apply · n/Esc cancel")
                session.send(b"y")
                session.wait_for_screen("Applying only the exact previewed findings")
                while not marker.exists() or not marker.read_text().endswith("\n"):
                    session.read_output()
                probe = int(marker.read_text())
                if not alive(probe):
                    raise AssertionError("positive control: the stubbed apply probe is not running")
                session.send(b"q\x03")
                session.settle(1.5)
                if session.process.poll() is not None:
                    raise AssertionError("q or Ctrl+C quit in the middle of an apply")
                session.wait_for_screen("Quitting is refused until this apply returns.")
                mark = len(session.output)
                session.process.send_signal(signal.SIGTERM)
                while session.process.poll() is None:
                    session.read_output()
                while select.select([session.master], [], [], 0)[0]:
                    if not session.read_output():
                        break
                if session.process.returncode != 143:
                    raise AssertionError(
                        f"SIGTERM during an apply exited {session.process.returncode}, expected 143"
                    )
                restored = session.output[mark:]
                if termios.tcgetattr(session.master) != session.original:
                    raise AssertionError("SIGTERM during an apply left the terminal attributes")
                if b"\x1b[?1049l" not in restored or b"\x1b[?25h" not in restored:
                    raise AssertionError("SIGTERM during an apply left the screen and cursor")
            gone_by = time.monotonic() + 60
            while alive(probe) and time.monotonic() < gone_by:
                time.sleep(0.1)
            if alive(probe):
                raise AssertionError("the probe the apply started still runs")
            if not (project / "node_modules" / "pkg" / "index.js").exists():
                raise AssertionError("an apply stopped in its preflight removed a target")
        finally:
            if probe is not None and alive(probe):
                kill_if_alive(probe)


def verify_stop_between_targets(binary):
    """`x` during an apply stops it between attempts, never inside one. The
    project purge removes `node_modules` first; the stubbed `pgrep` answers at
    once until that is gone, then blocks the `artifacts` liveness probe that
    runs before `target` is attempted, which is the positive control that the
    apply was mid-plan. q and Ctrl+C stay refused; `x` must say it is
    stopping, and once the probe is released the outcome must report the
    untried `target` as not attempted, with `target` byte for byte intact and
    only the removed item in the journal."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        marker = home / "pgrep.pid"
        release = home / "pgrep.release"
        name = "-".join(["a-project-whose-directory-name-wraps"] * 4)
        gate = home / "dev" / name / name / "node_modules"
        project = stale_project(
            home,
            pgrep=(
                f"if [ -e '{gate}' ]; then exit 1; fi\n"
                f"echo $$ > '{marker}'\n"
                f"while [ ! -e '{release}' ]; do /bin/sleep 0.1; done\nexit 1"
            ),
        )
        kept = (project / "target" / "debug" / "out").read_bytes()
        probe = None
        try:
            with Session(binary, home, rows=18, columns=64) as session:
                session.deadline = time.monotonic() + 90
                session.wait_for("Scan everything")
                session.send(b"p")
                session.wait_for_screen("Review every finding")
                session.ready_for_keys()
                session.send(b"sa")
                session.wait_for_screen("then Enter")
                session.send(b"0\r")
                while not marker.exists() or not marker.read_text().endswith("\n"):
                    session.read_output()
                probe = int(marker.read_text())
                if not alive(probe):
                    raise AssertionError("positive control: the stubbed artifacts probe is not running")
                if project.joinpath("node_modules").exists():
                    raise AssertionError("positive control: the first target was not removed")
                session.wait_for_screen("1 of 2 ·", "x stop after this item")
                session.send(b"q\x03")
                session.settle(1.5)
                if session.process.poll() is not None:
                    raise AssertionError("q or Ctrl+C quit in the middle of an apply")
                session.wait_for_screen("Quitting is refused until this apply returns.")
                session.send(b"x")
                session.wait_for_screen("Stopping after the current item")
                release.write_text("")
                session.wait_for_screen("Stopped by you: 1 done, 1 not attempted.")
                session.ready_for_keys()
                # At 18 rows the errors sit below the long removal note.
                session.send(b"jjjj")
                session.wait_for_screen("stopped by you: 1 not attempted")
                session.quit(expected_status=1)
            if (project / "target" / "debug" / "out").read_bytes() != kept:
                raise AssertionError("a target after the stop was touched")
            journal = home / "state" / "devtrim" / "journal.jsonl"
            records = [json.loads(line) for line in journal.read_text().splitlines()]
            phases = [record["phase"] for record in records]
            if phases != ["attempt", "result"] or not records[0]["target"].endswith("node_modules"):
                raise AssertionError(f"the journal holds more than the removed item: {records}")
        finally:
            if probe is not None and alive(probe):
                kill_if_alive(probe)


def verify_scan_board(binary):
    """A Scan everything lists every category as it finishes. The stubbed
    `pgrep` never answers, so the categories that probe for builds stay
    waiting while the rest finish; the screen must show both kinds of row and
    the done count beside the clock, then q stops the scan as before. The
    stub running is the positive control that the scan was still blocked."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        marker = home / "pgrep.pid"
        stale_project(home, pgrep=f"echo $$ > '{marker}'\nexec /bin/sleep 120")
        probe = None
        try:
            with Session(binary, home, rows=18, columns=64) as session:
                session.deadline = time.monotonic() + 90
                session.wait_for("Scan everything")
                session.send(b"1")
                session.wait_for_screen("Scanning everything", "of 10 categories done")
                session.wait_for_screen("installers   0 B · 0 findings", "node-modules waiting")
                while not marker.exists() or not marker.read_text().endswith("\n"):
                    session.read_output()
                probe = int(marker.read_text())
                if not alive(probe):
                    raise AssertionError("positive control: the stubbed probe is not running")
                session.send(b"q")
                while session.process.poll() is None:
                    session.read_output()
                if session.process.returncode != 130:
                    raise AssertionError(f"q during a scan exited {session.process.returncode}")
        finally:
            if probe is not None and alive(probe):
                kill_if_alive(probe)


def verify_stop_during_a_command(binary):
    """A typed command can run for minutes, so `x` during one says it waits
    for the command, which then finishes; the next command never starts. The
    stubbed `docker` blocks its image prune until released, logging every
    call; the builder prune must never be called and the journal must hold
    only the image prune."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        (home / "bin").mkdir()
        calls = home / "docker.calls"
        marker = home / "docker.pid"
        release = home / "docker.release"
        host = "unix:///var/run/docker.sock"
        write_script(
            home / "bin" / "docker",
            f"echo \"$*\" >> '{calls}'\n"
            "case \"$*\" in\n"
            f"  'context inspect') printf '%s\\n' '[{{\"Endpoints\":{{\"docker\":{{\"Host\":\"{host}\"}}}}}}]' ;;\n"
            f"  '--host {host} version') printf 'Docker version 28.0.0\\n' ;;\n"
            f"  '--host {host} system df'*)\n"
            "    printf 'Images\\t2GB\\t1GB (50%%)\\t0\\n'\n"
            "    printf 'Build Cache\\t3GB\\t1GB\\t0\\n' ;;\n"
            f"  '--host {host} buildx ls'*) ;;\n"
            f"  '--host {host} image prune -a -f')\n"
            f"    echo $$ > '{marker}'\n"
            f"    while [ ! -e '{release}' ]; do /bin/sleep 0.1; done\n"
            "    printf 'Total reclaimed space: 1GB\\n' ;;\n"
            f"  '--host {host} builder prune -a -f') printf 'Total:\\t3GB\\n' ;;\n"
            "  *) exit 1 ;;\n"
            "esac",
        )
        probe = None
        try:
            with Session(binary, home, rows=18, columns=64) as session:
                session.deadline = time.monotonic() + 90
                session.wait_for("Scan everything")
                session.send(b"7")
                session.wait_for_screen("Review every finding")
                session.ready_for_keys()
                session.send(b"a")
                session.wait_for_screen("Esc cancel")
                visible = screen_text(render_screen(session.output, session.rows, session.columns))
                session.send(b"y" if "y apply" in visible else b"4\r")
                while not marker.exists() or not marker.read_text().endswith("\n"):
                    session.read_output()
                probe = int(marker.read_text())
                session.wait_for_screen("0 of 2 ·", "x stops after this command")
                session.send(b"x")
                session.wait_for_screen("Stopping after the current command")
                release.write_text("")
                session.wait_for_screen("Stopped by you: 1 done, 1 not attempted.")
                session.quit(expected_status=1)
            if any("builder prune" in line for line in calls.read_text().splitlines()):
                raise AssertionError("the command after the stop was run")
            journal = home / "state" / "devtrim" / "journal.jsonl"
            records = [json.loads(line) for line in journal.read_text().splitlines()]
            if [record["phase"] for record in records] != ["attempt", "result"] or "image" not in records[0]["argv"]:
                raise AssertionError(f"the journal holds more than the finished command: {records}")
        finally:
            if probe is not None and alive(probe):
                kill_if_alive(probe)


def uv_cache_home(directory):
    home = Path(directory).resolve()
    cache = home / ".cache" / "uv"
    cache.mkdir(parents=True)
    (cache / "blob").write_bytes(b"x")
    return home, cache


def verify_confirmation_feedback_at_minimum_size(binary):
    """At 64×18 the typed confirmation covers the footer, so it must say inside
    itself that an answer did not match, and an answer stops at 32 characters.
    The correct answer typed afterwards is the positive control that the same
    confirmation applies."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home, cache = uv_cache_home(directory)
        with Session(binary, home, rows=18, columns=64) as session:
            session.wait_for("Scan everything")
            session.send(b"2")
            session.wait_for_screen("Review every finding")
            session.ready_for_keys()
            session.send(b"sa")
            session.wait_for_screen("This plan:")
            session.send(b"\r")
            session.wait_for_screen("This plan:", "Confirmation mismatch. The plan was not applied.")
            session.send(b"7" * 40)
            session.wait_for_screen("Longer than any acknowledgment; Backspace erases.")
            visible = screen_text(render_screen(session.output, session.rows, session.columns))
            longest = max(len(run) for run in re.findall(r"7+", visible))
            if longest != 32:
                raise AssertionError(f"the typed answer shows {longest} characters, expected 32")
            session.send(b"\r")
            session.wait_for_screen("This plan:", "Confirmation mismatch. The plan was not applied.")
            if not cache.exists():
                raise AssertionError("a mismatched answer applied the plan")
            session.send(b"0\r")
            session.wait_for_screen("permanently deleted uv package cache")
            if cache.exists():
                raise AssertionError("positive control: the typed answer did not apply")
            session.quit()


def verify_too_small_screen_quits_only_on_q(binary):
    """Esc means back everywhere else, so on the too-small screen it must not end
    the session; `q` is the positive control that the screen still quits."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        with Session(binary, Path(directory).resolve(), rows=10, columns=40) as session:
            session.wait_for_screen("terminal too small")
            session.send(b"\x1b")
            session.settle(1.0)
            if session.process.poll() is not None:
                raise AssertionError("Esc ended the session on the too-small screen")
            session.quit()


def verify_outcome_rescans(binary):
    """`r` on the apply outcome scans again: a cache recreated after the apply
    appears in the fresh results, which only a new scan can know about."""
    with tempfile.TemporaryDirectory(prefix="devtrim-tui-", dir=binary.parent) as directory:
        home, cache = uv_cache_home(directory)
        with Session(binary, home) as session:
            session.wait_for("Scan everything")
            session.send(b"2")
            session.wait_for_screen("Review every finding")
            session.ready_for_keys()
            session.send(b"sa0\r")
            session.wait_for_screen("permanently deleted uv package cache", "r rescan")
            session.ready_for_keys()
            cache.mkdir()
            (cache / "blob").write_bytes(b"x")
            session.send(b"r")
            session.wait_for_screen("Review every finding", "uv package cache")
            session.quit()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    arguments = parser.parse_args()
    binary = arguments.binary.resolve(strict=True)
    try:
        verify_a_session_ends_with_unread_output()
        verify_menu(binary)
        checks = (
            verify_blocked_apply_refuses_quit,
            verify_stop_between_targets,
            verify_stop_during_a_command,
            verify_type_ahead,
            verify_paste_and_modified_keys_never_approve,
            verify_selection,
            verify_action_keys_explain_themselves,
            verify_scan_lands_on_the_home,
            verify_purge,
            verify_minimum_size,
            verify_confirmation_feedback_at_minimum_size,
            verify_too_small_screen_quits_only_on_q,
            verify_outcome_rescans,
            verify_scan_error_exit,
            verify_scan_board,
        )
        # Each scenario owns a PTY and home. Session uses preexec_fn to attach
        # the controlling terminal, so each worker must remain single-threaded.
        workers = min(4, os.cpu_count() or 1)
        with ProcessPoolExecutor(workers, mp_context=multiprocessing.get_context("spawn")) as pool:
            stops = pool.submit(verify_slow_scan_stops, binary)
            results = [pool.submit(check, binary) for check in checks]
            stop_seconds = stops.result()
            for result in results:
                result.result()
    except (AssertionError, OSError, termios.error) as error:
        # The stack names which check failed and where; a bare OSError such
        # as ESRCH says nothing about which call raised it.
        traceback.print_exc(file=sys.stderr)
        print(f"tui: {error}", file=sys.stderr)
        return 1
    print(
        "tui: menu, help, cancel, quit, terminal restoration, type-ahead discard,"
        " pasted and Alt-modified answers refused, selection, action-key explanations, Scan everything landing on the home, project purge, the minimum-size"
        " detail pane and view, confirmation feedback and answer limit at 64×18, Esc on the too-small"
        " screen, rescanning from the outcome, stopping a scan blocked on its probe, and refusing to"
        " quit an apply blocked on its probe, the Scan everything category list, and stopping an apply"
        " with x between targets and during a typed command passed"
    )
    print(f"tui: seconds from stop to exit during a blocked scan: {stop_seconds}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
