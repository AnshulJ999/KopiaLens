"""Exactly what a preview showed goes, by kopia's own list of every file before and after."""
from __future__ import annotations

from pathlib import Path

import pytest

FOLDERS = ("docs", "media")


def left(repo) -> dict:
    return {folder: repo.held(folder) for folder in FOLDERS}


def without(before: dict, gone: dict[str, set[str]]) -> dict:
    return {folder: {at: {n: o for n, o in names.items() if n not in gone.get(folder, ())} for at, names in snaps.items()} for folder, snaps in before.items()}


@pytest.mark.parametrize("by", ["object-id", "filename"])
def test_files_with_and_without_their_copies(box, by):
    """By content, the copies under other names go as well, in every source the preview names. By name, only the files themselves."""
    repo = box.usual()
    with box.kopialens(repo) as k:
        k.index()
        before = left(repo)
        files = [{"source": repo.source("docs"), "full_path": repo.path(f"docs/{n}")} for n in ("a.txt", "new.txt")]
        plan = k.post("/api/delete/plan", {"repo": "1", "files": files, "method": "remove", "by": by, "copies": True})
        shown = {folder: {Path(m["full_path"]).relative_to(repo.files / folder).as_posix() for m in plan["matches"] if m["source"] == repo.source(folder)} for folder in FOLDERS}
        assert shown == ({"docs": {"a.txt", "new.txt", "sub/copy of a.txt"}, "media": {"copy of a.txt"}} if by == "object-id" else {"docs": {"a.txt", "new.txt"}, "media": set()})
        job = {"files": files, "sources": plan["scope"], "by": by}
        ids = [s["id"] for s in repo.snapshots()]
        k.do("remove_files", {**job, "dry": True})
        assert [s["id"] for s in repo.snapshots()] == ids and left(repo) == before, "a dry run changes nothing"
        k.do("remove_files", job)
        assert left(repo) == without(before, shown)
        k.index()
        found = {Path(r["full_path"]).as_posix() for r in k.get("/api/search", repo="1", limit=100)["results"]}
        assert found == {(repo.files / folder / n).as_posix() for folder, snaps in left(repo).items() for names in snaps.values() for n in names}
    repo.verify()


def test_one_version_of_a_folder(box):
    repo = box.usual()
    repo.write("docs/sub/more.txt", b"more")
    repo.back_up("docs")
    with box.kopialens(repo) as k:
        k.index()
        before = left(repo)
        plan = k.post("/api/prune/plan", {"repo": "1", "source": repo.source("docs"), "full_path": repo.path("docs/sub")})
        rows = sorted(plan["rows"], key=lambda r: r["first"])
        assert plan["kind"] == "folder" and [len(r["snapshots"]) for r in rows] == [1] * 5, "each snapshot is one row"
        older, chosen = rows[0], [r["snapshots"][0] for r in rows[:2]]
        j = k.do("prune_versions", {"items": [{"obj": older["obj"], "snapshot_ids": [s["id"] for s in chosen]}], "full_path": repo.path("docs/sub")})
        assert not j.get("removed_nothing")
        times = {s["start_time"] for s in chosen}
        assert repo.held("docs") == {at: {n: o for n, o in names.items() if at not in times or not n.startswith("sub/")} for at, names in before["docs"].items()}
        assert repo.held("media") == before["media"]
        # What isn't there any more can't be removed again, and kopia calls that a success
        again = k.do("prune_versions", {"items": [{"obj": older["obj"], "snapshot_ids": [s["id"] for s in repo.snapshots("docs") if s["startTime"] in times]}], "full_path": repo.path("docs/sub")})
        assert again["removed_nothing"] is True
    repo.verify()


def test_snapshots_of_which_one_is_gone_already(box):
    repo = box.usual()
    with box.kopialens(repo) as k:
        k.index()
        before, ids = left(repo), [s["id"] for s in repo.snapshots("docs")]
        k.get("/api/sources", repo="1")
        repo.kopia("snapshot", "delete", ids[1], "--delete")
        j = k.do("snapshot_delete", {"snapshot_ids": ids[:3]})
        assert j["already_gone"] == 1 and not j["errors"]
        assert k.audit()[-1]["summary"]["already_gone"] == 1
    assert left(repo) == {**before, "docs": dict(list(before["docs"].items())[3:])}


def test_a_name_that_begins_with_a_dash(box):
    repo = box.usual()
    repo.write("docs/-dash.txt", b"dash")
    repo.back_up("docs")
    with box.kopialens(repo) as k:
        k.index()
        before = left(repo)
        k.do("remove_files", {"files": [{"source": repo.source("docs"), "full_path": repo.path("docs/-dash.txt")}], "sources": [repo.source("docs")], "by": "filename"})
    assert left(repo) == without(before, {"docs": {"-dash.txt"}})


@pytest.mark.parametrize("wrong", [{"sources": []}, {"sources": "ada@desk:/"}, {"by": "name"}, {"by": 5}, {"files": "a.txt"}, {"files": []}, {"sources": [None]}])
def test_a_request_that_is_not_clear_is_refused(box, wrong):
    """What can't be understood must never be left out, since the delete would reach further."""
    repo = box.usual()
    with box.kopialens(repo) as k:
        k.index()
        stored = repo.stored()
        params = {"files": [{"source": repo.source("docs"), "full_path": repo.path("docs/a.txt")}], "sources": [repo.source("docs")], **wrong}
        status, said = k.ask("/api/jobs/start", {"kind": "remove_files", "repo": "1", "params": params})
        assert status in (400, 422) or k.end_of(said["job_id"])["state"] == "failed", said
    assert repo.stored() == stored


def test_a_delete_is_held_when_its_rule_was_not_saved(box):
    """"Exclude and delete" without the rule would only delete, and the next backup brings the files back."""
    repo, gate = box.usual(), box.gate()
    with box.kopialens(repo, gate=gate) as k:
        k.index()
        before = left(repo)
        then = {"kind": "remove_files", "params": {"files": [{"source": repo.source("docs"), "full_path": repo.path("docs/a.txt")}], "sources": [repo.source("docs")]}}
        gate.fail("set")
        gate.fail("import")
        j = k.end_of(k.begin("policy_write", {"writes": [{"target": repo.source("docs"), "add": ["a.txt"]}], "then": then}))
        assert j["state"] == "failed" and j["held"] is True
        assert not gate.calls("remove-files")
        gate.mend("set")
        gate.mend("import")
        k.do("policy_write", {"writes": [{"target": repo.source("docs"), "add": ["a.txt"]}], "then": then})
    assert repo.policy(repo.path("docs"))["files"]["ignore"] == ["a.txt"]
    assert left(repo) == without(before, {"docs": {"a.txt", "sub/copy of a.txt"}})
