"""macOS positive controls using only a disposable, inode-bound fixture home."""

import fcntl
import json
import os
import re
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import time

from tui import Session, render_screen, screen_text


ROOT = Path(__file__).resolve().parents[2]


def allow_fixture_permanent(work):
    """Opt in only after build() installed the inode-pinned fixture in this copy."""
    if not __debug__:
        raise RuntimeError("Fixture checks require enabled assertions")
    sink = work / "blood/trash_move.c"
    source = sink.read_text()
    assert not sink.samefile(ROOT / "blood/trash_move.c")
    fixture = Path(__file__).with_name("blood-fixture.c").read_text()
    assert source.count(fixture) == 1 and "TO_TRASH, fixture_rename" in source
    home = Path(json.loads(re.search(r"^#define FIXTURE_HOME (.+)$", source, re.M)[1]))
    assert home.resolve(strict=True) == home and home.parent == Path("/private/tmp")
    assert home.is_dir() and home.name.startswith("devtrim-")
    st = home.stat()
    assert f"#define FIXTURE_DEVICE {st.st_dev}ULL\n#define FIXTURE_INODE {st.st_ino}ULL\n{fixture}" in source
    assert source.count("if (!fixture_home(home)) return MOVE_REFUSED;") == 1
    for name in ("devtrim_shred", "devtrim_empty_entry"):
        first = source.index(f"int32_t {name}(")
        end = source.index("\n}", first) + 2
        entry = source[first:end]
        assert entry.count("devtrim_account_home(home)") == 1
        source = source[:first] + entry.replace("devtrim_account_home(home)", "fixture_home(home)") + source[end:]
    sink.write_text(source)


def prepare_terminal(work, home):
    allow_fixture_permanent(work)
    source = work / "blood/tui_progress.blood"
    text = source.read_text()
    assert text.count("account_home_matches(home)") == 1
    source.write_text(text.replace("account_home_matches(home)", f"(home == {json.dumps(str(home))})"))


def build(home, work, *, prepare=None):
    for name in ("workspace.blood", "package.lock"):
        shutil.copyfile(ROOT / name, work / name)
    for name in ("blood", "blood-cli", "blood-desktop"):
        dest = work / name
        dest.mkdir()
        for source in (ROOT / name).iterdir():
            if source.suffix in (".blood", ".c", ".h", ".m"):
                shutil.copyfile(source, dest / source.name)

    # By default scope the substitutions to the public Trash move in this
    # copy. Only allow_fixture_permanent can opt in other entry points.
    sink = work / "blood/trash_move.c"
    source = sink.read_text()
    first = source.index("int32_t devtrim_trash_move(")
    end = source.index("\n}", first) + 2
    move = source[first:end]
    assert move.count("devtrim_account_home(home)") == move.count("TO_TRASH, foundation_move") == 1
    move = move.replace("devtrim_account_home(home)", "fixture_home(home)")
    move = move.replace("TO_TRASH, foundation_move", "TO_TRASH, fixture_rename")
    st = home.stat()
    fixture = (f"#define FIXTURE_HOME {json.dumps(str(home))}\n"
               f"#define FIXTURE_DEVICE {st.st_dev}ULL\n"
               f"#define FIXTURE_INODE {st.st_ino}ULL\n"
               + Path(__file__).with_name("blood-fixture.c").read_text())
    sink.write_text(source[:first] + fixture + "\n" + move + source[end:])
    if prepare is not None:
        prepare(work)
    cli = work / "devtrim"
    subprocess.run(["blood", "build", "devtrim_cli.main", "--dev", "--frozen", "-o", cli],
                   cwd=work, timeout=300, check=True)

    return cli


def confirm(s, *, permanent=False, omit_size=False):
    screen = screen_text(render_screen(s.output, s.rows, s.columns))
    challenge = re.search(r"Type ([0-9a-f]{8}(?:-\d+)?) ", screen)[1]
    assert challenge.endswith("-0") if permanent else "-" not in challenge
    assert "SHA-256 · " + challenge[:8] in screen
    if omit_size:
        challenge = challenge[:8]
    for index, digit in enumerate(challenge):
        s.send(digit.encode())
        s.wait_for_screen("Input: " + challenge[:index + 1])
    s.send(b"\r")


def terminal_commands(cli, home, env, key, count, digest, command):
    session = Session(cli, home, arguments=["tui"])
    session.environment = dict(env, TERM="xterm-256color")
    with session as s:
        s.wait_for_screen("Caches")
        s.send(key)
        s.wait_for_screen(f"Selected {count}/{count}")
        s.send(b"a")
        s.wait_for_screen("Review selection", "run commands", command, digest, "Type ")
        confirm(s)
        s.wait_for_screen(f"{count} command(s) completed.")
        s.quit()


def exercise(cli, home):
    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    (home / "bin").mkdir()
    env = dict(HOME=str(home), PATH=str(home / "bin"), LANG="en_US.UTF-8", TMPDIR=str(home))
    journal = home / ".local/state/devtrim/journal.jsonl"
    data = os.urandom(8192)
    completed = set()

    def run(*args, request=b"", expected=0):
        result = subprocess.run([cli, *args], cwd=home, env=env, capture_output=True,
                                input=request, timeout=45)
        assert result.returncode == expected, (args, result.stdout[:600], result.stderr[:300])
        assert result.stdout.count(b"\n") == 1, result.stdout[:600]
        return json.loads(result.stdout)

    def prepare(relative):
        target = home / relative
        target.mkdir(parents=True)
        (target / "payload").write_bytes(data)
        return target, target.stat().st_ino

    def check(target, inode, *, error=None, payload="payload", remaining=0):
        location = target if error else trash / target.name
        assert not (trash / target.name if error else target).exists()
        assert location.stat().st_ino == inode
        assert (location / payload if location.is_dir() else location).read_bytes() == data
        rows = [json.loads(line) for line in journal.read_bytes().splitlines()]
        offset = 2 * len(completed)
        assert len(rows) == offset + 2 * (1 + remaining)
        start, finish = rows[offset:offset + 2]
        assert start["phase"] == "attempt" and finish["phase"] == "result"
        assert start["id"] == finish["id"] and start["id"] not in completed
        assert start["identity"]["ino"] == inode and start["target"] == str(target)
        assert start["action"] == "trash"
        if error:
            assert finish["status"] == "error" and error in finish["error"]
            assert "trash_entry_changed" not in finish
        else:
            assert finish["status"] == "ok" and "trash_entry_changed" in finish
        completed.add(start["id"])

    def apply(relative, *args):
        target, inode = prepare(relative)
        plan = run(*args, "--json")
        assert [f["path"] for f in plan["findings"]] == [str(target)], plan
        out = run(*args, "--apply", "--expect-digest", plan["plan_digest"], "-y", "--json")
        assert out["summary"]["items_touched"] == 1 and not out["errors"], out
        check(target, inode)

    def permanent_receipt(operation, target):
        start, finish = map(json.loads, journal.read_bytes().splitlines()[-2:])
        assert (start["phase"], start["op"], start["action"], start["target"]) == (
            "attempt", operation, "shred", str(target))
        assert finish["phase"] == "result" and finish["status"] == "ok" and finish["id"] == start["id"]
        assert start["id"] not in completed
        completed.add(start["id"])

    # A same-size replacement below the selected directory leaves the root
    # identity intact. The old confirmation must not admit the replacement.
    purge, _ = prepare(".Trash/purge")
    session = Session(cli, home, arguments=["tui"])
    session.environment = dict(env, TERM="xterm-256color")
    with session as s:
        s.wait_for_screen("Caches")
        s.send(b"0")
        s.wait_for_screen("Selected 1/1")
        s.send(b"a")
        s.wait_for_screen("Review selection", "Irreversible", str(purge), "Type ")
        confirm(s, permanent=True, omit_size=True)
        s.wait_for_screen("Confirmation mismatch", "Selected 1/1")
        assert (purge / "payload").read_bytes() == data and not journal.exists()
        s.send(b"a")
        s.wait_for_screen("Review selection", "Irreversible", str(purge), "Type ")
        (purge / "payload").rename(home / "old-payload")
        (purge / "payload").write_bytes(data)
        confirm(s, permanent=True)
        s.wait_for_screen("Plan changed. Nothing deleted.")
        assert (purge / "payload").read_bytes() == data and not journal.exists()
        s.quit(expected_status=1)

    cache, _ = prepare("Library/Caches/pip")
    # A PTY avoids the independent automation-only digest requirement.
    for args in (["clean", "caches", "--apply"], ["tui"]):
        session = Session(cli, home, arguments=[*args, "--root="])
        session.environment = dict(env, TERM="xterm-256color")
        with session as s:
            s.wait_for("root must not be empty")
            assert s.process.wait(timeout=10) == 2
        assert (cache / "payload").read_bytes() == data and not journal.exists()
    permanent = run("clean", "caches", "--shred", "--json")["plan_digest"]
    assert permanent != run("clean", "caches", "--json")["plan_digest"]
    for key, target, operation in ((b"2", cache, "caches"), (b"0", purge, "trash-empty")):
        session = Session(cli, home, arguments=["tui"])
        session.environment = dict(env, TERM="xterm-256color")
        with session as s:
            s.wait_for_screen("Caches")
            s.send(key)
            s.wait_for_screen("Selected 1/1")
            if key == b"2":
                s.send(b"s")
                s.wait_for_screen("PERMANENT")
            s.send(b"a")
            s.wait_for_screen("Review selection", "Irreversible", str(target), "Type ")
            if key == b"2":
                s.wait_for_screen(permanent)
            confirm(s, permanent=True)
            s.wait_for_screen("1 item(s) permanently deleted.")
            s.quit()
        assert not target.exists() and not (trash / target.name).exists()
        permanent_receipt(operation, target)
    assert (home / "old-payload").read_bytes() == data

    apply("Library/Caches/Yarn", "clean", "caches", "--root=")
    apply("Library/Caches/pnpm/v10/metadata", "free", "1")

    def uv_cache():
        uv, inode = prepare(".cache/uv")
        (uv / "CACHEDIR.TAG").write_text("Signature: 8a477f597d28d172789f06886806bc55\n")
        (uv / "sdists-v9").mkdir()
        (uv / "sdists-v9/.git").touch()
        return uv, inode

    def apply_caches(digest, expected):
        return run("clean", "caches", "--apply", "--expect-digest", digest, "-y", "--json", expected=expected)

    uv, _ = uv_cache()
    lock = uv / ".lock"
    before = journal.read_bytes()
    preview = run("clean", "caches", "--json")
    assert [row["path"] for row in preview["findings"]] == [str(uv)]
    assert not os.path.lexists(lock)
    # Same layout and bytes, different cache identity. Refuse before
    # touching the lock in either tree or opening a journal attempt.
    uv.rename(home / "old-uv")
    uv, inode = uv_cache()
    stale = apply_caches(preview["plan_digest"], 1)
    assert "plan drifted" in stale["errors"][0], stale
    assert not os.path.lexists(lock) and not os.path.lexists(home / "old-uv/.lock")
    digest = run("clean", "caches", "--json")["plan_digest"]
    outside = home / "unexpected-lock"
    lock.symlink_to(outside)
    assert apply_caches(digest, 1)["errors"]
    assert lock.is_symlink() and not os.path.lexists(outside)
    assert uv.stat().st_ino == inode and journal.read_bytes() == before
    lock.unlink()
    # Neither an untagged root nor a nameless wheel lock inherits the
    # shared-mode exception. Rejection must happen before journaling.
    (uv / "sdists-v9").rename(home / "sdists-v9")
    (uv / "CACHEDIR.TAG").rename(home / "CACHEDIR.TAG")
    lock.write_bytes(b"unexpected")
    assert run("clean", "caches", "--json", expected=1)["errors"]
    assert journal.read_bytes() == before
    lock.unlink()
    (home / "sdists-v9").rename(uv / "sdists-v9")
    (home / "CACHEDIR.TAG").rename(uv / "CACHEDIR.TAG")
    parity = runpy.run_path(str(ROOT / "scripts/tests/blood-plan-parity.py"))
    wheel, nested, archive = parity["uv_wheel_layout"](uv)
    link_text = os.readlink(wheel)
    contents = (archive / "module.py").read_bytes()
    bare = nested.with_name(".lock")
    nested.rename(bare)
    assert run("clean", "caches", "--json", expected=1)["errors"]
    assert journal.read_bytes() == before
    bare.rename(nested)
    digest = run("clean", "caches", "--json")["plan_digest"]
    # Keep the reviewed path and layout while invalidating the permission
    # exception. Neither lock may reach the journal with arbitrary content.
    for invalid in (lock, nested):
        invalid.write_bytes(b"unexpected")
        assert apply_caches(digest, 1)["errors"] and journal.read_bytes() == before
        assert invalid.read_bytes() == b"unexpected" and uv.stat().st_ino == inode
        invalid.write_bytes(b"")
    # Retarget only the link. The unchanged archive and byte count cannot
    # authorize a move when the link now leaves the reviewed root.
    escaped = uv.parent / archive.relative_to(uv)
    escaped.mkdir(parents=True)
    (escaped / "keep").write_bytes(data)
    wheel.unlink()
    wheel.symlink_to("../" + link_text)
    assert apply_caches(digest, 1)["errors"] and journal.read_bytes() == before
    assert os.readlink(wheel) == "../" + link_text and (escaped / "keep").read_bytes() == data
    wheel.unlink()
    wheel.symlink_to(link_text)
    link_ino = wheel.lstat().st_ino
    with lock.open("rb") as held:
        fcntl.flock(held, fcntl.LOCK_SH | fcntl.LOCK_NB)
        digest = run("clean", "caches", "--json")["plan_digest"]
        denied = apply_caches(digest, 1)
        assert denied["summary"]["items_touched"] == 0 and denied["results"][0]["status"] == "error", denied
        check(uv, inode, error="uv is using its cache")
        assert lock.stat().st_ino == os.fstat(held.fileno()).st_ino
        fcntl.flock(held, fcntl.LOCK_UN)
    moved = apply_caches(digest, 0)
    assert moved["summary"]["items_touched"] == 1 and not moved["errors"], moved
    check(uv, inode)
    assert (trash / "uv/sdists-v9/.git").read_bytes() == b""
    moved_wheel = trash / "uv" / wheel.relative_to(uv)
    assert moved_wheel.lstat().st_ino == link_ino and os.readlink(moved_wheel) == link_text
    assert (escaped / "keep").read_bytes() == data
    assert (trash / "uv" / archive.relative_to(uv) / "module.py").read_bytes() == contents
    for prior in (lock, nested):
        info = (trash / "uv" / prior.relative_to(uv)).lstat()
        assert info.st_size == 0 and info.st_mode & 0o777 == 0o666

    # The fixture sink never replaces an existing receipt. Make room for
    # a second cache, this time without a pre-existing lock file.
    (trash / "uv").rename(trash / "uv-after-release")
    uv, inode = uv_cache()
    digest = run("clean", "caches", "--json")["plan_digest"]
    assert not os.path.lexists(lock)
    moved = apply_caches(digest, 0)
    assert moved["summary"]["items_touched"] == 1 and not moved["errors"], moved
    check(uv, inode)
    created = trash / "uv/.lock"
    assert created.is_file() and not created.is_symlink() and created.stat().st_size == 0

    gradle = home / ".gradle"
    caches, dists = gradle / "caches", gradle / "wrapper/dists"
    for folder in (caches / "modules-2", dists / "gradle-9.8.1-bin"):
        folder.mkdir(parents=True)
        (folder / "download").write_bytes(data)
    properties = gradle / "gradle.properties"
    properties.write_bytes(b"org.gradle.parallel=true\n")
    original = properties.stat()
    cache_ino, dists_ino = caches.stat().st_ino, dists.stat().st_ino
    plan = run("clean", "caches", "--json")
    paths = [str(caches), str(dists)]
    assert [row["path"] for row in plan["findings"]] == paths, plan
    before = journal.read_bytes()
    # A process starting a program, exiting or switching user, as ps does,
    # gives no answer for a moment. None of these is Gradle. The loop reads
    # a pipe between rounds, so it ends by itself once this side closes it.
    churn = "while read -r round; do /bin/ps -o pid= -p $$; /usr/bin/true; (exec /bin/sleep 0); done"
    with subprocess.Popen(["/bin/sh", "-c", churn], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                          cwd=home, env=env) as busy:
        busy.stdin.write(b"go\n" * 3000)
        busy.stdin.flush()
        for _ in range(40):
            again = run("clean", "caches", "--json")
            assert again["plan_digest"] == plan["plan_digest"] and not again["errors"], again
        assert busy.poll() is None, "the short-lived processes ended before the previews"
        busy.kill()
    # Simulate daemon argv only, with a pipe keeping the child alive
    # between the idle preview and the attempted dispatch.
    with subprocess.Popen(["/usr/bin/python3", "-B", "-I", "-S", "-",
                           "org.gradle.launcher.daemon.bootstrap.GradleDaemon"],
                          stdin=subprocess.PIPE, cwd=home, env=env) as daemon:
        denied = apply_caches(plan["plan_digest"], 1)
        assert daemon.poll() is None and denied["errors"] and not denied.get("applied"), denied
        assert journal.read_bytes() == before
        assert caches.stat().st_ino == cache_ino and dists.stat().st_ino == dists_ino
        assert not (trash / "caches").exists() and not (trash / "dists").exists()
        daemon.communicate(b"", timeout=10)
    moved = apply_caches(plan["plan_digest"], 0)
    assert moved["summary"]["items_touched"] == 2 and not moved["errors"], moved
    assert [item["path"] for item in moved["results"] if item["status"] == "ok"] == paths
    check(caches, cache_ino, payload="modules-2/download", remaining=1)
    check(dists, dists_ino, payload="gradle-9.8.1-bin/download")
    assert properties.read_bytes() == b"org.gradle.parallel=true\n"
    assert properties.stat().st_ino == original.st_ino and properties.stat().st_mtime_ns == original.st_mtime_ns

    def mcp(name, *roots, failed=False, **arguments):
        frame = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name=name, arguments=arguments))
        reply = run("mcp", "--allow-apply", "--structured-only", *roots, request=json.dumps(frame).encode() + b"\n")
        assert reply["result"]["isError"] == failed, reply
        if failed and "structuredContent" not in reply["result"]:
            return reply["result"]["content"][0]["text"]
        return reply["result"]["structuredContent"]

    target, inode = prepare(".cache/gh")
    flags = ("--root=", "--root", str(home / "bin"))
    plan = mcp("plan", *flags, operation="caches")
    assert plan["eligible_for_mcp_apply"], plan
    assert [row["path"] for row in plan["findings"]] == [str(target)]
    out = mcp("apply", *flags, operation="caches", plan_digest=plan["plan_digest"], approved_by_user=True, dry_run=False)
    assert out["applied"] and out["summary"]["items_touched"] == 1 and not out["errors"], out
    check(target, inode)

    installer = home / "Downloads/old.dmg"
    installer.parent.mkdir()
    installer.write_bytes(data)
    os.utime(installer, (1577836800, 1577836800))
    inode = installer.stat().st_ino
    plan = run("clean", "installers", "--json")
    out = run("clean", "installers", "--apply", "-y", "--expect-digest", plan["plan_digest"], "--json")
    assert out["summary"]["items_touched"] == 1 and not out["errors"], out
    check(installer, inode)
    apply(".claude/cache", "clean", "agents")
    agent, identity = prepare(".pi/web-search-cache")
    digest = run("clean", "agents", "--json")["plan_digest"]
    session = Session(cli, home, arguments=["tui"])
    session.environment = dict(env, TERM="xterm-256color")
    with session as s:
        s.wait_for_screen("Caches")
        s.send(b"a")
        s.wait_for_screen("Selected 1/1", str(agent))
        s.send(b"s")
        s.wait_for_screen("Agent data can only be moved to Trash.")
        s.send(b"a")
        s.wait_for_screen("Review selection", "move to Trash", digest, "Type ")
        confirm(s)
        s.wait_for_screen("1 item(s) moved to Trash.")
        s.quit()
    check(agent, identity)
    apply("Library/Developer/Xcode/iOS DeviceSupport/Device 19", "clean", "xcode")

    root = home / "Library/Developer/Toolchains"
    old, active, managed = [root / f"swift-{version}-RELEASE.xctoolchain" for version in ("6.0", "6.4", "6.1")]
    identities = {}
    for directory in (old, active, managed):
        directory.mkdir(parents=True)
        (directory / "compiler").write_bytes(data)
        identities[directory] = directory.stat().st_ino
    latest = root / "swift-latest.xctoolchain"
    latest.symlink_to(active.name)
    config = home / ".swiftly/config.json"
    config.parent.mkdir()
    settings = json.dumps(dict(inUse=None, installedToolchains=["6.1.0"]))
    config.write_text(settings)
    # A shared regular file still withholds permanent approval, even when
    # an ordinary symlink is present in the bundle too.
    (old / "swiftc").symlink_to("compiler")
    before = journal.read_bytes()
    linked = run("clean", "toolchains", "--shred", "--json")
    assert linked["plan_digest"] and journal.read_bytes() == before
    os.link(old / "compiler", home / "shared-compiler")
    refused = run("clean", "toolchains", "--shred", "--json", expected=1)
    assert refused["errors"] and "plan_digest" not in refused and journal.read_bytes() == before, refused
    plan = run("clean", "toolchains", "--json")
    assert [(row["path"], row["action"]["type"]) for row in plan["findings"]] == [
        (str(old), "trash"), (str(managed), "none"),
    ], plan
    args = ("clean", "toolchains", "--apply", "-y", "--json", "--expect-digest")
    before = journal.read_bytes()
    latest.unlink()
    latest.symlink_to(old.name)
    denied = run(*args, plan["plan_digest"], expected=1)
    assert "plan drifted" in denied["errors"][0] and journal.read_bytes() == before, denied
    assert os.readlink(latest) == old.name and config.read_text() == settings
    for directory, identity in identities.items():
        assert directory.stat().st_ino == identity and (directory / "compiler").read_bytes() == data
        assert not (trash / directory.name).exists()

    latest.unlink()
    latest.symlink_to(active.name)
    restored = run("clean", "toolchains", "--json")
    moved = run(*args, restored["plan_digest"])
    assert moved["summary"]["items_touched"] == 1 and not moved["errors"], moved
    assert [(row["path"], row["status"]) for row in moved["results"]] == [(str(old), "ok")], moved
    check(old, identities[old], payload="compiler")
    assert os.readlink(trash / old.name / "swiftc") == "compiler"
    assert (home / "shared-compiler").read_bytes() == data
    assert os.readlink(latest) == active.name and config.read_text() == settings
    for directory in (active, managed):
        assert directory.stat().st_ino == identities[directory] and (directory / "compiler").read_bytes() == data
        assert not (trash / directory.name).exists()

    target, inode = prepare("Library/Caches/pip")
    session = Session(cli, home, arguments=["tui"])
    session.environment = dict(env, TERM="xterm-256color")
    with session as s:
        s.wait_for_screen("Caches")
        s.send(b"2")
        s.wait_for_screen("Selected 1/1")
        s.send(b"a")
        s.wait_for_screen("Review selection", "SHA-256", str(target), "Type ")
        confirm(s)
        s.wait_for_screen("1 item(s) moved to Trash.")
        s.quit()
    check(target, inode)

    pair = [prepare("Library/Caches/go-build"), prepare("Library/Caches/CocoaPods")]
    selected = run("clean", "caches", "--json")["findings"]
    total = sum(row["size_bytes"] for row in selected)
    assert len(selected) == 2 and total > 0
    hold = home / "hold"
    hold.touch()
    session = Session(cli, home, arguments=["tui"])
    session.environment = dict(env, TERM="xterm-256color")
    with session as s:
        s.wait_for_screen("Caches")
        s.send(b"1")
        s.wait_for_screen("v report")
        s.send(b"2")
        s.wait_for_screen("Selected 2/2")
        s.send(b"a")
        s.wait_for_screen("Review selection")
        s.send(b"G")
        s.wait_for_screen("Type ")
        confirm(s)
        s.wait_for_screen("x stop after this item")
        progress = "\n".join(render_screen(s.output, s.rows, s.columns))
        assert f"0 of 2 · 0 B of {round(total / 1024)} KB" in progress, progress
        assert "s elapsed" in progress and "~/Library/Caches/" in progress, progress
        until = time.monotonic() + 5
        while all(path.exists() for path, _ in pair) and time.monotonic() < until:
            time.sleep(0.01)
        (first, identity), = [item for item in pair if not item[0].exists()]
        (second, saved), = [item for item in pair if item[0].exists()]
        assert (trash / first.name).stat().st_ino == identity
        s.send(b"x")
        s.wait_for_screen("Stopping after the current item")
        hold.rename(home / "released")
        s.wait_for_screen("Stopped by you: 1 done, 1 not attempted.")
        # A clean stop permits a new review but never resumes the old batch.
        s.send(b"r")
        s.wait_for_screen("Selected 1/1")
        s.send(b"a")
        s.wait_for_screen("Review selection", str(second), "Type ")
        s.send(b"\x1b")
        s.wait_for_screen("Selected 1/1")
        s.send(b"b")
        s.wait_for_screen("v report")
        s.quit(expected_status=1)
    check(first, identity)
    assert second.stat().st_ino == saved and (second / "payload").read_bytes() == data
    second.rename(home / "untouched")

    # Reuse the dated standalone checkout from the Rust comparison.
    common = runpy.run_path(str(ROOT / "scripts/tests/blood-parity.py"))
    common["seed"](home, "tagged")
    repo = home / "example"
    # A review of the named checkout cannot be replayed with a second,
    # empty flag. Reject before journal admission even with explicit consent.
    scope = ("purge", "--root", str(repo), "--json")
    original = run(*scope)
    assert [row["path"] for row in original["findings"]] == [str(repo / "cache")]
    before = journal.read_bytes()
    refused = run(*scope, "--root=", "--apply", "-y", "--expect-digest", original["plan_digest"], expected=1)
    assert not refused["findings"] and "plan drifted" in refused["errors"][0]
    reviewed = mcp("plan", "--root", str(repo), operation="purge")
    assert reviewed["plan_digest"] == original["plan_digest"]
    refusal = mcp("apply", "--root=", "--root", str(repo), failed=True, operation="purge",
                  approved_by_user=True, dry_run=False, plan_digest=reviewed["plan_digest"])
    assert "plan drifted" in refusal
    assert journal.read_bytes() == before and (repo / "cache").is_dir()
    (repo / "cache").rename(home / "tagged-cache")
    (repo / "package.json").write_text("{}")
    (repo / "package-lock.json").write_text("{}")
    (repo / "Cargo.toml").write_text("[workspace]\n")
    apply("example/node_modules", "clean", "node-modules", "--root", str(repo))
    apply("example/target", "purge", "--root", str(repo))

    # Rebuilt output contains a link to the checkout metadata. The CLI
    # must remove the reviewed output and leave that directory intact.
    git_head = repo / ".git/HEAD"
    head = git_head.read_bytes()
    for leaf, category in (("node_modules", "node-modules"), ("target", "artifacts"), ("cache", "artifacts")):
        if leaf == "cache":
            target = (home / "tagged-cache").rename(repo / leaf)
        else:
            target, _ = prepare(f"example/{leaf}")
        (target / "bin").mkdir()
        (target / "bin/link").symlink_to(repo / ".git")
        args = ("clean", category, "--root", str(repo), "--shred", "--json")
        plan = run(*args)
        assert [row["path"] for row in plan["findings"]] == [str(target)], plan
        result = run(*args, "--apply", "--expect-digest", plan["plan_digest"], "--yolo")
        assert result["summary"]["items_touched"] == 1 and not result["errors"], result
        assert not target.exists() and git_head.read_bytes() == head
        permanent_receipt(category, target)
    for leaf in ("node_modules", "target"):
        assert (trash / leaf / "payload").read_bytes() == data

    def attempt():
        digest = run("clean", "caches", "--json")["plan_digest"]
        return run("clean", "caches", "--apply", "--expect-digest", digest, "-y", "--json", expected=1)

    target, inode = prepare("Library/Caches/mise")
    unknown = attempt()
    assert not target.exists() and (trash / target.name).stat().st_ino == inode
    assert unknown["results"][0]["status"] == "unknown" and unknown["summary"]["items_touched"] == 0
    pending = journal.read_bytes()
    assert len(pending.splitlines()) == 2 * len(completed) + 1
    last = json.loads(pending.splitlines()[-1])
    assert last["phase"] == "attempt" and last["target"] == str(target) and last["id"] not in completed
    target, inode = prepare("Library/Caches/typescript")
    refused = attempt()
    assert "previous apply outcome unknown" in refused["errors"][0], refused
    assert refused["results"][0]["status"] == "not_attempted"
    assert target.stat().st_ino == inode and journal.read_bytes() == pending
    digest = mcp("plan", operation="caches")["plan_digest"]
    for _ in range(2):
        blocked = mcp("apply", failed=True, operation="caches", plan_digest=digest,
                      approved_by_user=True, dry_run=False)
        assert not blocked["applied"] and blocked["results"][0]["status"] == "not_attempted"
        assert "previous apply outcome unknown" in blocked["errors"][0]
        assert target.stat().st_ino == inode and journal.read_bytes() == pending
    target.rename(home / "blocked-typescript")
    uv, inode = uv_cache()
    refused = attempt()
    assert "previous apply outcome unknown" in refused["errors"][0], refused
    assert refused["results"][0]["status"] == "not_attempted"
    assert uv.stat().st_ino == inode and (uv / "payload").read_bytes() == data
    assert not os.path.lexists(uv / ".lock") and journal.read_bytes() == pending


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        raise SystemExit("Requires macOS and enabled assertions")
    with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="devtrim-fixture-") as directory, \
            tempfile.TemporaryDirectory(prefix="devtrim-build-") as workspace:
        home = Path(directory)
        exercise(build(home, Path(workspace), prepare=lambda work: prepare_terminal(work, home)), home)
    print("Blood guarded CLI, MCP, TUI, stop and lost receipt controls passed")
