#!/usr/bin/env python3
"""Isolated PTY checks and optional live process-CPU samples for read-only views."""

import argparse
import errno
import fcntl
import hashlib
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import tempfile
import termios
import time

from tui import render_screen, stale_project, write_script


class View:
    def __init__(self, binary, home, arguments):
        self.master, self.slave = pty.openpty()
        self.output = bytearray()
        self.resize(40, 120)
        self.original = termios.tcgetattr(self.slave)
        environment = {"HOME": str(home), "PATH": str(home / "bin"),
                       "DEVTRIM_TEST_TOOLS": str(home / "tools"),
                       "TERM": "xterm-256color", "LANG": "en_US.UTF-8"}
        for name in ("CONFIG", "CACHE", "STATE"):
            environment[f"XDG_{name}_HOME"] = str(home / name.lower())

        def attach():
            fcntl.ioctl(self.slave, termios.TIOCSCTTY, 0)

        self.process = subprocess.Popen([str(binary), *arguments], cwd=home,
                                        env=environment, stdin=self.slave,
                                        stdout=self.slave, stderr=self.slave,
                                        start_new_session=True, preexec_fn=attach)

    def resize(self, rows, columns):
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))

    def read(self, timeout=0.05):
        if select.select([self.master], [], [], timeout)[0]:
            try:
                chunk = os.read(self.master, 65536)
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                chunk = b""
            self.output.extend(chunk)
            assert len(self.output) < 10_000_000, "PTY output bound exceeded"
            return bool(chunk)
        return True

    def wait(self, text, start=0, timeout=20):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            self.read()
            plain = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", self.output[start:])
            # Ratatui ends each completed frame by hiding the cursor. A body
            # substring can arrive before the frame footer and input cycle finish.
            if (b"".join(text.encode().split()) in b"".join(plain.split())
                    and self.output.endswith(b"\x1b[?25l")):
                return
            assert self.process.poll() is None, f"exited before displaying {text!r}"
        raise AssertionError(f"timed out displaying {text!r}")

    def wait_screen(self, rows, columns, text, gone, timeout=20):
        """Waits until `text` is visible and `gone` is not, on the screen
        rebuilt from everything drawn so far."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            self.read()
            visible = "\n".join(render_screen(self.output, rows, columns))
            if text in visible and gone not in visible:
                return
            assert self.process.poll() is None, f"exited before displaying {text!r}"
        raise AssertionError(f"timed out displaying {text!r} without {gone!r}")

    def send(self, keys):
        start = len(self.output)
        os.write(self.master, keys)
        return start

    def hold(self, seconds):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.read(min(0.05, max(0, deadline - time.monotonic())))
            assert self.process.poll() is None, "view exited during idle sample"

    def quit(self, expected=0):
        started = time.monotonic()
        self.send(b"q")
        while self.process.poll() is None and time.monotonic() - started < 2:
            self.read()
        assert self.process.poll() == expected, (
            f"quit expected status {expected}, got {self.process.poll()} after "
            f"{time.monotonic() - started:.3f}s; terminal tail={bytes(self.output[-300:])!r}"
        )
        while select.select([self.master], [], [], 0)[0] and self.read(0):
            pass
        assert termios.tcgetattr(self.master) == self.original, "terminal mode was not restored"
        assert b"\x1b[?1049l" in self.output, "alternate screen was not restored"
        assert b"\x1b[?25h" in self.output, "cursor was not restored"
        return time.monotonic() - started

    def stop(self, signal_number):
        """A signal from outside ends the view as it ends the CLI, exit
        128 + signal, but only after the terminal is restored."""
        os.kill(self.process.pid, signal_number)
        started = time.monotonic()
        while self.process.poll() is None and time.monotonic() - started < 2:
            self.read()
        expected = 128 + signal_number
        assert self.process.poll() == expected, (
            f"PV views/signal-restore: signal {signal_number} gave status {self.process.poll()},"
            f" expected {expected}"
        )
        while select.select([self.master], [], [], 0)[0] and self.read(0):
            pass
        assert termios.tcgetattr(self.master) == self.original, (
            f"PV views/signal-restore: terminal mode was not restored after signal {signal_number}"
        )
        assert b"\x1b[?1049l" in self.output, "alternate screen was not restored after a signal"
        assert b"\x1b[?25h" in self.output, "cursor was not restored after a signal"

    def close(self):
        # The terminal closes first: macOS keeps a killed process exiting until
        # its unread output is taken, and nothing reads it any more.
        os.close(self.master)
        os.close(self.slave)
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()


def cpu_seconds(process):
    result = subprocess.run(["/bin/ps", "-p", str(process.pid), "-o", "time="],
                            check=True, capture_output=True, text=True)
    fields = result.stdout.strip().split(":")
    assert 2 <= len(fields) <= 3, f"unexpected process CPU time: {result.stdout!r}"
    total = 0.0
    for field in fields:
        total = total * 60 + float(field)
    return total


def probe_pid(home):
    """The blocking stub's PID once it has written one whole line, else None."""
    try:
        text = (home / "probe-pid").read_text()
    except FileNotFoundError:
        return None
    return int(text) if text.endswith("\n") and text.strip().isdigit() else None


def culprit(binary, home):
    """The culprit line names where a folder's space is, and `m` descends
    straight there, one level per `b` back."""
    corpus = home / "culprit"
    (corpus / "big" / "a" / "b").mkdir(parents=True)
    (corpus / "big" / "a" / "b" / "movie.mov").write_bytes(b"x" * 300_000)
    (corpus / "big" / "a" / "b" / "note").write_bytes(b"x")
    (corpus / "small").mkdir()
    (corpus / "small" / "data").write_bytes(b"x" * 4096)
    view = View(binary, home, ["analyze", str(corpus)])
    try:
        view.wait("Contents")
        # The cursor stays on whichever entry arrived first; start at the top.
        view.send(b"g")
        view.wait_screen(40, 120, "mostly in a/b/movie.mov", gone="Measuring")
        start = view.send(b"m")
        view.wait("movie.mov", start)
        view.wait_screen(40, 120, "/culprit/big/a/b", gone="mostly in a/b/movie.mov")
        view.send(b"b")
        view.wait_screen(40, 120, "/culprit/big/a ", gone="/culprit/big/a/b")
        view.quit()
    finally:
        view.close()


def verdicts(binary):
    """`v` loads devtrim's own verdicts from one scan, in a home outside the
    protected system temporary folder: a stale project's `target` and
    `node_modules` read OFFERED, the projects folder HOLDS 2, and `f` keeps
    only those. A quit while the scan is still running kills the command it
    is waiting on and exits as an interrupted scan does."""
    with tempfile.TemporaryDirectory(prefix="devtrim-readonly-", dir=binary.parent) as directory:
        home = Path(directory).resolve()
        project = stale_project(home)
        (home / "elsewhere").mkdir()
        view = View(binary, home, ["analyze", str(project)])
        try:
            view.wait("Contents")
            # Home first: the cursor stays on whichever entry arrived first.
            start = view.send(b"gv")
            view.wait("OFFERED · TRASH · devtrim clean artifacts", start)
            view.wait_screen(40, 120, "OFFERED     node_modules/", gone="loading devtrim's verdicts")
            view.quit(expected=0)
        finally:
            view.close()
        view = View(binary, home, ["analyze", str(home)])
        try:
            view.wait("Contents")
            start = view.send(b"v")
            view.wait("NOT OFFERED", start)
            view.send(b"f")
            # Ratatui redraws only changed cells: read the rebuilt screen.
            view.wait_screen(40, 120, "Contents · filtered", gone="NOT OFFERED")
            view.wait_screen(40, 120, "HOLDS 2", gone="NOT OFFERED")
            view.quit(expected=0)
        finally:
            view.close()
        write_script(home / "bin" / "git", 'printf "%s\\n" "$$" > "$HOME/probe-pid"\nexec /bin/sleep 60')
        view = View(binary, home, ["analyze", str(project)])
        try:
            view.wait("Contents")
            view.send(b"gv")
            view.wait_screen(40, 120, "loading devtrim's verdicts", gone="Read-only.")
            deadline = time.monotonic() + 10
            while not probe_pid(home):
                assert time.monotonic() < deadline, "the verdict scan never started its probe"
                view.hold(0.05)
            pid = probe_pid(home)
            # Navigation keeps working while the scan runs.
            view.send(b"j")
            view.wait_screen(40, 120, "▶      4 KB", gone="Read-only.")
            view.wait_screen(40, 120, "loading devtrim's verdicts", gone="Read-only.")
            view.quit(expected=130)
            deadline = time.monotonic() + 2
            while True:
                try:
                    os.kill(pid, 0)
                except ProcessLookupError:
                    break
                assert time.monotonic() < deadline, "quit left the verdict scan's probe running"
                time.sleep(0.015)
        finally:
            view.close()
            pid = probe_pid(home)
            if pid:
                try:
                    os.kill(pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass


def exercise(binary, home):
    corpus = home / "navigation"
    corpus.mkdir()
    for index in range(60):
        child = corpus / f"row-{index:03}"
        child.mkdir()
        (child / "selected-child").write_bytes(b"x" * (100 - index))
    view = View(binary, home, ["analyze", str(corpus)])
    try:
        view.wait("Contents")
        start = view.send(b"k" * 60 + b"j" * 45 + b"\r")
        view.wait("row-045", start)
        view.wait("selected-child", start)
        start = view.send(b"?")
        view.wait("open or close this reference", start)
        # A PTY window-size ioctl does not always enqueue a resize event.
        # Reopen help to verify its layout at the new dimensions.
        view.resize(24, 90)
        start = view.send(b"?")
        view.wait("selected-child", start)
        start = view.send(b"?")
        view.wait("open or close this reference", start)
        view.send(b"\x1b")
        # Ratatui redraws only the cells the overlay covered, so the listing
        # is read from the rebuilt screen rather than from new output.
        view.wait_screen(24, 90, "selected-child", gone="open or close this reference")
        latency = view.quit()
    finally:
        view.close()
    wide = home / "progress"
    wide.mkdir()
    for index in range(2048):
        (wide / f"entry-{index:04}").touch()
    view = View(binary, home, ["analyze", str(wide)])
    try:
        view.wait("Measuring")
        progress_latency = view.quit()
    finally:
        view.close()
    view = View(binary, home, ["status", "--watch"])
    try:
        # With an empty PATH no signal can be read, so no band may be named.
        view.wait("health unknown (no signal could be read)")
        start = len(view.output)
        view.resize(24, 90)
        view.wait("health", start)
        view.quit(expected=1)  # The empty PATH deliberately reports unavailable metrics.
    finally:
        view.close()
    view = View(binary, home, ["analyze", str(corpus)])
    try:
        view.wait("Contents")
        view.stop(signal.SIGTERM)
    finally:
        view.close()
    view = View(binary, home, ["status", "--watch"])
    try:
        view.wait("health")
        view.stop(signal.SIGINT)
    finally:
        view.close()
    stub = home / "bin/sysctl"
    stub.write_text('#!/bin/sh\nprintf "%s\\n" "$$" > "$HOME/probe-pid"\nexec /bin/sleep 60\n')
    stub.chmod(0o755)
    view = View(binary, home, ["status", "--watch"])
    try:
        view.wait("sampling")
        deadline = time.monotonic() + 5
        # The stub's `>` creates the file before printf writes the PID, so
        # wait for the PID itself: under load the empty file was read.
        while not probe_pid(home):
            assert time.monotonic() < deadline, "blocking probe never started"
            view.hold(0.05)
        stalled_latency = view.quit()
    finally:
        view.close()
        pid = probe_pid(home)
        if pid:
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        stub.unlink()
    return {"analyze_quit_seconds": latency, "analyze_progress_quit_seconds": progress_latency,
            "stalled_status_quit_seconds": stalled_latency}


def benchmark(binary, home, seconds, count):
    corpus = home / "wide"
    corpus.mkdir(exist_ok=True)
    if not any(corpus.iterdir()):
        for index in range(count):
            (corpus / f"entry-{index:05}").write_bytes(b"x")
    measurements = []
    for arguments, ready, exit_code in [(["analyze", str(corpus)], "Contents", 0),
                                         (["status", "--watch"], "health", 1)]:
        view = View(binary, home, arguments)
        try:
            view.wait(ready, timeout=60)
            view.hold(0.3)
            before = cpu_seconds(view.process)
            load = os.getloadavg()
            started = time.monotonic()
            view.hold(seconds)
            elapsed = time.monotonic() - started
            used = cpu_seconds(view.process) - before
            view.quit(expected=exit_code)
            measurements.append({"view": arguments[0], "seconds": elapsed,
                                 "process_cpu_seconds": used, "load_start": load,
                                 "load_end": os.getloadavg(), "children": count})
        finally:
            view.close()
    return {"binary": str(binary), "sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            "terminal": "120x40", "measurements": measurements}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--benchmark", action="store_true")
    parser.add_argument("--seconds", type=float, default=6)
    parser.add_argument("--children", type=int, default=6000)
    args = parser.parse_args()
    if args.seconds <= 0 or args.children <= 0:
        parser.error("seconds and children must be positive")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="devtrim-readonly-") as directory:
        home = Path(directory)
        (home / "bin").mkdir()
        if args.benchmark:
            result = benchmark(binary, home, args.seconds, args.children)
        else:
            result = exercise(binary, home)
            culprit(binary, home)
            verdicts(binary)
        print(json.dumps(result))


if __name__ == "__main__":
    main()
