"""Exercise public terminal flows and a real linked checkout, only in disposable homes."""

import errno
import fcntl
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import termios

from tui import Session, render_screen, screen_text


def scan_board(cli, home, environment, pt):
    # The VM is much larger than pip, but its host disk is informational.
    image = home / "Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw"
    image.parent.mkdir(parents=True)
    contents = os.urandom(131072)
    image.write_bytes(contents)
    session = Session(cli, home, rows=17, columns=64, arguments=["tui"])
    session.environment = environment.copy()
    with session as s:
        s.wait_for_screen("64×18")
        s.rows = 18
        fcntl.ioctl(s.slave, termios.TIOCSWINSZ, struct.pack("HHHH", s.rows, s.columns, 0, 0))
        s.wait_for_screen("Caches")
        for key in (b"1", b"r"):
            start = len(s.output)
            s.send(key)
            s.wait_for_screen("v relatório" if pt else "v report", "2  Caches")
            menu = render_screen(s.output, s.rows, s.columns)
            assert any(line.startswith("▶ 2  Caches") for line in menu), menu
            # The board and final menu can arrive in a single PTY read.
            raw = s.output[start:].decode(errors="replace")
            heading = "Escaneando tudo" if pt else "Scanning everything"
            _, found, rest = raw.partition(heading)
            assert found, (key, heading, raw[:1000])
            initial = rest.partition("\x1b[2J")[0]
            progress = "0 de 10 categorias concluídas" if pt else "0 of 10 categories done"
            assert progress in initial, (key, progress, initial[:1000])
            waiting = "node-modules aguardando" if pt else "node-modules waiting"
            assert waiting in initial, (key, waiting, initial[:1000])
            s.send(b"v")
            s.wait_for_screen("Docker Desktop VM disk image", "pip package cache")
        s.send(b"o")
        s.wait_for_screen("Item informativo" if pt else "Informational row", "Docker Desktop")
        s.send(b"/pip\r")
        s.wait_for_screen("n/N próxima/anterior" if pt else "n/N next/previous")
        s.send(b"o")
        s.wait_for_screen("Seleção 1/1" if pt else "Selected 1/1", "pip package cache")
        s.send(b"b")
        s.wait_for_screen("v relatório" if pt else "v report")

        # A failed category must be identified on the menu. Its diagnostic
        # opens in place, without routing to a writable category.
        blocked = home / "Library/Group Containers/HUAQ24HBR6.dev.orbstack/data"
        blocked.parent.mkdir(parents=True)
        blocked.symlink_to(image.parent, target_is_directory=True)
        s.send(b"1")
        failed = "FALHOU" if pt else "FAILED"
        s.wait_for_screen(failed, "Varredura parcial" if pt else "Partial scan")
        menu = render_screen(s.output, s.rows, s.columns)
        assert any("7  Docker" in line and failed in line for line in menu), menu
        s.send(b"v")
        s.wait_for_screen("cannot open parent")
        s.send(b"o")
        s.wait_for_screen("Sem categoria para revisar" if pt else "No category to review")
        # Repair just Docker. Both the old diagnostic and the failed badge
        # must disappear, and the previously measured pip row must remain.
        blocked.rename(blocked.with_name("saved-link"))
        s.send(b"b")
        s.wait_for_screen("2  Caches")
        s.send(b"7")
        s.wait_for_screen("Docker Desktop VM disk image")
        s.send(b"b")
        s.wait_for_screen("7  Docker")
        menu = render_screen(s.output, s.rows, s.columns)
        assert all(failed not in line for line in menu if "7  Docker" in line), menu
        s.send(b"v")
        s.wait_for_screen("Docker Desktop VM disk image", "pip package cache")
        assert "cannot open parent" not in screen_text(render_screen(s.output, s.rows, s.columns))

        # A paused project emits an unclassified row from the shared walk.
        # Refreshing the same walk must replace it, not append another copy.
        project = home / "Projects/paused"
        project.mkdir(parents=True)
        marker = project / "DISK_SPACE_KEEP"
        marker.touch()
        for key in (b"p", b"p"):
            s.send(b"b")
            s.wait_for_screen("2  Caches")
            s.send(key)
            s.wait_for_screen("Not measured")
            s.send(b"b")
            s.wait_for_screen("v relatório" if pt else "v report")
            s.send(b"v")
            s.wait_for_screen("Not measured", "Docker Desktop VM disk image", "pip package cache")
            assert screen_text(render_screen(s.output, s.rows, s.columns)).count("Not measured") == 1
        marker.rename(project / "paused-before")
        s.send(b"b")
        s.wait_for_screen("2  Caches")
        s.send(b"3")
        s.wait_for_screen("Nada encontrado" if pt else "Nothing found")
        s.send(b"b")
        s.wait_for_screen("RELER" if pt else "RESCAN")
        s.send(b"v")
        s.wait_for_screen("Dados desatualizados" if pt else "Outdated report")
        s.send(b"4")
        s.wait_for_screen("Nada encontrado" if pt else "Nothing found")
        s.send(b"b")
        s.wait_for_screen("v relatório" if pt else "v report")
        s.send(b"v")
        s.wait_for_screen("Docker Desktop VM disk image", "pip package cache")
        assert "Not measured" not in screen_text(render_screen(s.output, s.rows, s.columns))
        s.quit(expected_status=1)
    assert image.read_bytes() == contents
    assert not (home / "state/devtrim/journal.jsonl").exists()
    # Both keys are handled in one input frame. A synchronous Trash walk
    # would finish before q, returning the status of the inspection instead.
    session = Session(cli, home, rows=18, columns=64, arguments=["tui"])
    session.environment = environment.copy()
    with session as s:
        s.wait_for_screen("2  Caches")
        s.send(b"0q")
        s.quit(expected_status=130)


def owner_inventory(cli, home, language):
    pt = language == "pt-BR"
    session = Session(cli, home, rows=18, columns=64, arguments=["tui"])
    session.environment.pop("XDG_CACHE_HOME")
    session.environment.update(DEVTRIM_LANG=language, LANG=language.replace("-", "_") + ".UTF-8")
    helper = home / "bin/npm"
    helper.write_text('#!/bin/sh\necho called > "$HOME/unexpected-owner-call"\n')
    helper.chmod(0o755)
    contents = os.urandom(8192)
    files = [home / "Library/Caches/pip/payload", home / ".npm/_cacache/payload"]
    for file in files:
        file.parent.mkdir(parents=True)
        file.write_bytes(contents)
    amount = f"{sum(file.stat().st_blocks for file in files) // 2} KB"
    badge = "SÓ LEITURA" if pt else "READ-ONLY"
    with session as s:
        s.wait_for_screen("2  Caches")
        s.send(b"1")
        s.wait_for_screen("Caches somente leitura" if pt else "Caches are read-only")
        menu = render_screen(s.output, s.rows, s.columns)
        assert any(line.startswith("▶ 1  ") for line in menu), menu
        assert any("2  Caches" in line and amount in line and badge in line for line in menu), menu
        s.send(b"j")
        s.wait_for_screen("Enter mostra os itens" if pt else "Enter shows findings")
        s.send(b"v")
        s.wait_for_screen("Inventory only.", "pip package cache", "npm package cache")
        s.send(b"/pip\r")
        s.wait_for_screen("n/N próxima/anterior" if pt else "n/N next/previous")
        assert ("o categoria" if pt else "o category") not in screen_text(render_screen(s.output, s.rows, s.columns))
        s.send(b"o")
        s.wait_for_screen("Item informativo" if pt else "Informational row")
        s.send(b"b")
        s.wait_for_screen("2  Caches")
        s.send(b"\r")
        s.wait_for_screen("SOMENTE LEITURA" if pt else "READ-ONLY", "Inventory only.", "pip package cache")
        s.send(b"a")
        s.wait_for_screen("Nenhum arquivo será removido" if pt else "No files will be removed")

        # A real measurement failure in the same group must take precedence
        # over the unverified owner warning, even when reported second.
        blocked = home / ".gradle/caches"
        blocked.parent.mkdir()
        blocked.symlink_to(files[0].parent, target_is_directory=True)
        s.send(b"b")
        s.wait_for_screen("2  Caches")
        s.send(b"1")
        failed = "FALHOU" if pt else "FAILED"
        s.wait_for_screen(failed, "Varredura parcial" if pt else "Partial scan")
        menu = render_screen(s.output, s.rows, s.columns)
        assert any("2  Caches" in line and failed in line for line in menu), menu
        s.send(b"v")
        s.wait_for_screen("Inventory only.", "cannot open cache")
        s.quit(expected_status=1)
    assert not (home / "unexpected-owner-call").exists()
    assert not (home / "state/devtrim/journal.jsonl").exists()
    assert all(file.read_bytes() == contents for file in files)


def terminal(cli, home, language):
    payload = home / "Library/Caches/pip/payload"
    payload.parent.mkdir(parents=True)
    expected = os.urandom(8192)
    payload.write_bytes(expected)
    pt = language == "pt-BR"
    session = Session(cli, home, arguments=["tui"])
    session.environment.pop("XDG_CACHE_HOME")
    session.environment.update(DEVTRIM_LANG=language, LANG=language.replace("-", "_") + ".UTF-8")
    selected = "Seleção" if pt else "Selected"
    review = "Revisar seleção" if pt else "Review selection"
    cancel = "Cancelado" if pt else "Cancelled"
    prompt = "Digite " if pt else "Type "
    echo = "Entrada: " if pt else "Input: "
    with session as s:
        for key, text in (
            (b"", "Caches"),
            (b"R", "Raízes dos projetos" if pt else "Project roots"),
            (b"b", "Caches"),
            (b"2", selected + " 1/1"),
            (b"s", "PERMANENTE" if pt else "PERMANENT"),
            (b"a", "Irreversível" if pt else "Irreversible"),
            (b"\x1b", cancel),
            (b" ", selected + " 0/1"),
            (b"s", "Modo Lixo" if pt else "Trash-first"),
            (b"s", "Selecione um item" if pt else "Select an item"),
            (b"/qqq\r", "Nenhum resultado" if pt else "No matches"),
            (b"/pip\r", "n/N próxima/anterior" if pt else "n/N next/previous"),
            (b"nN\r", "Fora da seleção" if pt else "Excluded from selection"),
            (b"b", selected + " 0/1"),
            (b"A", selected + " 1/1"),
            (b"a", review),
            (b"\r", "Confirmação incorreta" if pt else "Confirmation mismatch"),
            (b" ", selected + " 0/1"),
            (b"a", "Selecione pelo menos um item" if pt else "Select at least one item"),
            (b"A", selected + " 1/1"),
            (b"a", review),
        ):
            if key:
                s.send(key)
            if not s.shows_within(text, 5):
                raise AssertionError((language, key, text, s.output[-800:]))
        s.wait_for_screen("SHA-256", str(payload.parent), prompt, f"{payload.stat().st_blocks * 512} bytes")
        challenge = review_challenge(s)
        answer = challenge.encode() + b"\r"
        for keys in (b"\x1b", b"\x1b[200~" + answer[:-1] + b"\x1b[201~", answer[:-1]):
            s.send(keys)
            s.wait_for_screen(cancel, selected + " 1/1")
            assert payload.read_bytes() == expected
            assert not (home / "state/devtrim/journal.jsonl").exists()
            s.send(b"a")
            s.wait_for_screen(prompt + challenge)
        s.send(answer[:1])
        s.wait_for_screen(echo + challenge[:1])
        s.columns -= 1
        fcntl.ioctl(s.slave, termios.TIOCSWINSZ, struct.pack("HHHH", s.rows, s.columns, 0, 0))
        s.wait_for_screen(cancel, selected + " 1/1")
        s.send(b"a")
        s.wait_for_screen(prompt + challenge)
        type_challenge(s, challenge, pt)
        # A same-size replacement at the same path must invalidate this
        # approval before the shared Trash executor is reached.
        payload.parent.rename(home / "previous")
        payload.parent.mkdir()
        payload.write_bytes(expected)
        s.send(b"\r")
        changed = "O plano mudou" if pt else "Plan changed"
        s.wait_for_screen(changed)
        assert ("x parar após este item" if pt else "x stop after this item") in s.output.decode(errors="replace")
        s.send(b"a")
        assert s.shows_within_steady(changed, 0.3)
        s.send(b"b")
        s.wait_for_screen("2  Caches")
        assert payload.read_bytes() == (home / "previous/payload").read_bytes() == expected
        assert not (home / "state/devtrim/journal.jsonl").exists()
        s.quit(expected_status=1)
        try:
            assert s.original == termios.tcgetattr(s.slave)
        except termios.error as error:
            if error.args[0] != errno.ENOTTY:
                raise
    scan_board(cli, home, session.environment, pt)
    assert payload.read_bytes() == expected
    stop_before_attempt(cli, home, session.environment, pt, payload, expected)


def review_challenge(s):
    screen = screen_text(render_screen(s.output, s.rows, s.columns))
    challenge = re.search(r"(?:Digite|Type) ([0-9a-f]{8}) ", screen)[1]
    assert "SHA-256 · " + challenge in screen
    return challenge


def type_challenge(s, challenge, pt):
    for i, digit in enumerate(challenge):
        s.send(digit.encode())
        s.wait_for_screen(("Entrada: " if pt else "Input: ") + challenge[:i + 1])


def stop_before_attempt(cli, home, environment, pt, first, expected):
    second = home / ".cache/gh/data"
    second.parent.mkdir(parents=True)
    second.write_bytes(expected)
    session = Session(cli, home, rows=18, columns=64, arguments=["tui"])
    session.environment = environment.copy()
    with session as s:
        s.wait_for_screen("2  Caches")
        s.send(b"2")
        s.wait_for_screen("Seleção 2/2" if pt else "Selected 2/2")
        s.send(b"a")
        s.wait_for_screen("Revisar seleção" if pt else "Review selection")
        s.send(b"G")
        s.wait_for_screen("Digite " if pt else "Type ")
        type_challenge(s, review_challenge(s), pt)
        # If the stop is ever missed, the first reviewed identity is stale.
        # The entire preflight must fail before a journal or Trash attempt.
        second.parent.rename(home / "old-gh")
        second.parent.mkdir()
        second.write_bytes(expected)
        start = len(s.output)
        s.send(b"\r")
        # Respond to the new progress frame inside the first stop window.
        # Replaying the full review transcript first can consume that window.
        s.wait_for("x parar após este item" if pt else "x stop after this item")
        s.send(b"q\x03xx")
        stopped = "2 não tentados." if pt else "2 not attempted."
        s.wait_for_screen(stopped)
        raw = s.output[start:].decode(errors="replace")
        assert ("Parando após o item atual" if pt else "Stopping after the current item") in raw, raw
        assert ("Aguarde o fim da operação" if pt else "Quitting is refused") in raw, raw
        s.send(b"xa")
        assert s.shows_within_steady(stopped, 0.3)
        s.send(b"r")
        s.wait_for_screen("Seleção 2/2" if pt else "Selected 2/2")
        s.quit(expected_status=1)
    assert first.read_bytes() == second.read_bytes() == (home / "old-gh/data").read_bytes() == expected
    assert not (home / "state/devtrim/journal.jsonl").exists()


def worktrees(cli, home):
    env = dict(HOME=str(home), LANG="C", PATH="/usr/bin:/bin",
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null")
    main, linked = home / "source", home / "other branch"
    for args in (
        ("init", "--template=", "-b", "main", main),
        ("-C", main, "commit", "--allow-empty", "-m", "empty"),
        ("-C", main, "worktree", "add", "-b", "feature", linked),
        ("-C", main, "worktree", "lock", linked),
    ):
        subprocess.run(["/usr/bin/git", "-c", "core.hooksPath=/dev/null", "-c", "user.name=Test",
                        "-c", "user.email=fixture@example.invalid", *args],
                       check=True, cwd=home, env=env, capture_output=True, timeout=20)
    outside = subprocess.run([cli, "worktrees", "--root", main, "--json"], check=True,
                             cwd=home, env=env, capture_output=True, timeout=20)
    rows = json.loads(outside.stdout)["findings"]
    assert [r["label"] for r in rows] == ["main worktree", "linked worktree", "not assessed"]
    assert rows[1]["path"] == str(linked) and rows[1]["size_bytes"] == 0 and "not measured" in rows[1]["note"]
    for redirected in (False, True):
        if redirected:
            pointer = next((main / ".git/worktrees").iterdir()) / "gitdir"
            pointer.rename(pointer.with_name("saved"))
            pointer.symlink_to("saved")
        result = subprocess.run([cli, "worktrees", "--root", home, "--json"],
                                cwd=home, env=env, capture_output=True, timeout=20)
        doc = json.loads(result.stdout)
        assert result.returncode == int(redirected) and bool(doc["errors"]) == redirected
        found = [r for r in doc["findings"] if r["label"] == "linked worktree"]
        if redirected:
            assert not found
        else:
            assert len(found) == 1 and "branch feature; locked" in found[0]["note"]


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve(strict=True)
    location = "/private/tmp" if sys.platform == "darwin" else None
    for locale in ("en-US", "pt-BR"):
        with tempfile.TemporaryDirectory(dir=location) as tmp:
            terminal(binary, Path(tmp), locale)
        with tempfile.TemporaryDirectory(dir=location) as tmp:
            owner_inventory(binary, Path(tmp), locale)
    with tempfile.TemporaryDirectory(dir=location) as tmp:
        worktrees(binary, Path(tmp))
    print("Blood bilingual terminal and reciprocal worktree contracts passed")
