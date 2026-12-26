"""The index: its state, a run in progress, and how fresh each repository is."""

from typing import Literal, NotRequired, TypedDict

from .common import Pause, RepoKind


class IndexSync(TypedDict):
    """Live counters while the backup's folders are read, level by level."""
    since: float
    """When this run began reading, and how many folders an earlier, stopped run had already read:
    together with ``read`` and ``at`` they give the speed."""
    read0: int
    read: int
    at: float
    level: NotRequired[int]
    level_folders: NotRequired[int]
    level_read: NotRequired[int]
    pieces: NotRequired[int]
    pieces_read: NotRequired[int]
    waiting_since: NotRequired[float]
    """The repository can't be reached; the run is waiting for it."""


class IndexSeed(TypedDict):
    done: int
    total: int


class IndexEstimate(TypedDict):
    """What a first index will take, each as [low, high]."""
    entries: list[int]
    folders: list[int]
    exact: bool
    bytes: list[int]
    seconds: list[int]
    stage_seconds: dict[str, float]


class IndexStage(TypedDict):
    name: str
    seconds: float | None
    """How long it usually takes."""
    state: Literal["pending", "current", "done"]


class IndexRunProgress(TypedDict):
    stage: str | None
    pct: int | None
    eta_seconds: int | None
    estimated: bool
    first_estimate: NotRequired[bool]
    stages: list[IndexStage]
    error: NotRequired[str]


class IndexPanelProgress(TypedDict):
    """What the indexing panel shows, in one place."""
    stage: str | None
    pct: int | None
    eta_seconds: int | None
    estimated: bool
    first_estimate: bool
    estimate: IndexEstimate | None
    stages: list[IndexStage] | None
    phase: str | None
    sync: IndexSync | None
    seed: IndexSeed | None
    current_source: str | None


class IndexSummary(TypedDict):
    rows: int
    sources: int
    snapshots: int
    distinct_paths: int
    logical_sum: int


class IndexStatus(TypedDict):
    repo: str
    building: bool
    never_indexed: bool
    via_server: NotRequired[bool]
    """Set only for a repository reached through a kopia server, which has no index and nothing below."""
    snapshots: NotRequired[int]
    indexed_snapshots: NotRequired[int]
    files: NotRequired[int | None]
    error: NotRequired[str | None]
    steps: NotRequired[list[str]]
    """The steps a run has, in order. Without it, a run has all of them."""
    # Not building
    missing_snapshots: NotRequired[int]
    last_indexed_at: NotRequired[str | None]
    summary: NotRequired[IndexSummary]
    # Building
    stage: NotRequired[str | None]
    phase: NotRequired[str | None]
    pct: NotRequired[int | None]
    sync: NotRequired[IndexSync | None]
    seed: NotRequired[IndexSeed | None]
    current_source: NotRequired[str | None]
    targets: NotRequired[int | None]
    """How many sources this run rebuilds."""
    offline: NotRequired[bool]
    offline_reason: NotRequired[str | None]
    offline_since: NotRequired[float | None]
    run: NotRequired[IndexRunProgress]
    progress: NotRequired[IndexPanelProgress]
    log_tail: NotRequired[list[str]]
    queued_repo: NotRequired[str | None]


class WorkerProgress(TypedDict):
    """The index worker's own report, a few seconds old at most."""
    repo: str
    stage: str
    started: float
    stage_started: NotRequired[float]
    updated: NotRequired[float]
    pid: int
    trigger: NotRequired[str]
    full: NotRequired[bool]
    indexed: NotRequired[int]
    total: NotRequired[int]
    targets: NotRequired[int | None]
    current_source: NotRequired[str | None]
    error: NotRequired[str | None]
    phase: NotRequired[str | None]
    sync: NotRequired[IndexSync | None]
    seed: NotRequired[IndexSeed | None]
    pct: NotRequired[int | None]
    estimate: NotRequired[IndexEstimate | None]


class RepoFreshness(TypedDict):
    repo: str
    name: str
    kind: RepoKind
    via_server: bool
    last_index: float | None
    """The last run that succeeded. It changes when a new index is in use."""
    last_attempt: float | None
    running: bool
    started: float | None
    elapsed: float | None
    error: str | None
    error_at: float | None
    progress: NotRequired[WorkerProgress | None]
    """While running."""
    # Backblaze
    last_check_ts: NotRequired[float | None]
    last_scan: NotRequired[float | None]
    """Backblaze's own last scan."""
    pending: NotRequired[bool]
    """Backblaze has newer data that is not indexed yet."""
    waiting_for_scan: NotRequired[bool]
    computer: NotRequired[str]


class Freshness(TypedDict):
    repos: list[RepoFreshness]
    now: float
    pause: Pause


class QueuedIndex(TypedDict):
    repo: str
    requested: float
    due: float
    reason: Literal["delete", "first"]


class QueuedIndexes(TypedDict):
    pending: list[QueuedIndex]
    delay: float
    now: float


class IndexLog(TypedDict):
    repo: str
    lines: list[str]
    cursor: int
    """Send it back as ``after`` for the lines that follow."""


IndexNotice = TypedDict("IndexNotice", {
    "id": str,
    "repo": str,
    "from": Literal["kept", "copy"],
    "generation": int,
    "version_at": float | None,
    "reason": str,
    "at": float,
    "kind": Literal["recovered"],
    "alerted": NotRequired[bool],
})


class SnapshotsBack(TypedDict):
    """Snapshots a delete had replaced or taken away, and that kopia lists again. Only the Rust server sends these."""
    id: str
    repo: str
    kind: Literal["files-back", "snapshots-back"]
    snapshots: list[str]


class IndexNotices(TypedDict):
    """Damaged indexes that were replaced by a backup copy, and snapshots that came back after a delete."""
    notices: list[IndexNotice | SnapshotsBack]
