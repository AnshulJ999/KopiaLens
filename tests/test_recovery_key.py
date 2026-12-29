"""The recovery key gets passwords back that really open the backups. kopia itself tries each one."""
from __future__ import annotations

import http.cookiejar
import shutil

from support.server import until

PASSWORD = "a password for the tests"


def make(k, *, leaked: bool = False, **more) -> dict:
    new = k.post("/api/recovery/new", more)
    return {**new, **k.post("/api/recovery/confirm", {"id": new["id"], "ending": new["key"][-4:], "leaked": leaked})}


def password_by(k, **how) -> str:
    return k.post("/api/recovery/use", how)["found"][0]["password"]


def key_files(repo) -> list:
    return sorted(repo.storage.glob("kopialens-key-*"))


def test_a_forgotten_repository_password(box):
    repo, other = box.usual(), box.repository("two")
    kept = {p.name: p.read_bytes() for p in repo.storage.glob("kopia.*")}
    with box.kopialens(repo, other) as k:
        assert k.ask("/api/recovery/new", {})[0] == 400, "without a password of KopiaLens, saved ones aren't given away"
        assert k.ask("/api/recovery/new", {"passwords": {"1": "not this one"}})[0] == 400
        new = k.post("/api/recovery/new", {"passwords": {"1": "throwaway"}})
        assert k.ask("/api/recovery/confirm", {"id": new["id"], "ending": "0000"})[0] == 400
        k.post("/api/recovery/confirm", {"id": new["id"], "ending": new["key"][-4:]})
        key = new["key"]
        assert not key_files(repo), "nothing is written into a repository that others back up"
        k.post("/api/recovery/repository", {"repo": "1", "allow": True})
        assert len(key_files(repo)) == 1 and b"throwaway" not in key_files(repo)[0].read_bytes()
        assert password_by(k, key=key.lower().replace("-", " ").replace("0", "o"), repo="1") == "throwaway"
        i = next(i for i, c in enumerate(key) if c in "23456")
        status, said = k.ask("/api/recovery/use", {"key": key[:i] + "7" + key[i + 1:], "repo": "1"})
        assert status == 401 and "typing mistake" in said["detail"]
        assert k.ask("/api/recovery/use", {"key": key, "repo": "2"})[0] == 401, "one it doesn't cover"
        held = [str(p) for p in k.root.rglob("*") if p.is_file() and any(w in p.read_bytes() for w in (key.encode(), key.replace("-", "").encode()))]
        assert held == []
    assert {p.name: p.read_bytes() for p in repo.storage.glob("kopia.*")} == kept
    repo.verify()
    # Another computer, which has the drive and the key
    with box.kopialens(other, name="new computer") as k:
        assert password_by(k, key=key, folder=str(repo.storage)) == "throwaway"
        shutil.copy(key_files(repo)[0], other.storage)
        assert k.ask("/api/recovery/use", {"key": key, "folder": str(other.storage)})[0] == 401, "a password isn't given for another repository"


def test_it_follows_a_new_password(box):
    repo = box.usual()
    with box.kopialens(repo, gate=box.gate()) as k:
        key = make(k, passwords={"1": "throwaway"})["key"]
        k.post("/api/recovery/repository", {"repo": "1", "allow": True})
        k.post("/api/repository/password", {"repo": "1", "current": "throwaway", "new": "the second one"})
        until(lambda: password_by(k, key=key, folder=str(repo.storage)), lambda p: p == "the second one")
        assert password_by(k, key=key, folder=str(repo.storage)) == "the second one"
        assert repo.opens_with("the second one") and not repo.opens_with("throwaway")
        # Somebody else may have the key: a new one, and new passwords
        second = make(k, leaked=True, passwords={"1": "the second one"})
        assert second["state"]["renewing"] == ["1"]
        assert until(lambda: k.ask("/api/recovery/use", {"key": key, "repo": "1"})[0], lambda status: status == 401) == 401
        assert k.ask("/api/recovery/renew", {"repo": "1", "new": "the third one", "ticket": "0" * 32})[0] == 400
        k.post("/api/recovery/renew", {"repo": "1", "new": "the third one", "ticket": second["ticket"]})
        assert password_by(k, key=second["key"], repo="1") == "the third one"
        assert repo.opens_with("the third one") and not repo.opens_with("the second one")
        assert until(lambda: len(key_files(repo)), lambda n: n == 1) == 1
        k.post("/api/recovery/off", {})
        assert not key_files(repo)
    assert repo.opens_with("the third one")


def test_a_forgotten_sign_in(box):
    """From another device. It ends every other session."""
    with box.kopialens(box.usual()) as k:
        k.post("/api/account/create", {"username": "ada", "password": PASSWORD})
        k.post("/api/encryption/setup", {"password": PASSWORD, "level": "index"})
        assert k.ask("/api/recovery/new", {"password": "not this one"})[0] == 401
        key = until(lambda: k.ask("/api/recovery/new", {"password": PASSWORD}), lambda x: x[0] == 200, every=1)[1]
        k.post("/api/recovery/confirm", {"id": key["id"], "ending": key["key"][-4:]})
        k.post("/api/encryption/lock")
        own = list(k.jar)
        k.jar.clear()
        assert k.ask("/api/recovery/use", {"key": key["key"], "repo": "1"})[0] == 401, "not without signing in"
        k.ask("/api/auth/recover", form={"recovery_key": key["key"], "new": "a new password", "confirm": "a new password"})
        status, said = k.ask("/api/account")
        assert status == 200 and said["encryption"]["unlocked"]
        k.jar.clear()
        for cookie in own:
            assert isinstance(cookie, http.cookiejar.Cookie)
            k.jar.set_cookie(cookie)
        assert k.ask("/api/account")[0] == 401


def test_a_dead_computer(box):
    """The copy folder on another drive and the key bring everything back."""
    repo, copy = box.usual(), box.root / "another drive"
    install = box.kopialens(repo, gate=box.gate(), index_backup_dir=str(copy))
    with install as k:
        k.index()
        k.post("/api/settings", {"kopialens": {"theme": "dark"}})
        key = make(k, passwords={"1": "throwaway"})["key"]
        k.post("/api/index/backups/copy")
        said = until(lambda: k.get("/api/index/backups"), lambda b: not b["copying"] and (b["config"] or {}).get("by_key"))
        assert said["config"]["by_key"] == 1
        found = k.get("/api/search", repo="1", limit=100)["results"]
    shutil.rmtree(install.data)
    shutil.rmtree(repo.config.parent)
    assert not any(b"throwaway" in p.read_bytes() for p in copy.rglob("*") if p.is_file())
    new = box.kopialens(name="new computer", gate=box.gate("gate of the new one"))
    with new as k:
        assert k.get("/api/index/backups/look", dir=str(copy))["by_key"] == 1
        assert k.ask("/api/index/backups/take-over", {"dir": str(copy), "secret": "0" * 32})[0] == 401
        assert k.post("/api/index/backups/take-over", {"dir": str(copy), "secret": key})["connected"] == ["1"]
    with new as k:
        assert k.post("/api/setup/probe", {"repo": "1"})["ok"]
        assert k.get("/api/search", repo="1", limit=100)["results"] == found
        assert k.post("/api/recovery/check", {"key": key})["repos"] == ["1"]

