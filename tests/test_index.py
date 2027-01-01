"""The index says the same as one that was made anew, whatever happened on the way."""
from __future__ import annotations

import json
import shutil
import tempfile
from pathlib import Path

import psutil

from support.kopia import Repository
from support.server import end, holding, until

PASSWORD = "a password for the tests"


def says(k, repo) -> dict:
    """What people see of it, without the time it was made."""
    drop = {"generation", "computed_at", "elapsed", "took", "cached", "took_ms", "seconds", "stamp", "index_at", "partial", "ranked"}

    def clean(value):
        if isinstance(value, dict):
            return {key: clean(v) for key, v in value.items() if key not in drop}
        return [clean(v) for v in value] if isinstance(value, list) else value

    docs = repo.source("docs")
    return clean({"search": k.get("/api/search", repo="1", limit=500, sort="full_path", dir="asc"), "folders": k.get("/api/search/group-by-folder", repo="1", sort="physical"),
                  "dashboard": k.get("/api/dashboard", repo="1")["rows"], "snapshots": [[s["id"], s["physical"], s["churn"], s["reclaimable"]] for s in k.get("/api/snapshots", repo="1", source=docs)["snapshots"]],
                  "tree": k.get("/api/tree", repo="1", source=docs, prefix=repo.path("docs"), mode="all")})


def test_continued_or_made_anew(box):
    repo = box.usual()
    with box.kopialens(repo) as k:
        k.index()
        repo.write("docs/later.txt", b"later" * 100)
        (repo.files / "docs" / "b.txt").unlink()
        repo.back_up("docs")
        repo.kopia("snapshot", "delete", repo.snapshots("docs")[1]["id"], "--delete")
        k.do("remove_files", {"files": [{"source": repo.source("docs"), "full_path": repo.path("docs/sub/deep.dat")}], "sources": [repo.source("docs")]})
        repo.back_up("media")
        k.index()
        continued = says(k, repo)
        k.index(full=True)
        assert continued == says(k, repo)
        names = {r["name"] for r in continued["search"]["results"]}
        assert "later.txt" in names and "b.txt" in names and "deep.dat" not in names


def test_free_space_is_that_of_the_storage(box):
    """Not that of the disk around it, which a list of the computer's disks names for network folders and the like."""
    memory = Path("/dev/shm")
    place = Path(tempfile.mkdtemp(prefix="kopialens-", dir=memory if memory.is_dir() else None))
    try:
        repo = Repository(place / "one").create()
        repo.write("docs/a.txt", "a")
        repo.back_up("docs")
        with box.kopialens(repo) as k:
            k.index()
            told, true = k.get("/api/stats", repo="1")["parsed"], shutil.disk_usage(repo.storage)
            assert told["capacity"] == true.total
            assert abs(told["available"] - true.free) < true.total / 50
            [row] = json.loads((k.data / "repos.json").read_text(encoding="utf-8"))["repos"]
            assert row["capacity"]["capacity"] == true.total
    finally:
        shutil.rmtree(place, ignore_errors=True)


def test_kopialens_and_the_run_die_in_the_middle(box):
    repo, gate = box.usual(), box.gate()
    install = box.kopialens(repo, gate=gate)
    with install as k:
        k.index()
        before = says(k, repo)
        repo.back_up("docs")
        gate.hold("-l")
        k.post("/api/index/build", repo="1", full="true")
        gate.wait("-l")
        assert k.is_indexing()
        end(k.die())
    gate.release("-l")
    with install as k:
        run = until(lambda: next(iter(k.get("/api/index/runs")["runs"]), {}), lambda r: r.get("ok") is False)
        assert run["ok"] is False and not k.is_indexing()
        assert says(k, repo)["search"] == before["search"], "the last good index is still there"
        k.index()
        continued = says(k, repo)
        k.index(full=True)
        assert continued == says(k, repo)
        assert not list(k.data.glob("index_*_repo1.*")), "nothing of the broken run is left"


def test_kopias_helper_dies_during_a_run(box):
    """The run reads through a kopia server of its own. It once waited for hours for one that was gone."""
    repo, gate = box.usual(), box.gate()
    with box.kopialens(repo, gate=gate) as k:
        # `content list -l`: the run asks for it once its helper answers
        gate.hold("-l")
        k.post("/api/index/build", repo="1")
        gate.wait("-l")
        helper = k.kopias("server")
        assert helper
        end(helper)
        gate.release("-l")
        assert until(lambda: k.is_indexing(), lambda on: not on, 60) is False
        run = k.get("/api/index/runs")["runs"][0]
        assert run["ok"], run
        made = says(k, repo)
        k.index(full=True)
        assert made == says(k, repo)


def spoil(k) -> None:
    folder = k.data / "engine" / "repo1"
    table = folder / json.loads((folder / "manifest.json").read_text(encoding="utf-8"))["tables"]["rows"][0]
    raw = table.read_bytes()
    table.write_bytes(raw[:4] + bytes(len(raw) - 204) + raw[-200:])


def test_a_damaged_index(box):
    """The one before it takes its place. Without one it says so, and the next run makes it anew."""
    repo = box.usual()
    install = box.kopialens(repo)
    with install as k:
        k.index(full=True)
        k.index(full=True)
        good = says(k, repo)
    spoil(install)
    with install as k:
        assert says(k, repo) == good
        assert until(lambda: [a for a in k.alerts() if "backup copy" in a["title"]]), "people are told"
    shutil.rmtree(install.data / "engine" / "repo1" / "versions")
    spoil(install)
    with install as k:
        status, said = k.ask("/api/search", repo="1")
        assert status >= 500 and "damaged" in json.dumps(said)
        k.index()
        assert says(k, repo) == good


def test_encrypted(box):
    """The same answers, and no file of KopiaLens holds a readable name from the backups."""
    repo = box.usual()
    repo.write("docs/a very secret name.txt", b"x")
    repo.back_up("docs")
    install = box.kopialens(repo)

    def names() -> list[str]:
        return holding(install.data, *(w for text in ("a very secret name", "deep.dat", "film.bin") for w in (text.encode(), text.encode("utf-16-le"))))

    with install as k:
        k.index()
        k.do("remove_files", {"files": [{"source": repo.source("media"), "full_path": repo.path("media/film.bin")}], "sources": [repo.source("media")], "dry": True})
        plain = says(k, repo)
        assert names(), "or this test proves nothing"
        k.post("/api/encryption/setup", {"password": PASSWORD, "level": "full"})
        started = k.post("/api/encryption/level", {"level": "full"})
        assert k.end_of(started["started"])["state"] == "done"
        assert says(k, repo) == plain
        until(names, lambda left: not left)
    assert names() == []
    with install as k:
        assert k.ask("/api/search", repo="1")[0] == 423
        assert k.ask("/api/encryption/unlock", {"password": "not this one"})[0] == 401
        k.post("/api/encryption/unlock", {"password": PASSWORD})
        until(lambda: k.ask("/api/search", repo="1")[0] == 200)
        assert says(k, repo) == plain
        k.index(full=True)
        assert says(k, repo) == plain
        assert names() == []
    assert psutil.pid_exists(install.process.pid) is False
