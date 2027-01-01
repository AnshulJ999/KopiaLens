"""Churn, Stats, notifications and "Show command"."""

from typing import Any, Literal, NotRequired, TypedDict

# ---- Churn ---------------------------------------------------------------------------------


class ChurnTotals(TypedDict):
    bytes: int
    logical: int
    files: int
    versions: int
    size_now: NotRequired[int]
    physical_latest: NotRequired[int]


class ChurnSource(ChurnTotals):
    source: str
    top_folder: str
    top_folder_bytes: int
    nested_in: str | None
    """A source that contains this one, so its new data counts there too."""
    physical_all: NotRequired[int | None]


class ChurnFolder(ChurnTotals):
    folder: str
    sources: list[str]
    source_count: int


class ChurnFileType(ChurnTotals):
    ext: str


class Churn(TypedDict):
    repo: str
    days: int
    depth: int
    cutoff: str
    stamp: str
    v: int
    computed_at: float
    elapsed: float
    cached: bool
    total_bytes: int
    total_bytes_deduped: int
    """What the repository really grew by: content in several places counted once."""
    total_files: int
    total_versions: int
    group_count: int
    by_source: list[ChurnSource]
    by_folder: list[ChurnFolder]
    by_ext: list[ChurnFileType]


# ---- Stats ---------------------------------------------------------------------------------


class HealthNote(TypedDict):
    id: str
    status: Literal["ok", "info", "warn"]
    title: str
    detail: str
    tip: NotRequired[str]
    fix_command: NotRequired[str | None]


class ContentStats(TypedDict):
    count: int
    total_bytes: int
    packed_bytes: int
    compression_pct: float | None


class MaintenanceFacts(TypedDict):
    owner: str | None
    owner_match: bool
    full_enabled: bool
    next_full: str | None
    next_quick: str | None
    last_run: str | None
    last_run_success: bool | None
    last_run_age_days: float | None
    last_quick: str | None
    last_quick_success: bool | None
    last_full: str | None
    last_full_success: bool | None


class SpeedLimits(TypedDict):
    """Bytes a second, None without a limit."""
    upload: float | None
    download: float | None


class RepositoryFormat(TypedDict):
    config_file: str
    description: str
    connected_as: str
    read_only: bool
    scripts: bool
    encryption: str
    hash: str
    splitter: str
    ecc: str
    format_version: int | None
    index_version: int | None
    max_pack_size: int | None
    epochs: bool
    # Only the Rust server sends these
    limits: NotRequired[SpeedLimits | None]
    """None for a repository reached through a kopia server."""
    shared_with: NotRequired[str | None]
    """The other app on this computer that uses the same connection file."""


class IndexCounts(TypedDict):
    file_versions: int


class RetentionCheck(TypedDict):
    """KopiaLens's copy of kopia's retention rules, compared with kopia's own answer."""
    status: Literal["none", "ok", "failed", "mismatch"]
    checked: int
    mismatches: int
    failed: int
    at: str | None
    detail: list[str]


class RepositoryFacts(TypedDict):
    duckdb_health: list[HealthNote]
    """The index's own state."""
    index: IndexCounts
    retention_check: RetentionCheck
    # Left out when kopia could not read the repository
    unique_id: NotRequired[str]
    storage_type: NotRequired[str | None]
    storage_path: NotRequired[str | None]
    capacity: NotRequired[int | None]
    available: NotRequired[int | None]
    content: NotRequired[ContentStats]
    maintenance: NotRequired[MaintenanceFacts]
    details: NotRequired[RepositoryFormat]
    growth: NotRequired[list[list[int]]]
    """[time, bytes] samples, at most one an hour."""
    growth_7d: NotRequired[int]


class RepositoryStats(TypedDict):
    repo: str
    repository_status: dict[str, Any] | str
    """kopia's own answer, or its text when that could not be read."""
    content_stats: str
    cache_info: str
    maintenance: dict[str, Any] | str
    parsed: RepositoryFacts
    health: list[HealthNote]
    audit_size: int
    blob_stats: str | None
    computed_at: float


class DescriptionSaved(TypedDict):
    ok: bool
    description: str


class LimitsSaved(TypedDict):
    ok: bool
    limits: SpeedLimits
    restart_apps: list[str]
    """Apps that go by the new limits only after their next start."""


class PasswordChanged(TypedDict):
    ok: bool
    ask_again: list[str]
    """Apps on this computer that have a connection of their own and need the new password."""


class KopiaCommands(TypedDict):
    commands: list[str]


# ---- Notifications -------------------------------------------------------------------------


class NotificationProfile(TypedDict):
    name: str
    type: str
    min_severity: int
    config: dict[str, Any]
    """Secrets are sent empty, with "<name>Set" beside them."""


class NotificationProfiles(TypedDict):
    profiles: list[NotificationProfile]
    severities: list[str]
