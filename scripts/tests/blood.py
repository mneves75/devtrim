"""Black-box checks of the Blood CLI with a throwaway home and no user configuration."""

import base64
import fcntl
import hashlib
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import tempfile
import time


def exercise(binary, home, external):
    # Host Docker and package managers vary across machines. Introduce
    # owner tools only in the cases that are explicitly checking them.
    tools = home / "tools"
    tools.mkdir(mode=0o700)
    env = {
        "HOME": str(home),
        "XDG_STATE_HOME": str(home / ".state"),
        "LANG": "C",
        "PATH": str(tools),
    }

    def run(*args, code=0, data=b""):
        result = subprocess.run(
            [binary, *args], cwd=home, env=env, input=data,
            capture_output=True, timeout=20, check=False,
        )
        if result.returncode != code:
            raise AssertionError((args, result.returncode, result.stdout[-1024:], result.stderr[:512]))
        return result.stdout

    def report(*args, code=0):
        out = run(*args, "--json", code=code)
        assert out.endswith(b"\n") and out.count(b"\n") == 1, out[:512]
        value = json.loads(out)
        assert bool(value["errors"]) == bool(code), value
        return value

    # Prompt flags never imply apply. A link followed by .. must not
    # silently broaden the scope to the link's lexical parent.
    assert report("purge", "--yolo") == report("purge")
    assert report("clean", "caches", "--yes") == report("clean", "caches")
    assert report("scan", "--root", "tools/..") == report("scan", "--root", ".")
    (home / "plain").touch()
    assert report("analyze", "plain", code=1)["errors"] == ["not a directory: plain"]
    (home / "linked").symlink_to(tools)
    assert not report("scan", "--root", "linked/..", code=2)["applied"]
    (home / "linked").unlink()

    # Start with a measurable, empty profile. Host package managers must not
    # influence this fixture. Both the lock and the snapshot stay inside it.
    empty = home / "empty"
    empty.mkdir(mode=0o700)
    state = home / "record/devtrim"
    history = state / "snapshots.jsonl"
    original = env
    env = dict(original, PATH=str(empty), XDG_STATE_HOME=str(state.parent))
    assert report("growth")["sample_count"] == 0 and not state.exists()
    first = report("growth", "--record")
    assert first["recorded"] and first["sample_count"] == 1
    assert history.stat().st_mode & 0o777 == 0o600
    assert json.loads(history.read_text()) == first["current"]
    assert (state / "snapshots.lock").stat().st_mode & 0o777 == 0o600
    writers = [subprocess.Popen([binary, "growth", "--record", "--json"], cwd=home,
                                env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
               for _ in range(3)]
    counts = []
    for process in writers:
        out, err = process.communicate(timeout=20)
        assert process.returncode == 0 and json.loads(out)["recorded"], (out, err)
        counts.append(json.loads(out)["sample_count"])
    assert sorted(counts) == [2, 3, 4], counts
    assert report("growth")["sample_count"] == 4
    # Keep a unique nearest prior sample, even when the latest record
    # becomes eligible between the two reads at a second boundary.
    week = first["current"]["ts"] - 7 * 86400
    history.write_text("".join(json.dumps(dict(first["current"], ts=week - 719 + i)) + "\n" for i in range(720)))
    recorded = report("growth", "--record")
    kept = [json.loads(line) for line in history.read_text().splitlines()]
    assert len(kept) == 720 and kept[0]["ts"] == week - 718 and kept[-1] == recorded["current"]
    assert not (state / ".snapshots.tmp").exists()
    saved = history.read_bytes()
    baseline_read = report("growth")
    with (state / "snapshots.lock").open("rb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        refused = report("growth", "--record", code=1)
        assert not refused["recorded"] and refused["sample_count"] == baseline_read["sample_count"] == 720
        assert refused["baseline_ts"] == baseline_read["baseline_ts"] == week
        assert history.read_bytes() == saved
    staging = state / ".snapshots.tmp"
    staging.write_bytes(b"unfinished")
    staging.chmod(0o640)
    assert not report("growth", "--record", code=1)["recorded"]
    assert history.read_bytes() == saved and staging.read_bytes() == b"unfinished"
    staging.chmod(0o600)
    assert report("growth", "--record")["recorded"] and not staging.exists()
    saved = history.read_bytes()
    history.write_bytes(saved + b"{bad}\n")
    assert not report("growth", "--record", code=1)["recorded"]
    assert history.read_bytes() == saved + b"{bad}\n"
    history.write_bytes(saved)
    if sys.platform == "darwin":
        acl = "group:everyone deny read,file_inherit,only_inherit"
        subprocess.run(["/bin/chmod", "+a", acl, state], check=True)
        try:
            refused = report("growth", "--record", code=1)
            assert not refused["recorded"] and ".snapshots.tmp back" in str(refused["errors"])
            assert history.read_bytes() == saved
        finally:
            subprocess.run(["/bin/chmod", "-N", state], check=True)
    # A link at any of the three leaves must never redirect a state write.
    for leaf in ("snapshots.jsonl", "snapshots.lock", ".snapshots.tmp"):
        for hard in (False, True):
            fixture = home / f"unsafe-{leaf}-{hard}"
            (fixture / "devtrim").mkdir(parents=True, mode=0o700)
            alias = fixture / "devtrim" / leaf
            if hard:
                os.link(history, alias)
            else:
                alias.symlink_to(history)
            env["XDG_STATE_HOME"] = str(fixture)
            assert not report("growth", "--record", code=1)["recorded"]
            assert history.read_bytes() == saved
    alias_dir = home / "redirect"
    alias_dir.symlink_to(state.parent)
    env["XDG_STATE_HOME"] = str(alias_dir)
    assert not report("growth", "--record", code=1)["recorded"]
    assert history.read_bytes() == saved
    # A late veto leaves the last complete snapshot intact, even if the
    # inventory can still measure the file.
    env["XDG_STATE_HOME"] = str(home / "measured")
    cache = home / ".cache/gh"
    cache.mkdir(parents=True)
    data = cache / "artifact"
    data.write_bytes(os.urandom(8192))
    assert "devtrim purge --root …" in run("scan", "--root=").decode()
    saved_report = report("growth", "--record")
    assert saved_report["recorded"] and saved_report["current"]["categories"]["caches"] == data.stat().st_blocks * 512
    measured = home / "measured/devtrim/snapshots.jsonl"
    sample = measured.read_bytes()
    (cache / "DISK_SPACE_KEEP").touch()
    withheld = report("growth", "--record", code=1)
    assert not withheld["recorded"] and "caches" not in withheld["current"]["categories"]
    assert measured.read_bytes() == sample
    cache.rename(home / "held-cache")
    env = original

    projects = home / "dev"
    project = projects / "workspace"
    build = project / "target"
    build.mkdir(parents=True)
    artifact = build / "name\n\x1b[31m"
    artifact.write_bytes(os.urandom(16384))
    os.link(artifact, build / "second")
    outside = home / "private"
    outside.mkdir()
    (outside / "unrelated").write_bytes(os.urandom(65536))
    (project / "link").symlink_to(outside)
    (project / "cycle").symlink_to(project)
    size = artifact.stat().st_blocks * 512
    entries = report("analyze", build)["findings"]
    assert [row["path"] for row in entries] == [str(artifact), str(build / "second")]
    # Each immediate child has an independent hard-link budget, as in 0.28.0.
    assert [row["size_bytes"] for row in entries] == [size, size]
    assert all(row["action"] == {"type": "info"} for row in entries)
    assert not report("analyze", project / "link", code=1)["findings"]
    assert not report("analyze", project / "cycle" / "target", code=1)["findings"]
    ranked = report("largest", "--root", project, "--root", projects, "--top=2")
    assert [r["path"] for r in ranked["findings"]] == [str(project), str(build)]
    assert [r["size_bytes"] for r in ranked["findings"]] == [size, size]
    assert not ranked["applied"]

    mapped = home / "map"
    mapped.mkdir()
    name = '<img src=x onerror="bad"> & report'
    (mapped / name).write_bytes(os.urandom(8192))
    if sys.platform == "darwin":
        mounts = subprocess.check_output(["/sbin/mount"], text=True, timeout=10)
        for parent in external.parents:
            if any(f" on {parent} (" in line and "noowners" in line.split(" (")[-1]
                   for line in mounts.splitlines()):
                blocked = external / "unprotected.html"
                refused = report("dashboard", mapped, "--output", blocked, code=1)
                assert "ownership" in refused["errors"][0] and not blocked.exists()
                break
    snapshot = home / "report.html"
    view = report("dashboard", mapped, "--output", snapshot, "--no-open")
    assert view["schema_version"] == 1 and view["output_file"] == str(snapshot)
    assert view["inventory"]["children"][0]["path"] == str(mapped / name)
    assert view["inventory"]["bytes"] == (mapped / name).stat().st_blocks * 512
    assert view["coverage"]["retained_nodes"] == 2 and not view["coverage"]["partial"]
    assert snapshot.stat().st_mode & 0o777 == 0o600
    page = snapshot.read_text()
    assert "<img" not in page and r"\u003cimg" in page and r"\u0026 report" in page
    assert "default-src 'none'" in page and "unsafe-inline" not in page
    embedded = page.split('<script id="snapshot" type="application/json">')[1].split("</script>")[0]
    assert json.loads(embedded)["inventory"][3][0] == [name, "f", view["inventory"]["bytes"]]
    assert page.count("<script") == page.count("</script>") == 2
    for tag in ("style", "script"):
        assert page.count(f"<{tag}>") == 1
        body = page.split(f"<{tag}>")[1].split(f"</{tag}>")[0]
        digest = base64.b64encode(hashlib.sha256(body.encode()).digest()).decode()
        assert f"{tag}-src 'sha256-{digest}'" in page
    # More detailed nodes must not duplicate hard links, follow the link
    # out of the tree, or drop bytes after the display depth is reached.
    deep = mapped / "a/b/c/d/e/f/g"
    deep.mkdir(parents=True)
    (deep / "data").write_bytes(os.urandom(8192))
    (mapped / "alias").symlink_to(outside)
    os.link(mapped / name, mapped / "second")
    detail = report("dashboard", mapped, "--output", home / "detail.html", "--no-open")
    assert detail["coverage"]["summarized_entries"] == 2
    assert detail["inventory"]["bytes"] == view["inventory"]["bytes"] + (deep / "data").stat().st_blocks * 512 + (mapped / "alias").lstat().st_blocks * 512
    assert next(n for n in detail["inventory"]["children"] if n["name"] == "alias")["children"] == []
    report("dashboard", project, "--output", snapshot, code=1)
    assert snapshot.read_text() == page
    report("dashboard", mapped, "--output", project / "link" / "redirect.html", code=1)
    assert not (outside / "redirect.html").exists()
    report("dashboard", mapped, "--output", home / "unexpected.sh", code=2)

    tasks = report("optimize", "--task=fonts", "--task", "quicklook", "--task", "fonts")
    assert [row["label"] for row in tasks["findings"]] == ["user font caches", "QuickLook thumbnail cache"]
    assert not tasks["applied"] and [row["action"] for row in tasks["findings"]] == [
        {"type": "command", "program": "atsutil", "args": ["databases", "-removeUser"]},
        {"type": "command", "program": "qlmanage", "args": ["-r", "cache"]},
    ]
    assert not report("optimize", "--task=fonts", "--task=arbitrary", code=1)["findings"]
    assert b"--allow-apply" in run("mcp", "--help")
    assert b"--expect-digest" in run("--help")
    missing = report("--apply", "optimize", code=1)
    assert not missing["findings"] and "explicit --task" in missing["errors"][0]
    prompted = report("optimize", "--task=fonts", "--apply", code=1)
    assert not prompted["applied"] and prompted["findings"] == tasks["findings"][:1]
    assert "non-interactive" in prompted["errors"][0]
    # Neither confirmation mode can authorize maintenance outside the account
    # home. A second veto keeps the journal inaccessible even if that check regresses.
    env = dict(original, XDG_STATE_HOME=str(external))
    for confirm in ("-y", "--yes", "--yolo"):
        denied = report(confirm, "--apply", "optimize", "--task=fonts", code=1)
        assert not denied["applied"] and denied["findings"] == prompted["findings"]
        assert "account's home directory" in denied["errors"][0]
    env = original

    cloud = home / "Library/Mobile Documents/com~apple~CloudDocs"
    cloud.mkdir(parents=True)
    with (cloud / "sparse").open("wb") as stream:
        stream.truncate(100 * 1024**2)
    (cloud / "alias").symlink_to(cloud / "sparse")
    cloud_report = report("icloud")["findings"]
    assert [(r["path"], r["size_bytes"]) for r in cloud_report] == [
        (str(cloud / "sparse"), 100 * 1024**2)
    ]

    disk = report("disk", "--warn-below", "1.25GiB")
    assert disk["warn_below_bytes"] == 5 * 1024**3 // 4
    assert 0 <= disk["available_bytes"] <= disk["total_bytes"]
    assert disk["below"] == (disk["available_bytes"] < disk["warn_below_bytes"])
    report("disk", "--warn-below", "18446744073709551616", code=2)

    journal = home / ".state/devtrim/journal.jsonl"
    assert not report("history")["entries"] and not journal.parent.exists()
    # An unverified daemon keeps the forecast partial even when a project
    # root was fully measured. Nothing on the temporary PATH may run.
    (empty / "docker").touch()
    env = dict(original, PATH=str(empty))
    initial = report("growth", code=1)
    assert any("Category forecast unavailable" in error for error in initial["errors"])
    assert initial["sample_count"] == 0 and initial["baseline_ts"] is None
    assert initial["daily_burn_bytes"] is None and not journal.parent.exists()
    assert not report("growth", "--record", code=1)["recorded"] and not journal.parent.exists()
    journal.parent.mkdir(parents=True)
    snapshots = journal.with_name("snapshots.jsonl")
    now = int(time.time())
    baseline = now - 2 * 86400
    capacity = disk["total_bytes"]
    samples = [dict(ts=ts, free_bytes=capacity, total_bytes=capacity, categories={"caches": 1234})
               for ts in (now + 86400, baseline, now - 86400)]
    rows = "".join(json.dumps(sample) + "\n" for sample in samples)
    snapshots.write_text(rows)
    snapshots.chmod(0o600)
    trend = report("growth", "--since", "2", code=1)
    assert trend["baseline_ts"] == baseline and trend["since_days"] == 2 and not trend["recorded"]
    assert trend["free_delta_bytes"] == trend["current"]["free_bytes"] - capacity
    assert trend["daily_burn_bytes"] > 0
    assert snapshots.read_text() == rows
    snapshots.write_text(json.dumps(dict(samples[0], ts=now - 60)))
    recent = report("growth", code=1)
    assert recent["baseline_ts"] == now - 60 and recent["free_delta_bytes"] is not None
    assert recent["daily_burn_bytes"] is None and recent["days_until_full"] is None
    snapshots.write_text(rows + "{bad}\n")
    invalid = report("growth", code=1)
    assert invalid["baseline_ts"] is None and invalid["days_until_full"] is None
    linked = snapshots.rename(journal.parent / "other-snapshots")
    linked.write_text(rows)
    snapshots.symlink_to(linked)
    assert report("growth", code=1)["baseline_ts"] is None
    report("growth", "--since=4294967296", code=2)
    env = original

    trash = home / ".Trash"
    trash.mkdir(mode=0o700)
    item = trash / "example"
    item.mkdir()
    (item / "value").write_bytes(os.urandom(8192))
    os.link(item / "value", item / "other")
    preview = report("trash-empty")
    assert not report("trash-empty", "--only-devtrim")["findings"]
    assert not preview["applied"] and len(preview["findings"]) == 1
    row = preview["findings"][0]
    assert row["path"] == str(item) and row["action"] == {"type": "shred"}
    assert row["danger"] == 9 and row["frees_at_least_bytes"] == 0
    assert row["size_bytes"] == (item / "value").stat().st_blocks * 512
    (trash / "alias").symlink_to(outside)
    (trash / ".git").mkdir()
    incomplete = trash / "incomplete"
    incomplete.mkdir()
    (incomplete / "alias").symlink_to(item)
    partial_trash = report("trash-empty", code=1)
    assert partial_trash["findings"] == [row] and len(partial_trash["errors"]) == 3
    trash.chmod(0o755)
    assert not report("trash-empty", code=1)["findings"]
    trash.chmod(0o700)

    attempt = dict(id="ce-01", ts=1, phase="attempt", op="artifacts",
                   action="trash", target=str(artifact), size_bytes=size)
    outcome = dict(attempt, ts=2, phase="result", status="ok")
    journal.with_suffix(".jsonl.1").write_text(json.dumps(attempt) + "\n")
    journal.write_text(json.dumps(outcome) + "\n")
    with journal.with_suffix(".lock").open("wb") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        assert not report("history", code=1)["entries"]
    assert report("history")["entries"] == [outcome]
    with journal.open("ab") as stream:
        stream.write(b"{bad}\n")
    assert report("history", code=1)["entries"] == [outcome]
    requests = [
        ("initialize", {}),
        ("tools/list", {}),
        ("tools/call", {"name": "largest", "arguments": {"top": 1}}),
        ("tools/call", {"name": "history", "arguments": {"limit": 1}}),
        ("tools/call", {"name": "history", "arguments": {"limit": 999}}),
        ("tools/call", {"name": "scan", "arguments": {"category": "unknown"}}),
        ("tools/call", {"name": "list_findings", "arguments": {"min_bytes": -1}}),
        ("tools/call", {"name": "list_findings", "arguments": {"root": str(outside)}}),
        ("tools/call", {"name": "snapshots", "arguments": {"root": "/"}}),
        ("tools/call", {"name": "largest", "arguments": {"root": str(outside)}}),
        ("tools/call", {"name": "apply", "arguments": {}}),
    ]
    payload = b""
    for index, (method, params) in enumerate(requests):
        frame = json.dumps(dict(jsonrpc="2.0", method=method, params=params, id=index)).encode()
        payload += b"Content-Length: %d\r\n\r\n" % len(frame) + frame if index == 0 else frame + b"\n"
    replies = list(map(json.loads, run("mcp", "--structured-only", data=payload).splitlines()))
    assert [v["id"] for v in replies] == list(range(len(requests)))
    assert replies[0]["result"]["serverInfo"]["name"] == "devtrim"
    tools = replies[1]["result"]["tools"]
    assert {t["name"] for t in tools} == {
        "disk", "history", "snapshots", "scan", "list_findings",
        "growth", "suggest", "explain_path", "overview", "plan", "free_plan", "apply",
    }
    for tool in tools:
        readonly = tool["name"] != "apply"
        assert tool["annotations"] == dict(readOnlyHint=readonly, destructiveHint=not readonly,
                                           idempotentHint=readonly)
    assert "read-only by default" in replies[0]["result"]["instructions"]
    # Earlier previews also exposed largest. Existing clients can still call it.
    result = replies[2]["result"]
    assert not result["content"] and result["structuredContent"]["findings"] == ranked["findings"][:1]
    history = replies[3]["result"]
    assert not history["content"] and history["structuredContent"]["entries"] == [outcome]
    assert replies[4]["result"]["structuredContent"]["entries"] == [outcome]
    for reply in replies[5:]:
        assert "error" in reply or reply["result"]["isError"]
    os.link(journal, home / "alias")
    assert not report("history", code=1)["entries"]

    # A worktree marker supplies context without reading or trusting its pointer.
    (project / ".git").write_text("gitdir: /unreachable\n")
    package = project / "packages/app"
    deps = package / "node_modules"
    deps.mkdir(parents=True)
    (package / "package.json").write_text("{}")
    (deps / "data").write_bytes(os.urandom(4096))
    (project / "Cargo.toml").touch()
    result = report("purge", "--root", package, code=1)
    assert [f["path"] for f in result["findings"]] == [str(deps)]
    assert result["findings"][0]["size_bytes"] == (deps / "data").stat().st_blocks * 512
    # The fixture lives below the default ~/dev root. Explicitly missing
    # roots must never fall back to that tree or the working directory.
    for flags in (("--root=",), ("--root=", "--root", package), ("--root", package, "--root=")):
        missing = report("purge", *flags)
        assert not missing["findings"] and not missing["errors"]
    assert not report("analyze", "", code=1)["findings"]
    candidates = report("worktrees", "--root", projects, "--root", project)
    assert [row["path"] for row in candidates["findings"]] == [str(project), None]
    assert candidates["findings"][-1]["label"] == "not assessed"
    assert candidates["findings"][0]["action"] == {"type": "info"}
    tagged = project / "generated"
    for location in (tagged, project / "Build"):
        location.mkdir()
        (location / "CACHEDIR.TAG").write_bytes(b"Signature: 8a477f597d28d172789f06886806bc55\ncomment")
        (location / "file").write_bytes(os.urandom(4096))
    marked = report("clean", "artifacts", "--root", project, code=1)
    assert str(tagged) in {r["path"] for r in marked["findings"]}
    assert str(project / "Build") not in {r["path"] for r in marked["findings"]}
    bad_marker = outside / "untrusted"
    bad_marker.mkdir()
    (bad_marker / ".git").symlink_to(project / ".git")
    assert report("worktrees", "--root", bad_marker, code=1)["findings"] == candidates["findings"][-1:]
    (project / "DISK_SPACE_KEEP").touch()
    withheld = report("clean", "node-modules", "--root", package, code=1)["findings"]
    assert len(withheld) == 1 and "DISK_SPACE_KEEP" in withheld[0]["note"]
    assert withheld[0]["size_bytes"] == 0 and withheld[0]["action"] == {"type": "info"}

    # Exercise the same protection file through both commands. The limit applies
    # after filtering, even if a larger protected path sorts ahead of the result.
    unclassified = home / "other"
    small = unclassified / "kept-result"
    small.mkdir(parents=True)
    (small / "data").write_bytes(os.urandom(4096))
    protected = unclassified / "protected"
    protected.mkdir()
    (protected / "data").write_bytes(os.urandom(65536))
    config = home / ".config/devtrim.toml"
    config.parent.mkdir(mode=0o700)
    config.write_text('protect = ["~/other/protected"]\n')
    suggested = report("suggest", "--root", "~/other", "--top", "1")
    assert [row["path"] for row in suggested["findings"]] == [str(small)]
    if external.parts[1].casefold() == "volumes":
        explanation = report("explain", external)
        assert explanation["protected"]["builtin"] is True and explanation["protected"].get("config") is None
    explained = report("explain", protected / "data")
    assert explained["protected"]["config"] == str(protected)
    assert not report("explain", project / "link", code=1)["findings"]
    config.write_text("protect = [")
    assert not report("suggest", "--root", unclassified, code=1)["findings"]
    assert not report("explain", protected, code=1)["findings"]
    assert not report("disk", code=1)["findings"]
    config.write_text('roots = ["~/other"]\n')
    assert report("largest", "--top", "1")["findings"][0]["path"] == str(protected)
    assert report("largest", "--root", projects)["findings"][0]["path"] == str(project)
    # Follow trusted dotfile links without losing either spelling of a protection.
    managed = home / "dotfiles"
    managed.mkdir(mode=0o700)
    target = managed / "settings.toml"
    alias = home / "protected-alias"
    alias.symlink_to(protected)
    config.rename(target)
    config.symlink_to("../dotfiles/settings.toml")
    target.write_text('protect = ["~/protected-alias"]\n')
    assert report("explain", protected / "data")["protected"]["config"] == str(alias)
    target.chmod(0o666)
    assert not report("disk", code=1)["findings"]
    target.chmod(0o600)
    if sys.platform == "darwin":
        subprocess.run(["/bin/chmod", "+a", "everyone allow read", target], check=True)
        assert not report("disk", code=1)["findings"]
        subprocess.run(["/bin/chmod", "-N", target], check=True)
        assert report("explain", protected)["protected"]["config"] == str(alias)
    target.rename(managed / "saved.toml")
    assert not report("disk", code=1)["findings"]
    (managed / "saved.toml").rename(target)
    config.parent.rename(home / "linked-config")
    config.parent.symlink_to("linked-config")
    assert report("explain", protected)["protected"]["config"] == str(alias)
    installer = home / "Downloads/Old.dmg"
    installer.parent.mkdir(exist_ok=True)
    installer.write_bytes(os.urandom(8192))
    modified = time.time() - 40 * 86400
    os.utime(installer, (modified, modified))
    for days, expected in ((45, []), (14, [str(installer)])):
        config.write_text(f"retain_days = {days}\n")
        plan = report("clean", "installers")
        assert [r["path"] for r in plan["findings"]] == expected
        assert ("plan_digest" in plan) == bool(expected)
        query = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                 "params": {"name": "scan", "arguments": {"category": "installers"}}}
        response = run("mcp", "--structured-only", data=json.dumps(query).encode() + b"\n")
        assert [r["path"] for r in json.loads(response)["result"]["structuredContent"]["findings"]] == expected
    config.write_text("")

    def mcp_calls(*calls, flags=()):
        frames = [dict(jsonrpc="2.0", method="tools/call", id=i, params=dict(name=name, arguments=args))
                  for i, (name, args) in enumerate(calls)]
        payload = b"".join(json.dumps(frame).encode() + b"\n" for frame in frames)
        replies = list(map(json.loads, run("mcp", "--structured-only", *flags, data=payload).splitlines()))
        assert [r["id"] for r in replies] == list(range(len(calls)))
        return [r["result"] for r in replies]

    # A missing project scope and an existing empty folder both produce
    # the same empty plan. Neither can select the default checkout.
    listing, no_projects, dry = mcp_calls(
        ("scan", {"category": "artifacts"}), ("plan", {"operation": "artifacts"}),
        ("apply", {"operation": "artifacts", "dry_run": True}), flags=("--allow-apply", "--root="))
    assert not listing["isError"] and not listing["structuredContent"]["findings"]
    enabled = ("--allow-apply", "--root", empty)
    empty_plan, = mcp_calls(("plan", {"operation": "artifacts"}), flags=enabled)
    clean = empty_plan["structuredContent"]
    assert not clean["findings"] and clean["eligible_for_mcp_apply"]
    assert no_projects == empty_plan
    assert dry["structuredContent"]["plan_digest"] == clean["plan_digest"]
    assert dry["structuredContent"]["dry_run"] and not dry["structuredContent"]["applied"]
    accepted, = mcp_calls(("apply", dict(operation="artifacts", dry_run=False, approved_by_user=True,
                                         plan_digest=clean["plan_digest"])), flags=enabled)
    assert not accepted["isError"] and not accepted["content"]
    assert accepted["structuredContent"] == dict(operation="artifacts", applied=False, dry_run=False,
                                                 plan_digest=clean["plan_digest"], note="nothing actionable to apply")
    ambiguous = (b'{"jsonrpc":"2.0","method":"tools/call","id":1,"params":{"name":"apply",'
                 b'"arguments":{"operation":"artifacts","dry_run":false,"approved_by_user":false,'
                 b'"approved_by_user":true}}}\n')
    assert json.loads(run("mcp", *enabled, data=ambiguous))["error"]["code"] == -32602
    for envelope, fields, extra, code in (
        ({"approved_by_user": True}, {}, {}, -32600),
        ({}, {"dry_run": False}, {}, -32602),
        ({}, {"_meta": False}, {}, -32602),
        ({}, {}, {"size": "1GiB"}, -32602),
        ({}, {}, {"plan_digest": "z" * 64}, -32602),
    ):
        params = dict(name="apply", arguments=dict(operation="artifacts", **extra), **fields)
        request = dict(jsonrpc="2.0", method="tools/call", id=1, params=params, **envelope)
        payload = json.dumps(request).encode() + b"\n"
        assert json.loads(run("mcp", *enabled, data=payload))["error"]["code"] == code

    pnpm = home / "Library/Caches/pnpm/v10"
    for name in ("metadata", "store"):
        (pnpm / name).mkdir(parents=True)
        (pnpm / name / "data").write_bytes(os.urandom(4096))
    # Owner discovery must never execute a helper supplied on PATH.
    helpers = home / "untrusted"
    helpers.mkdir()
    for tool, relative in (("npm", ".npm/_cacache"), ("brew", "Library/Caches/Homebrew"),
                           ("go", "go/pkg/mod")):
        program = helpers / tool
        program.write_text('#!/bin/sh\necho called > "$HOME/unexpected-owner-call"\n')
        program.chmod(0o755)
        folder = home / relative
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "payload").write_bytes(os.urandom(4096))
    env = dict(original, PATH=str(helpers), GOMODCACHE=str(home / "go/pkg/mod"))
    untrusted = report("clean", "caches", code=1)
    assert all(any(tool in error for error in untrusted["errors"]) for tool in ("go", "brew", "npm"))
    assert "plan_digest" not in untrusted and not (home / "unexpected-owner-call").exists()
    assert any(row["path"] == str(home / "go/pkg/mod") for row in untrusted["findings"])
    # A closed cache preview binds identity even if name and size stay equal.
    env = dict(original, PATH=str(empty))
    preview = report("clean", "caches")
    assert not preview["applied"] and len(preview["findings"]) == 1
    metadata, = preview["findings"]
    assert metadata["path"] == str(pnpm / "metadata") and metadata["action"] == {"type": "trash"}
    assert len(bytes.fromhex(preview["plan_digest"])) == 32
    hypothetical = report("clean", "caches", "--shred")
    assert hypothetical["plan_digest"] != preview["plan_digest"] and not hypothetical["applied"]
    assert hypothetical["findings"][0]["action"]["type"] == "shred" and hypothetical["findings"][0]["danger"] == 9
    refused = report("clean", "caches", "--shred", "--apply", "-y", "--expect-digest", hypothetical["plan_digest"], code=1)
    assert "typed confirmation" in refused["errors"][0] and (pnpm / "metadata/data").exists()
    changed_mode = report("clean", "caches", "--shred", "--apply", "--yolo", "--expect-digest", preview["plan_digest"], code=1)
    assert "drifted" in changed_mode["errors"][0] and (pnpm / "metadata/data").exists()
    approval = dict(operation="caches", approved_by_user=True, plan_digest=preview["plan_digest"])
    live = dict(approval, dry_run=False)
    planned, dry, refused = mcp_calls(("plan", {"operation": "caches"}),
                                      ("apply", dict(approval, dry_run=True)), ("apply", live))
    for answer in (planned, dry):
        doc = answer["structuredContent"]
        assert doc["plan_digest"] == preview["plan_digest"] and doc["findings"] == [metadata]
        assert doc["actionable_bytes"] == metadata["size_bytes"]
        assert not doc["eligible_for_mcp_apply"]
    doc = dry["structuredContent"]
    assert doc["dry_run"] and not doc["applied"] and not doc["allow_apply_enabled"]
    assert refused["isError"] and "read-only" in refused["content"][0]["text"]
    unchanged = (pnpm / "metadata/data").read_bytes()
    default, unapproved, missing = mcp_calls(
        ("apply", approval), ("apply", dict(live, approved_by_user=False)),
        ("apply", dict(operation="caches", dry_run=False, approved_by_user=True)), flags=enabled)
    doc = default["structuredContent"]
    assert doc["allow_apply_enabled"] and doc["dry_run"] and not doc["applied"]
    assert doc["eligible_for_mcp_apply"] and doc["plan_digest"] == preview["plan_digest"]
    for reply, reason in ((unapproved, "approved_by_user"), (missing, "missing `plan_digest`")):
        assert reply["isError"] and reason in reply["content"][0]["text"]
        assert preview["plan_digest"] not in str(reply)
    assert (pnpm / "metadata/data").read_bytes() == unchanged
    (pnpm / "metadata").rename(pnpm / "previous")
    (pnpm / "metadata").mkdir()
    (pnpm / "previous/data").rename(pnpm / "metadata/data")
    replacement = report("clean", "caches")
    assert replacement["findings"] == [metadata] and replacement["plan_digest"] != preview["plan_digest"]
    stale, = mcp_calls(("apply", live), flags=enabled)
    assert stale["isError"] and "plan drifted" in stale["content"][0]["text"]
    assert replacement["plan_digest"] not in str(stale)
    # A matching digest must still fail if the state directory escapes HOME.
    env = dict(env, XDG_STATE_HOME=str(external))
    stale_cli = report("--apply", "-y", "--expect-digest", preview["plan_digest"], "clean", "caches", code=1)
    assert not stale_cli["applied"] and "plan drifted" in stale_cli["errors"][0]
    request = dict(live, plan_digest=replacement["plan_digest"])
    dry, unsafe = mcp_calls(("apply", dict(request, dry_run=True)), ("apply", request), flags=enabled)
    policy = dry["structuredContent"]
    assert policy["eligible_for_mcp_apply"] and policy["dry_run"] and not policy["applied"]
    assert policy["plan_digest"] == replacement["plan_digest"]
    assert unsafe["isError"] and "unsupported targets" in unsafe["content"][0]["text"]
    env = dict(original, PATH=str(empty))
    assert (pnpm / "metadata/data").read_bytes() == unchanged
    github = home / ".cache/gh"
    github.mkdir(parents=True)
    (github / "small").write_bytes(os.urandom(4096))
    (pnpm / "metadata/large").write_bytes(os.urandom(65536))
    both = report("clean", "caches")
    assert [r["path"] for r in both["findings"]] == [str(github), str(pnpm / "metadata")]
    assert both["findings"][0]["size_bytes"] < both["findings"][1]["size_bytes"]
    github.rename(home / "saved-gh")
    config.write_text('protect = ["~/Library/Caches/pnpm/v10/metadata"]\n')
    assert "plan_digest" not in report("clean", "caches", code=1)
    config.write_text("")
    env = original
    cache = home / ".codex/cache"
    models = home / ".ollama/models"
    scratch = project / "codex-worktree.a1B2c3"
    supergoal = project / ".supergoal/evidence"
    for folder in (cache, models, scratch, supergoal, home / ".codex/sessions", project / "kimi-x.12345!"):
        folder.mkdir(parents=True)
        (folder / "file").write_bytes(os.urandom(16384))
    os.link(cache / "file", cache / "alias")
    vm = home / "Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw"
    vm.parent.mkdir(parents=True)
    with vm.open("wb") as image:
        image.write(os.urandom(16384))
        image.truncate(64 * 1024**2)
    (vm.parent.parent / "Docker.raw").symlink_to(outside / "unrelated")
    scan = report("scan", "--all", "--root", project)
    paths = {row["path"] for row in scan["findings"]}
    assert str(pnpm / "metadata") in paths and str(pnpm / "store") not in paths
    assert all("category" not in row for row in scan["findings"])
    by_path = {row["path"]: row for row in scan["findings"]}
    assert by_path[str(vm)]["action"]["type"] == "none" and by_path[str(vm)]["danger"] == 0
    assert by_path[str(cache)]["action"]["type"] == "trash"
    assert by_path[str(models)]["action"]["type"] == "info"
    assert not scan["applied"] and "plan_digest" not in scan
    permanent = report("scan", "--shred", "--root", project)
    actions = {r["path"]: r["action"]["type"] for r in permanent["findings"]}
    assert actions[str(cache)] == "trash", actions[str(cache)]
    assert "shred" in actions.values()
    summary = run("scan", "--shred", "--root", project)
    assert b"devtrim clean agents --apply" in summary and b"agents --apply --shred" not in summary
    env = dict(original, PATH=str(empty))
    goal = report("free", "1.5GiB", "--root", project, code=1)
    env = original
    assert goal["target_bytes"] == goal["shortfall_bytes"] == 3 * 1024**3 // 2
    assert not goal["applied"] and not goal["findings"] and goal["selected_bytes"] == 0
    totals = {r["category"]: r["inventory_bytes"] for r in goal["categories"]}
    assert list(totals.items()) == sorted(totals.items(), key=lambda entry: (-entry[1], entry[0]))
    report("free", "18446744073709551616", code=2)
    expected = {"agents": [cache], "docker": [vm], "leftovers": [models, scratch, supergoal]}
    for category, targets in expected.items():
        scoped = report("clean", category, "--root", projects, "--root", project)
        assert totals[category] == sum(by_path[str(t)]["size_bytes"] for t in targets)
        if category == "agents":
            assert len(bytes.fromhex(scoped["plan_digest"])) == 32
            assert all(row["action"]["type"] == "trash" and row["rebuild_cost"] == "redownload"
                       for row in scoped["findings"])
        else:
            assert all(row == by_path[row["path"]] for row in scoped["findings"])
        assert sorted(row["path"] for row in scoped["findings"]) == sorted(map(str, targets))
        for row in scoped["findings"]:
            target = Path(row["path"])
            measured = vm if target == vm else target / "file"
            assert row["size_bytes"] == measured.stat().st_blocks * 512, row

    alternate = home / ".codex-work/cache"
    alternate.mkdir(parents=True)
    (alternate / "data").write_bytes(os.urandom(8192))
    config.write_text('codex_homes = ["~/.codex-work"]\n')
    profiles = report("clean", "agents")["findings"]
    assert {row["path"] for row in profiles} == {str(cache), str(alternate)}
    assert len({row["label"] for row in profiles}) == 2
    config.write_text('codex_homes = ["~/.codex", "~/.codex-work"]\n')
    assert not report("clean", "agents", code=1)["findings"]
    config.write_text("")

    summary = home / "Code"
    (summary / ".git").mkdir(parents=True)
    for i in range(10):
        crate = summary / f"crate-{i}"
        (crate / "target").mkdir(parents=True)
        (crate / "Cargo.toml").touch()
        (crate / "target" / "binary").write_bytes(os.urandom((i + 1) * 16384))
    compact = run("scan", "--root", summary)
    expanded = run("scan", "--root", summary, "--all")
    assert compact.count(b"target artifacts") == 5 and b"5 more" in compact
    assert b"crate-9/target" in compact and b"crate-0/target" not in compact
    assert expanded.count(b"target artifacts") == 10
    rows = report("scan", "--root", summary)["findings"]
    artifacts = [dict(row, category="artifacts") for row in rows if row["label"].endswith("target artifacts")]
    assert len(artifacts) == 10
    artifacts.sort(key=lambda row: -row["size_bytes"])

    # A broken project root must not spoil a cache-only MCP query.
    (home / "Projects").symlink_to(outside)
    calls = [
        ("scan", {"category": "caches"}),
        ("list_findings", {"category": "caches", "query": "PNPM", "min_bytes": 1}),
        ("list_findings", {"category": "artifacts", "query": "crate-", "limit": 2}),
    ]
    frames = "".join(
        json.dumps(dict(jsonrpc="2.0", method="tools/call", params=dict(name=name, arguments=args), id=i)) + "\n"
        for i, (name, args) in enumerate(calls)
    )
    replies = [json.loads(line)["result"] for line in run("mcp", "--structured-only", data=frames.encode()).splitlines()]
    caches, selected, partial_scan = replies
    assert not caches["isError"] and not caches["content"]
    assert caches["structuredContent"]["operation"] == "caches"
    assert not selected["isError"] and selected["structuredContent"]["total_matched"] == 1
    assert selected["structuredContent"]["findings"][0]["path"] == str(pnpm / "metadata")
    assert not partial_scan["isError"] and not partial_scan["content"]
    partial_rows = partial_scan["structuredContent"]
    assert partial_rows["errors"] and partial_rows["total_matched"] == 10
    for row in partial_rows["findings"]:
        assert row["rebuild_cost"] and "rebuild_hint" in row
    assert [{k: v for k, v in r.items() if k not in {"rebuild_cost", "rebuild_hint"}}
            for r in partial_rows["findings"]] == artifacts[:2]

    bundle_id = "org.example.DevtrimFixture"
    app = home / "Applications/DevtrimFixture.app"
    (app / "Contents").mkdir(parents=True)
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": bundle_id}))
    for name in (bundle_id, bundle_id + "Extra"):
        folder = home / "Library/Caches" / name
        folder.mkdir()
        (folder / "data").write_bytes(os.urandom(4096))
    if sys.platform == "darwin":
        located = report("uninstall", app)
        assert {r["path"] for r in located["findings"]} == {str(app), str(home / "Library/Caches" / bundle_id)}
        assert not located["applied"] and all(r["action"] == {"type": "info"} for r in located["findings"])
    alias = app.with_name("Alias.app")
    alias.symlink_to(app)
    assert not report("uninstall", alias, code=1)["findings"]

    bundle = outside / "work.screenstudio"
    bundle.mkdir()
    media = bundle / "clip"
    media.write_bytes(os.urandom(4096))
    (bundle / "alias").symlink_to(project)
    storage = report("app-storage", "--root", outside)
    measured = [row for row in storage["findings"] if row["path"] == str(bundle)]
    assert len(measured) == 1 and measured[0]["size_bytes"] == media.stat().st_blocks * 512
    excluded = report("app-storage", "--root", build, code=1)
    assert any("excluded directory scope" in error for error in excluded["errors"])

    # After the display cap, a later failed subtree must still be marked partial.
    denied = home / "restricted"
    denied.mkdir()
    for i in range(37):
        directory = denied / str(i)
        directory.mkdir(mode=0)
    partial = report("analyze", denied, code=1)
    assert len(partial["errors"]) == 33 and "5 additional" in partial["errors"][-1]
    assert len(partial["findings"]) == 37
    assert all("lower bound" in item["note"] for item in partial["findings"])
    refused = report("purge", "--root", denied, code=1)
    assert "plan_digest" not in refused and not refused["applied"]
    rows = refused["findings"]
    assert [r["label"] for r in rows] == ["node_modules: unreadable folders", "artifacts: unreadable folders"]
    assert all(r["action"]["type"] == "info" and r["path"] is None and r["size_bytes"] == 0 for r in rows)
    assert refused["errors"] == [r["note"] for r in rows]
    assert all(m.startswith("37 folder(s)") and m.endswith("and 34 more") for m in refused["errors"])

    before = {p: (p.lstat().st_ino, p.lstat().st_size, p.lstat().st_mtime_ns) for p in home.rglob("*")}
    for args in (("clean", "all", "--apply"), ("mcp", "--allow-apply", "--allow-apply"),
                 ("--allow-apply", "disk"), ("--apply", "disk"), ("--yes", "scan"),
                 ("--yolo", "growth"), ("--expect-digest", "0" * 64, "clean", "caches"),
                 ("--apply", "optimize", "--task=fonts", "--expect-digest", "0" * 64),
                 ("free", "5G", "--apply"), ("dashboard", "--apply"), ("scan", "--output", snapshot),
                 ("disk", "--record"), ("growth", "--record", "--record"), ("trash-empty", "--confirm", "-1"),
                 ("purge", "--expect-digest", "bad"), ("disk", "--shred"), ("analyze", b"\xff"),
                 ("purge", "--root=", "--apply"), ("growth", "--root=", "--record"),
                 ("dashboard", "--root=", "--no-open", "--output", home / "blank.html")):
        refusal = report(*args, code=2)
        assert not refusal["applied"] and not refusal["findings"]
    assert before == {p: (p.lstat().st_ino, p.lstat().st_size, p.lstat().st_mtime_ns) for p in home.rglob("*")}


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions must be enabled")
    binary = Path(sys.argv[1]).resolve(strict=True)
    # macOS temp lies in protected /private/var and the build lives under
    # target, an excluded Screen Studio ancestor. Keep both out of the fixture.
    repo = Path(__file__).resolve().parents[2]
    # The checkout may be on noowners storage. Config, journal and Trash
    # require a private home. Keep a second directory on the original volume.
    private = "/private/tmp" if sys.platform == "darwin" else repo
    with tempfile.TemporaryDirectory(prefix="devtrim-blood-", dir=private) as folder:
        with tempfile.TemporaryDirectory(prefix="devtrim-volume-", dir=repo) as external:
            exercise(binary, Path(folder).resolve(), Path(external).resolve())
    print("Blood CLI contracts passed")
