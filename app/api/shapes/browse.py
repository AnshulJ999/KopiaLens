"""Tree, Search and Snapshots."""

from typing import Literal, NotRequired, TypedDict

# ---- Tree ----------------------------------------------------------------------------------


class TreeRow(TypedDict):
    """A child of the open folder. Which fields come depends on the view (see ``Tree.mode``)."""
    path: str
    name: str
    """The full path in the flat view."""
    type: Literal["file", "folder"]
    size: int | None
    physical: int | None
    """None for a folder in the "full" view, where it is not worked out."""
    files: int
    modified: str
    versions: NotRequired[int | None]
    """Not in the "full", flat and "reclaimable" views. None for a folder."""
    last_seen: NotRequired[str]
    source: NotRequired[str]
    """Flat view only."""
    content_id: NotRequired[str | None]
    """"full" and flat views, with Pro."""


class Tree(TypedDict):
    children: list[TreeRow]
    mode: Literal["full", "changed", "reclaimable", "all", "flat"]


class PathHolder(TypedDict):
    source: str
    snapshots: NotRequired[int]
    """This and ``latest`` only when asked for with ``detail``."""
    latest: NotRequired[str | None]


class PathHolders(TypedDict):
    paths: dict[str, list[PathHolder]]
    capped: bool
    """Too many paths for ``detail``: nothing was looked up."""


# ---- Search --------------------------------------------------------------------------------


class SearchFile(TypedDict):
    source: str
    full_path: str
    name: str
    ext: str | None
    size: int | None
    """This and ``physical`` are the newest version's."""
    physical: int | None
    exclusive: int | None
    versions: int
    first_seen: str | None
    last_seen: str | None
    in_latest: bool
    copies: int
    """Paths holding the same content, this one included."""
    sources: int
    stored_all_versions: NotRequired[int | None]
    """Only when sorted by it: the nightly value, None for a file outside the ranked list."""
    frees_all_versions: NotRequired[int | None]
    on_disk: NotRequired[bool]
    repo: NotRequired[str]
    """Only in a search across all repositories."""


class SearchFolder(TypedDict):
    """A folder in the list that mixes files and folders."""
    kind: Literal["folder"]
    full_path: str
    name: str
    loose: bool
    """Stands for the files directly in the folder, not everything under it."""
    size: int
    physical: int | None
    """None until worked out for the rows on screen, as are the other values that can be None."""
    files: int
    deleted_files: int
    first_seen: str | None
    last_seen: str | None
    sources: int
    source: str | None
    """None when several sources hold it."""
    stored_all_versions: int | None
    frees_all_versions: int | None
    frees_with_copies: NotRequired[int | None]
    """When the identical copies elsewhere go too."""
    versions: int | None


class RankedSort(TypedDict):
    available: bool
    """False: no nightly ranking yet, so the list is sorted by Physical instead."""
    kind: Literal["stored", "frees"] | None
    count: int


class SearchPage(TypedDict):
    results: list[SearchFile]
    total: int
    offset: int
    limit: int
    ranked: RankedSort | None


class MixedSearchPage(TypedDict):
    results: list[SearchFile | SearchFolder]
    total: int
    """Files only; ``folders`` counts the folders of the whole list."""
    folders: int
    offset: int
    limit: int


class SkippedRepo(TypedDict):
    repo: str
    reason: str


class AllReposSearchPage(TypedDict):
    results: list[SearchFile]
    total: int
    offset: int
    limit: int
    sort: str
    searched: list[str]
    skipped: list[SkippedRepo]
    max_depth: int


class FolderGroup(TypedDict):
    folder: str
    loose: bool
    phys: int | None
    """The files' own Physical added up, which ranks the list; ``physical`` is the exact figure."""
    logical: int | None
    files: int
    deleted_files: int
    first_seen: str | None
    last_seen: str | None
    excl: int
    sources: int
    source: str | None
    physical: int | None
    physical_all: int | None
    freeable: int | None
    freeable_with_copies: NotRequired[int | None]
    """When the identical copies elsewhere go too."""
    folder_versions: int | None


class FolderGroups(TypedDict):
    rows: list[FolderGroup]
    depth: int
    mode: Literal["deepest", "nested", "own"]


class FolderValues(TypedDict):
    folder: str
    loose: bool
    physical: int | None
    physical_all: int | None
    freeable: int | None
    freeable_with_copies: NotRequired[int | None]
    """When the identical copies elsewhere go too."""
    files: int | None
    logical: int | None


class FolderVersionCounts(TypedDict):
    versions: dict[str, int]
    """By folder."""


class FileSpace(TypedDict):
    source: str
    full_path: str
    stored: int | None
    """Every version together. None while the index does not know the file's pieces."""
    frees: int | None


class FilesSpace(TypedDict):
    rows: list[FileSpace]


class FileVersion(TypedDict):
    snapshot_id: str
    start_time: str
    size: int | None
    mtime: str | None
    content_id: NotRequired[str | None]
    """With Pro."""


class FileVersions(TypedDict):
    versions: list[FileVersion]
    """Newest first."""
    contents: int
    """How many different contents they hold."""


# ---- Snapshots -----------------------------------------------------------------------------


class Snapshot(TypedDict):
    id: str
    source: str
    start_time: str
    end_time: str
    logical: int
    files: int
    dirs: int
    pins: list[str] | None
    retention: list[str]
    """kopia's reasons for keeping it, such as "daily-1"."""
    description: str
    root: NotRequired[str | None]
    """With Pro."""
    same: str | None
    """Equal for identical snapshots."""
    physical: int | None
    accum: float | None
    churn: int | None
    reclaimable: int | None


class Snapshots(TypedDict):
    source: str
    """"*ALL*" for every source."""
    snapshots: list[Snapshot]
    analyzed: bool
    analysis_fresh: bool
    """False: the space figures belong to the previous index run."""
    analyzing: bool
    all_sources: NotRequired[bool]
