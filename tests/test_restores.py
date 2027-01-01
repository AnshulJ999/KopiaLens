"""What comes back is what was backed up, and whatever doesn't come back is named."""
from __future__ import annotations

import os
import random
import shutil
import sys

import psutil
import pytest

from support.server import end, until

# What the page sends when nobody changes an option (frontend-v2/src/panels/restore/data.ts)
AS_THE_PAGE = {"restore_owners": True, "restore_permissions": True, "restore_times": True, "ignore_errors": True, "write_files_atomically": False, "write_sparse_files": False, "ignore_permission_errors": True,
               "parallel": 8, "shallow": "", "shallow_minsize_kb": "", "zip_uncompressed": False, "skip_existing": True, "overwrite_files": False, "overwrite_directories": True, "overwrite_symlinks": False, "delete_extra": False}
REPLACE = {**AS_THE_PAGE, "skip_existing": False, "overwrite_files": True}


def files(folder) -> dict[str, bytes]:
    return {p.relative_to(folder).as_posix(): p.read_bytes() for p in folder.rglob("*") if p.is_file()}


def restoring(repo, target, options=AS_THE_PAGE, obj=None):
    return {"items": [{"source_id": obj or repo.snapshots("docs")[-1]["rootEntry"]["obj"], "target": str(target)}], "options": options}


def named(job) -> dict[str, str]:
    return {i["path"]: i["why"] for i in (job.get("not_restored") or {}).get("items", [])}


def test_a_folder_and_a_file_under_another_name(box):
    repo = box.usual()
    (repo.files / "docs" / "empty folder").mkdir()
    os.utime(repo.files / "docs" / "a.txt", (1_600_000_000, 1_600_000_000))
    repo.back_up("docs")
    there = box.root / "back"
    with box.kopialens(repo) as k:
        k.do("restore", restoring(repo, there / "all"))
        k.do("restore", restoring(repo, there / "another name.txt", obj=repo.object_of(repo.snapshots("docs")[-1], "b.txt")))
    assert files(there / "all") == files(repo.files / "docs")
    assert (there / "all" / "empty folder").is_dir()
    assert int((there / "all" / "a.txt").stat().st_mtime) == 1_600_000_000
    assert (there / "another name.txt").read_bytes() == (repo.files / "docs" / "b.txt").read_bytes()


@pytest.mark.parametrize("goes_on", [True, False])
def test_keep_existing_brings_back_only_what_is_missing(box, goes_on):
    """kopia calls each file it keeps an error, also for people who want a restore to stop at the first one."""
    repo = box.usual()
    docs = repo.files / "docs"
    whole = files(docs)
    (docs / "b.txt").write_bytes(b"mine")
    (docs / "a.txt").unlink()
    shutil.rmtree(docs / "sub")
    with box.kopialens(repo) as k:
        j = k.do("restore", restoring(repo, docs, {**AS_THE_PAGE, "ignore_errors": goes_on}))
    assert files(docs) == {**whole, "b.txt": b"mine"}
    assert j["kept_existing"] == 1 and not j["errors"]


def test_what_cannot_be_read_is_named_and_the_rest_comes_back(box):
    repo = box.usual()
    repo.write("docs/other/fine.txt", b"fine" * 100)
    repo.write("docs/other/lost.txt", b"lost" * 100)
    repo.back_up("docs")
    newest = repo.snapshots("docs")[-1]
    of = repo.inside(newest["rootEntry"]["obj"])
    repo.damage(repo.object_of(newest, "sub"), of["other/lost.txt"])
    there = box.root / "back"
    install = box.kopialens(repo)
    with install as k:
        j = k.do("restore", restoring(repo, there))
        wanted = {str(there / "sub"): "unreadable", str(there / "other" / "lost.txt"): "unreadable"}
        assert named(j) == wanted and j["errors"] == 2
        task = next(t for t in k.get("/api/tasks", repo="1")["tasks"] if t["id"] == f"job:{j['job_id']}")
        assert task["status"] == "warning"
        nothing = k.end_of(k.begin("restore", restoring(repo, box.root / "nothing.txt", obj=of["other/lost.txt"])))
        assert nothing["state"] == "failed" and nothing["error"] == "Nothing could be restored."
    with install as k:
        assert named(k.job(j["job_id"])) == wanted, "also after a restart"
    assert files(there) == {n: c for n, c in files(repo.files / "docs").items() if not n.startswith("sub/") and n != "other/lost.txt"}


def large_repository(box):
    """A file large enough to be caught in its middle, since kopia may only read this much a second."""
    repo = box.repository()
    repo.write("docs/large.bin", random.Random(1).randbytes(40_000_000))
    repo.write("docs/small.txt", b"small" * 40)
    repo.back_up("docs")
    repo.kopia("repository", "throttle", "set", "--download-bytes-per-second", "12000000")
    shutil.rmtree(repo.cache, ignore_errors=True)
    return repo


def in_its_middle(k, repo, target, options) -> str:
    """Starts a restore, and returns once the large file is half there."""
    file = target / "large.bin"
    before = file.read_bytes()[:64] if file.exists() else None
    job = k.begin("restore", restoring(repo, target, options))
    until(lambda: file.exists() and file.stat().st_size > 1_000_000 and file.read_bytes()[:64] != before, every=0.01)
    assert k.job(job)["state"] == "running", "it was over too soon"
    return job


@pytest.mark.parametrize("way", ["stopped", "crashed"])
def test_a_restore_that_was_cut_off_and_is_started_again(box, way):
    """"Keep existing" would take a half-written file for one that is there."""
    repo, there = large_repository(box), box.root / "back"
    install = box.kopialens(repo)
    with install as k:
        job = in_its_middle(k, repo, there, AS_THE_PAGE)
        if way == "stopped":
            k.post("/api/jobs/stop", {"job_id": job})
            assert k.end_of(job)["state"] == "stopped"
        else:
            end(k.die())
    with install as k:
        # KopiaLens answers a moment before it has taken up what was cut off
        assert until(lambda: k.ask("/api/jobs/status", job_id=job)[0] == 200)
        k.end_of(job)
        whole = files(repo.files / "docs")
        assert until(lambda: all(content == whole[n] for n, content in files(there).items())), "no half-written file stays under its real name"
        repo.kopia("repository", "throttle", "set", "--download-bytes-per-second", "unlimited")
        k.do("restore", restoring(repo, there))
    assert files(there) == whole


def test_a_file_that_was_being_replaced_is_named(box):
    """It can't be taken away like a new one, since it was the user's own."""
    repo, there = large_repository(box), box.root / "back"
    there.mkdir()
    (there / "large.bin").write_bytes(b"an older version " * 1000)
    with box.kopialens(repo) as k:
        # So that the date of the file is surely before the restore
        os.utime(there / "large.bin", (1_700_000_000, 1_700_000_000))
        until(lambda: False, seconds=1.2)
        job = in_its_middle(k, repo, there, REPLACE)
        k.post("/api/jobs/stop", {"job_id": job})
        end = k.end_of(job)
    content = (there / "large.bin").read_bytes()
    assert content == (repo.files / "docs" / "large.bin").read_bytes() or "large.bin" in str({key: value for key, value in end.items() if key != "root"})


@pytest.mark.skipif(sys.platform == "win32", reason="Windows has no such links and permissions")
def test_links_permissions_and_odd_names(box):
    """As kopia's own restore of the same snapshot."""
    repo = box.repository()
    docs = repo.files / "docs"
    for name in ("plain.txt", "odd: name?.txt", "ends with a dot.", "back\\slash.txt", "ends with a space ", "private/key"):
        repo.write(f"docs/{name}", name)
    (docs / "private").chmod(0o700)
    (docs / "private" / "key").chmod(0o600)
    (docs / "plain.txt").chmod(0o444)
    for link, to in {"to a file": "plain.txt", "to a folder": "private", "to nowhere": "not there", "out": "/etc/hosts"}.items():
        (docs / link).symlink_to(to)
    repo.back_up("docs")
    mine, kopias = box.root / "mine", box.root / "kopias"
    with box.kopialens(repo) as k:
        k.do("restore", restoring(repo, mine))
    repo.kopia("snapshot", "restore", repo.snapshots("docs")[0]["rootEntry"]["obj"], kopias)

    def look(folder):
        return {str(p.relative_to(folder)): (os.readlink(p) if p.is_symlink() else p.is_dir() or p.read_bytes(), p.lstat().st_mode, p.lstat().st_uid) for p in sorted(folder.rglob("*"))}

    assert look(mine) == look(kopias)
    assert {n: x[0] for n, x in look(mine).items()} == {n: x[0] for n, x in look(docs).items()}


def test_no_kopia_stays_after_a_stop(box):
    repo = large_repository(box)
    with box.kopialens(repo) as k:
        job = in_its_middle(k, repo, box.root / "back", AS_THE_PAGE)
        working = k.kopias("restore")
        assert working
        k.post("/api/jobs/stop", {"job_id": job})
        k.end_of(job)
        assert not psutil.wait_procs(working, timeout=10)[1]
