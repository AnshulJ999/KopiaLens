"""What the app asks for when it opens: setup, repositories, this computer, licence, access."""

from typing import Any, Literal, NotRequired, TypedDict

from .common import ProFeature, RepoKind, WriteMode
from .settings import ServedSettings


class StorageCapacity(TypedDict, total=False):
    capacity: int | None
    available: int | None


class RepoStorage(TypedDict):
    """As last read from kopia, so it can be shown while the repository is offline."""
    type: str
    kind: Literal["local", "network", "cloud", "server", "unknown"]
    config: dict[str, Any]
    """kopia's own fields for this storage type, with every credential replaced by "***"."""
    capacity: StorageCapacity
    captured_at: float
    """0 when never read."""


class Repo(TypedDict):
    id: str
    name: str
    short_name: str
    kind: RepoKind
    config_file: str
    source: str
    """How it was added: "connected", "sample" and so on."""
    counts_as_backup: bool
    unique_id: str
    storage: RepoStorage
    via_server: bool
    """Reached through a kopia server, which refuses the reads an index needs."""
    kopia_readonly: bool
    demo: bool
    sample: bool
    demo_badge: NotRequired[bool]


class KopiaPlace(TypedDict):
    path: str
    source: str


class KopiaProgram(TypedDict):
    available: bool
    path: str
    source: str
    version: str
    """Empty until it was read once."""
    tested: str
    minimum: NotRequired[str]
    compat: NotRequired[Literal["older", "behind", "newer", "ok", "unknown"]]
    bundled: bool
    searched: list[KopiaPlace]
    """Filled only when kopia was not found."""
    detail: str


UpgradeStep = TypedDict("UpgradeStep", {"from": int, "to": int, "name": str})
UpgradeRun = TypedDict("UpgradeRun", {"from": int, "to": int, "name": str, "seconds": float, "report": dict[str, Any]})


class DataFolder(TypedDict):
    version: int
    app_version: int
    unversioned: bool
    newer: bool
    """Written by a newer KopiaLens, so this one leaves it alone."""
    pending: list[UpgradeStep]
    running: bool
    last: UpgradeRun | None
    error: str
    detail: str


class AppState(TypedDict):
    """The repositories in the user's order, and every setting."""
    repos: list[Repo]
    kopia: KopiaProgram
    data: DataFolder
    settings: ServedSettings


class FirstRun(TypedDict):
    required: bool
    """A server install where nobody has chosen a protection yet."""
    open: bool
    closes_at: float | None
    needs_code: bool


class SetupClosed(TypedDict):
    """What setup may say before the setup code was entered."""
    setup_unlocked: Literal[False]
    needed: bool
    first_run: FirstRun
    profile: Literal["desktop", "server"]
    ingress: bool
    docker: bool
    setup_skipped: bool


class SetupOpen(TypedDict):
    setup_unlocked: Literal[True]
    needed: bool
    first_run: FirstRun
    profile: Literal["desktop", "server"]
    ingress: bool
    docker: bool
    setup_skipped: bool
    rerun: bool
    resume_step: Literal["", "connect", "protect", "start", "summary"]
    kopia_user: Literal["", "yes", "no"]
    protection_chosen: bool
    has_account: bool
    encryption_level: Literal["off", "index", "full"]
    kopia: KopiaProgram
    index_mode: Literal["daily", "changes", "interval", "off"]
    index_time: str
    index_time_set: bool
    allowed_hosts: list[str]
    repos: list[Repo]


type Setup = SetupOpen | SetupClosed


class ComputerFormats(TypedDict):
    """This computer's own formats; one that can't be told is left out."""
    local: bool
    """The browser runs on this computer, so these formats are the user's."""
    locale: NotRequired[str | None]
    clock: NotRequired[Literal["12", "24"]]
    date: NotRequired[Literal["dmy", "mdy", "iso"]]
    number: NotRequired[Literal["en-US", "en-IN", "de-DE", "fr-FR"]]


class MountSupport(TypedDict):
    ok: bool
    reason: str
    dir: str | None
    """None on Windows, where a mount gets a drive letter."""
    host_dir: str


class Host(TypedDict):
    formats: ComputerFormats
    os: Literal["windows", "macos", "linux"]
    docker: bool
    can_open: bool
    """The server can show a folder on a screen."""
    file_manager: str
    folder_picker: Literal["native", "browser"]
    native_picker_possible: bool
    mount: MountSupport
    data_persistent: bool
    restart: Literal["desktop", "addon", "container", ""]


class About(TypedDict):
    notices: bool
    version: str
    commit: str | None
    profile: Literal["desktop", "server"]
    data_dir: str
    config_dir: str
    data_format: int
    kopia: KopiaProgram
    python: str
    os: str
    compiled: bool
    platform: str
    certificates: str


class UpdateLicence(TypedDict):
    covers_through: int
    """The last major version the licence covers."""
    latest_covered: str | None


class UpdateInstall(TypedDict):
    state: str
    pct: int | None
    error: str | None
    at: float


class UpdateStatus(TypedDict):
    version: str
    beta: bool
    channel: Literal["stable", "beta"]
    checks_enabled: bool
    stats_enabled: bool
    available: bool
    skipped: bool
    """The user doesn't want to be reminded of this version."""
    latest: str | None
    latest_beta: bool
    url: str | None
    notice: str | None
    checked_at: float | None
    licence: UpdateLicence | None
    """Set when the new version is past what the licence covers."""
    can_install: bool
    install: UpdateInstall | None


class HelpLinks(TypedDict):
    docs: str
    repo: str
    issues: str
    support_email: str
    discord: str
    support: Any


class HelpInfo(TypedDict):
    version: str
    install_type: str
    os: str
    pro: bool
    access: str
    links: HelpLinks
    update: UpdateStatus
    changes_unseen: bool
    """KopiaLens was updated and nobody has seen what is new yet."""


class OtherLicence(TypedDict):
    id: str
    plan: str
    state: str
    expires: str | None


class PatreonSupport(TypedDict):
    support_cents: int
    threshold_cents: int


class Licence(TypedDict):
    state: Literal["none", "invalid", "banned", "expired", "not_covered", "active"]
    reason: str
    pending_release: int
    locked: list[ProFeature]
    """The Pro features this install has not unlocked."""
    features: dict[str, str]
    """Each Pro feature with the line that says it needs Pro."""
    pricing_url: str
    offline_url: str
    check_host: str
    demo: bool
    demo_hint: bool
    # With a licence
    id: NotRequired[str]
    plan: NotRequired[str]
    name: NotRequired[str]
    email: NotRequired[str]
    expires: NotRequired[str | None]
    renewable: NotRequired[bool]
    renew_due: NotRequired[bool]
    renew_error: NotRequired[str]
    source: NotRequired[str]
    origin: NotRequired[str]
    stored: NotRequired[bool]
    others: NotRequired[list[OtherLicence]]
    checked_at: NotRequired[str | None]
    patreon: NotRequired[PatreonSupport]


class RepoEncryption(TypedDict):
    repo: str
    generation: int | None
    encrypted: bool
    pending: bool
    """On disk it does not match the chosen level yet."""


class BackblazeEncryption(TypedDict):
    repo: str
    generation: int | None
    encrypted: bool
    pending: bool
    exists: bool


class SetAsideFolder(TypedDict):
    path: str
    bytes: int


class EncryptionStatus(TypedDict):
    configured: bool
    level: Literal["off", "index", "full"]
    enabled: bool
    unlocked: bool
    remembered: bool
    remember_state: Literal["waiting", "unavailable", "on", "off"]
    has_recovery: bool
    pending: list[str]
    repos: list[RepoEncryption]
    backblaze: BackblazeEncryption
    files_pending: int
    set_aside: list[SetAsideFolder]


class EncryptionChange(TypedDict):
    ok: bool
    status: EncryptionStatus


class RepoWriteMode(TypedDict):
    override: WriteMode | None
    """None: the repository follows the app-wide mode."""
    mode: WriteMode
    kopia_readonly: bool


WriteModes = TypedDict("WriteModes", {
    "modes": list[WriteMode],
    "labels": dict[str, str],
    "global": WriteMode,
    "repos": dict[str, RepoWriteMode],
    "password": bool,
    "jobs": dict[str, WriteMode | None],
    "routes": dict[str, WriteMode | Literal["by kind"] | None],
})


class Sources(TypedDict):
    sources: list[str]


class KopiaClient(TypedDict):
    """This computer's name in the repository (user@host). Empty when it can't be read."""
    user: str
    host: str
    enable_actions: bool
    server_allows_scripts: NotRequired[bool]
    """Only on a server: whether whoever starts it allows scripts to be turned on (``KOPIALENS_ALLOW_SCRIPTS``)."""


class ConfigNotice(TypedDict):
    """A settings file that could not be read, and what replaced it."""
    id: str
    at: float
    file: str
    kept_as: str | None
    kind: Literal["recovered", "reset"]
    backup_id: NotRequired[str]
    backup_at: NotRequired[float]


class ConfigBackup(TypedDict):
    id: str
    kind: str | None
    at: float | None
    app_version: str
    note: str
    files: list[str]
    groups: list[str]
    size: int


class ConfigBackups(TypedDict):
    backups: list[ConfigBackup]
    notices: list[ConfigNotice]
    keep: dict[str, int]
    groups: list[str]


class Approval(TypedDict):
    """Something an API token asked to do that needs the user's yes."""
    id: str
    token_id: str
    token_name: str
    token_mode: str
    method: str
    route: str
    label: str
    detail: str
    facts: list[list[str]]
    """Name and value pairs."""
    sample: list[str]
    sample_total: int
    request: str
    needs_password: bool
    created: float
    expires: float
    status: str
    decided_by: str | None
    decided: float | None


class Approvals(TypedDict):
    approvals: list[Approval]
    waiting: int
    ttl: int
    has_account: bool
