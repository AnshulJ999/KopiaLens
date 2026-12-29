"""Pro opens with a licence that KopiaLens's own key has signed, and with nothing else. What gets files back is free."""
from __future__ import annotations

from support.build import text64
from support.server import licence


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
