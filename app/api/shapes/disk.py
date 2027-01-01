"""The Excluded tab and disk scanning."""

from typing import Literal, NotRequired, TypedDict


class EverythingState(TypedDict):
    supported: bool
    installed: bool | None
    """None when it was not looked for."""
    running: bool | None
    es_path: NotRequired[str]
    es_found: NotRequired[bool]


class ScannerState(TypedDict):
    found: bool


class DiskScan(TypedDict):
    id: int
    path: str
    kind: str
    state: Literal["queued", "running", "done", "stopped"]
    lane: Literal["short", "long"]
    """"long" is a count the user started, shown with Stop."""
    why: str
    files: int
    folders: int
    bytes: int
    seconds: float


class DiskLookup(TypedDict):
    mode: Literal["auto", "everything", "scan", "off"]
    provider: Literal["everything", "scan"] | None
    available: bool
    everything: EverythingState
    scanner: NotRequired[ScannerState]
    note: str
    scan_budget: float
    scans: list[DiskScan]


class DiskScanStart(TypedDict):
    scan: DiskScan


class DiskScanStop(TypedDict):
    stopped: bool


class BackupComputers(TypedDict):
    computers: list[str]


class BackedUpAs(TypedDict):
    """The path this folder has in the backups, when it is another computer's."""
    path: str
    computer: str


class ExcludedDrive(TypedDict):
    path: str
    used: int
    total_size: int | None
    total_files: int | None
    counting: bool
    state: str
    counted_at: float | None
    backed_bytes: int
    backed_files: int
    excluded_bytes: int
    excluded_files: int
    bz_backed_bytes: int
    bz_backed_files: int
    place: bool
    """A folder or network place added in Settings, not a drive."""
    backed_up_as: BackedUpAs | None


class ExcludedDrives(TypedDict):
    drives: list[ExcludedDrive]
    everything_ok: bool
    disk_lookup: DiskLookup


class ExcludedEntry(TypedDict):
    name: str
    is_dir: bool
    status: Literal["backed", "partial", "excluded", "new", "empty", "counting", "not_counted", "other_disk"]
    disk_bytes: int
    backed_bytes: int
    excluded_bytes: int
    pct_excluded: float | None
    backed_files: int
    excluded_files: int
    total_size: int
    total_files: int
    last_backed: str
    repo: str
    """The repositories that hold it, joined with "+"; "bz" is Backblaze."""
    bz_backed_bytes: int
    bz_backed_files: int
    mtime: str | None
    counted_at: NotRequired[float | None]
    """Folders only."""


class DiskNotes(TypedDict):
    unreadable: list[str]
    other_fs: list[str]


class ExcludedList(TypedDict):
    folder: str
    items: list[ExcludedEntry]
    total_excluded: int
    total_backed: int
    count: int
    counting: int
    """While above 0, ask again shortly."""
    not_counted: int
    counted_at: float | None
    notes: DiskNotes
    not_indexed: bool
    backed_up_as: BackedUpAs | None
    scans: list[DiskScan]


class IncludeCommand(TypedDict):
    repo: str
    name: str
    command: str


class IncludeCommands(TypedDict):
    path: str
    commands: list[IncludeCommand]
