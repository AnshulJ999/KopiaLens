"""Changes that meet: one waits for the other, one is stopped, or KopiaLens ends in between. kopia says what is left."""
from __future__ import annotations

import random
import subprocess
import sys

import psutil

from support.kopia import KOPIA, NO_WINDOW, environment
from support.server import until


def removal(repo, *names):
    return {"files": [{"source": repo.source("docs"), "full_path": repo.path(f"docs/{n}")} for n in names], "sources": [repo.source("docs")]}


def test_three_deletes_behind_an_index_run(box):
    """kopia gives a snapshot a new id whenever files are taken out of it, so the later ones name ids that are gone by then."""
    repo, gate = box.usual(), box.gate()
    with box.kopialens(repo, gate=gate) as k:
        k.index()
        before, snaps = repo.held("docs"), repo.snapshots("docs")
        times, ids = list(before), [s["id"] for s in snaps]
        gate.hold("index", "content")
        k.post("/api/index/build", repo="1", full="true")
        until(lambda: gate.calls("index") or gate.calls("content"))
        of_a = repo.object_of(snaps[0], "a.txt")
        jobs = [k.begin("remove_files", removal(repo, "b.txt")),
                k.begin("prune_versions", {"items": [{"obj": of_a, "snapshot_ids": ids[:2]}], "full_path": repo.path("docs/a.txt")}),
                k.begin("snapshot_delete", {"snapshot_ids": [ids[2]]})]
        waiting = until(lambda: [k.job(j) for j in jobs], lambda all_of_them: [j.get("in_line") for j in all_of_them] == [1, 2, 3])
        assert [j["started"] for j in waiting] == [None] * 3
        assert waiting[0]["progress_text"] == "Waiting for indexing to finish"
        assert repo.held("docs") == before
        gate.release("index", "content")
        ends = [k.end_of(j) for j in jobs]
        assert [(j["state"], j["errors"]) for j in ends] == [("done", 0)] * 3, [j["lines"] for j in ends]
        assert ends[0]["finished"] <= ends[1]["started"] and ends[1]["finished"] <= ends[2]["started"]
    # A prune goes by content, so the copy of a.txt in the same snapshots goes, too
    gone = {times[0]: {"a.txt", "sub/copy of a.txt", "b.txt"}, times[1]: {"a.txt", "sub/copy of a.txt", "b.txt"}, times[3]: {"b.txt"}}
    assert repo.held("docs") == {at: {n: o for n, o in before[at].items() if n not in names} for at, names in gone.items()}
    repo.verify()


def test_a_pin_and_a_description_during_a_delete(box):
    """kopia writes a snapshot anew for each of them. Two at a time would leave it twice."""
    repo, gate = box.usual(), box.gate()
    with box.kopialens(repo, gate=gate) as k:
        k.index()
        before, ids = repo.held("docs"), [s["id"] for s in repo.snapshots("docs")]
        gate.hold("remove-files")
        first = k.begin("remove_files", removal(repo, "b.txt"))
        gate.wait("remove-files")
        pin = k.begin("snapshot_pin", {"snapshot_ids": [ids[3]], "remove": False, "pin_name": "keep"})
        assert until(lambda: k.job(pin)["progress_text"]) == "Waiting for the delete to finish"
        gate.release("remove-files")
        assert [k.end_of(j)["state"] for j in (first, pin)] == ["done", "done"]
        # The id is the one from before the delete, as an open page still has it
        k.post("/api/engine/snapshot-description", {"repo": "1", "snapshot_id": ids[2], "description": "a note", "password": "throwaway"})
    rows = repo.snapshots("docs")
    assert repo.held("docs") == {at: {n: o for n, o in names.items() if n != "b.txt"} for at, names in before.items()}
    assert len(rows) == 4
    assert rows[3]["pins"] == ["keep"] and rows[2]["description"] == "a note"


def test_stopped_or_forbidden_while_it_waits(box):
    repo, gate = box.usual(), box.gate()
    with box.kopialens(repo, gate=gate) as k:
        k.index()
        stored = repo.stored()
        gate.hold("index", "content")
        k.post("/api/index/build", repo="1", full="true")
        until(lambda: gate.calls("index") or gate.calls("content"))
        stopped, late = k.begin("remove_files", removal(repo, "a.txt")), k.begin("remove_files", removal(repo, "b.txt"))
        k.post("/api/jobs/stop", {"job_id": stopped})
        assert k.end_of(stopped)["state"] == "stopped"
        k.post("/api/write-mode", {"repo": "1", "mode": "read_only"})
        gate.release("index", "content")
        end = k.end_of(late)
        assert end["state"] == "failed" and "Read-only" in end["error"]
        assert not gate.calls("remove-files")
        assert [(r["event"], r["action"]) for r in k.audit() if r["action"] == "remove-files"] == [("canceled", "remove-files"), ("executed", "remove-files")]
    assert repo.stored() == stored


def test_kopialens_dies_while_one_delete_runs_and_another_waits(box):
    repo, gate = box.usual(), box.gate()
    install = box.kopialens(repo, gate=gate)
    with install as k:
        k.index()
        before = repo.held("docs")
        gate.hold("remove-files")
        running = k.begin("remove_files", removal(repo, "b.txt"))
        gate.wait("remove-files")
        waiting = k.begin("remove_files", removal(repo, "a.txt"))
        left = k.die()
        assert any(p.is_running() for p in left), "kopia goes on without KopiaLens"
    with install as k:
        assert until(lambda: k.ask("/api/jobs/status", job_id=running)[0], lambda status: status == 200) == 200
        assert k.job(running)["state"] == "running"
        third = k.begin("remove_files", removal(repo, "new.txt"))
        gate.release("remove-files")
        assert k.end_of(running)["state"] == "interrupted"
        assert k.end_of(third)["state"] == "done"
        assert k.job(waiting)["state"] == "stopped"
        assert next(r["action"] for r in k.audit() if r["event"] == "interrupted") == "remove-files"
        psutil.wait_procs(left, timeout=20)
    held = repo.held("docs")
    # Except on Windows, kopia ends at the first line that nobody reads any more. Then the interrupted delete took nothing away
    gone = {"new.txt"} if sys.platform != "win32" and "b.txt" in str(held) else {"b.txt", "new.txt"}
    assert held == {at: {n: o for n, o in names.items() if n not in gone} for at, names in before.items()}
    repo.verify()


def test_a_backup_waits_for_maintenance_without_safety(box):
    """Such a maintenance may take away what a backup beside it has just written."""
    repo, gate = box.usual(), box.gate()
    with box.kopialens(repo, gate=gate) as k:
        k.run_backups()
        gate.hold("maintenance")
        care = k.begin("maintenance", {"full": True, "safety": "none"})
        gate.wait("maintenance")
        assert k.backups("1", "maintenance"), "the backups make room"
        backup = k.begin("snapshot_create", {"source": repo.source("docs"), "via_server": True})
        assert until(lambda: k.job(backup)["progress_text"]) == "Waiting for maintenance to finish"
        assert k.ask("/api/engine/snapshot", {"repo": "1", "source": repo.source("docs")})[0] == 409
        assert len(repo.snapshots("docs")) == 4
        gate.release("maintenance")
        care, backup = k.end_of(care), k.end_of(backup)
        assert care["state"] == backup["state"] == "done" and care["finished"] <= backup["started"]
    assert len(repo.snapshots("docs")) == 5
    repo.verify()


def test_deleted_files_that_come_back(box):
    """A backup by another program runs while a file is deleted. When kopia tidies up its records during both, the old snapshots are
    there again beside the new ones: people are told, and can remove exactly those."""
    repo = box.usual()

    def records() -> int:
        return len(repo.kopia("content", "list", "--prefix=m").splitlines())

    def packs() -> int:
        """Of these the backup writes the first one after it has read the records."""
        return sum(b.relative_to(repo.storage).as_posix().startswith("p") for b in repo.storage.rglob("*.f"))

    # kopia tidies up once there are 16 blocks of records
    for i in range(20):
        if records() >= 15:
            break
        repo.write("docs/new.txt", f"round {i}")
        repo.back_up("docs")
    assert records() == 15
    repo.write("large/large.bin", random.Random(5).randbytes(60_000_000))
    slowly = box.root / "slow.config"
    repo.kopia("repository", "connect", "filesystem", "--path", repo.storage, "--cache-directory", box.root / "slow-cache", "--override-username=ada", "--override-hostname=desk", config=slowly)
    repo.kopia("repository", "throttle", "set", "--upload-bytes-per-second", "12000000", config=slowly)
    with box.kopialens(repo) as k:
        k.index()
        before, had = repo.held("docs"), packs()
        old = {s["id"] for s in repo.snapshots("docs")}
        other = psutil.Popen([KOPIA, "--config-file", str(slowly), "snapshot", "create", repo.path("large")], env=environment(repo.home, KOPIA_PASSWORD="throwaway"), stdin=subprocess.DEVNULL,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=NO_WINDOW)
        until(lambda: other.poll() is not None or packs() > had, every=0.02)
        other.suspend()
        assert other.poll() is None, "the backup was over too soon"
        k.do("remove_files", removal(repo, "b.txt"))
        assert not k.get("/api/index/notices")["notices"]
        other.resume()
        other.wait(60)
        back = {s["id"] for s in repo.snapshots("docs")} & old
        assert back, "kopia lists the old ones again, or this test proves nothing"
        k.get("/api/sources", repo="1", force="true")
        notices = until(lambda: k.get("/api/index/notices")["notices"])
        assert [(n["kind"], set(n["snapshots"])) for n in notices] == [("files-back", back)]
        k.do("snapshot_delete", {"snapshot_ids": notices[0]["snapshots"], "beside_newer": True})
        assert not k.get("/api/index/notices")["notices"]
    assert repo.held("docs") == {at: {n: o for n, o in names.items() if n != "b.txt"} for at, names in before.items()}
    assert len(repo.snapshots("docs")) == len(before)
