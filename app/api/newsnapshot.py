"""New snapshot of any folder (KopiaUI's "New Snapshot") and the facts for deleting a source.

/newsnap/check: is the path on this computer, which source it becomes, and the policy kopia will
apply to it. The estimate and the snapshot itself run as jobs (snapshot_estimate, snapshot_create).
/newsnap/source: snapshot and pin counts plus whether the source has its own policy.
/newsnap/places and /newsnap/measure: what there is to back up on this computer, how big it is, and
what exclusion rules would leave out of it. Both read the disk only, never a repository.
"""

from __future__ import annotations

import os

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel, Field

import config

from ..core import policyresolve
from ..core.sources import sources_index
from .policies import _defined, client_options
from .answers import answers
from .shapes.tools import BackupPlaces, FolderMeasure, NewSnapshotCheck, SourceFacts

router = APIRouter(tags=["newsnapshot"])


def _need_kopia(repo: str) -> None:
    demo_refused = config.is_demo(repo) and config.DEMO_SHOW is None   # a showcase copy plays it
    if repo not in config.REPOS or config.repo_kind(repo) != "kopia" or demo_refused:
        raise HTTPException(status_code=404, detail=f"unknown repository: {repo}")


def _exists(repo: str, path: str) -> bool:
    """A demo never reads this disk: a path exists when the copy has backed it up."""
    if config.is_demo(repo):
        from ..core.demosim import path_known
        return path_known(repo, path)
    return os.path.exists(path)


def _policy_summary(repo: str, source: str) -> dict:
    defined = _defined(repo)
    eff, _df = policyresolve.resolve(defined, source)
    chain = policyresolve.hierarchy(defined, source)
    nearest = next((k for k, _p in chain if k in defined), policyresolve.GLOBAL)
    sch = eff.get("scheduling") or {}
    ret = eff.get("retention") or {}
    keep = [(n, ret.get(f"keep{n}")) for n in ("Latest", "Hourly", "Daily", "Weekly", "Monthly", "Annual")]
    return {
        "own": source in defined,
        "from": "global" if nearest == policyresolve.GLOBAL else nearest,
        "interval": sch.get("intervalSeconds") or 0,
        "times": [policyresolve.tod_string(t) for t in (sch.get("timeOfDay") or [])],
        "cron": sch.get("cron") or [],
        "manual": bool(sch.get("manual")),
        "retention": {n.lower(): v for n, v in keep if v},
        "rules": len((eff.get("files") or {}).get("ignore") or []),
    }


@router.get("/newsnap/check")
@answers(NewSnapshotCheck)
def check(repo: str, path: str) -> dict:
    """Where a new snapshot of ``path`` would go. Paths are this computer's: KopiaLens can only
    back up what the machine it runs on can read."""
    _need_kopia(repo)
    raw = (path or "").strip().strip('"')
    if not raw:
        raise HTTPException(status_code=400, detail="Enter a folder path.")
    if not os.path.isabs(raw):
        return {"ok": False, "error": "Enter a full path."}
    norm = os.path.abspath(raw)
    client = client_options(repo)
    if not client["host"]:
        return {"ok": False, "error": "Couldn't read this computer's connection to the repository."}
    if not _exists(repo, norm):
        return {"ok": False, "path": norm, "error": "That path doesn't exist on this computer."}
    source = policyresolve.make_key(client["user"], client["host"], norm)
    snaps = sources_index(repo).get(source) or []
    kind = "dir" if config.is_demo(repo) or os.path.isdir(norm) else "file"
    return {"ok": True, "path": norm, "kind": kind,
            "source": source, "identity": f"{client['user']}@{client['host']}",
            "snapshots": len(snaps), "policy": _policy_summary(repo, source)}


@router.get("/newsnap/places")
@answers(BackupPlaces)
def places(repo: str = "") -> dict:
    """The user's own folders and this computer's drives. ``repo``: where the backup would go; for
    sample data there are none, since the disk is never looked at."""
    from ..core import disklookup
    from ..core.userfolders import user_folders
    if disklookup.demo_now():
        return {"home": "", "folders": [], "drives": []}
    drives = [{"path": d["path"], "used": d["used"], "total": d["total"]} for d in disklookup.list_drives(local=True) if "place" not in d]
    return {**user_folders(), "drives": drives}


class RuleList(BaseModel):
    id: str
    rules: list[str] = Field(max_length=2000)


class MeasureBody(BaseModel):
    path: str
    lists: list[RuleList] = Field(default_factory=list, max_length=50)


@router.post("/newsnap/measure")
@answers(FolderMeasure)
def measure(body: MeasureBody, repo: str = "") -> dict:
    """How big a folder is and what lists of exclusion rules would leave out of it, read from the disk
    with the rules as they would be written for that folder. ``repo`` as in /newsnap/places."""
    from ..core import disklookup, leaveout
    path = os.path.abspath(body.path.strip().strip('"')) if body.path.strip() else ""
    if not path or (not disklookup.demo_now() and not os.path.exists(path)):
        raise HTTPException(status_code=404, detail="That folder doesn't exist.")
    return leaveout.measure(path, [(one.id, one.rules) for one in body.lists])


@router.get("/newsnap/source")
@answers(SourceFacts)
def source_info(repo: str, source: str) -> dict:
    _need_kopia(repo)
    snaps = sources_index(repo).get(source)
    if snaps is None:
        raise HTTPException(status_code=404, detail="That source has no snapshots in this repository.")
    return {"source": source, "snapshots": len(snaps),
            "pinned": sum(1 for s in snaps if s.get("pins")),
            "has_policy": source in _defined(repo)}
