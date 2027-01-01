"""The Backblaze screens. ``drive`` is a drive letter on Windows and a volume's short name on a Mac;
``label`` and ``root`` are what to show and where it starts."""

from typing import Any, Literal, NotRequired, TypedDict

type BackupState = Literal["backed", "excluded", "mixed"]


class BackblazeRemaining(TypedDict, total=False):
    """Backblaze's own count of what is left to upload, as text. Empty until it writes one."""
    remaining_files: str
    remaining_bytes: str


class BackblazeCompleted(TypedDict, total=False):
    """When Backblaze last finished a backup, as text: YYYYMMDDhhmmss and milliseconds."""
    localdatetime: str
    gmt_millis: str


# ---- State ---------------------------------------------------------------------------------


class BackblazeDrive(TypedDict):
    drive: str
    label: str
    root: str
    total: int
    backed: int


class BackblazeProgress(TypedDict):
    """The drive being read. There is none before the first and after the last, while the share is None or 1."""
    drive: str | None
    at: int | None
    """Which drive it is, counted from 1."""
    of: int | None
    share: float | None
    """How much of Backblaze's file lists is read, from 0 to 1."""


class BackblazeStatus(TypedDict):
    building: bool
    progress: BackblazeProgress | None
    """While building: what it is busy with, once it has said so."""
    available: bool
    """The Backblaze data folder can be reached."""
    last_run: float | None
    last_error: str | None
    rebuild_queued: bool
    # How fresh it is
    last_check_ts: float | None
    last_reindex_ts: float | None
    last_scan: float | None
    """Backblaze's own last scan."""
    pending: bool
    """Backblaze has newer data that is not indexed yet."""
    waiting_for_scan: bool
    folder_change_pending: bool
    computer: str
    # Left out, with ``error`` instead, when the index can't be read
    built: NotRequired[bool]
    drives: NotRequired[list[BackblazeDrive]]
    total_files: NotRequired[int]
    backed_files: NotRequired[int]
    cached_at: NotRequired[float | None]
    remaining: NotRequired[BackblazeRemaining]
    platform: NotRequired[Literal["windows", "mac"]]
    sep: NotRequired[str]
    this_computer: NotRequired[bool]
    """False: another computer's data, so nothing is compared with this one's Kopia backups."""
    error: NotRequired[str]


class BackblazeRefresh(TypedDict):
    started: bool
    reason: NotRequired[str]


# ---- Dashboard -----------------------------------------------------------------------------


class BackblazeDriveTotals(TypedDict):
    drive: str
    label: str
    root: str
    total: int
    backed_files: int
    backed_bytes: int
    excluded_files: int
    excluded_bytes: int
    auth_files: int | None
    """Backblaze's own figures; None when it reports none for the drive."""
    auth_bytes: int | None
    diff: int | None
    """backed_files - auth_files. Files still in the upload queue explain a difference."""
    queue_files: int


class BackblazeOverview(TypedDict):
    rows: list[BackblazeDriveTotals]
    auth_grand_files: int
    auth_grand_bytes: int
    cached_at: float | None


class BackblazeCategory(TypedDict):
    num: int
    bytes: int


class BackblazeStats(TypedDict):
    grand_files: int
    grand_bytes: int
    filestats: dict[str, BackblazeCategory]
    """By Backblaze's category: "docs", "pict", "music", "video", "zips", "everything" and so on."""
    remaining: BackblazeRemaining
    last_completed: BackblazeCompleted
    overview: dict[str, str]
    zbytes_history: list[Any]
    fileids_total: int | None


# ---- Search, Tree, Excluded ----------------------------------------------------------------


class BackblazeFile(TypedDict):
    drive: str
    full_path: str
    name: str
    ext: str | None
    size: int
    excluded: int
    """1 when a rule leaves it out, else 0."""
    excl_rule: str | None


class BackblazeSearchPage(TypedDict):
    total: int
    rows: list[BackblazeFile]


class BackblazeFolderGroup(TypedDict):
    folder: str
    files: int
    bytes: int


class BackblazeFolderGroups(TypedDict):
    depth: int
    rows: list[BackblazeFolderGroup]


class BackblazeEntry(TypedDict):
    name: str
    is_dir: bool
    total_files: int
    total_bytes: int
    backed_files: int
    backed_bytes: int
    excluded_files: int
    excluded_bytes: int
    status: BackupState
    excl_rule: str | None


class BackblazeFolder(TypedDict):
    prefix: str
    children: list[BackblazeEntry]


class BackblazeCoverageDrive(TypedDict):
    drive: str
    label: str
    path: str
    total_files: int
    backed_files: int
    backed_bytes: int
    excluded_files: int
    excluded_bytes: int
    auth_files: int | None
    diff: int | None
    kopia_backed_files: int
    kopia_backed_bytes: int


class BackblazeCoverageDrives(TypedDict):
    drives: list[BackblazeCoverageDrive]
    grand_files: int
    grand_bytes: int
    cross_check: bool
    """The Kopia figures mean something: this is the same computer."""


class BackblazeCoverageList(TypedDict):
    prefix: str
    items: list[BackblazeEntry]
    count: int


class KopiaCoverage(TypedDict):
    bytes: int
    files: int
    repos: list[str]


class BackblazeKopiaCoverage(TypedDict):
    prefix: str
    coverage: dict[str, KopiaCoverage]
    """By child name: lower case on Windows, exact on a Mac."""


# ---- Exclusions ----------------------------------------------------------------------------


class BackblazeRuleLayers(TypedDict):
    folders: list[str]
    extensions: list[str]
    editable_count: int
    mandatory_count: int


class BackblazeRuleImpact(TypedDict):
    rule: str
    files: int
    bytes: int


class BackblazeExclusions(TypedDict):
    layers: BackblazeRuleLayers
    impact: list[BackblazeRuleImpact]
    dormant_folders: list[str]
    """Folder rules that match no file."""


class BackblazeNewRule(TypedDict):
    """What to paste into Backblaze, or ``error``."""
    how: NotRequired[str]
    snippet: NotRequired[str]
    error: NotRequired[str]


class BackblazeNamingGap(TypedDict):
    folder: str
    backed_files: int
    backed_bytes: int
    excluded_files: int
    excluded_bytes: int
    total_files: int
    total_bytes: int
    status: BackupState


class BackblazeNamingGaps(TypedDict):
    query: str
    rows: list[BackblazeNamingGap]


# ---- Churn, Queue, Sessions, Health --------------------------------------------------------


class BackblazeChurnRow(TypedDict):
    folder: str
    count: int
    pct: float
    drive: str
    status: Literal["active", "excluded", "gone"]
    backed_now: int
    bytes_now: int
    delta: int | None
    """Backed files compared with the oldest day on record; None without one."""


class BackblazeChurn(TypedDict):
    total_recent: int
    rows: list[BackblazeChurnRow]
    depth: int
    cached_at: NotRequired[float]


class BackblazeQueueDrive(TypedDict):
    drive: str | None
    files: int
    bytes: int | None


class BackblazeQueue(TypedDict):
    total_files: int
    total_bytes: int
    by_drive: list[BackblazeQueueDrive]
    by_folder: list[BackblazeFolderGroup]
    updated: float | None
    """When Backblaze last wrote its queue. None: KopiaLens never found it."""
    has_list: bool
    left_files: int
    """Backblaze's own count, which exists even without a queue to read."""
    left_bytes: int


class BackblazeRun(TypedDict):
    started: str
    ended: str
    files: int
    bytes: int


class BackblazeUploadDay(TypedDict):
    date: str
    success: int | None
    fail: int | None


class BackblazeBigUpload(TypedDict):
    ts: str
    bytes: int | None
    detail: str | None
    src: str | None


class BackblazeDay(TypedDict):
    day: str
    files: int | None
    bytes: int | None
    uploaded: NotRequired[int]
    """Without the files whose content Backblaze already had."""


class BackblazeWindow(TypedDict):
    files: int
    bytes: int
    uploaded: NotRequired[int]


class BackblazeSessions(TypedDict):
    runs: list[BackblazeRun]
    uploads: list[BackblazeUploadDay]
    deletion_events: list[BackblazeBigUpload]
    backup_days: list[BackblazeDay]
    last_30d: BackblazeWindow


class BackblazeNotice(TypedDict):
    id: str
    level: Literal["info"]
    text: str


class BackblazeVersion(TypedDict):
    installed: str
    newest: str
    platform: Literal["windows", "mac"]
    outdated: bool


class BackblazeHealth(TypedDict):
    ok: bool
    issues: list[str]
    notices: list[BackblazeNotice]
    drives: list[BackblazeDriveTotals]
    remaining: BackblazeRemaining
    version: BackblazeVersion


class BackblazeImport(TypedDict):
    ok: bool
    reason: NotRequired[str]
    imported: NotRequired[int]
    total: NotRequired[int]
    dir: NotRequired[str]
