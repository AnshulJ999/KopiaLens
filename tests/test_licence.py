"""Pro opens with a licence that KopiaLens's own key has signed, and with nothing else. What gets files back is free."""
from __future__ import annotations

import json
import time

from support.build import text64
from support.server import licence, until


def test_deletes_need_a_real_licence_and_restores_need_none(box):
    repo, gate = box.usual(), box.gate()
    delete = {"files": [{"source": repo.source("docs"), "full_path": repo.path("docs/b.txt")}], "sources": [repo.source("docs")]}
    with box.kopialens(repo, gate=gate, pro=False) as k:
        k.index()
        stored, before = repo.stored(), repo.held("docs")

        def is_refused() -> bool:
            status, said = k.ask("/api/jobs/start", {"kind": "remove_files", "repo": "1", "params": delete})
            return status == 403 and "Pro" in said["detail"]

        assert is_refused()
        good = licence(k.programs)
        head, version, said, foot = good.split(".")
        for wrong in (licence(k.programs, is_forged=True), f"{head}.{version}.{text64(b'{}' + b'0' * 64)}.{foot}", good[:-len(foot) - 5] + "AAAA." + foot, "", "TEST-0001"):
            assert k.ask("/api/licence", {"text": wrong})[0] >= 400, wrong
            assert is_refused()
        there = box.root / "back"
        k.do("restore", {"items": [{"source_id": repo.snapshots("docs")[-1]["rootEntry"]["obj"], "target": str(there)}], "options": {}})
        assert (there / "b.txt").read_bytes() == (repo.files / "docs" / "b.txt").read_bytes()
        assert not gate.calls("remove-files") and repo.stored() == stored

        k.post("/api/licence", {"text": good})
        k.do("remove_files", delete)
        assert repo.held("docs") == {at: {n: o for n, o in names.items() if n != "b.txt"} for at, names in before.items()}
        assert k.ask("/api/licence?id=TEST-0001", method="DELETE")[0] == 200
        assert is_refused()


def test_old_days_of_a_drive_need_a_licence_and_its_newest_list_never_does(box):
    """Somebody whose drive died months ago needs its last list, and a list of a failing drive doesn't count as that."""
    repo = box.usual()
    install = box.kopialens(repo, pro=False, disk_paths=[{"path": str(repo.files)}])

    def listed(k):
        return until(lambda: k.get("/api/drives"), lambda d: not d["work"], 60)["drives"]

    def were_made(*days_ago: int, doubted: bool = False) -> None:
        [path] = (install.data / "drives").glob("*/manifest.json")
        said = json.loads(path.read_text(encoding="utf-8"))
        for s, days in zip(said["snapshots"], days_ago, strict=True):
            s["at"] = int(time.time() - days * 86400)
        said["snapshots"][-1]["is_doubted"] = doubted
        path.write_text(json.dumps(said), encoding="utf-8")

    def opens(k) -> list[bool]:
        """Whether each day can be looked at, the oldest first. The list of days has to say the same, and a comparison, too."""
        days = k.get("/api/drives/snapshots", drive=drive)["snapshots"][::-1]
        status = [k.ask("/api/drives/browse", drive=drive, snapshot=d["number"])[0] for d in days]
        assert set(status) <= {200, 403}
        assert [d["needs_pro"] for d in days] == [s == 403 for s in status] == [k.ask("/api/drives/differences", drive=drive, **{"from": d["number"]})[0] == 403 for d in days]
        assert k.ask("/api/drives/browse", drive=drive)[0] == 200
        # Planning a recovery by one of them is the same look back
        for route in ("/api/drives/lost", "/api/recoveries/plan"):
            assert [k.ask(route, drive=drive, snapshot=d["number"])[0] for d in days] == status and k.ask(route, drive=drive)[0] == 200, route
        return [s == 200 for s in status]

    for n in range(3):
        with install as k:
            if n == 0:
                k.post("/api/drives/setup", {"every_hours": 0, "drives": [{"id": d["id"], "on": True} for d in k.get("/api/drives")["drives"]]})
            else:
                repo.write(f"docs/day {n}.txt", str(n))
                k.post("/api/drives/scan", {})
            drive = listed(k)[0]["id"]
        were_made(*(3 * (n + 1 - i) for i in range(n + 1)))
    for days, doubted, free in (((50, 31, 5), False, [False, False, True]), ((50, 29, 5), False, [False, True, True]), ((90, 80, 70), False, [False, False, True]), ((90, 80, 70), True, [False, True, True])):
        were_made(*days, doubted=doubted)
        with install as k:
            assert opens(k) == free, (days, doubted)
    with install as k:
        k.post("/api/licence", {"text": licence(k.programs)})
        assert opens(k) == [True] * 3
