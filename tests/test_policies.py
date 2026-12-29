"""Policies: a change touches only what was asked, and what KopiaLens says a policy will do is what kopia does."""
from __future__ import annotations

import copy
import json
from datetime import datetime, timedelta, timezone

import pytest


def everything(repo) -> dict:
    return json.loads(repo.kopia("policy", "export"))


def test_a_change_touches_nothing_else(box):
    repo = box.usual()
    docs = repo.path("docs")
    repo.kopia("policy", "set", docs, "--keep-daily", "5", "--compression", "zstd", "--add-ignore", "*.old", "--add-ignore", "/cache/", "--snapshot-interval", "6h", "--max-file-size", "5000000", "--one-file-system", "true")
    before = everything(repo)
    with box.kopialens(repo) as k:
        body = {"repo": "1", "target": repo.source("docs"), "changes": {"add": ["zz*", "a first*"], "fields": {"retention.keepLatest": 7}}}
        assert k.ask("/api/policies/save", body)[0] == 422, "nothing is saved without the confirmation"
        assert everything(repo) == before
        said = k.post("/api/policies/save", {**body, "confirmed": True})
        assert said["stored_matches"]
        wanted = copy.deepcopy(before)
        one = next(p for name, p in wanted.items() if name.endswith("docs"))
        one["retention"]["keepLatest"] = 7
        one["files"]["ignore"] = ["*.old", "/cache/", "zz*", "a first*"]
        assert everything(repo) == wanted

        # A copy brings back what a delete took away
        copy_name = k.post("/api/policies/backup", {"repo": "1"})["backup"]["name"]
        k.post("/api/policies/save", {"repo": "1", "target": repo.source("docs"), "changes": {"delete_policy": True}, "confirmed": True})
        k.post("/api/policies/save", {"repo": "1", "target": "global", "changes": {"remove": ["*.bak"], "add": ["*.tmp"]}, "confirmed": True})
        assert set(everything(repo)) != set(wanted)
        k.post("/api/policies/restore", {"repo": "1", "name": copy_name, "confirmed": True})
    assert everything(repo) == wanted


KEEP = ("latest", "hourly", "daily", "weekly", "monthly", "annual")
RETENTION = [(10, 48, 7, 4, 24, 3), (0, 0, 7, 0, 0, 0), (0, 5, 0, 3, 0, 0), (1, 0, 0, 0, 0, 0), (0, 0, 0, 0, 5, 2), (3, 2, 2, 2, 2, 1), (0, 0, 0, 0, 0, 0)]


@pytest.fixture
def years(box):
    """A folder with backups over three years, close together at the end."""
    repo = box.repository()
    repo.write("docs/a.txt", b"a")
    repo.kopia("policy", "set", "--global", "--keep-latest", "1000")
    now = datetime.now(timezone.utc).replace(microsecond=0)
    ages = [timedelta(days=d) for d in (1100, 800, 420, 400, 366, 200, 170, 95, 61, 60, 31, 30, 22, 15, 14, 13, 8, 7, 6, 3, 2)] + [timedelta(hours=h, minutes=m) for h, m in ((30, 0), (26, 10), (26, 0), (9, 0), (5, 1), (2, 59), (2, 2), (1, 1), (0, 20), (0, 3))]
    for i, age in enumerate(ages):
        at = (now - age).strftime("%Y-%m-%d %H:%M:%S UTC")
        repo.back_up("docs", "--start-time", at, "--end-time", at, *(["--pin", "kept"] if i in (1, 11) else []))
    return repo


def test_simulate_keeps_what_kopia_keeps(box, years):
    with box.kopialens(years) as k:
        k.index()
        for numbers in RETENTION:
            policy = dict(zip(KEEP, numbers))
            said = k.post("/api/simulate", {"repo": "1", "source": years.source("docs"), "policy": policy})
            years.kopia("policy", "set", years.path("docs"), *(f"--keep-{name}={n}" for name, n in policy.items()))
            reasons = {s["id"]: sorted(s.get("retentionReason") or []) for s in years.snapshots("docs")}
            pinned = {s["id"] for s in years.snapshots("docs") if s.get("pins")}
            assert {s["id"]: sorted(set(s["reasons"]) - {"pinned"}) for s in said["snapshots"]} == reasons, policy
            assert {s["id"] for s in said["snapshots"] if "pinned" in s["reasons"]} == pinned
            if any(numbers):
                assert {s["id"] for s in said["snapshots"] if s["kept"]} == pinned | {i for i, why in reasons.items() if why}, policy


def test_the_next_backup_is_when_kopia_makes_it(box):
    """The Dashboard works it out by itself, also for repositories that another program backs up."""
    repo = box.repository()
    ways = {"interval": ["--snapshot-interval", "5h"], "times": ["--snapshot-time", "7:30,22:10"], "cron": ["--snapshot-time-crontab", "15 3 * * 1-5"], "both": ["--snapshot-interval", "36h", "--snapshot-time", "12:00"],
            "month": ["--snapshot-time-crontab", "0 6 1 * *"], "by hand": ["--manual"]}
    for name, how in ways.items():
        repo.write(f"{name}/a.txt", name)
        repo.back_up(name)
        repo.kopia("policy", "set", repo.path(name), *how)

    def minute(text: str | None):
        """An ISO time, which is this computer's own when it has no zone."""
        return text and datetime.fromisoformat(text.replace("Z", "+00:00")).astimezone(timezone.utc).replace(second=0, microsecond=0)

    with box.kopialens(repo) as k:
        k.index()
        ours = {r["source"]: minute(r["next_snapshot"]) for r in k.get("/api/dashboard", repo="1")["rows"]}
        k.run_backups()
        kopias = {s["source"]: minute(s["next"]) for s in k.get("/api/engine/sources", repo="1")["sources"]}
    assert set(ours) == {repo.source(name) for name in ways}
    assert ours == kopias
