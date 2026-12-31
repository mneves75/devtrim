#!/usr/bin/env bash
# Use the executable's SHA-256 from a trusted build receipt, never a ZIP digest.
set -eu
exec python3 -I -S - "$@" <<'PY'
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile

VERSION = "0.29.0-alpha.17"
HOME = Path(os.environ["HOME"])
BIN = HOME / ".local/bin"
STORE = HOME / ".local/lib/devtrim-blood"
SELECTED = BIN / "devtrim-blood"
DEFAULT = BIN / "devtrim"
BACKUP = BIN / "devtrim-rust"
RECEIPT = STORE / "default-link"


def require(condition, reason):
    if not condition:
        raise SystemExit(f"install-blood: {reason}")


def trusted(path, directory=False):
    info = path.lstat()
    kind = stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode)
    require(kind and info.st_uid == os.geteuid() and not info.st_mode & 0o002,
            f"unsafe type, ownership or permissions at {path}")
    if info.st_mode & 0o020:
        # Linux reports the POSIX ACL mask in the group bits. An explicit
        # root entry can set that mask even when the group has no access.
        require(path == HOME and sys.platform == "linux", f"unsafe permissions at {path}")
        acl = subprocess.check_output(["/usr/bin/getfacl", "-cEnp", "--", path],
                                      env={"LC_ALL": "C"}, text=True, timeout=5)
        require(acl.strip().splitlines() == [
            "user::rwx", "user:0:rwx", "group::---", "mask::rwx", "other::---",
        ], f"untrusted access to {path}")


def open_input(path):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    if not stat.S_ISREG(os.fstat(fd).st_mode):
        os.close(fd)
        raise SystemExit(f"install-blood: expected a regular file at {path}")
    return os.fdopen(fd, "rb")


def digest(path):
    h = hashlib.sha256()
    with open_input(path) as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def validate(path, expected):
    trusted(path)
    require(digest(path) == expected, f"SHA-256 mismatch at {path}")
    with path.open("rb") as stream:
        header = stream.read(20)
    host = os.uname()
    if host.sysname == "Darwin" and host.machine == "arm64":
        native = header[:8] == bytes.fromhex("cffaedfe0c000001") and header[12:16] == b"\x02\0\0\0"
    else:
        machine = {"x86_64": 62, "aarch64": 183}.get(host.machine)
        native = (host.sysname == "Linux" and header[:6] == b"\x7fELF\x02\x01"
                  and int.from_bytes(header[18:20], "little") == machine)
    require(native, f"expected a native {host.sysname} {host.machine} executable")
    result = subprocess.run([path, "--version"], env={"HOME": str(HOME), "PATH": "/usr/bin:/bin"},
                            stdin=subprocess.DEVNULL, capture_output=True, timeout=10)
    require(result.returncode == 0 and result.stdout == f"devtrim {VERSION}\n".encode(),
            f"expected devtrim {VERSION} from {path}")


def link_target(path):
    if not os.path.lexists(path):
        return None
    require(path.is_symlink() and path.lstat().st_uid == os.geteuid(),
            f"refusing to replace {path}")
    return Path(os.readlink(path))


def sync_dir(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def exact_target(path):
    return os.readlink(path) if link_target(path) is not None else None


def select_default(original, temp):
    # Persist the prior selection before changing either public name. Device
    # numbers can change across boots, so compare owner and exact link targets.
    journal = Path(temp) / "receipt"
    with journal.open("x") as stream:
        json.dump({"original": original, "selected": str(SELECTED)}, stream)
        stream.flush()
        os.fsync(stream.fileno())
    os.link(journal, RECEIPT)
    sync_dir(STORE)
    if original is None:
        DEFAULT.symlink_to(SELECTED)
    else:
        candidate = Path(temp) / "default"
        candidate.symlink_to(SELECTED)
        require(exact_target(DEFAULT) == original, "original link changed")
        BACKUP.symlink_to(original)
        sync_dir(BIN)
        require(exact_target(BACKUP) == original == exact_target(DEFAULT),
                "original link changed before switch")
        candidate.replace(DEFAULT)
    sync_dir(BIN)
    require(exact_target(DEFAULT) == str(SELECTED), "default selection changed")


def check_selection(args):
    default = exact_target(DEFAULT)
    if not os.path.lexists(RECEIPT):
        if args.rollback:
            require(default != str(SELECTED), "selected link has no receipt")
            print("No managed default to restore.")
            return None
        if args.preserve_link is None:
            require(default is None, f"unmanaged link at {DEFAULT}")
        else:
            require(default == args.preserve_link and os.path.isabs(default)
                    and default not in (str(SELECTED), str(DEFAULT), str(BACKUP)),
                    f"expected an exact absolute match for {DEFAULT}")
            trusted(Path(default))
            require(os.access(default, os.X_OK), "previous binary is not executable")
            require(not os.path.lexists(BACKUP), f"refusing to overwrite {BACKUP}")
        return default

    trusted(RECEIPT)
    record = json.loads(RECEIPT.read_text())
    original = record["original"]
    require(record["selected"] == str(SELECTED) and
            (original is None or isinstance(original, str) and os.path.isabs(original)),
            "invalid selection receipt")
    require(args.preserve_link is None or args.preserve_link == original,
            "preserved target does not match --preserve-link")
    backup = exact_target(BACKUP) if original is not None else None
    if not args.rollback:
        require(default == str(SELECTED) and backup == original,
                "interrupted or changed selection, verify links and run --rollback")
        return original

    if default == str(SELECTED):
        if original is None:
            DEFAULT.unlink()
        else:
            require(backup == original, "missing or changed previous selection")
            BACKUP.replace(DEFAULT)
    else:
        require(default == original and backup in (None, original), "unexpected links during rollback")
        if backup is not None:
            BACKUP.unlink()
    sync_dir(BIN)
    require(exact_target(DEFAULT) == original, "could not verify restored link")
    RECEIPT.unlink()
    sync_dir(STORE)
    print(f"Restored {original or 'the prior PATH selection'}. Installed binaries retained.")


def install(args):
    os.umask(0o077)
    require(HOME.is_absolute() and HOME != Path("/") and HOME.resolve(strict=True) == HOME,
            "use an absolute HOME without symbolic links")
    trusted(HOME, directory=True)
    for directory in (HOME / ".local", BIN, STORE.parent, STORE):
        if os.path.lexists(directory):
            trusted(directory, directory=True)

    first_selection = args.default and not os.path.lexists(RECEIPT)
    if args.default or args.rollback:
        original = check_selection(args)
        if args.rollback:
            return

    current = link_target(SELECTED)
    if current is not None:
        version, _, checksum = current.parent.name.rpartition("-")
        require(current.parent.parent == STORE and current.name == SELECTED.name
                and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-alpha\.[0-9]+)?", version)
                and re.fullmatch(r"[a-f0-9]{64}", checksum), f"unmanaged link at {SELECTED}")
        trusted(current.parent, directory=True)
        trusted(current)
        require(digest(current) == checksum, f"existing binary has changed at {current}")

    checksum = args.sha256.lower()
    require(re.fullmatch(r"[a-f0-9]{64}", checksum), "expected a SHA-256 hex digest")
    source = Path(args.binary)
    require(stat.S_ISREG(source.lstat().st_mode), "expected a regular executable file")
    if sys.platform == "darwin":
        attrs = subprocess.check_output(["/usr/bin/xattr", source.absolute()])
        require(b"com.apple.quarantine" not in attrs.splitlines(),
                "download is quarantined. Use a trusted local build with Gatekeeper enabled")

    target = STORE / f"{VERSION}-{checksum}" / SELECTED.name
    if os.path.lexists(target.parent):
        trusted(target.parent, directory=True)
    for directory in (HOME / ".local", STORE.parent, STORE, BIN):
        if not os.path.lexists(directory):
            directory.mkdir()
            sync_dir(directory.parent)
        trusted(directory, directory=True)
    with tempfile.TemporaryDirectory(dir=STORE) as temp:
        stage = Path(temp) / SELECTED.name
        if os.path.lexists(target):
            require(digest(source) == checksum, f"SHA-256 mismatch at {source}")
            validate(target, checksum)
        else:
            with open_input(source) as src, stage.open("xb") as dst:
                shutil.copyfileobj(src, dst)
                os.fchmod(dst.fileno(), 0o500)
                dst.flush()
                os.fsync(dst.fileno())
            validate(stage, checksum)
            target.parent.mkdir(exist_ok=True)
            os.link(stage, target)
            sync_dir(target.parent)
            sync_dir(STORE)
        if current is None:
            SELECTED.symlink_to(target)
        elif current != target:
            candidate = Path(temp) / "selection"
            candidate.symlink_to(target)
            require(link_target(SELECTED) == current, "selection changed during installation")
            candidate.replace(SELECTED)
        sync_dir(BIN)
        if first_selection:
            require(link_target(SELECTED) == target, "selected binary changed before switch")
            select_default(original, temp)

    print(f"Installed {SELECTED} -> {target}")
    if args.default:
        print(f"Selected {DEFAULT}. Check that {BIN} comes first in your PATH.")


parser = argparse.ArgumentParser(prog="install-blood.sh")
mode = parser.add_mutually_exclusive_group()
mode.add_argument("--default", action="store_true", help="also select Blood as ~/.local/bin/devtrim")
mode.add_argument("--rollback", action="store_true", help="restore the prior default selection")
parser.add_argument("--preserve-link", metavar="TARGET",
                    help="with --default, retain a symlink matching this absolute target as devtrim-rust")
parser.add_argument("binary", nargs="?")
parser.add_argument("sha256", nargs="?")
args = parser.parse_args()
if args.preserve_link is not None and not args.default:
    parser.error("--preserve-link requires --default")
if args.rollback:
    if args.binary is not None:
        parser.error("--rollback takes no other arguments")
elif not args.binary or not args.sha256:
    parser.error("provide a native BINARY and its trusted SHA256")
try:
    install(args)
except (OSError, subprocess.SubprocessError, RuntimeError, ValueError, KeyError, TypeError) as error:
    sys.exit(f"install-blood: {error}")
PY
