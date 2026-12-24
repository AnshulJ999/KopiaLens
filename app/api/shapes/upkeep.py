"""Account, encryption, settings backups, updates, help and the first-run steps."""

from typing import Any, Literal, NotRequired, TypedDict

from .jobs import JobStatus
from .start import EncryptionStatus, FirstRun, Licence, UpdateStatus

# ---- Account -------------------------------------------------------------------------------


class AccountEncryption(TypedDict):
    configured: bool
    enabled: bool
    unlocked: bool


class Account(TypedDict):
    has_account: bool
    username: str | None
    sign_in_on: bool
    protected: bool
    unlocks_encryption: bool
    """The sign-in password is the encryption password too."""
    session_days: int
    session_choices: list[int]
    encryption: AccountEncryption
    first_run: FirstRun


class AccountChange(TypedDict):
    ok: bool
    both: NotRequired[bool]
    """The encryption password changed with the sign-in password."""
    state: Account


# ---- Encryption ----------------------------------------------------------------------------


class RecoveryKey(TypedDict):
    ok: bool
    recovery_key: str | None
    """Shown once and never sent again."""
    status: EncryptionStatus


class EncryptionLevelStart(TypedDict):
    started: str
    """The job's id."""
    job: JobStatus
    status: EncryptionStatus


class LostFile(TypedDict):
    path: str
    what: Literal["keystore", "index", "backblaze", "cache", "history"]
    bytes: int


class EncryptionResetPreview(TypedDict):
    configured: bool
    remove: list[LostFile]
    trim: list[LostFile]
    """Files that lose only their encrypted lines."""
    reindex: list[str]
    backblaze: bool
    bytes: int
    history_lost: int
    aside_dir: str


class UnremovedFile(TypedDict):
    path: str
    error: str


class EncryptionReset(TypedDict):
    ok: bool
    removed: int
    failed: int
    kept_copy: str
    reindex: list[str]
    failed_paths: list[UnremovedFile]
    status: EncryptionStatus


# ---- Settings backups ----------------------------------------------------------------------


class RestoredSetting(TypedDict):
    id: str
    group: str
    kind: Literal["setting", "file", "repo-added", "repo-removed", "repo-field"]
    label: str
    now: Any
    backup: Any
    """Secrets are sent as "(hidden)"."""
    risky: bool
    repo: NotRequired[str]
    repo_name: NotRequired[str]


class SettingsRestorePlan(TypedDict):
    items: list[RestoredSetting]
    risky: list[str]


class SettingsImport(TypedDict):
    token: str
    version: str
    exported_at: float | None
    groups: list[str]
    plan: SettingsRestorePlan


class SettingsRestored(TypedDict):
    restored: list[str]
    safety: str | None
    """The backup made just before."""
    restart_needed: bool


# ---- App -----------------------------------------------------------------------------------


class RestartAnswer(TypedDict):
    ok: bool
    reason: NotRequired[Literal["no-tray"]]
    how: NotRequired[Literal["container"]]


class Autostart(TypedDict):
    available: bool
    on: bool
    pending: bool


class Started(TypedDict):
    started: bool


class UpdateCheck(TypedDict):
    ok: bool
    update: UpdateStatus


class VersionChanges(TypedDict):
    version: str
    date: str | None
    """YYYY-MM-DD, or null for a version without a release date."""
    text: str
    """Markdown."""


class ReleaseNotes(TypedDict):
    versions: list[VersionChanges]
    read: bool
    """False when an update's notes couldn't be read; true with no versions means nothing is listed."""


class UsagePreview(TypedDict):
    sends: bool
    payload: dict[str, Any] | None


class DiagnosticsPreview(TypedDict):
    id: str
    files: dict[str, str]
    """Each file's name and text."""
    file_name: str


class DocsPage(TypedDict):
    title: str
    md: str


class DocsGroup(TypedDict):
    title: str
    pages: list[str]


class Docs(TypedDict):
    pages: dict[str, DocsPage]
    groups: list[DocsGroup]
    files: list[str]


# ---- Licence -------------------------------------------------------------------------------


class PatreonSignIn(TypedDict):
    url: str
    session: str


class PatreonWaiting(TypedDict):
    pending: Literal[True]


class PatreonDone(Licence):
    pending: Literal[False]


type PatreonClaim = PatreonWaiting | PatreonDone


# ---- First-run steps -----------------------------------------------------------------------


class SetupBegun(TypedDict):
    ok: bool
    needed: bool


class FirstIndexStart(TypedDict):
    ok: bool
    queued: list[str]
    started: bool
