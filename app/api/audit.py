"""Audit-trail reader. The JSONL itself is written by ``core/audit.py``; this is the
read-only surface the Logs tab renders."""

from __future__ import annotations

from fastapi import APIRouter

from ..core import audit
from .answers import answers
from .shapes.tools import AuditLog

router = APIRouter(tags=["audit"])


@router.get("/audit")
@answers(AuditLog)
def audit_tail(limit: int = 200, groups: str = "", hide_routine: bool = False, repo: str = "") -> dict:
    """The last ``limit`` audit rows the Logs tab shows (oldest first), the file size and a count
    per filter chip. ``groups`` lists the chips that are on (none = everything); ``hide_routine``
    is the tickbox's filter, used when the chips are switched off in the frontend. ``repo`` keeps
    the rows and the counts to one repository."""
    limit = max(1, min(limit, 2000))
    chosen = {g for g in groups.split(",") if g in audit.GROUPS}

    def keep(rec: dict) -> bool:
        if repo and rec.get("repo") != repo:
            return False
        if chosen:
            return audit.in_groups(rec, chosen)
        return not hide_routine or audit.group(rec) == "changes"

    return {"records": audit.read_view(limit, keep), "size": audit.size_bytes(),
            "counts": audit.group_counts(repo)}
