#!/usr/bin/env bash
# Package a runnable macOS Devtrim.app bundle pairing the native Rune desktop
# binary with the exact devtrim CLI binary beside it in Contents/MacOS/.
# Assembles and publishes entirely relative to a single validated O_NOFOLLOW
# directory descriptor using macOS `renameatx_np(..., RENAME_EXCL)`.
set -euo pipefail

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
desktop_dir=$(cd "$script_dir/.." && pwd)
repo_root=$(cd "$desktop_dir/.." && pwd)

out_dir="${1:-$desktop_dir/dist}"
profile="${DEVTRIM_BUNDLE_PROFILE:-release}"
target_dir="${CARGO_TARGET_DIR:-$repo_root/target}"
desktop_target_dir="${DEVTRIM_DESKTOP_TARGET_DIR:-$desktop_dir/target}"

version=$(sed -n 's/^version = "\([^"]*\)"$/\1/p' "$repo_root/Cargo.toml" | head -n 1)
[[ -n "$version" ]] || { echo "cannot read version from Cargo.toml" >&2; exit 1; }

cargo_flags=(--locked)
bin_subdir="debug"
if [[ "$profile" == "release" ]]; then
  cargo_flags+=(--release)
  bin_subdir="release"
fi

echo "Building devtrim CLI ($profile)..."
(cd "$repo_root" && CARGO_TARGET_DIR="$target_dir" cargo build "${cargo_flags[@]}")

echo "Building devtrim-desktop ($profile)..."
(cd "$desktop_dir" && CARGO_TARGET_DIR="$desktop_target_dir" cargo build "${cargo_flags[@]}")

python3 -B - \
  "$out_dir" \
  "$desktop_target_dir/$bin_subdir/devtrim-desktop" \
  "$target_dir/$bin_subdir/devtrim" \
  "$desktop_dir/assets/compiled/Assets.car" \
  "$desktop_dir/assets/compiled/AppIcon.icns" \
  "$version" <<'PY'
import ctypes
import errno
import os
import secrets
import stat
import struct
import sys

out_dir, desktop_bin, cli_bin, icon_car, icon_icns, version = sys.argv[1:7]
abs_out = os.path.abspath(out_dir)
if not abs_out.startswith("/"):
    sys.exit(f"output path must be absolute: {abs_out}")

libc = ctypes.CDLL("/usr/lib/libSystem.B.dylib", use_errno=True)
libc.renameatx_np.argtypes = [
    ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint
]
libc.renameatx_np.restype = ctypes.c_int
fstatfs_fn = getattr(libc, "fstatfs$INODE64", libc.fstatfs)
fstatfs_fn.argtypes = [ctypes.c_int, ctypes.c_void_p]
fstatfs_fn.restype = ctypes.c_int
RENAME_EXCL = 0x00000004
MNT_IGNORE_OWNERSHIP = 0x00200000
ACL_TYPE_EXTENDED = 0x00000100
ACL_FIRST_ENTRY = 0
ACL_NEXT_ENTRY = -1
ACL_EXTENDED_DENY = 2

libc.acl_get_fd_np.argtypes = [ctypes.c_int, ctypes.c_uint]
libc.acl_get_fd_np.restype = ctypes.c_void_p
libc.acl_free.argtypes = [ctypes.c_void_p]
libc.acl_free.restype = ctypes.c_int
libc.acl_get_entry.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.POINTER(ctypes.c_void_p)]
libc.acl_get_entry.restype = ctypes.c_int
libc.acl_get_tag_type.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint)]
libc.acl_get_tag_type.restype = ctypes.c_int

def fd_ignores_ownership(fd: int, label: str) -> bool:
    buf = ctypes.create_string_buffer(2168)
    ctypes.set_errno(0)
    if fstatfs_fn(fd, buf) != 0:
        err = ctypes.get_errno()
        sys.exit(f"fstatfs failed on {label}: {os.strerror(err)}")
    f_flags = struct.unpack_from("<I", buf.raw, 64)[0]
    return (f_flags & MNT_IGNORE_OWNERSHIP) != 0

def fd_has_acl_allow(fd: int, label: str) -> bool:
    ctypes.set_errno(0)
    acl = libc.acl_get_fd_np(fd, ACL_TYPE_EXTENDED)
    if not acl:
        err = ctypes.get_errno()
        if err == errno.ENOENT:
            return False
        sys.exit(f"acl_get_fd_np failed on {label}: {os.strerror(err)}")
    try:
        entry = ctypes.c_void_p()
        rc = libc.acl_get_entry(acl, ACL_FIRST_ENTRY, ctypes.byref(entry))
        while rc == 0:
            tag = ctypes.c_uint()
            if libc.acl_get_tag_type(entry, ctypes.byref(tag)) != 0:
                return True
            if tag.value != ACL_EXTENDED_DENY:
                return True
            rc = libc.acl_get_entry(acl, ACL_NEXT_ENTRY, ctypes.byref(entry))
        return False
    finally:
        libc.acl_free(acl)

euid = os.geteuid()
dir_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC

def check_dir_fd(fd: int, is_terminal: bool, label: str) -> None:
    st = os.fstat(fd)
    if not stat.S_ISDIR(st.st_mode):
        sys.exit(f"refusing non-directory: {label}")
    if fd_ignores_ownership(fd, label):
        sys.exit(f"refusing directory on volume that ignores ownership: {label}")
    if fd_has_acl_allow(fd, label):
        sys.exit(f"refusing directory with ACL allow grant: {label}")
    if is_terminal:
        if st.st_uid != euid:
            sys.exit(f"refusing output directory owned by uid {st.st_uid}: {label}")
        if st.st_mode & 0o022:
            sys.exit(f"refusing group/world-writable output directory: {label}")
    else:
        if st.st_uid not in (euid, 0):
            sys.exit(f"refusing ancestor owned by uid {st.st_uid}: {label}")
        if (st.st_mode & 0o022) and not (st.st_mode & stat.S_ISVTX):
            sys.exit(f"refusing writable non-sticky ancestor: {label}")

# Walk from `/` to `abs_out` using O_NOFOLLOW directory descriptors, creating
# missing trailing directories with mode 0700.
segments = [part for part in abs_out.split("/") if part]
cur_fd = os.open("/", dir_flags)
try:
    check_dir_fd(cur_fd, len(segments) == 0, "/")
    for idx, seg in enumerate(segments):
        is_last = idx + 1 == len(segments)
        try:
            nxt_fd = os.open(seg, dir_flags, dir_fd=cur_fd)
        except FileNotFoundError:
            os.mkdir(seg, 0o700, dir_fd=cur_fd)
            nxt_fd = os.open(seg, dir_flags, dir_fd=cur_fd)
        os.close(cur_fd)
        cur_fd = nxt_fd
        check_dir_fd(cur_fd, is_last, f"/{'/'.join(segments[:idx + 1])}")

    # Refuse if Devtrim.app already exists under the validated dir_fd.
    try:
        os.lstat("Devtrim.app", dir_fd=cur_fd)
        sys.exit(f"destination already exists (never overwritten): {abs_out}/Devtrim.app")
    except FileNotFoundError:
        pass

    # Stage inside a unique mode-0700 directory directly under the held dir_fd.
    stage_name = None
    for _ in range(32):
        candidate = f".devtrim-bundle-{os.getpid()}-{secrets.token_hex(6)}"
        try:
            os.mkdir(candidate, 0o700, dir_fd=cur_fd)
            stage_name = candidate
            break
        except FileExistsError:
            continue
    if stage_name is None:
        sys.exit("exhausted unique staging directory names")

    stage_fd = os.open(stage_name, dir_flags, dir_fd=cur_fd)
    try:
        os.mkdir("Contents", 0o755, dir_fd=stage_fd)
        contents_fd = os.open("Contents", dir_flags, dir_fd=stage_fd)
        try:
            os.mkdir("MacOS", 0o755, dir_fd=contents_fd)
            os.mkdir("Resources", 0o755, dir_fd=contents_fd)
            # The binaries, then the icon: Assets.car is the layered icon macOS 26
            # and later render, AppIcon.icns the flat one earlier systems read
            # (scripts/build-icon.sh compiles both from assets/AppIcon.icon).
            for folder, mode, files in (
                ("MacOS", 0o755, ((desktop_bin, "devtrim-desktop"), (cli_bin, "devtrim"))),
                ("Resources", 0o644, ((icon_car, "Assets.car"), (icon_icns, "AppIcon.icns"))),
            ):
                folder_fd = os.open(folder, dir_flags, dir_fd=contents_fd)
                try:
                    for src, dst_name in files:
                        with open(src, "rb") as src_f:
                            data = memoryview(src_f.read())
                        out_fd = os.open(
                            dst_name,
                            os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                            mode,
                            dir_fd=folder_fd,
                        )
                        try:
                            # os.write may write less than it was given.
                            while data:
                                data = data[os.write(out_fd, data):]
                            os.fsync(out_fd)
                        finally:
                            os.close(out_fd)
                finally:
                    os.close(folder_fd)

            plist = f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleExecutable</key>
  <string>devtrim-desktop</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIconName</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.mneves75.devtrim</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Devtrim</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>{version}</string>
  <key>CFBundleVersion</key>
  <string>{version}</string>
  <key>LSMinimumSystemVersion</key>
  <string>14.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
""".encode("utf-8")
            plist_fd = os.open(
                "Info.plist",
                os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                0o644,
                dir_fd=contents_fd,
            )
            try:
                os.write(plist_fd, plist)
                os.fsync(plist_fd)
            finally:
                os.close(plist_fd)
        finally:
            os.close(contents_fd)
    finally:
        os.close(stage_fd)

    rc = libc.renameatx_np(cur_fd, os.fsencode(stage_name), cur_fd, b"Devtrim.app", RENAME_EXCL)
    if rc != 0:
        err = ctypes.get_errno()
        sys.exit(f"renameatx_np(RENAME_EXCL) failed: {os.strerror(err)}")
finally:
    os.close(cur_fd)

print(f"Bundled {abs_out}/Devtrim.app (version {version})")
PY
