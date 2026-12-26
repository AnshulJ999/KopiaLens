"""What ran and what runs: tasks, who runs each repository's backups, index history, API tokens."""

from typing import Any, Literal, NotRequired, TypedDict

from .common import Counter, WriteMode
from .jobs import EngineSource, RepoBackups

# ---- Tasks ---------------------------------------------------------------------------------


class RemovedSnapshots(TypedDict):
    """Snapshots that retention removed after a backup."""
    count: int
    taken: list[float]
    """When they were taken, the newest first; at most 50."""


class Task(TypedDict):
    """A KopiaLens job or a task of KopiaLens's kopia server."""
    id: str
    """"job:<id>" or "engine:<repo>:<server run>.<id>"."""
    repo: str
    origin: Literal["kopialens", "engine"]
    kind: str
    description: str
    source: str
    status: str
    """"running", "success", "warning", "failed", "canceled", "interrupted"; kopia may add others."""
    start: float | None
    end: float | None
    error: str
    progress: str
    counters: dict[str, Counter]
    done: NotRequired[int | None]
    """Jobs only, as is ``total``: finished commands out of all."""
    total: NotRequired[int | None]
    in_line: NotRequired[int]
    """Only while a job waits: its place among those of the repository that do. Its status is "running" then too."""
    storage_silent_since: NotRequired[float]
    """Only while a backup runs whose storage doesn't answer: since when."""
    log_path: NotRequired[str]
    removed: NotRequired[RemovedSnapshots]


class ListedTask(Task):
    routine: bool
    """Finished cleanly within a moment, such as a backup with nothing new."""


class Tasks(TypedDict):
    tasks: list[ListedTask]
    running: int
    history_days: int
    routine_seconds: float


class TaskDetail(Task):
    lines: list[str]
    cursor: int
    # Jobs only
    job_id: NotRequired[str]
    commands: NotRequired[str]
    kopia_log: NotRequired[bool]
    """kopia's own full log exists (ask with ``log=kopia``)."""
    skipped_earlier: NotRequired[bool]


# ---- Who runs the backups ------------------------------------------------------------------


class RunningKopia(TypedDict):
    """A kopia server found running on this repository."""
    app: str
    label: str
    pid: int
    config: str
    same_file: bool


class BackupsView(TypedDict):
    """What was found on this computer. A demo repository sends only the first three."""
    engine: str
    running: list[RunningKopia]
    conflict: str | bool
    repo: NotRequired[str]
    choice: NotRequired[Literal["kopialens", "external"]]
    config: NotRequired[str]
    identity: NotRequired[str]
    kopiaui_config: NotRequired[str]
    kopiaui_shares_file: NotRequired[bool]
    kopiaui_installed: NotRequired[bool]
    kopiaui_running: NotRequired[bool]
    kopiaui_autostart: NotRequired[bool]
    blinkdisk_vault: NotRequired[str]
    blinkdisk: NotRequired[bool]
    owner: NotRequired[str | None]
    """The computer that runs the repository's maintenance."""
    owner_is_us: NotRequired[bool | None]


class BackupsMessage(TypedDict):
    level: Literal["info", "warn", "error"]
    title: str
    detail: str


class NameCheck(TypedDict):
    """This computer's name is in the repository in more than one letter case."""
    current: str
    suggested: str
    sources: int
    connect_needed: bool
    merge_from: str | None
    split: bool
    user: str
    host: str
    kopiaui_shares_file: bool


class DemoBackups(TypedDict):
    repo: str
    choice: Literal["kopialens"]


class BackupsDetail(TypedDict):
    status: RepoBackups | DemoBackups
    view: BackupsView
    health: list[BackupsMessage] | None
    hints: list[BackupsMessage]
    """Signs of another app; nothing is wrong by itself."""
    identity: NameCheck | None
    sources: list[EngineSource]


class SourcePauseState(TypedDict):
    on: bool
    until: float | None
    since: NotRequired[float | None]


class DescriptionChange(TypedDict):
    ok: bool
    need_password: NotRequired[bool]
    """kopia's saved password was not found: ask for it and send again."""


class NameFixed(TypedDict):
    ok: bool
    identity: str


# ---- Index history -------------------------------------------------------------------------


class IndexRun(TypedDict):
    """One finished index run. A damaged record has only ``ts``, ``repo``, ``ok`` and ``reason``."""
    ts: str | None
    repo: str
    ok: bool
    reason: str | None
    ts_epoch: NotRequired[float]
    trigger: NotRequired[str]
    """"nightly" (the schedule), "new" (new backups), "delete", "first", or "manual"."""
    actor: NotRequired[str]
    """Who started it by hand."""
    full: NotRequired[bool]
    elapsed: NotRequired[float]
    log: NotRequired[Any]
    stages: NotRequired[dict[str, float]]
    errors: NotRequired[dict[str, str]]
    skipped: NotRequired[list[str] | bool]
    analysis_failed_sources: NotRequired[Any]
    refcount_misses: NotRequired[Any]
    unreadable_dirs: NotRequired[Any]
    warnings: NotRequired[Any]


class IndexRuns(TypedDict):
    runs: list[IndexRun]


class KeptIndex(TypedDict):
    generation: int | None
    published_at: float | None
    bytes: int


class RepoIndexBackups(TypedDict):
    repo: str
    versions: list[KeptIndex]
    copying: bool
    copy: dict[str, Any] | None
    """The copy folder's last result."""


class IndexBackups(TypedDict):
    keep: int
    dir: str
    copying: bool
    repos: list[RepoIndexBackups]


# ---- API tokens ----------------------------------------------------------------------------


class ApiToken(TypedDict):
    id: str
    name: str
    mode: WriteMode | None
    created: float | None
    created_by: str
    expires: float | None
    """None: never."""
    expired: bool
    last_used: float | None


class ApiTokens(TypedDict):
    tokens: list[ApiToken]
    modes: list[WriteMode]
    labels: dict[str, str]
    expiry_days: list[int]
    default_expiry_days: int
    default_mode: WriteMode
    sign_in: bool


class NewApiToken(ApiTokens):
    created: ApiToken
    secret: str
    """Shown once; it is not stored."""


# ---- One snapshot --------------------------------------------------------------------------


class SnapshotCrumb(TypedDict):
    name: str
    path: str


class SnapshotEntry(TypedDict):
    name: str
    type: str
    """kopia's: "d" for a folder, "f" for a file, "s" for a link."""
    size: int
    files: int | None
    """None for a file."""
    mtime: str
    full_path: str


class SnapshotFolder(TypedDict):
    source: str
    snapshot_id: str
    start_time: str
    path: str
    crumbs: list[SnapshotCrumb]
    entries: list[SnapshotEntry]


class SnapshotDiff(TypedDict):
    command: str
    output: NotRequired[str]


class AnalysisStart(TypedDict):
    started: bool
    reason: NotRequired[str]
    source: NotRequired[str]
    repo: NotRequired[str]


class AnalysisResult(TypedDict):
    saved: bool
    reason: str | None


class AnalysisStatus(TypedDict):
    repo: str
    analyzing_all: bool
    last_run: AnalysisResult | None


class PinCommand(TypedDict):
    remove: bool
    command: str
