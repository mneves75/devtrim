"""Compare two real macOS CLIs. An unequal stream or exit code fails the run."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


COMMANDS = (
    "scan clean purge free trash-empty app-storage worktrees uninstall optimize analyze "
    "dashboard largest suggest explain status disk growth icloud snapshots history tui "
    "mcp skill manpage completions"
).split()
CATEGORIES = (
    "caches node-modules artifacts simulators xcode docker toolchains installers agents leftovers"
).split()


def cases():
    yield "--help"
    for name in COMMANDS:
        yield f"{name} --help"
    for name in CATEGORIES:
        yield f"clean {name} --json"
    yield from (
        "scan", "scan --all", "scan --json", "clean", "clean --json", "clean installers",
        "purge", "purge --json", "free 10GiB --json", "free invalid --json",
        "trash-empty --json", "trash-empty --only-devtrim --json",
        "disk --warn-below 1", "disk --warn-below invalid --json",
        "disk --warn-below 12XB --json", "disk --warn-below -5G",
        "history", "history --json", "history --limit 0 --json",
        "worktrees", "worktrees --json", "largest", "largest --json",
        "largest --root ./example --json", "analyze ./example --json",
        "suggest --json", "explain ./example/a --json", "app-storage", "app-storage --json",
        "icloud --json", "uninstall DevtrimMissing --json", "optimize --json",
        "optimize --task bad --json", "status --watch --json", "tui --json",
        "completions bash", "completions zsh", "completions fish", "skill", "manpage",
        "mcp --structured-only", "--json", "--json --help", "--json --version",
        "invalid-command --json", "--json invalid-command", "--json disk --oops",
    )


def run(binary, command, home):
    env = {key: str(home) for key in (
        "HOME", "TMPDIR", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "CARGO_HOME",
        "NPM_CONFIG_CACHE", "UV_CACHE_DIR", "UV_TOOL_DIR",
    )}
    env.update(PATH="/usr/bin:/bin", LANG="C")
    data = b'{"jsonrpc":"2.0","method":"tools/list","params":{},"id":1}\n' if command.startswith("mcp ") else b""
    result = subprocess.run(
        ["devtrim", *command.split()], executable=binary, env=env, cwd=home,
        input=data, capture_output=True, timeout=45, check=False,
    )
    return result.returncode, result.stdout, result.stderr


def compare(reference, candidate, command, home):
    # Each pair sees the very same path, inode layout and environment.
    actual = []
    for binary in (reference, candidate):
        try:
            actual.append(run(binary, command, home))
        except subprocess.TimeoutExpired:
            return {"command": command, "different": ["timeout"], "side": len(actual)}
    fields = ("exit", "stdout", "stderr")
    left, right = actual
    diff = [key for key, a, b in zip(fields, left, right) if a != b]
    if left[0] < 0 or right[0] < 0:
        diff.append("signal")
    if "--json" in command:
        for stream in (left[1], right[1]):
            try:
                if not isinstance(json.loads(stream), dict) or stream.count(b"\n") != 1 or not stream.endswith(b"\n"):
                    raise ValueError
            except ValueError:
                diff.append("invalid JSON")
                break
    return {"command": command, "different": diff, "exit": [left[0], right[0]]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--parent", type=Path, default=Path("/private/tmp"))
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("The 0.28.0 reference requires macOS")
    binaries = [p.resolve(strict=True) for p in (args.reference, args.candidate)]
    hashes = [hashlib.sha256(p.read_bytes()).hexdigest() for p in binaries]
    if hashes[0] == hashes[1]:
        parser.error("The reference and candidate are identical")
    results = []
    with tempfile.TemporaryDirectory(dir=args.parent.resolve(strict=True)) as folder:
        root = Path(folder)
        versions = [run(exe, "--version", root) for exe in binaries]
        if versions[0] != (0, b"devtrim 0.28.0\n", b"") or versions[1][0] or not versions[1][1].startswith(b"devtrim "):
            parser.error("Expected a working 0.28.0 reference and a working candidate")
        for command in cases():
            with tempfile.TemporaryDirectory(dir=root) as tmp:
                home = Path(tmp)
                example = home / "example"
                (example / "folder").mkdir(parents=True)
                (example / "a").write_bytes(b"a" * 8192)
                (example / "folder/data").write_bytes(b"b" * 16384)
                results.append(compare(*binaries, command, home))
    failed = sum(bool(row["different"]) for row in results)
    print(json.dumps({"sha256": hashes, "cases": results, "total": len(results),
                      "matched": len(results) - failed, "mismatched": failed}))
    return int(bool(failed) or not results)


if __name__ == "__main__":
    sys.exit(main())
