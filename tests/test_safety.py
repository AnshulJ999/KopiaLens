"""Rules that hold for the whole program, also for a route that is added tomorrow: the list of routes comes from the code."""
from __future__ import annotations

import re
import sys
import time

import pytest

from support import build
from support.server import holding, until

sys.path.insert(0, str(build.ROOT / "packaging"))
import api_routes  # noqa: E402

ROUTES = sorted(api_routes.served())
PASSWORD = "a password nobody may read"

# Asked before anybody can be signed in
OPEN = {("post", "/api/auth/login"), ("post", "/api/auth/logout"), ("post", "/api/auth/recover"), ("post", "/api/auth/reset"), ("get", "/api/onboarding/state"), ("post", "/api/onboarding/setup-code"),
        ("post", "/api/helper/join")}       # with a code that lasts some minutes

# They work something out or show it, and change nothing. Everything else that isn't a GET is refused to a token that may only read.
LOOKING = {
    "/api/actions/batch-detail", "/api/actions/browse-folder", "/api/actions/mount-browse", "/api/actions/mount-open", "/api/actions/remove-detail", "/api/actions/remove-list", "/api/actions/remove-plan",
    "/api/actions/unmount", "/api/actions/unmount-all", "/api/config-backups/import", "/api/delete/plan", "/api/delete/stats", "/api/drives/check", "/api/drives/presence", "/api/folder/detail", "/api/help/check-updates",
    "/api/newsnap/measure", "/api/policies/diff", "/api/policies/exclusion-targets", "/api/policies/exclusion-variants", "/api/policies/multi-plan", "/api/policies/preview", "/api/policies/price", "/api/policies/resolve", "/api/policies/retention-effect",
    "/api/prune/plan", "/api/prune/price", "/api/restore/check", "/api/restore/check/{id}/stop", "/api/restore/open", "/api/restore/plan", "/api/search/folder-values", "/api/search/folder-versions", "/api/search/versions",
    "/api/setup/probe", "/api/simulate", "/api/simulate/all", "/api/snapshots/analyze", "/api/snapshots/analyze-all", "/api/tree/holders",
}
# They hand out secrets
SECRET = {"/api/tokens", "/api/approvals", "/api/config-backups/export"}


def address(path: str) -> str:
    """With something in place of its variables. The settings may be exported by a token, accounts and keys never."""
    return re.sub(r"\{\w+\}", "1", path) + ("?groups=settings,accounts,keys" if path.endswith("/export") and "config" in path else "")


def test_no_route_answers_without_signing_in(box):
    with box.kopialens(box.repository()) as k:
        k.post("/api/account/create", {"username": "ada", "password": PASSWORD})
        k.jar.clear()
        # Nothing is sent along: who refuses a request may close the connection before all of it has arrived
        answered = {(method, path): k.ask(address(path), method=method.upper())[0] for method, path in ROUTES if (method, path) not in OPEN}
        assert len(answered) > 250
        assert {route: status for route, status in answered.items() if status != 401} == {}


def test_a_token_that_may_only_read(box):
    repo = box.usual()
    with box.kopialens(repo) as k:
        k.index()
        k.post("/api/account/create", {"username": "ada", "password": PASSWORD})
        token = k.post("/api/tokens", {"name": "reader", "mode": "read_only"})["secret"]
        assert k.ask("/api/search", token=token, repo="1")[0] == 200
        wrong = {}
        for method, path in ROUTES:
            looks = method == "get" and path not in SECRET or path in LOOKING
            if (method, path) in OPEN or looks or path.startswith("/api/helper/"):
                continue
            status, said = k.ask(address(path), method=method.upper(), token=token)
            if status not in (401, 403):
                wrong[method, path] = (status, str(said)[:200])
        assert wrong == {}


def test_read_only_refuses_whatever_changes_a_repository(box):
    repo, gate = box.usual(), box.gate()
    with box.kopialens(repo, gate=gate) as k:
        k.index()
        ids, docs = [s["id"] for s in repo.snapshots("docs")], repo.source("docs")
        backup = k.post("/api/policies/backup", {"repo": "1"})["backup"]["name"]
        k.post("/api/write-mode", {"repo": "1", "mode": "read_only"})
        stored, of_policies = repo.stored(), repo.kopia("policy", "export")
        file = {"source": docs, "full_path": repo.path("docs/a.txt")}
        jobs = {"remove_files": {"files": [file], "sources": [docs]}, "prune_versions": {"items": [{"obj": repo.object_of(repo.snapshots("docs")[0], "a.txt"), "snapshot_ids": ids[:1]}], "full_path": file["full_path"]},
                "snapshot_delete": {"snapshot_ids": ids[:1]}, "source_delete": {"source": docs}, "maintenance": {"full": True}, "policy_write": {"writes": [{"target": "global", "add": ["*.x"]}]},
                "snapshot_create": {"source": docs}, "snapshot_pin": {"snapshot_ids": ids[:1], "pin_name": "x"}, "move_history": {"from": docs, "to": repo.source("media")}, "restore": {"source_id": ids[0], "target": str(box.root / "out")}}
        routes = {"/api/engine/choice": {"choice": "kopialens", "password": "throwaway"}, "/api/engine/snapshot": {"source": docs}, "/api/engine/snapshot-description": {"snapshot_id": ids[0], "description": "x", "password": "throwaway"},
                  "/api/stats/description": {"description": "x"}, "/api/repository/limits": {"upload": 5}, "/api/repository/password": {"current": "throwaway", "new": "another one"},
                  "/api/policies/save": {"target": "global", "changes": {"add": ["*.x"]}, "confirmed": True}, "/api/policies/restore": {"name": backup, "confirmed": True}, "/api/notify/profile": {"name": "x", "type": "webhook"}, "/api/notify/profile/delete": {"name": "x"}}
        calls = len(gate.calls())
        said = {**{kind: k.ask("/api/jobs/start", {"kind": kind, "repo": "1", "params": params})[0] for kind, params in jobs.items()}, **{path: k.ask(path, {"repo": "1", **body})[0] for path, body in routes.items()}}
        assert {what: status for what, status in said.items() if status != 403} == {}
        # The address can't name another repository than the body does
        assert k.ask("/api/policies/save", {"repo": "1", "target": "global", "changes": {"add": ["*.x"]}, "confirmed": True}, repo="2")[0] == 403
        assert not [c for c in gate.calls()[calls:] if re.search(r"\b(set|create|delete|remove-files|run|import|pin|change-password)\b", c)]
    assert repo.stored() == stored and repo.kopia("policy", "export") == of_policies
    assert repo.opens_with("throwaway") and not (box.root / "out").exists()


def test_no_password_is_written_anywhere(box):
    repo, install = box.usual(), box.kopialens(gate=box.gate())
    with install as k:
        k.post("/api/account/create", {"username": "ada", "password": PASSWORD})
        # The first one: KopiaLens knows no repository yet
        k.post("/api/setup/connect", {"provider": "filesystem", "fields": {"path": str(repo.storage)}, "password": "throwaway", "name": "One"})
        until(lambda: k.get("/api/repos")["repos"])
        one = k.get("/api/repos")["repos"][0]["id"]
        k.index(one)
        k.post("/api/encryption/setup", {"password": PASSWORD, "level": "index"})
        k.post("/api/repository/password", {"repo": one, "current": "throwaway", "new": "the next repository password"})
        k.ask("/api/encryption/unlock", {"password": "a wrong one with letters"})
        k.do("snapshot_verify", {"percent": 100}, one)
    assert holding(install.root, *(w.encode() for w in (PASSWORD, "the next repository password", "a wrong one with letters"))) == []
    assert list((install.root / "home" / "temp").glob("kopialens-read-*")) == [], "a copy of the connection stayed behind"
    assert repo.opens_with("the next repository password")


@pytest.mark.waits
def test_left_alone_it_leaves_kopia_alone(box):
    """The tray icon asks every three seconds, and that once started kopia 3,600 times a day."""
    repo, gate = box.usual(), box.gate()
    repo.grow_old()
    with box.kopialens(repo, gate=gate, light_mode="always", light_interval=60) as k:
        k.index()
        key = k.post("/api/recovery/new", {"passwords": {"1": "throwaway"}})
        k.post("/api/recovery/confirm", {"id": key["id"], "ending": key["key"][-4:]})
        k.get("/api/dashboard", repo="1")
        until(lambda: len(gate.calls()), lambda n: time.sleep(4) or len(gate.calls()) == n, 40)
        calls, stored, end = gate.calls(), repo.stored(), time.monotonic() + 62
        while time.monotonic() < end:
            for path in ("/api/shell/state", "/api/engine/status", "/api/index/freshness"):
                k.get(path)
            time.sleep(3)
        # Only Windows lets the files look as if they had been created long ago. Elsewhere kopia is asked once more, when it has
        # certainly seen the newest of them
        more = gate.calls()[len(calls):]
        assert len(more) <= (sys.platform != "win32"), more
        assert repo.stored() == stored


@pytest.mark.waits
def test_what_another_program_backs_up_shows_by_itself(box):
    """The other side of leaving kopia alone: one question is enough."""
    repo, gate = box.usual(), box.gate()
    repo.grow_old()
    with box.kopialens(repo, gate=gate) as k:
        k.get("/api/sources", repo="1")
        asked = len(gate.calls("snapshot list"))
        repo.write("another folder/a.txt", b"x")
        repo.back_up("another folder")
        assert until(lambda: repo.source("another folder") in k.get("/api/sources", repo="1")["sources"], seconds=80, every=1)
        assert len(gate.calls("snapshot list")) - asked <= 2
