"""Adding, checking, changing and removing repositories."""

from typing import Any, Literal, NotRequired, TypedDict

from .indexing import IndexEstimate
from .start import KopiaProgram, Repo


class KopiaFound(TypedDict):
    path: str
    source: str
    version: str
    in_use: bool
    newest: bool


class KopiaPrograms(KopiaProgram):
    found: list[KopiaFound]
    """Every kopia on this computer."""


# ---- Forms ---------------------------------------------------------------------------------


class ProviderField(TypedDict):
    key: str
    flag: str
    label: str
    kind: Literal["text", "password", "path", "file", "int", "bool", "lines"]
    required: bool
    secret: bool
    default: str | int | bool | None
    help: str
    help_create: str
    """Shown on Create instead of ``help``."""
    placeholder: str
    warn: str
    """Shown when the box is ticked."""
    warn_create: str
    advanced: bool
    env: str
    negate: NotRequired[str]
    identity: NotRequired[Literal["username", "hostname"]]
    connect_only: NotRequired[bool]


class Provider(TypedDict):
    key: str
    label: str
    summary: str
    cloud: bool
    password: bool
    can_create: bool
    requires_any: list[list[str]]
    """In each group, at least one field must be filled."""
    requires_any_unless: str
    fields: list[ProviderField]


class Providers(TypedDict):
    providers: list[Provider]
    config_location: Literal["data", "kopia"]
    kopia_folder_ok: bool
    format_choices: dict[str, list[str]]
    """What Create can choose, kopia's default first."""


class FoundConnection(TypedDict):
    config_file: str
    filename: str
    folder: Literal["data", "kopia", "blinkdisk"]
    kopiaui: bool
    is_default: bool
    managed: bool
    type: str
    kind: str
    label: str
    config: dict[str, Any]
    """Credentials are replaced by "***"."""
    description: str
    in_store: bool
    repo_id: str


class FoundRepositoryFolder(TypedDict):
    path: str
    in_store: bool


class ContainerFolders(TypedDict):
    docker: bool
    attached: list[str]
    folders: list[FoundRepositoryFolder]


class FoundConnections(TypedDict):
    dir: str
    configs: list[FoundConnection]
    container: ContainerFolders


# ---- One repository ------------------------------------------------------------------------


class StorageKey(TypedDict):
    key: str
    label: str


class ReconnectNeeds(TypedDict):
    possible: bool
    """False: remove the repository and add it again."""
    keys: list[StorageKey]


class ConnectionCheck(TypedDict):
    ok: bool
    config_file: str
    error: str
    type: str
    kind: str
    unique_id: str
    capacity: int | None
    available: int | None
    config: dict[str, Any]
    missing_config: NotRequired[Literal[True]]
    reconnect: NotRequired[ReconnectNeeds]
    """With ``missing_config``."""


class ConnectionRestored(TypedDict):
    ok: bool
    status: ConnectionCheck


class RepoSaved(TypedDict):
    """A repository that is already here is refused with 409, ``duplicate_of`` and
    ``duplicate_name``; a shared connection file with 409 and ``shared_with``."""
    ok: bool
    repo: Repo


class RepositoryContents(TypedDict):
    repo: str
    snapshots: int
    sources: int
    hosts: int
    newest: str
    estimate: IndexEstimate | None


ConnectionMove = TypedDict("ConnectionMove", {
    "repo": str,
    "from": str,
    "to": str,
    "ours": bool,
    "default": bool,
    "used_by": list[str],
})


class ConnectionMoved(TypedDict):
    ok: bool
    repo: Repo
    to: str


class DataFile(TypedDict):
    path: str
    bytes: int


class RepoRemovePreview(TypedDict):
    repo: str
    name: str
    paths: list[str]
    bytes: int
    files: list[DataFile]
    config_file: str | None
    managed_config: bool
    config_files: list[DataFile]
    """Deleted only when the user asks for the connection file to go too."""
    kopia_repository_untouched: Literal[True]


class FailedFile(TypedDict):
    path: str
    error: str


class RepoRemoved(TypedDict):
    ok: bool
    repo: str
    removed: list[str]
    failed: list[FailedFile]
    state_cleaned: Any
    config_deleted: str
    generations: dict[str, Any]


# ---- Sample data and Backblaze -------------------------------------------------------------


class SampleData(TypedDict):
    state: Literal["idle", "building", "done", "error"]
    started: NotRequired[float]
    step: NotRequired[str]
    repo: NotRequired[str]
    name: NotRequired[str]
    error: NotRequired[str]


class BackblazeSetup(TypedDict):
    found: bool
    path: str
    blocked: bool
    """The folder is there, but this account can't read it."""
    blocked_path: str
    host_mac: bool
    added: bool
    drives: int
    default: str
    computer: str
    this_computer: bool
    platform: str


class BackblazeAdded(TypedDict):
    ok: bool
    repo: Repo
    drives: int
    started: bool
