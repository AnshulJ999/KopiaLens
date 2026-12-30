"""A drive comes back by a plan of many restores, also when something goes wrong on the way. It says "done" only when it is."""
from __future__ import annotations

import json
import os
import shutil
import time
from pathlib import Path

from support.server import until
from test_drives import set_up

NAMES = ("alpha", "beta", "gamma", "delta")


def files_in(folder: Path) -> dict[str, bytes]:
    return {p.relative_to(folder).as_posix(): p.read_bytes() for p in folder.rglob("*") if p.is_file()} if folder.exists() else {}


def four(box, gate=None):
    """Four folders with a backup each, so four restores one after the other: a repository, its files, and an install."""
    repo = box.repository()
    for n, name in enumerate(NAMES, 1):
        for i in range(25):
            repo.write(f"{name}/{i}.txt", f"{name} {i} " * 100 * n)
        repo.back_up(name)
    return repo, files_in(repo.files), box.kopialens(repo, gate=gate, disk_paths=[{"path": str(repo.files)}])


def plan_of(k, id) -> dict:
    return next(p for p in k.get("/api/recoveries")["plans"] if p["id"] == id)


def over(k, id) -> dict:
    return until(lambda: plan_of(k, id), lambda p: p["state"] != "running" and not p["job"], 90)


def do(k, id, what, **more) -> None:
    k.post(f"/api/recoveries/{id}", {"do": what, **more})


def begin(k, repo, target=None) -> str:
    """The drive fails, and its recovery starts."""
    drive = set_up(k)[0]["id"]
    os.rename(repo.files, repo.files.with_name("gone"))
    return k.post("/api/recoveries/start", {"drive": drive, "target": str(target or repo.files)})["id"]


def next_restore(gate) -> None:
    """Lets the restore that waits go, and holds the one after it."""
    gate.wait("restore")
    gate.release("restore")
    time.sleep(0.07)            # whoever waits looks every 20 ms, and the next one starts later than this
    gate.hold("restore")


def test_a_damaged_folder_does_not_hold_up_the_rest(box):
    """It is named with the reason, and tried again alone."""
    gate = box.gate()
    repo, wanted, install = four(box, gate)
    with install as k:
        k.index()
        before = repo.stored()
        repo.damage(repo.snapshots("beta")[0]["rootEntry"]["obj"])
        id = begin(k, repo)
        plan = over(k, id)
        assert (plan["state"], plan["restored"][0], plan["to_restore"][0]) == ("done", 75, 100)
        assert [(Path(a["to"]).name, a["files"], a["missing"], a["why"]) for a in plan["aside"]] == [("beta", 25, 25, "unreadable")]
        assert files_in(repo.files) == {name: content for name, content in wanted.items() if not name.startswith("beta/")}
        for name, content in before.items():
            (repo.storage / name).write_bytes(content)
        shutil.rmtree(repo.cache, ignore_errors=True)       # kopia keeps the damaged piece there
        tried = len(gate.calls("restore"))
        do(k, id, "again")
        plan = over(k, id)
        assert (plan["state"], plan["aside"], plan["restored"][0]) == ("done", [], 100)
        assert files_in(repo.files) == wanted and len(gate.calls("restore")) == tried + 1


def test_the_repository_drops_out_and_comes_back(box):
    """Nothing is passed over: the plan stops, and goes on with the restore that failed."""
    gate = box.gate()
    repo, wanted, install = four(box, gate)
    with install as k:
        k.index()
        gate.hold("restore")
        id = begin(k, repo)
        next_restore(gate)
        gate.wait("restore")
        repo.storage.rename(repo.storage.with_name("unplugged"))
        gate.release("restore")
        plan = over(k, id)
        assert plan["state"] == "failed" and plan["error"] and not plan["aside"]
        repo.storage.with_name("unplugged").rename(repo.storage)
        do(k, id, "restore")
        plan = over(k, id)
        assert (plan["state"], plan["aside"], files_in(repo.files) == wanted) == ("done", [], True)


def test_another_drive_halfway_gets_everything(box):
    """The same drive under another letter doesn't begin anew."""
    gate = box.gate()
    repo, wanted, install = four(box, gate)
    small, large = box.root / "small", box.root / "large"
    small.mkdir(), large.mkdir()
    with install as k:
        k.index()
        gate.hold("restore")
        id = begin(k, repo, small)
        next_restore(gate)
        next_restore(gate)
        gate.wait("restore")
        do(k, id, "stop")
        gate.release("restore")
        assert over(k, id)["state"] == "stopped" and files_in(small)
        do(k, id, "target", target=str(large))
        do(k, id, "restore")
        assert over(k, id)["state"] == "done" and files_in(large) == wanted
        large.rename(box.root / "another letter")
        do(k, id, "target", target=str(box.root / "another letter"))
        assert plan_of(k, id)["state"] == "done"


def test_stop_and_go_on_at_once(box):
    gate = box.gate()
    repo, wanted, install = four(box, gate)
    with install as k:
        k.index()
        gate.hold("restore")
        id = begin(k, repo)
        gate.wait("restore")
        do(k, id, "stop")
        do(k, id, "restore")
        gate.release("restore")
        assert over(k, id)["state"] == "done" and files_in(repo.files) == wanted


def test_a_repository_on_the_drive_does_not_count(box):
    """It would be gone with it."""
    repo = box.usual()
    with box.kopialens(repo, disk_paths=[{"path": str(repo.root)}]) as k:
        k.index()
        drive = set_up(k)[0]["id"]
        plan = k.get("/api/recoveries/plan", drive=drive)
        assert plan["sums"]["kopia"] == [0, 0] and plan["repos"] == []
        assert [(w["repo"], w["part"]) for w in plan["without"]] == [("1", "drive")]


def test_every_repository_of_a_plan_has_to_allow_restores(box):
    """Said before anything is restored, and not halfway."""
    one, two = box.repository("one"), box.repository("two")
    two.files = one.files
    for repo, folder in ((one, "docs"), (two, "photos")):
        repo.write(f"{folder}/a.txt", folder)
        repo.back_up(folder)
    with box.kopialens(one, two, disk_paths=[{"path": str(one.files)}]) as k:
        k.index("1")
        k.index("2")
        drive = set_up(k)[0]["id"]
        back = box.root / "back"
        for repo in ("1", "2"):
            k.post("/api/write-mode", {"repo": repo, "mode": "read_only"})
            assert k.ask("/api/recoveries/start", {"drive": drive, "target": str(back)})[0] == 409
            k.post("/api/write-mode", {"repo": repo, "mode": "full"})
        assert not files_in(back) and k.get("/api/recoveries")["plans"] == []
        id = k.post("/api/recoveries/start", {"drive": drive, "target": str(back)})["id"]
        assert over(k, id)["state"] == "done" and files_in(back) == files_in(one.files)


def test_a_drive_that_was_always_there_is_missed(box):
    """Only after the time somebody chose, and not one that comes and goes."""
    usual, rare = box.root / "usual", box.root / "rare"
    for folder in (usual, rare):
        folder.mkdir()
        (folder / "a.txt").write_text("a")
    install = box.kopialens(box.repository(), disk_paths=[{"path": str(usual)}, {"path": str(rare)}], drive_gone_hours=6)
    with install as k:
        ids = {Path(d["path"]).name: d["id"] for d in set_up(k) if Path(d["path"]).name in ("usual", "rare")}
    at = time.time()
    days = [time.strftime("%Y-%m-%d", time.localtime(at - n * 86400)) for n in (4, 3, 2, 1)]

    def seen(hours: float) -> None:
        there = {ids["usual"]: days, ids["rare"]: [days[0], days[1], days[3]]}
        said = {"days": days, "drives": {id: {"days": those, "last": at - 7 * 3600, "gone": at - hours * 3600, "is_told": True} for id, those in there.items()}}
        (install.data / "drives_seen.json").write_text(json.dumps(said), encoding="utf-8")

    def missed(k) -> dict[str, float]:
        return {Path(d["path"]).name: d["gone"] for d in k.get("/api/drives")["drives"] if d["gone"] is not None}

    for folder in (usual, rare):
        folder.rename(folder.with_name(folder.name + " away"))
    seen(5.9)
    with install as k:
        assert missed(k) == {}
    seen(6.1)
    with install as k:
        assert missed(k) == {"usual": at - 7 * 3600}
        k.post("/api/settings", {"kopialens": {"drive_gone_hours": 0}})
        assert missed(k) == {}
        k.post("/api/settings", {"kopialens": {"drive_gone_hours": 6}})
        usual.with_name("usual away").rename(usual)
        assert missed(k) == {}
