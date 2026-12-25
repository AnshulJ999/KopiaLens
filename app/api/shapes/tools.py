"""Prune versions, Simulate, New snapshot, Logs and Remote access."""

from typing import Any, Literal, NotRequired, TypedDict

from .panels import NotFound

# ---- Prune versions ------------------------------------------------------------------------


class PruneSnapshot(TypedDict):
    id: str | None
    """Empty without Pro."""
    source: str
    start_time: str
    pinned: bool


class PruneVersion(TypedDict):
    """One version of the file or folder, held by one or more snapshots."""
    id: int
    obj: str
    """Empty without Pro."""
    size: int
    files: int | None
    """None for a file."""
    frees: int
    """What removing only this version frees; for several, ask for a price."""
    first: str
    last: str
    pinned: bool
    retention: list[str]
    elsewhere: bool
    """The same content is stored at another path."""
    whole_snapshot: bool
    """The folder is all the snapshot holds, so the snapshot itself is deleted."""
    unreadable: bool
    since_index: bool
    """Newer than the index, so its figure reads low."""
    snapshots: list[PruneSnapshot]


class FoundPrunePlan(TypedDict):
    found: Literal[True]
    token: str
    kind: Literal["file", "folder"]
    full_path: str
    holders: list[str]
    other_machines: Any
    stored: int
    unknown: int
    rows: list[PruneVersion]


type PrunePlan = FoundPrunePlan | NotFound


class PruneCommand(TypedDict):
    obj: str | None
    """None: these snapshots are deleted whole."""
    snapshot_ids: list[str]


class PrunePrice(TypedDict):
    frees: int
    unknown: int
    uncertain: bool
    remove: int
    keep: int
    stays: int
    snapshots: int
    commands: list[PruneCommand]


class PruneOutlier(TypedDict):
    source: str
    full_path: str
    obj: str
    """Empty without Pro."""
    first: str
    size: int
    versions: int
    frees: int


class PruneOutliers(TypedDict):
    ready: bool
    """False until an index run has worked them out."""
    rows: list[PruneOutlier]


# ---- Simulate ------------------------------------------------------------------------------


class SimulatedSnapshot(TypedDict):
    id: str
    start_time: str
    kept: bool
    reasons: list[str]
    frees: int | None
    pins: list[str]
    description: str


class SourceSimulation(TypedDict):
    source: str
    snapshots: list[SimulatedSnapshot]
    frees_ready: bool
    policy: dict[str, int]
    total_snapshots: int
    keep_snapshots: int
    delete_snapshots: int
    reclaim: int
    reclaim_gb: float
    pinned_by_other_sources: int
    """Bytes that stay because another source uses them."""
    pinned_by_other_sources_gb: float
    delete_ids: list[str]
    reasons: dict[str, Any]
    note: str | None


class SimulatedSource(TypedDict):
    source: str
    total_snapshots: int
    keep_snapshots: int
    delete_snapshots: int
    reclaim: int
    reclaim_gb: float
    pins: int


class AllSourcesSimulation(TypedDict):
    rows: list[SimulatedSource]
    combined_reclaim: int
    """The true total: what several sources share is counted once."""
    combined_reclaim_gb: float
    sum_per_source: int
    shared_between_sources: int
    shared_between_sources_gb: float
    policy: dict[str, int]
    cached: bool
    computed_at: float
    note: str | None


class NoSavedSimulation(TypedDict):
    cached: Literal[False]
    empty: Literal[True]


type Simulation = SourceSimulation | AllSourcesSimulation | NoSavedSimulation


# ---- New snapshot --------------------------------------------------------------------------

NewSnapshotPolicy = TypedDict("NewSnapshotPolicy", {
    "own": bool,
    "from": str,
    "interval": int,
    "times": list[str],
    "cron": list[str],
    "manual": bool,
    "retention": dict[str, int],
    "rules": int,
})


class NewSnapshotPlace(TypedDict):
    """Where a new snapshot of a path would go."""
    ok: Literal[True]
    path: str
    kind: Literal["dir", "file"]
    source: str
    identity: str
    snapshots: int
    policy: NewSnapshotPolicy


class NewSnapshotRefused(TypedDict):
    ok: Literal[False]
    path: NotRequired[str]
    error: str


type NewSnapshotCheck = NewSnapshotPlace | NewSnapshotRefused


class UserFolder(TypedDict):
    id: Literal["documents", "pictures", "desktop", "music", "videos", "saves", "downloads", "apps"]
    path: str


class DriveSpace(TypedDict):
    path: str
    used: int
    total: int


class BackupPlaces(TypedDict):
    """What there is to back up on this computer."""
    home: str
    """The user's folder; empty where there is none, as in a container."""
    folders: list[UserFolder]
    drives: list[DriveSpace]


class LeftOutPart(TypedDict):
    lists: list[str]
    """All the lists these bytes fall under. They are left out when one of them is on."""
    bytes: int


class LeftOutItem(TypedDict):
    path: str
    size: int | None
    is_dir: bool


class LeftOutFinds(TypedDict):
    count: int
    examples: list[LeftOutItem]


class FolderMeasure(TypedDict):
    """How big a folder is, and what lists of exclusion rules would leave out of it."""
    provider: Literal["everything", "scan"] | None
    available: bool
    note: str
    size: int | None
    files: int | None
    complete: bool
    sized: bool
    """False where only the number of finds is known."""
    parts: list[LeftOutPart]
    found: dict[str, LeftOutFinds]
    """By list."""
    unread: list[str]
    """Rules that kopia couldn't read either."""


class SourceFacts(TypedDict):
    source: str
    snapshots: int
    pinned: int
    has_policy: bool


# ---- Logs ----------------------------------------------------------------------------------


class LogRecord(TypedDict):
    ts: float | None
    level: str
    logger: str
    message: str


class AppLog(TypedDict):
    records: list[LogRecord]
    """Newest first."""
    path: str
    file: Literal["app", "debug"]
    debug_available: bool
    truncated: bool


class AuditRecord(TypedDict):
    """One recorded action. A damaged line has only ``ts``, ``event`` and ``action``."""
    ts: str | None
    event: str
    action: str
    repo: NotRequired[str | None]
    summary: NotRequired[dict[str, Any]]
    rc: NotRequired[int | None]
    duration_s: NotRequired[float | None]
    log_file: NotRequired[str | None]
    actor: NotRequired[str | None]


class AuditLog(TypedDict):
    records: list[AuditRecord]
    """Oldest first."""
    size: int
    counts: dict[str, int]
    """Per filter: "changes", "snapshots", "previews", "failed"."""


# ---- Remote access -------------------------------------------------------------------------


class Certificate(TypedDict):
    """What the certificate says, or ``error``."""
    subject: NotRequired[str]
    names: NotRequired[list[str]]
    expires: NotRequired[str]
    sha256: NotRequired[str]
    error: NotRequired[str]


class RunningAccess(TypedDict):
    """How this server was started. Changes apply after a restart."""
    bind: NotRequired[str]
    mode: NotRequired[str]
    https: NotRequired[bool]
    cert: NotRequired[str | None]
    proxies: NotRequired[list[str]]
    cert_info: Certificate | None


class RemoteAccess(TypedDict):
    profile: Literal["desktop", "server"]
    access: Literal["window", "computer", "addresses", "network"]
    modes: list[str]
    access_addresses: list[str]
    https: Literal["off", "auto", "files"]
    https_allowed: bool
    https_cert: str
    https_key: str
    trusted_proxies: list[str]
    allowed_hosts: list[str]
    bind_override: str
    env: list[str]
    """Environment variables that win over these settings."""
    running: RunningAccess
    restart_needed: bool
    you_are_remote: bool
    you_are: str
