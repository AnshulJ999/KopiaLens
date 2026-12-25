"""Restore, mounts, dry runs and the folder picker."""

from typing import Literal, NotRequired, TypedDict

# ---- Restore -------------------------------------------------------------------------------


class RestoreItemPlan(TypedDict):
    name: str
    type: str
    """"d" for a folder, "f" for a file."""
    size: int
    files: int
    mtime: str
    snapshot_id: str | None
    snap_time: str
    source_id: str
    """What the restore job is given."""
    obj: NotRequired[str]
    """With Pro."""
    expired: NotRequired[bool]
    """No snapshot holds this version any more, so its modified time is lost."""
    source: str
    full_path: str
    target: str
    target_exists: bool
    # With a preview
    new: NotRequired[int]
    identical: NotRequired[int]
    different: NotRequired[int]
    extra: NotRequired[int | None]
    """None: not checked, because the listing stopped at its cap."""
    listed: NotRequired[int]
    bad_names: NotRequired[int]
    """Names this computer can't create."""
    different_paths: NotRequired[list[str]]
    extra_paths: NotRequired[list[str]]
    bad_paths: NotRequired[list[str]]
    unreadable: NotRequired[int]
    """Folders that can't be read from the backup, each with everything in it."""
    unreadable_paths: NotRequired[list[str]]
    capped: NotRequired[bool]
    archive: NotRequired[Literal[True]]


class RestoreTotals(TypedDict):
    files: int
    size: int
    new: int
    identical: int
    different: int
    extra: int
    bad_names: int
    capped: bool
    extra_unchecked: bool
    unreadable: NotRequired[int]


class RestorePlan(TypedDict):
    repo: str
    target_mode: Literal["folder", "original", "beside"]
    items: list[RestoreItemPlan]
    totals: RestoreTotals
    full_check: bool


class RestoreCheckStart(TypedDict):
    check_id: str


class RestoreCheck(TypedDict):
    state: Literal["running", "done", "stopped", "failed"]
    listed: int
    error: str
    plan: RestorePlan | None


class Opening(TypedDict):
    opening: str


# ---- Mounts --------------------------------------------------------------------------------


class Mount(TypedDict):
    pid: int
    repo: str
    snapshot_id: str
    mountpoint: str
    shown: str
    """The mount point as the user finds it; in Docker, the folder on the host."""
    started: float
    log: str
    source: NotRequired[str]
    snap_time: NotRequired[str]
    path: NotRequired[str]
    open: NotRequired[str | None]


class Mounts(TypedDict):
    mounts: list[Mount]


class NewMount(TypedDict):
    pid: int
    command: list[str]
    mountpoint: str
    shown: str
    opening: str | None


class UnmountedAll(TypedDict):
    unmounted: int


# ---- Deleting ------------------------------------------------------------------------------


class SnapshotDeleteCommands(TypedDict):
    executed: Literal[False]
    count: int
    commands: str


class DryRun(TypedDict):
    """A dry run that finished. ``ok`` False still carries kopia's output."""
    ok: bool
    returncode: int
    output: str
    truncated: NotRequired[bool]
    log: NotRequired[str]
    elapsed: NotRequired[float]
    commands: NotRequired[int]
    error: NotRequired[str]
    entries: NotRequired[int]
    snapshots: NotRequired[int]
    final_line: NotRequired[str]


# ---- Folder picker -------------------------------------------------------------------------


class PickedFolder(TypedDict):
    path: str | None
    """None when the dialog was cancelled."""


class ComputerFolder(TypedDict):
    name: str
    path: str


class ComputerFolders(TypedDict):
    path: str
    parent: str
    folders: list[ComputerFolder]
    truncated: bool
