"""The Dashboard."""

from typing import NotRequired, TypedDict


class DashboardRow(TypedDict):
    """One backed-up source."""
    rank: int
    """Position by physical size, largest first, from 0."""
    source: str
    snaps: int
    logical_latest: int
    logical_sum: int
    physical: int
    """Stored size of every version, each piece once within the source."""
    physical_latest: int
    accum: float
    """physical / physical_latest; 0 when the latest version is too small to compare."""
    repo_pct: float
    """Share of the repository's stored size, 0-100."""
    freeable: int
    dedup: float
    """logical_sum / physical."""
    pins: int
    first: str
    """Date only (YYYY-MM-DD), "?" with no snapshot. ``first_time`` has the exact moment."""
    last: str
    first_time: str
    last_time: str
    next_snapshot: str | None
    """An ISO time; without a zone it is the server's local time."""
    status: str | None
    files_latest: int
    files_distinct: int
    """Paths ever backed up, across every snapshot."""
    missed_at: str | None
    quiet: bool
    """A slot passed with no snapshot, but the same computer backed up after it: nothing was new here."""
    overdue: bool


class Dashboard(TypedDict):
    rows: list[DashboardRow]
    union_total: int
    """Stored size of the whole repository, each piece once."""
    elapsed: float
    cached: bool
    hash: str
    """Changes when the set of snapshots does."""
    computed_at: float
    stale: NotRequired[bool]
    """These are the previous numbers; the new ones are being worked out."""
    stale_build_in_progress: NotRequired[bool]
