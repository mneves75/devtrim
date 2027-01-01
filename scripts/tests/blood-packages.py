"""Compare npm, Homebrew and Go plans on macOS and exercise the fixture-only Trash sink."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[2]
COMMON = runpy.run_path(str(Path(__file__).with_name("blood-plan-parity.py")))["COMMON"]
BREW = "Library/Caches/Homebrew"
BLOOD_PATH = "/opt/homebrew/bin:/usr/bin:/bin"
NPM_PROFILES = (".npm", ".cache/npm", ".npm/team/test", ".cache/npm/dev")


def environment(home, npm, path):
    return dict(COMMON["environment"](home), PATH=path, NPM_CONFIG_CACHE=str(home / npm),
                HOMEBREW_CACHE=str(home / BREW), GOMODCACHE=str(home / "go/pkg/mod"),
                XDG_STATE_HOME=str(home / ".local/state"))


def reference_tools(home):
    tools = home / "reference"
    tools.mkdir()
    # Only shell builtins. No installed package manager may answer Rust's queries.
    for name, query, pin in (("npm", "config get cache", "NPM_CONFIG_CACHE"),
                             ("brew", "--cache", "HOMEBREW_CACHE"),
                             ("go", "env GOMODCACHE", "GOMODCACHE")):
        program = tools / name
        program.write_text(f'#!/bin/sh\n[ "$PWD" = "$HOME" ] && [ "$*" = "{query}" ] || exit 2\n'
                           f'printf "%s\\n" "${pin}"\n')
        program.chmod(0o700)
    return str(tools)


def payload(path, size=8192):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(os.urandom(size))


def seed(home, npm, *, split, ordered):
    root = home / npm
    brew = home / BREW
    payload(root / "_cacache/content-v2/aa/data")
    payload(root / "_npx/keep")
    payload(brew / "downloads/data")
    expected = [root / "_cacache"]
    if split:
        # Git evidence, not a filename suffix, protects this clone. The link
        # must stay even though its destination is a regular download.
        payload(brew / "source/.git/config")
        payload(brew / "source/keep")
        (brew / "leave").symlink_to("downloads/data")
        payload(brew / "z.tar.gz")
        payload(brew / "a bottle", 4096)
        (brew / "downloads/alias").symlink_to("data")
        expected.extend([brew / "a bottle", brew / "downloads", brew / "z.tar.gz"])
    else:
        (brew / "bottle").symlink_to("downloads/data")
        expected.append(brew)
    if ordered:
        payload(home / ".cache/gh/data", 4096)
        payload(home / ".gradle/caches/modules-2/data", 32768)
        expected.insert(0, home / ".cache/gh")
        expected.append(home / ".gradle/caches")
    if split:
        mod = home / "go/pkg/mod"
        payload(mod / "cache/download/example.com/m/@v/v1.0.0.zip")
        payload(mod / "example.com/m@v1.0.0/main.go")
        (mod / "example.com/m@v1.0.0").chmod(0o555)
        expected.append(mod)
    return expected


def preview(binary, home, env, expected, *, mcp=False, goal=None):
    before = COMMON["snapshot"](home)
    operation = "free" if goal else "caches"
    argv = ["devtrim", "free", goal, "--json"] if goal else ["devtrim", "clean", "caches", "--json"]
    data = b""
    if mcp:
        argv = ["devtrim", "mcp", "--structured-only"]
        params = (dict(name="free_plan", arguments={"size": goal}) if goal else
                  dict(name="plan", arguments={"operation": "caches"}))
        request = dict(id=1, jsonrpc="2.0", method="tools/call", params=params)
        data = (json.dumps(request) + "\n").encode()
    result = subprocess.run(argv, executable=binary, env=env, cwd=home,
                            input=data, capture_output=True, timeout=45)
    assert COMMON["snapshot"](home) == before, (binary.name, argv, "preview changed fixture")
    assert result.stdout.endswith(b"\n") and result.stdout.count(b"\n") == 1, result
    doc = json.loads(result.stdout)
    if expected is None:
        assert not mcp and result.returncode == 1 and doc["errors"], doc
        assert "plan_digest" not in doc and not doc["applied"], doc
        return
    assert result.returncode == 0, result
    if mcp:
        assert doc["id"] == 1 and doc["jsonrpc"] == "2.0", doc
        reply = doc["result"]
        assert not reply["isError"] and reply["content"] == [], reply
        doc = reply["structuredContent"]
        assert doc["eligible_for_mcp_apply"] is False, doc
    assert doc["operation"] == operation and not doc["errors"] and not doc.get("applied"), doc
    assert [row["path"] for row in doc["findings"]] == list(map(str, expected)), doc
    assert all(row["action"]["type"] == "trash" and row["size_bytes"] > 0 for row in doc["findings"])
    digest = doc["plan_digest"]
    assert len(digest) == 64 and len(bytes.fromhex(digest)) == 32
    return digest, result.stdout, result.stderr


def paired_preview(binaries, home, reference, candidate, expected, *, goal=None):
    for mcp in (False, True):
        rust = preview(binaries[0], home, reference, expected, mcp=mcp, goal=goal)
        blood = preview(binaries[1], home, candidate, expected, mcp=mcp, goal=goal)
        if rust != blood:
            raise AssertionError((expected, goal, mcp, "Rust", rust, "Blood", blood))
        if mcp:
            assert blood[0] == cli_digest, "CLI and MCP returned different plan digests"
        else:
            cli_digest = blood[0]
    return cli_digest


def compare_pins(binaries, home):
    # All stores exist throughout. Change only the owner pin, keeping sizes
    # identical so a stale choice of npm store cannot hide behind the totals.
    tools = reference_tools(home)
    seed(home, ".npm", split=False, ordered=False)
    for npm in NPM_PROFILES[1:]:
        payload(home / npm / "_cacache/content-v2/aa/data")
        payload(home / npm / "_npx/keep")
    brew = home / BREW
    digests = []
    for npm in NPM_PROFILES:
        reference = environment(home, npm, tools)
        # Limit owner metadata to the Homebrew prefix. In particular, exposing
        # /usr/bin to an aggregate scan would enable the system xcrun probe.
        candidate = environment(home, npm, "/opt/homebrew/bin")
        store = home / npm / "_cacache"
        cache = paired_preview(binaries, home, reference, candidate, [store, brew])
        small = paired_preview(binaries, home, reference, candidate, [brew], goal="1")
        full = paired_preview(binaries, home, reference, candidate, [brew, store], goal="1GiB")
        digests.append((cache, small, full))
    assert len({cache for cache, _, _ in digests}) == len(NPM_PROFILES)
    assert len({full for _, _, full in digests}) == len(NPM_PROFILES)
    assert len({small for _, small, _ in digests}) == 1, "Homebrew alone is independent of the npm pin"
    for unsafe in (".npm/_nPx/nested", ".cache/npm/_logs", ".npm/foo/node_modules", ".npm-copy",
                   ".npm/team.TFSTATE", ".npm/.hidden"):
        payload(home / unsafe / "_cacache/content-v2/aa/data")
        preview(binaries[1], home, environment(home, unsafe, BLOOD_PATH), None)
    (home / ".npm/redirect").symlink_to("team")
    preview(binaries[1], home, environment(home, ".npm/redirect/test", BLOOD_PATH), None)


def compare(binaries, home, npm, split):
    expected = seed(home, npm, split=split, ordered=True)
    reference = environment(home, npm, reference_tools(home))
    candidate = environment(home, npm, BLOOD_PATH)
    human = []
    for binary, env in zip(binaries, (reference, candidate), strict=True):
        text = subprocess.run([binary, "clean", "caches"], cwd=home, env=env, input=b"",
                              capture_output=True, check=True, timeout=45)
        human.append((text.stdout, text.stderr))
    assert human[0] == human[1], (npm, split, human)
    paired_preview(binaries, home, reference, candidate, expected)

    config = home / ".config/devtrim.toml"
    config.parent.mkdir()
    for protected in (f"{npm}/_cacache/content-v2", f"{BREW}/downloads/data"):
        config.write_text(f'protect = ["~/{protected}"]\n')
        preview(binaries[1], home, candidate, None)
    config.write_text("")
    if split:
        payload(home / BREW / ".private")
        preview(binaries[1], home, candidate, expected)
    link = home / BREW / ("downloads/alias" if split else "bottle")
    link.unlink()
    link.symlink_to(home / npm / "_npx/keep")
    preview(binaries[1], home, candidate, None)
    hostile = home / "hostile"
    hostile.mkdir()
    for name in ("npm", "brew"):
        tool = hostile / name
        tool.write_text('#!/bin/sh\n: > "$HOME/unexpected-owner-call"\nexit 9\n')
        tool.chmod(0o700)
    preview(binaries[1], home, dict(candidate, PATH=f"{hostile}:{BLOOD_PATH}"), None)
    assert not (home / "unexpected-owner-call").exists()


def contents(target):
    if target.name == "mod":
        return (target / "example.com/m@v1.0.0/main.go").read_bytes()
    if target.name == "_cacache":
        return (target / "content-v2/aa/data").read_bytes()
    return (target / "data" if target.is_dir() else target).read_bytes()


def guarded(home, work):
    # The only executable passed --apply is rebuilt with the inode-bound
    # fixture_rename substitution. Never fall back to either release binary.
    harness = runpy.run_path(str(Path(__file__).with_name("blood-guarded.py")))
    cli = harness["build"](home, work)
    assert cli.resolve(strict=True) == work / "devtrim"
    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    expected = seed(home, ".npm", split=True, ordered=False)
    env = environment(home, ".npm", BLOOD_PATH)
    digest, _, _ = preview(cli, home, env, expected)
    retained = [home / ".npm/_npx", home / BREW / "source"]
    before = [COMMON["snapshot"](folder) for folder in retained]
    entries = [(target, target.stat().st_ino, contents(target)) for target in expected]
    journal = home / ".local/state/devtrim/journal.jsonl"
    apply = [cli, "clean", "caches", "--apply", "--expect-digest", digest, "-y", "--json"]

    def refused(settings):
        result = subprocess.run(apply, cwd=home, env=settings, capture_output=True, input=b"", timeout=45)
        assert result.returncode == 1 and json.loads(result.stdout)["errors"], result
        assert not journal.exists() and not any(trash.iterdir())
        assert all(contents(path) == data for path, _, data in entries)

    refused(dict(env, npm_config_cache=str(home / ".cache/npm")))
    last = home / BREW / "z.tar.gz"
    held = last.rename(home / "previous")
    last.write_bytes(held.read_bytes())
    assert last.stat().st_ino != held.stat().st_ino
    refused(env)
    held.replace(last)
    mod = home / "go/pkg/mod"
    refused(dict(env, GOMODCACHE=str(home / "elsewhere")))
    downloads = (mod / "cache/download").rename(home / "downloads-aside")
    refused(env)
    downloads.rename(mod / "cache/download")
    mod.chmod(0o555)
    refused(env)
    mod.chmod(0o755)
    denied = subprocess.run([cli, "clean", "caches", "--json", "--shred"], cwd=home, env=env,
                            capture_output=True, input=b"", timeout=45)
    assert denied.returncode and "plan_digest" not in json.loads(denied.stdout), denied
    result = subprocess.run(apply, cwd=home, env=env, capture_output=True, input=b"", timeout=45)
    assert result.returncode == 0, result
    doc = json.loads(result.stdout)
    assert doc["applied"] and not doc["errors"] and doc["summary"]["items_touched"] == len(expected), doc
    assert [(r["path"], r["status"]) for r in doc["results"]] == [(str(p), "ok") for p in expected]
    assert [COMMON["snapshot"](folder) for folder in retained] == before
    assert os.readlink(home / BREW / "leave") == "downloads/data"
    assert {path.name for path in trash.iterdir()} == {path.name for path in expected}
    rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert len(rows) == 2 * len(entries)
    for i, (target, inode, data) in enumerate(entries):
        moved = trash / target.name
        assert not os.path.lexists(target) and moved.stat().st_ino == inode
        assert contents(moved) == data
        start, finish = rows[2 * i:2 * i + 2]
        assert start["phase"] == "attempt" and finish["phase"] == "result"
        assert start["id"] == finish["id"] and start["target"] == str(target)
        assert start["identity"]["ino"] == inode and start["action"] == "trash"
        assert finish["status"] == "ok" and "trash_entry_changed" in finish
    assert os.readlink(trash / "downloads/alias") == "data"

    # Reuse the same fixture-bound binary. Keep the old receipts and move
    # a different npm store plus a whole Homebrew cache with MCP opt-in.
    (trash / "_cacache").rename(trash / "prior-npm")
    (home / BREW).rename(home / "retained-checkout")
    profile = ".cache/npm/dev"
    targets = seed(home, profile, split=False, ordered=False)
    alternate = home / ".cache/npm/_cacache"
    payload(alternate / "content-v2/aa/data")
    retained_store = COMMON["snapshot"](alternate)
    identity = [(str(p), p.stat().st_ino) for p in targets]
    env = environment(home, profile, BLOOD_PATH)
    digest, original, _ = preview(cli, home, env, targets)

    def mcp_apply(approved):
        args = dict(operation="caches", plan_digest=digest, dry_run=False, approved_by_user=approved)
        call = dict(id=1, jsonrpc="2.0", method="tools/call", params=dict(name="apply", arguments=args))
        result = subprocess.run([cli, "mcp", "--allow-apply", "--structured-only"], cwd=home, env=env,
                                capture_output=True, input=(json.dumps(call) + "\n").encode(), timeout=45, check=True)
        return json.loads(result.stdout)["result"]

    saved = journal.read_bytes()
    assert mcp_apply(False)["isError"] and journal.read_bytes() == saved
    env["NPM_CONFIG_CACHE"] = str(alternate.parent)
    replacement, changed, _ = preview(cli, home, env, [alternate, targets[1]])
    assert replacement != digest
    assert json.loads(original)["findings"][0]["size_bytes"] == json.loads(changed)["findings"][0]["size_bytes"]
    assert mcp_apply(True)["isError"] and journal.read_bytes() == saved and targets[0].is_dir()
    env["NPM_CONFIG_CACHE"] = str(home / profile)
    reply = mcp_apply(True)
    assert not reply["isError"] and reply["structuredContent"]["applied"], reply
    assert [(r["path"], r["status"]) for r in reply["structuredContent"]["results"]] == [
        (path, "ok") for path, _ in identity]
    for path, inode in identity:
        assert not os.path.lexists(path) and (trash / Path(path).name).stat().st_ino == inode
    assert os.readlink(trash / "Homebrew/bottle") == "downloads/data"
    assert (home / profile / "_npx/keep").is_file()
    assert COMMON["snapshot"](alternate) == retained_store


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--candidate-sha256", required=True)
    args = parser.parse_args()
    if sys.platform != "darwin" or not __debug__:
        parser.error("requires macOS and enabled assertions")
    if shutil.which("go", path=BLOOD_PATH) == "/usr/bin/go":
        parser.error("the fixture must not launch a system Go owner query")
    binaries = [p.resolve(strict=True) for p in (args.reference, args.candidate)]
    hashes = [hashlib.sha256(p.read_bytes()).hexdigest() for p in binaries]
    manifest = json.loads((ROOT / "tests.json").read_bytes())
    if hashes[0] == hashes[1] or hashes != [manifest["blood_candidate"]["rust_reference_sha256"],
                                          args.candidate_sha256.lower()]:
        parser.error("binary identity mismatch")
    for npm in NPM_PROFILES:
        for split in (False, True):
            with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-package-") as tmp:
                compare(binaries, Path(tmp), npm, split)
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-pins-") as tmp:
        compare_pins(binaries, Path(tmp))
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-package-") as tmp, \
            tempfile.TemporaryDirectory(prefix="devtrim-build-") as work:
        guarded(Path(tmp), Path(work).resolve())
    print(json.dumps(dict(sha256=hashes, previews=12 * len(NPM_PROFILES), guarded_moves=5, mcp_moves=2)))


if __name__ == "__main__":
    main()
