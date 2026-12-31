"""Compare two real macOS CLIs. An unequal stream or exit code fails the run."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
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


def argument_vectors():
    # Always pass an argv array. An empty element, a literal "--" and an
    # omitted argument are three different inputs to the released CLI.
    for names, prefix in (([*COMMANDS, "help"], ()), (CATEGORIES, ("clean",))):
        for name in names:
            for i in range(len(name)):
                for typo in (name[:i] + name[i + 1:], name[:i] + name[i:i + 2][::-1] + name[i + 2:]):
                    if typo not in names:
                        yield (*prefix, typo)
    for command in COMMANDS:
        for flag in ("--version", "--jso", "--json=1", "--help=1", "-x", "--bad-flag"):
            yield command, flag, "--help"
    for command, flag in (("history", "--limit"), ("growth", "--since"),
                          ("largest", "--top"), ("trash-empty", "--confirm")):
        for value in ("", "+", "--", "--bad", "-5", "--help", "0x01", "4294967296", "+42x",
                      "9223372036854775808", "18446744073709551616", "18446744073709551616x"):
            yield command, flag, value, "--help"
            yield command, f"{flag}={value}", "--help"
        yield command, flag, "1", flag, "2"
    for command in ("clean", "free", "analyze", "explain", "uninstall", "completions"):
        for tail in (("",), ("", "--json"), ("--", "--json"), ("a", "b"), ("a", "--unknown"),
                     ("-ñ",), ("-yv", "--help"), ("--json", "--help=1"), ("--root", "--")):
            yield command, *tail
    for command in ("scan", "purge", "largest", "worktrees", "app-storage", "suggest", "clean"):
        yield command, "--root=", "--json"
    for command in (
        "--all scan", "--top --json suggest", "-- clean", "--json scna", "-yh", "-yy", "-hh",
        "help help --json", "help clean --help", "help -- scan", "scan --root= --root=./example",
        "scan --all --root --oops", "scan --root x --all --json=1", "clean --root x --json=1",
        "clean caches -1", "clean --json --jso", "clean ca --help", "clean --shred --shred",
        "free 1 --json --json", "free --root= 2 --json", "explain --root= x --json",
        "history --limit=1 --help=1", "history --limit 1 --help=1", "history --limt=10",
        "growth --since=-0 --help", "growth --since=-01", "disk --warn-below --json",
        "disk --warn-below a --help", "mcp --structured-only --help=1", "optimize --task= --json",
    ):
        yield tuple(command.split())


def compare_arguments(binaries, home):
    seed(home, "history")
    pristine = snapshot(home)
    env = environment(home)
    vectors = dict.fromkeys(argument_vectors())
    failures = []
    for args in vectors:
        streams = []
        for binary in binaries:
            result = subprocess.run(["devtrim", *args], executable=binary, cwd=home, env=env,
                                    input=b"", capture_output=True, timeout=15)
            if snapshot(home) != pristine or result.returncode not in (0, 1, 2):
                raise AssertionError(f"Mutation or unexpected exit {result.returncode} for {binary} {args!r}")
            streams.append((result.returncode, result.stdout, result.stderr))
        fields = [k for k, a, b in zip(("exit", "stdout", "stderr"), *streams, strict=True) if a != b]
        if fields:
            failures.append(dict(argv=args, different=fields))
    return dict(total=len(vectors), matched=len(vectors) - len(failures), differences=failures)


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
        "status", "status --json", "disk", "disk --json", "growth", "growth --json",
        "snapshots", "snapshots --json", "analyze ./example", "largest --root ./example",
        "invalid-command --json", "--json invalid-command", "--json disk --oops",
    )


PROBES = (
    ("trash", "trash-empty --json"),
    ("history", "history --limit 1 --json"),
    ("caches", "clean caches --json"),
    ("tagged", "clean artifacts --root ./example --json"),
    ("config-root", "largest --top 1 --json"),
    ("config-protect", "explain ./other/protected/data --json"),
    ("config-linked", "explain ./other/protected/data --json"),
    ("hardlinks", "analyze ./example --json"),
    ("cloud", "icloud --json"),
    ("growth", "growth --since 2 --json"),
    ("initialize", "mcp --structured-only"),
    ("history-call", "mcp --structured-only"),
    ("cache-call", "mcp"),
)
CACHE = "Library/Caches/pnpm/v10/metadata"
TARGETS = {
    "trash": ".Trash/item", "caches": CACHE, "cache-call": CACHE,
    "tagged": "example/cache", "config-root": "other/protected",
    "config-protect": "other/protected", "config-linked": "other/protected",
    "cloud": "Library/Mobile Documents/com~apple~CloudDocs/blob",
}


def environment(home):
    return dict(HOME=str(home), TMPDIR=str(home), XDG_STATE_HOME=str(home / ".state"),
                XDG_CONFIG_HOME=str(home / ".config"), CARGO_HOME=str(home / ".cargo"),
                NPM_CONFIG_CACHE=str(home / ".npm"), UV_CACHE_DIR=str(home / ".cache/uv"),
                UV_TOOL_DIR=str(home / ".local/share/uv/tools"), PATH=f"{home}/.fixture-bin:/bin", LANG="C")


def seed(home, fixture):
    example = home / "example"
    (example / "folder").mkdir(parents=True)
    (example / "a").write_bytes(b"a" * 8192)
    (example / "folder/data").write_bytes(b"b" * 16384)
    if fixture == "hardlinks":
        os.link(example / "a", example / "alias")
    elif fixture in ("history", "history-call", "growth"):
        base = home / ".state/devtrim"
        base.mkdir(mode=0o700, parents=True)
        if fixture == "growth":
            path = base / "snapshots.jsonl"
            record = dict(ts=1700000000, total_bytes=2**40, free_bytes=2**39, categories={"caches": 8192})
        else:
            path = base / "journal.jsonl"
            record = dict(id="ce-01", ts=2, phase="result", op="artifacts", action="trash",
                          target=str(example / "a"), size_bytes=8192, status="ok")
        path.write_text(json.dumps(record) + "\n")
        path.chmod(0o600)
    elif fixture in TARGETS:
        target = home / TARGETS[fixture]
        if fixture == "cloud":
            target.parent.mkdir(parents=True)
            with target.open("wb") as stream:
                stream.truncate(100 * 1024**2)
            return
        target.mkdir(parents=True)
        (target / "data").write_bytes(b"d" * 16384)
        if fixture in ("caches", "cache-call"):
            store = target.parent / "store"
            store.mkdir()
            (store / "data").write_bytes(b"s" * 8192)
        elif fixture == "trash":
            target.parent.chmod(0o700)
            os.link(target / "data", target / "alias")
        elif fixture == "config-linked":
            (home / "dotfiles").mkdir(mode=0o700)
            (home / "dotfiles/settings").write_text('protect = ["~/alias"]\n')
            (home / ".config").mkdir(mode=0o700)
            (home / ".config/devtrim.toml").symlink_to("../dotfiles/settings")
            (home / "alias").symlink_to("other/protected")
        elif fixture.startswith("config-"):
            (home / ".config").mkdir(mode=0o700)
            line = 'roots = ["~/other"]' if fixture == "config-root" else 'protect = ["~/other/protected"]'
            (home / ".config/devtrim.toml").write_text(line + "\n")
        elif fixture == "tagged":
            # Git is the only /usr/bin helper the project fixture needs.
            tools = home / ".fixture-bin"
            tools.mkdir(mode=0o700)
            (tools / "git").symlink_to("/usr/bin/git")
            (target / "CACHEDIR.TAG").write_text("Signature: 8a477f597d28d172789f06886806bc55\n")
            old = "2020-01-01T00:00:00+0000"
            env = dict(environment(home), GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null",
                       GIT_AUTHOR_DATE=old, GIT_COMMITTER_DATE=old, GIT_CEILING_DIRECTORIES=str(home))
            for args in (["init", "--template="], ["add", "a"], ["commit", "-m", "fixture"]):
                subprocess.run(["/usr/bin/git", "-c", "user.name=Fixture", "-c",
                                "user.email=fixture@example.invalid", *args], cwd=example, env=env,
                               stdin=subprocess.DEVNULL, capture_output=True, timeout=20, check=True)


def snapshot(home):
    # Access time can change on a read. Contents, mode, identity and mtime must not.
    result = {}
    for path in (home, *home.rglob("*")):
        info = path.lstat()
        value = None
        if stat.S_ISREG(info.st_mode):
            with path.open("rb") as stream:
                digest = hashlib.sha256()
                for chunk in iter(lambda: stream.read(65536), b""):
                    digest.update(chunk)
                value = digest.digest()
        elif stat.S_ISLNK(info.st_mode):
            value = os.readlink(path)
        result[path] = (info.st_mode, info.st_ino, info.st_mtime_ns, info.st_ctime_ns, value)
    return result


def request(fixture):
    method, params = "tools/list", {}
    if fixture == "initialize":
        method = "initialize"
        params = dict(protocolVersion="2025-03-26", capabilities={}, clientInfo=dict(name="parity", version="1"))
    elif fixture == "history-call":
        method, params = "tools/call", dict(name="history", arguments={"limit": 1})
    elif fixture == "cache-call":
        method, params = "tools/call", dict(name="list_findings", arguments={"category": "caches", "query": "pnpm"})
    return (json.dumps(dict(jsonrpc="2.0", method=method, params=params, id=1)) + "\n").encode()


def run(binary, command, home, fixture=None, *, data=None):
    if data is None:
        data = request(fixture) if command.split()[0] == "mcp" and "--help" not in command else b""
    env = environment(home)
    argv = ["devtrim", *command.split()]
    if argv[1] == "status":
        env["PATH"] = str(home / ".no-tools") if fixture == "no-status-tools" else "/usr/bin:/bin"
    if argv[1] == "snapshots" and "--help" not in argv:
        # Compare the real executables' refusal paths without asking Time
        # Machine for this host's snapshots. Success uses the fixture parser.
        profile = '(version 1)(allow default)(deny process-exec (literal "/usr/bin/tmutil"))'
        argv = ["/usr/bin/sandbox-exec", "-p", profile, str(binary), *argv[1:]]
        binary = argv[0]
    result = subprocess.run(
        argv, executable=binary, env=env, cwd=home,
        input=data, capture_output=True, timeout=45, check=False,
    )
    if argv[0] == "/usr/bin/sandbox-exec" and (result.returncode != 1 or b"tmutil" not in result.stdout + result.stderr):
        raise AssertionError("expected an explicit snapshot probe refusal")
    return result.returncode, result.stdout, result.stderr


def witnessed(fixture, doc, home):
    if fixture in ("initialize", "history-call", "cache-call"):
        if doc.get("id") != 1 or doc.get("jsonrpc") != "2.0":
            return False
        reply = doc["result"]
        if fixture == "initialize":
            return reply["serverInfo"]["name"] == "devtrim" and reply["protocolVersion"] == "2025-03-26"
        if reply.get("isError"):
            return False
        doc = reply["structuredContent"]
    if fixture in ("history", "history-call"):
        entry = doc["entries"][0]
        return entry["id"] == "ce-01" and entry["target"] == str(home / "example/a") and entry["status"] == "ok"
    if fixture == "growth":
        return doc["baseline_ts"] == 1700000000 and doc["recorded"] is False
    if fixture in ("config-protect", "config-linked"):
        configured = "alias" if fixture == "config-linked" else TARGETS[fixture]
        return (doc["path"] == str(home / TARGETS[fixture] / "data")
                and doc["protected"]["config"] == str(home / configured))
    if doc.get("applied"):
        return False
    paths = {item["path"] for item in doc["findings"] if item["size_bytes"] > 0}
    if fixture in ("caches", "cache-call") and str((home / CACHE).parent / "store") in paths:
        return False
    if fixture == "hardlinks":
        # Analyze preserves the caller's relative spelling. Each immediate child
        # gets an independent allocation budget even when two names share an inode.
        names = {"./example/a", "./example/alias"}
        links = [item for item in doc["findings"] if item["path"] in names]
        return (names <= paths and len(links) == 2
                and links[0]["size_bytes"] == links[1]["size_bytes"]
                and all(item["action"] == {"type": "info"} for item in links))
    return str(home / TARGETS[fixture]) in paths


def check_response(row, side, home, stream):
    diff = row["different"]
    try:
        doc = json.loads(stream)
        if not isinstance(doc, dict) or stream.count(b"\n") != 1 or not stream.endswith(b"\n"):
            raise ValueError
    except (ValueError, RecursionError):
        diff.append(side + " invalid JSON")
        doc = {}
    if row["fixture"]:
        try:
            ok = witnessed(row["fixture"], doc, home)
        except (KeyError, IndexError, TypeError, AttributeError):
            ok = False
        row["witness"][side] = ok
        if not ok:
            diff.append(side + " missing witness")
    return doc


def differing_fields(reference, candidate, prefix="$"):
    """Report field paths from the original pair without retaining process or path values."""
    if type(reference) is not type(candidate):
        yield prefix
    elif isinstance(reference, dict):
        for key in reference.keys() ^ candidate.keys():
            yield f"{prefix}.{key}"
        for key in reference.keys() & candidate.keys():
            yield from differing_fields(reference[key], candidate[key], f"{prefix}.{key}")
    elif isinstance(reference, list):
        if len(reference) != len(candidate):
            yield f"{prefix}.length"
        for left, right in zip(reference, candidate):
            yield from differing_fields(left, right, f"{prefix}[]")
    elif reference != candidate:
        yield prefix


def compare(reference, candidate, command, home, fixture):
    # Every pair uses the same files at the same paths. Never reuse mutated input.
    diff = []
    category = "help" if "--help" in command else command.split()[0]
    row = dict(command=command, fixture=fixture, different=diff, exit=[],
               category=category if category in COMMANDS or category == "help" else "parser")
    if fixture:
        row["witness"] = {}
    try:
        seed(home, fixture)
        pristine = snapshot(home)
    except (OSError, subprocess.SubprocessError):
        diff.append("fixture setup")
        return row
    outputs = []
    documents = []
    for side, binary in (("reference", reference), ("candidate", candidate)):
        try:
            actual = run(binary, command, home, fixture)
            outputs.append(actual)
            row["exit"].append(actual[0])
            if actual[0] < 0:
                diff.append(side + " signal")
            if "--json" in command or category == "mcp":
                documents.append(check_response(row, side, home, actual[1]))
        except subprocess.TimeoutExpired:
            diff.append(side + " timeout")
        except OSError:
            diff.append(side + " launch")
        try:
            if snapshot(home) != pristine:
                diff.append(side + " mutation")
                break
        except OSError:
            diff.append(side + " unreadable tree")
            break
        if not outputs:
            break
    if len(outputs) == 2:
        diff.extend(key for key, a, b in zip(("exit", "stdout", "stderr"), *outputs) if a != b)
        if "stdout" in diff and len(documents) == 2:
            row["json_differences"] = sorted(set(differing_fields(*documents)))
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--candidate-sha256", required=True)
    parser.add_argument("--arguments-only", action="store_true", help="compare parser exits and raw streams")
    parser.add_argument("--parent", type=Path, default=Path("/private/tmp"))
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("The 0.28.0 reference requires macOS")
    binaries = [p.resolve(strict=True) for p in (args.reference, args.candidate)]
    hashes = [hashlib.sha256(p.read_bytes()).hexdigest() for p in binaries]
    manifest = json.loads((Path(__file__).resolve().parents[2] / "tests.json").read_bytes())
    if hashes[0] == hashes[1]:
        parser.error("The reference and candidate are identical")
    if hashes[0] != manifest["blood_candidate"]["rust_reference_sha256"]:
        parser.error("Reference SHA-256 differs from tests.json")
    if hashes[1] != args.candidate_sha256.lower():
        parser.error("Candidate SHA-256 differs from the supplied digest")
    results = []
    with tempfile.TemporaryDirectory(dir=args.parent.resolve(strict=True)) as folder:
        root = Path(folder)
        expected = [b"devtrim 0.28.0\n", b"devtrim 0.29.0-alpha.19\n"]
        for exe, version in zip(binaries, expected):
            pristine = snapshot(root)
            if run(exe, "--version", root) != (0, version, b"") or snapshot(root) != pristine:
                parser.error("Expected devtrim 0.28.0 and devtrim 0.29.0-alpha.19")
        if args.arguments_only:
            result = compare_arguments(binaries, root)
            print(json.dumps(dict(sha256=hashes, **result)))
            return int(result["matched"] != result["total"] or not result["total"])
        suite = [(None, command) for command in cases()]
        for fixture, command in suite + list(PROBES):
            with tempfile.TemporaryDirectory(dir=root) as tmp:
                results.append(compare(*binaries, command, Path(tmp), fixture))
    failed = sum(bool(row["different"]) for row in results)
    coverage = {}
    for row in results:
        count = coverage.setdefault(row["category"], dict(total=0, matched=0))
        count["total"] += 1
        count["matched"] += int(not row["different"])
    missing = {side: [row["fixture"] for row in results if row["fixture"]
                      and not row["witness"].get(side)] for side in ("reference", "candidate")}
    print(json.dumps({"sha256": hashes, "cases": results, "total": len(results),
                      "matched": len(results) - failed, "mismatched": failed,
                      "coverage": coverage, "missing_witnesses": missing}))
    return int(bool(failed) or not results)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        sys.exit("Parity setup or verification failed: " + type(error).__name__)
