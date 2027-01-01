"""The program and its data folder: which one it takes, which one it refuses, and what somebody can still do from outside."""
from __future__ import annotations

import html
import json
import re
import subprocess
from pathlib import Path

import pytest

from support import build
from support.kopia import NO_WINDOW
from support.server import free_port, until

PASSWORD = "a password for the tests"


def files(folder) -> dict[str, bytes]:
    return {p.relative_to(folder).as_posix(): p.read_bytes() for p in folder.rglob("*") if p.is_file()}


def test_a_new_install(box):
    install = box.kopialens(pro=False)
    (install.data / "settings.json").unlink()
    with install as k:
        assert k.get("/api/repos")["repos"] == []
        assert "version" in json.loads((k.data / "data_version.json").read_text(encoding="utf-8"))
        assert k.get("/api/licence")["state"] != "active"


def test_a_new_repository_after_a_connect_that_found_none(box):
    """kopia's own connect leaves its older folder layout behind, and a repository made there would keep it."""
    one, empty, left = box.repository(), box.root / "empty", box.root / "left by kopia"
    empty.mkdir()
    left.mkdir()
    one.kopia("repository", "connect", "filesystem", "--path", left, config=box.root / "no.config", may_fail=True)
    assert [p.name for p in left.iterdir()] == [".shards"]
    form = lambda folder: {"provider": "filesystem", "fields": {"path": str(folder)}, "password": "throwaway"}
    with box.kopialens(one, gate=box.gate()) as k:
        said = k.ask("/api/setup/connect", form(empty))
        assert said[0] == 400 and "no kopia repository" in said[1]["detail"] and not list(empty.iterdir())
        k.post("/api/setup/create", form(left))
    assert json.loads((left / ".shards").read_text())["default"] == json.loads((one.storage / ".shards").read_text())["default"]


def test_the_port_comes_from_the_settings(box):
    install = box.kopialens(box.repository())
    install.port = free_port()
    install.env["KOPIALENS_PORT"] = "not a number"
    install.set({"port": install.port})
    with install as k:
        assert k.get("/api/repos")["repos"]


def test_a_second_copy_ends_and_leaves_the_first_alone(box):
    first = box.kopialens(box.usual())
    with first as k:
        k.index()
        second = subprocess.run([str(k.programs / build.SERVER)], cwd=k.root, env=k.env, stdin=subprocess.DEVNULL, capture_output=True, text=True, creationflags=NO_WINDOW, timeout=60)
        assert "this one ends" in second.stdout + second.stderr
        assert k.get("/api/search", repo="1", q="film")["total"] == 1


@pytest.mark.parametrize("name, content", [("data_version.json", {"version": 4}), ("settings.json", {"kopialens": {"auth_password_hash": "x"}})])
def test_data_from_before_1_0_is_refused_untouched(box, name, content):
    install = box.kopialens(pro=False)
    (install.data / "settings.json").unlink()
    (install.data / name).write_text(json.dumps(content), encoding="utf-8")
    before = files(install.data)
    done = subprocess.run([str(install.programs / build.SERVER)], cwd=install.root, env=install.env, stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=NO_WINDOW, timeout=60)
    assert done.returncode == 1 and "before 1.0" in done.stdout + done.stderr
    assert files(install.data) == before


def test_newer_data_opens_and_keeps_its_mark(box):
    install = box.kopialens(box.repository())
    (install.data / "data_version.json").write_text('{"version": 9999}', encoding="utf-8")
    with install as k:
        assert k.get("/api/repos")["repos"]
    assert json.loads((install.data / "data_version.json").read_text(encoding="utf-8"))["version"] == 9999


def test_a_forgotten_password_in_the_apps_window(box):
    """It takes a code only the desktop app gets, and the window that app opened. Each alone is refused, and so is a code that was used."""
    install, own = box.kopialens(box.repository(), env={"KOPIALENS_SHELL_TOKEN": "the app's own secret"}), "the app's own secret"
    form = lambda code, new="another password", again="": {"code": code, "new": new, "confirm": again or new}
    with install as k:
        ask = lambda shell="": k.ask("/api/shell/reset-code", {}, shell=shell)
        reset = lambda *typed: k.ask("/api/auth/reset", form=form(*typed))[0]
        k.post("/api/account/create", {"username": "ada", "password": PASSWORD})
        k.post("/api/encryption/setup", {"password": PASSWORD, "level": "index"})
        assert k.get("/api/account")["unlocks_encryption"]
        assert (ask()[0], ask("a guess")[0]) == (403, 403), "being signed in isn't enough"
        k.post("/api/encryption/lock")
        browser = list(k.jar)
        k.jar.clear()
        assert (ask()[0], ask("a guess")[0]) == (401, 401)
        code = ask(own)[1]["code"]
        assert reset(code) == 403 and "/api/auth/reset" not in k.ask("/login/recover", code=code)[1]["text"], "a browser that has the code"
        opens = k.ask("/api/shell/open-code", {}, shell=own)[1]["code"]
        k.ask("/shell/open", code=k.ask("/api/shell/open-code", {}, shell=own)[1]["code"])
        assert [reset(wrong) for wrong in ("", "a guess", opens)] == [403] * 3, "the window without the right code"
        page = k.ask("/login/recover", code=code)[1]["text"]
        assert 'action="/api/auth/reset"' in page and ">ada<" in page and "keeps it" in page
        assert (reset(code, "short"), reset(code, "another password", "a different one")) == (400, 400)
        assert k.ask("/api/account")[0] == 401
        reset(code)
        account = k.get("/api/account")
        assert (account["unlocks_encryption"], account["encryption"]["unlocked"]) == (False, False)
        assert [a["title"] for a in k.alerts()].count("Your KopiaLens password was reset") == 1
        assert reset(code, "a third password") == 403
        assert k.ask("/api/encryption/unlock", {"password": "another password"})[0] != 200
        k.post("/api/encryption/unlock", {"password": PASSWORD})
        k.jar.clear()
        for cookie in browser:
            k.jar.set_cookie(cookie)
        assert k.ask("/api/account")[0] == 401, "every other browser is signed out"
        k.ask("/api/auth/login", form={"username": "ada", "password": "another password"})
        assert k.ask("/api/account")[0] == 200


def test_a_forgotten_password(box):
    """On the computer itself, while KopiaLens runs."""
    install = box.kopialens(box.repository())

    def reset(typed: str) -> int:
        return subprocess.run([str(install.programs / build.SERVER), "--reset-password"], input=typed, env=install.env, capture_output=True, text=True, creationflags=NO_WINDOW, timeout=60).returncode

    with install as k:
        k.post("/api/account/create", {"username": "ada", "password": PASSWORD})
        # The page names the very program this test starts
        [named] = re.findall(r'"([^"]+)" --reset-password', html.unescape(k.ask("/login/recover")[1]["text"]).replace('""', '"'))
        assert Path(named).samefile(install.programs / build.SERVER)
        assert reset("short\nlong enough 1\nlong enough 2\n") == 1
        assert k.ask("/api/account")[0] == 200
        assert reset("another password\nanother password\n") == 0
        assert k.ask("/api/account")[0] == 401, "every browser is signed out"
        assert k.ask("/api/auth/login", form={"username": "ada", "password": PASSWORD}) and k.ask("/api/account")[0] == 401
        until(lambda: k.ask("/api/auth/login", form={"username": "ada", "password": "another password"}) and k.ask("/api/account")[0] == 200, every=1)
        assert k.ask("/api/account")[0] == 200
