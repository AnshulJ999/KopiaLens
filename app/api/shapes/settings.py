"""Settings. What each one means, and its default, is in ``app/settings.py``."""

from typing import Any, Literal, NotRequired, TypedDict

from .common import WriteMode, open_shape


@open_shape
class KopiaLensSettings(TypedDict):
    # Kept by the screens
    columns: list[Any]
    last_panel: str
    window: dict[str, Any]
    tables: NotRequired[dict[str, Any]]
    # Formats and appearance
    time_format: Literal["auto", "relative", "absolute"]
    number_style: Literal["system", "en-US", "de-DE", "fr-FR", "en-IN"]
    byte_units: Literal["decimal", "binary"]
    date_style: Literal["system", "dmy", "mdy", "iso"]
    clock: str | int
    """"system", 12 or 24, as text or a number."""
    theme: str
    density: Literal["comfortable", "normal", "compact", "dense", "custom"]
    density_pct: int
    density_space: int
    font: Literal["inter", "geist", "plex", "system"]
    sort_arrows: Literal["sorted", "all"]
    file_icons: Literal["material", "filled", "outline", "fluent", "emoji"]
    table_align: Literal["auto", "left", "center", "right"]
    light_theme: str
    dark_theme: str
    logo: str
    tray_icon: str
    show_pro_badge: bool
    repo_labels: Literal["short", "full"]
    retention_chips: Literal["kopiaui", "uniform", "custom"]
    retention_chip_color: str
    # Layout of the screens
    ui: Literal["classic", "new"]
    """What "/" opens."""
    page_address: bool
    dashboard_page_size: str | int
    tab_order: list[str]
    repo_order: NotRequired[list[str]]
    page_size: str | int
    """Rows per page in Search: a number, as text or not, or "Infinite"."""
    docs_view: Literal["popup", "side"]
    panel_layout: Literal["classic", "tabbed"]
    policy_layout: Literal["tabs", "scroll"]
    policy_leave: Literal["ask", "keep"]
    policy_folded: NotRequired[list[str]]
    task_view: str
    header_search_only: bool
    hide_overdue: bool
    ask_snapshot_now: bool
    snapshot_progress: Literal["panel", "button"]
    repo_status: Literal["auto", "one", "top"]
    repo_chip_click: Literal["card", "switch"]
    # What each tab was left on
    churn_days: str | int
    churn_depth: int
    churn_view: Literal["folder", "source", "ext"]
    churn_default: bool
    group_depth: int
    group_min_depth: int | str
    group_loose: bool
    group_depth_mode: Literal["deepest", "nested", "own"]
    delete_top_n: int
    tree_mode: Literal["full", "changed", "reclaimable", "all"]
    tree_view: Literal["list", "tree"]
    tree_dedupe: bool
    search_sort: str
    search_dir: Literal["asc", "desc"]
    search_dedupe: bool
    search_kind: Literal["files", "folders", "both"]
    search_dedupe_by: Literal["path", "content"]
    recent_backup: str | int
    snap_source: NotRequired[str]
    snap_source_by_repo: dict[str, str]
    tree_source_by_repo: dict[str, str]
    owner_filter_by_repo: dict[str, str]
    sim_policy_by_repo: dict[str, Any]
    bz_tree_drive: NotRequired[str]
    bz_churn_depth: NotRequired[int]
    bz_churn_collapse: NotRequired[bool]
    bz_queue_depth: NotRequired[int]
    bz_queue_collapse: NotRequired[bool]
    bz_sessions_layout: NotRequired[Literal["stacked", "beside"]]
    # Indexing and background work
    index_mode: Literal["daily", "changes", "interval", "off"]
    index_time: str
    index_interval: int
    index_worker_timeout: int
    index_first_timeout: int
    index_retry_delay: int
    index_max_retries: int
    index_wait_unreachable: int
    index_stall_timeout: int
    index_keep_versions: int
    index_backup_dir: str
    quit_indexing: Literal["finish", "stop"]
    reindex_after_delete_delay: int
    folder_prewarm_budget: int
    rank_count: int
    light_interval: int
    light_mode: Literal["in_use", "always", "off"]
    dashboard_mode: Literal["nightly", "interval"]
    dashboard_interval: int
    dashboard_refresh: int
    startup_delay: int
    store_idle_close: int
    duckdb_memory: str
    duckdb_threads: int
    # Tasks, logs, notifications
    log_cleanup_days: int
    task_history_days: int
    task_routine_seconds: float
    task_routine_hours: float
    task_hide_routine: bool
    audit_hide_routine: bool
    audit_groups: list[str]
    engine_takeback: Literal["auto", "wait"]
    notify_webhook: dict[str, Any]
    notifications: Literal["all", "warnings", "off"]
    debug_log: bool
    # Programs, folders and disk questions
    kopia_path: str
    kopia_config_location: str
    kopia_timeout: int
    es_path: str
    disk_lookup: Literal["everything", "auto", "scan", "off"]
    disk_scan_budget: int
    disk_scan_threads: int
    disk_scan_background: bool
    disk_count_drives: bool
    disk_ignore_search: bool
    disk_follow_links: bool
    disk_sizes_minutes: int
    disk_show_local: bool
    disk_paths: list[dict[str, Any]]
    folder_picker: Literal["auto", "native", "browser"]
    mount_dir: str
    mount_host_path: str
    excluded_tolerance: float
    remove_plan_cap: int
    # Updates and the desktop app
    update_check: bool
    usage_stats: bool
    update_channel: Literal["stable", "beta"]
    experimental: bool
    exp_notes: bool
    control_api: bool
    port: int
    control_port: int
    tray_click: Literal["window", "menu"]
    tray_double_click: Literal["window", "none"]
    desktop_signin: bool
    # Access and encryption, each saved through its own route
    write_mode: NotRequired[WriteMode]
    encryption_level: Literal["off", "index", "full"]
    encryption: bool
    auth_enabled: bool
    session_days: int
    bind_host: str
    allowed_hosts: list[str]
    base_path: str
    access: NotRequired[str]
    access_addresses: NotRequired[list[str]]
    https: NotRequired[str]
    https_cert: NotRequired[str]
    https_key: NotRequired[str]
    trusted_proxies: NotRequired[list[str]]
    # How far setup got
    onboarded: NotRequired[bool]
    setup_skipped: NotRequired[bool]
    setup_step: NotRequired[str]
    setup_rerun: NotRequired[bool]
    kopia_user: NotRequired[str]


@open_shape
class ServedKopiaLensSettings(KopiaLensSettings):
    """The settings plus what "Automatic" comes to on this computer."""
    auth_protected: bool
    """An account exists and sign-in is on."""
    memory_auto: str
    threads_auto: int
    threads_worker: int
    cpu_count: int


@open_shape
class BackblazeSettings(TypedDict):
    bzdata_path: str
    computer: Literal["auto", "this", "other"]
    updates: Literal["auto", "off"]
    store: Literal["parquet", "sqlite"]
    history_days: int
    bz_reindex_min_gap: int
    collapse_prefixes: list[str]
    eventlog_archive_path: str


@open_shape
class Settings(TypedDict):
    last_repo: str
    recent: str
    listing_backend: Literal["subprocess", "server"]
    kopialens: KopiaLensSettings
    backblaze: BackblazeSettings


@open_shape
class ServedSettings(TypedDict):
    last_repo: str
    recent: str
    listing_backend: Literal["subprocess", "server"]
    kopialens: ServedKopiaLensSettings
    backblaze: BackblazeSettings


type TableLayouts = dict[str, Any]
"""Each table's saved layout by table id, exactly as the screens saved it."""
