#!/usr/bin/env python3
"""Keep native siblings after a real, read-only foreign-device boundary."""

from __future__ import annotations

import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import time

# Tests point this at a stub that fails on cue; the gate itself uses the system tool.
HDIUTIL = os.environ.get("DEVTRIM_TEST_HDIUTIL", "/usr/bin/hdiutil")
SCENARIOS = ("discovery", "whatsapp", "bundle")
# Hosted runners answered `create failed - Resource busy` right after the previous
# scenario's detach (v0.17.2-beta1 run 45761956154, v0.18.0 run 46229126299): the image
# helper had not let go yet. That exact answer is retried a bounded number of times;
# any other failure is still the test's.
CREATE_ATTEMPTS = 5


def checked(command: list[str], *, env: dict[str, str] | None = None) -> subprocess.CompletedProcess:
    result = subprocess.run(command, env=env, capture_output=True, timeout=60)
    if result.returncode:
        raise RuntimeError(
            f"{command[0]} exited {result.returncode}: "
            f"{result.stderr.decode(errors='replace')}"
        )
    return result


def measure(binary: Path, home: Path, roots: list[Path], expected: int) -> None:
    environment = os.environ.copy()
    environment.update(HOME=str(home), PATH="/usr/bin:/bin", NO_COLOR="1")
    command = [str(binary), "app-storage", "--json"]
    for root in roots:
        command.extend(["--root", str(root)])
    result = checked(command, env=environment)
    document = json.loads(result.stdout)
    assert document["operation"] == "app-storage" and document["applied"] is False
    assert document["errors"] == [], document
    assert all(finding["action"]["type"] == "info" for finding in document["findings"])
    actual = sum(finding["size_bytes"] for finding in document["findings"])
    assert actual == expected, f"expected {expected} native bytes, reported {actual}: {document}"


def create_image(source: Path, image: Path) -> None:
    command = [
        HDIUTIL, "create", "-size", "16m", "-fs", "HFS+",
        "-volname", "devtrim-test", "-format", "UDRW", "-srcfolder",
        str(source), str(image),
    ]
    for attempt in range(1, CREATE_ATTEMPTS + 1):
        result = subprocess.run(command, capture_output=True, timeout=60)
        stderr = result.stderr.decode(errors="replace")
        busy = result.returncode == 1 and "create failed - Resource busy" in stderr
        if not busy or attempt == CREATE_ATTEMPTS:
            break
        print(f"hdiutil create busy, retrying ({attempt}/{CREATE_ATTEMPTS})", file=sys.stderr)
        image.unlink(missing_ok=True)
        time.sleep(attempt)
    if result.returncode:
        raise RuntimeError(f"{HDIUTIL} exited {result.returncode}: {stderr}")


def scenario(binary: Path, base: Path, name: str) -> None:
    directory = base / name
    home = directory / "home"
    home.mkdir(parents=True)
    if name == "whatsapp":
        root = home / "Library/Group Containers/group.net.whatsapp.WhatsApp.shared/Message/Media"
        roots = []
    elif name == "bundle":
        root = directory / "projects/edit.screenstudio"
        roots = [root.parent]
    else:
        root = directory / "projects"
        roots = [root]
    root.mkdir(parents=True)
    native = root / ("z-native.screenstudio/raw" if name == "discovery" else "z-native.raw")
    native.parent.mkdir(parents=True, exist_ok=True)
    native.write_bytes(b"native data" * 1024)
    expected = native.stat().st_blocks * 512
    assert expected > 0

    foreign_source = directory / "foreign-source/hidden.screenstudio"
    foreign_source.mkdir(parents=True)
    (foreign_source / "raw").write_bytes(b"foreign data must stay excluded" * 1024)
    image = directory / "foreign.dmg"
    create_image(foreign_source.parent, image)
    mount = root / "a-device"
    mount.mkdir()
    try:
        attached = checked([
            HDIUTIL, "attach", "-readonly", "-noautoopen", "-mountpoint",
            str(mount), "-plist", str(image),
        ])
        entities = plistlib.loads(attached.stdout)["system-entities"]
        assert any(entity.get("mount-point") == str(mount) for entity in entities)
        assert mount.stat().st_dev != root.stat().st_dev, "fixture did not cross devices"
        measure(binary, home, roots, expected)
        if name == "discovery":
            foreign_root = mount / "hidden.screenstudio"
            foreign_bytes = (foreign_root / "raw").stat().st_blocks * 512
            measure(binary, home, [root, foreign_root], expected + foreign_bytes)
    finally:
        # Never recursively clean a fixture while its mounted filesystem remains.
        if os.path.ismount(mount):
            checked([HDIUTIL, "detach", str(mount)])
        assert not os.path.ismount(mount), f"test mount remains: {mount}"


def main() -> int:
    names = tuple(sys.argv[2:]) or SCENARIOS
    if sys.platform != "darwin" or len(sys.argv) < 2 or not set(names) <= set(SCENARIOS):
        print(f"usage (macOS): app-storage-devices.py <devtrim-binary> [{'|'.join(SCENARIOS)}]...", file=sys.stderr)
        return 2
    binary = Path(sys.argv[1]).resolve(strict=True)
    scratch = Path(__file__).resolve().parents[2] / ".scratch"
    scratch.mkdir(exist_ok=True)
    base = Path(tempfile.mkdtemp(prefix="app-storage-devices-", dir=scratch))
    failures = []
    try:
        for name in names:
            try:
                scenario(binary, base, name)
                print(f"PASS {name}: foreign volume excluded, native siblings retained")
            except Exception as error:
                failures.append(name)
                print(f"FAIL {name}: {error}", file=sys.stderr)
    finally:
        mounts = [
            base / "discovery/projects/a-device",
            base / "whatsapp/home/Library/Group Containers/group.net.whatsapp.WhatsApp.shared/Message/Media/a-device",
            base / "bundle/projects/edit.screenstudio/a-device",
        ]
        if any(os.path.ismount(mount) for mount in mounts):
            print(f"retaining fixture with attached test volume: {base}", file=sys.stderr)
            failures.append("cleanup")
        else:
            shutil.rmtree(base)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
