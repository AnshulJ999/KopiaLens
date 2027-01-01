"""Jobs (what a user started) and the backup engine."""

from typing import Any, Literal, NotRequired, TypedDict

from .common import Counter

type JobKind = Literal["remove_files", "prune_versions", "snapshot_delete", "maintenance", "restore", "policy_write",
                       "snapshot_create", "snapshot_pin", "snapshot_estimate", "source_delete", "move_history",
                       "snapshot_verify", "encryption_level", "blob_stats"]
type JobState = Literal["running", "done", "failed", "stopped", "interrupted"]
"""``interrupted``: KopiaLens ended before the job did, so its outcome isn't known."""


class FreedSpace(TypedDict):
    """The repository folder around a maintenance run."""
    before: int
    after: int
    freed: int


class NotRestoredItem(TypedDict):
    path: str
    is_dir: bool
    """A folder stands for everything in it."""
    why: Literal["unreadable", "full", "in_use", "denied", "name", "other"]
    said: str
    """Kopia's own words."""


class NotRestored(TypedDict):
    """What a restore had to leave out."""
    count: int
    folders: int
    items: NotRequired[list[NotRestoredItem]]
    """Only for one job that is followed, and the first ones where there are many."""


class DryRunSummary(TypedDict, total=False):
    entries: int
    snapshots: int
    final_line: str


class PolicyWriteResult(TypedDict):
    target: str
    ok: bool
    error: str
    # Only when kopia was asked to save
    before: NotRequired[list[str]]
    after: NotRequired[list[str]]
    stored: NotRequired[list[str]]
    """The rules kopia has now, read back after saving."""
    fields: NotRequired[list[Any]]
    matches: NotRequired[bool]
    backup: NotRequired[str]


class Job(TypedDict):
    """One job. A job from before the last restart comes from the history file and has fewer fields."""
    job_id: str
    kind: JobKind
    kind_label: str
    also_deletes: NotRequired[bool]
    """It adds policy rules and then deletes what they leave out."""
    repo: str
    label: str
    dry: bool
    mutating: bool
    state: JobState
    rc: int | None
    error: str | None
    created: float
    started: float | None
    """None while it waits for indexing or for another change of the repository; ``progress_text`` says which."""
    in_line: NotRequired[int]
    """Only while it waits: its place among the jobs of the repository that do."""
    finished: float | None
    elapsed: float
    total: int
    """Commands to run; ``done`` counts the finished ones."""
    done: int
    errors: int
    log_path: str
    counters: NotRequired[dict[str, Counter]]
    detail: NotRequired[dict[str, Any]]
    """History only."""
    results: NotRequired[list[PolicyWriteResult]]
    held: NotRequired[bool]
    """A rule was not saved, so the delete after it waits for the user."""
    target: NotRequired[str | None]
    line_count: NotRequired[int]
    commands_text: NotRequired[str]
    dry_summary: NotRequired[DryRunSummary]
    summary: NotRequired[DryRunSummary]
    progress_pct: NotRequired[float | None]
    progress_text: NotRequired[str]
    stop_requested: NotRequired[bool]
    actor: NotRequired[str | None]
    note: NotRequired[str]
    freed: NotRequired[FreedSpace | None]
    not_restored: NotRequired[NotRestored]
    removed_nothing: NotRequired[bool]
    """It was to remove something, and nothing of it was there any more."""
    already_gone: NotRequired[int]
    """Snapshots it named that weren't there any more."""
    kept_last: NotRequired[int]
    """Snapshots it left alone, since no newer copy of them was there any more."""
    kept_existing: NotRequired[int]
    """Files a restore kept as they are, though they differ from the backup."""
    removed_unfinished: NotRequired[int]
    """Files a restore had begun when it ended early. They were taken away again, so that the next one brings them back."""
    maybe_incomplete: NotRequired[list[str]]
    """Files a restore was replacing when it ended early. They may be neither the old nor the new ones."""
    replaces_files: NotRequired[bool]
    """A restore that replaces files which differ from the backup."""
    storage_silent_since: NotRequired[float]
    """Only while a backup runs whose storage doesn't answer: since when."""
    level: NotRequired[dict[str, Any]]
    server_task: NotRequired[str]
    snapshot_id: NotRequired[str | None]


class JobStatus(Job):
    line_count: int
    lines: list[str]
    """Output after the ``after`` cursor, each line starting with its time."""
    cursor: int
    skipped: int
    """Lines that left memory before they were asked for; the log file has them."""
    from_history: NotRequired[bool]


class JobList(TypedDict):
    jobs: list[Job]


class JobStop(TypedDict):
    ok: bool
    state: JobState
    how: NotRequired[Literal["event", "terminated", "flagged"]]


class TaskStop(TypedDict):
    ok: bool
    # When the task is a KopiaLens job
    state: NotRequired[JobState]
    how: NotRequired[Literal["event", "terminated", "flagged"]]


class EnginePause(TypedDict):
    on: bool
    until: float | None
    """None while on: until resumed."""
    scope: Literal["all", "repo"]


class BackupEvidence(TypedDict, total=False):
    """What the snapshot list says about backups another app runs. Empty when no list is in memory."""
    known: bool
    last_snapshot: str | None
    by: str
    overdue: bool


class RepoBackups(TypedDict):
    repo: str
    choice: Literal["kopialens", "external"]
    state: str
    engine: str
    """The app running the backups now: "kopialens", "kopiaui", "blinkdisk", "none" and so on."""
    conflict: str
    until_restart: bool
    pause: EnginePause
    next: str | None
    paused_sources: int
    done_seq: int
    """Goes up when a backup or maintenance task finishes, which is when a screen loads again."""
    evidence: BackupEvidence
    error: str | None
    retry_at: float | None
    connecting: bool


class EngineStatus(TypedDict):
    pause: EnginePause
    repos: list[RepoBackups]
    running_tasks: int
    alert_seq: int
    approvals_waiting: int


class EngineAlert(TypedDict):
    id: int
    ts: float
    repo: str | None
    level: Literal["info", "warn", "error"]
    title: str
    body: str


class EngineAlerts(TypedDict):
    alerts: list[EngineAlert]


class PausedSource(TypedDict):
    on: bool
    until: float | None
    since: float | None


class UploadProgress(TypedDict):
    hashedBytes: int | None
    cachedBytes: int | None
    estimatedBytes: int | None
    hashedFiles: int | None
    cachedFiles: int | None
    directory: str | None


class EngineSource(TypedDict):
    source: str
    status: str
    next: str | None
    task: str
    paused: PausedSource | None
    progress: UploadProgress | None


class EngineSources(TypedDict):
    running: bool
    sources: list[EngineSource]
