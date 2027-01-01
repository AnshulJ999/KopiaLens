"""Backups that KopiaLens makes itself, and what it does beside other programs that make them."""
from __future__ import annotations

import json
import os
import random
import shutil
import subprocess
import sys

import psutil
import pytest

from support.kopia import KOPIA, NO_WINDOW, environment
from support.server import end, until


def servers(repo) -> list[psutil.Process]:
    """kopia servers that have this repository open."""
    found = []
    for p in psutil.process_iter(["cmdline"]):
        words = p.info["cmdline"] or []
        if str(repo.config) in words and "server" in words and "start" in words:
            found.append(p)
    return found


@pytest.mark.waits
def test_planned_backups_go_on_for_a_minute(box):
    """Behind a small program that starts the real kopia, as Scoop and Chocolatey install it: KopiaLens once took its own kopia for
    another program's, and stopped the backups."""
    repo, gate = box.usual(), box.gate()
    repo.kopia("policy", "set", repo.path("docs"), "--snapshot-interval", "10s")
    install = box.kopialens(repo, gate=gate)
    with install as k:
        k.run_backups()
        # It looks for other programs' servers every few seconds
        seen = set()
        until(lambda: seen.add(k.get("/api/engine/repo", repo="1")["status"]["state"]), lambda _: len(repo.snapshots("docs")) >= 8, 60, 1)
        assert seen == {"running"}
        assert len(repo.snapshots("docs")) >= 8
        assert {a["level"] for a in k.alerts()} <= {"info"}
        k.process.terminate()
        k.process.wait(30)
    assert until(lambda: servers(repo), lambda s: not s, 20) == [], "nothing stays when KopiaLens ends"


@pytest.mark.waits
def test_it_gives_way_to_another_program_and_comes_back(box):
    repo = box.usual()
    with box.kopialens(repo) as k:
        k.run_backups()
        other = psutil.Popen([KOPIA, "--config-file", str(repo.config), "server", "start", "--insecure", "--without-password", "--address=127.0.0.1:0"], env=environment(repo.home, KOPIA_PASSWORD="throwaway"),
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=NO_WINDOW)
        try:
            assert k.backups("1", "blocked")
            assert until(lambda: servers(repo), lambda s: len(s) == 1, 20) == [other]
            assert until(lambda: [a for a in k.alerts() if a["level"] == "warn"]), "people are told"
        finally:
            end([other])
        assert k.backups("1", "running")


def test_kopiaui_gets_a_repository_back(box):
    """KopiaLens takes it over with a connection of its own, and puts KopiaUI's in its place again when it hands it back."""
    repo = box.usual()
    install = box.kopialens(repo, gate=box.gate())
    home = install.root / "home"
    theirs = {"win32": home / "roaming", "darwin": home / "Library" / "Application Support"}.get(sys.platform, home / ".config") / "kopia" / "repository-1.config"
    theirs.parent.mkdir(parents=True, exist_ok=True)
    for file in repo.config.parent.iterdir():
        shutil.copy(file, theirs.parent / file.name.replace("repository.config", theirs.name))
    connection = theirs.read_bytes()
    rows = json.loads((install.data / "repos.json").read_text(encoding="utf-8"))
    rows["repos"][0]["config_file"] = str(theirs)
    (install.data / "repos.json").write_text(json.dumps(rows), encoding="utf-8")
    with install as k:
        view = lambda: k.get("/api/engine/repo", repo="1")["view"]
        take = {"repo": "1", "choice": "kopialens", "how": "move"}
        status, said = k.ask("/api/engine/choice", {**take, "password": "wrong"})
        assert status >= 400 and said["detail"] == "That isn't this repository's password."
        assert theirs.read_bytes() == connection and not view()["kopiaui_gets_back"]
        k.post("/api/engine/choice", {**take, "password": "throwaway"})
        assert k.backups("1", "running") and not theirs.exists() and view()["kopiaui_gets_back"]
        k.post("/api/engine/choice", {"repo": "1", "choice": "external", "how": "share", "password": ""})
        assert theirs.read_bytes() == connection and not view()["kopiaui_gets_back"] and view()["kopiaui_config"]


def test_paused_or_read_only_has_no_kopia_server(box):
    repo = box.usual()
    with box.kopialens(repo) as k:
        k.run_backups()
        assert len(servers(repo)) == 1
        for stop, state, go_on in ((("/api/engine/pause", {"hours": 2}), "paused", ("/api/engine/resume", {})),
                                   (("/api/write-mode", {"repo": "1", "mode": "read_only"}), "write_mode", ("/api/write-mode", {"repo": "1", "mode": "full"})),
                                   (("/api/engine/choice", {"repo": "1", "choice": "external"}), "off", None)):
            k.post(*stop)
            assert k.backups("1", state)
            assert until(lambda: servers(repo), lambda s: not s, 40) == []
            if go_on:
                k.post(*go_on)
                assert k.backups("1", "running")


def test_a_backup_by_hand_and_one_that_is_stopped(box):
    repo = box.usual()
    repo.write("large/large.bin", random.Random(2).randbytes(40_000_000))
    with box.kopialens(repo) as k:
        for through_server in (False, True):
            if through_server:
                k.run_backups()
            j = k.do("snapshot_create", {"source": repo.source("docs"), "description": "by hand", "via_server": through_server})
            newest = repo.snapshots("docs")[-1]
            assert newest["rootEntry"]["summ"]["files"] == sum(len(f) for _, _, f in os.walk(repo.files / "docs"))
            assert through_server or (j["snapshot_id"] == newest["id"] and newest["description"] == "by hand")
        k.post("/api/engine/choice", {"repo": "1", "choice": "external"})
        until(lambda: servers(repo), lambda s: not s)
        repo.kopia("repository", "throttle", "set", "--upload-bytes-per-second", "8000000")
        job = k.begin("snapshot_create", {"source": repo.source("large"), "path": repo.path("large")})
        working = until(lambda: k.kopias("create"))
        assert working
        k.post("/api/jobs/stop", {"job_id": job})
        assert k.end_of(job)["state"] == "stopped"
        assert not psutil.wait_procs(working, timeout=10)[1]
    assert not repo.snapshots("large"), "no half snapshot counts as a whole one"
    repo.verify()


def damage_files(repo) -> None:
    """One place in each file that holds what was backed up."""
    for blob in repo.storage.rglob("*.f"):
        if blob.relative_to(repo.storage).parts[0].startswith("p"):
            blob.chmod(0o600)
            with open(blob, "r+b") as f:
                f.seek(blob.stat().st_size // 2)
                f.write(b"XXXX")


def damage_a_folder(repo) -> None:
    """The list of what is in it. kopia still has a good one on this computer."""
    good = repo.cache.with_name("good cache")
    shutil.copytree(repo.cache, good)
    repo.damage(repo.snapshots("docs")[0]["rootEntry"]["obj"])
    shutil.rmtree(repo.cache, ignore_errors=True)
    shutil.copytree(good, repo.cache)


@pytest.mark.parametrize("percent, damage", [(100, damage_files), (0, damage_a_folder)], ids=["files", "folders"])
def test_verify_reads_the_storage(box, percent, damage):
    """kopia itself reads from its cache on this computer, and calls a damaged repository fine."""
    repo = box.usual()
    with box.kopialens(repo) as k:
        assert not k.do("snapshot_verify", {"percent": percent})["errors"]
        repo.kopia("snapshot", "verify", f"--verify-files-percent={percent}")
        damage(repo)
        repo.kopia("snapshot", "verify", f"--verify-files-percent={percent}")       # raises if kopia notices, and then this test proves nothing
        bad = k.end_of(k.begin("snapshot_verify", {"percent": percent}))
        assert bad["errors"] and bad["error"]
