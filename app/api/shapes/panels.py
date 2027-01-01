"""The file and folder panels."""

from typing import Literal, NotRequired, TypedDict


class NotFound(TypedDict):
    found: Literal[False]


class FileAt(TypedDict):
    source: str
    full_path: str


# ---- File ----------------------------------------------------------------------------------


class FileDetailVersion(TypedDict):
    snapshot_id: str
    start_time: str
    size: int
    content_id: NotRequired[str | None]
    """With Pro."""


class FileChunk(TypedDict):
    cid: str
    """kopia's id with Pro, else "#1", "#2" and so on, numbered as in the breakdown's ``pieces``."""
    packed: int
    refs: int
    exclusive: bool
    """Removing the file frees it."""


class FoundFile(TypedDict):
    found: Literal[True]
    source: str
    full_path: str
    content_id: NotRequired[str | None]
    """With Pro."""
    versions: list[FileDetailVersion]
    logical: int
    physical: int
    """The newest version's."""
    physical_all_versions: int
    freeable: int
    """What removing every version from every holder frees."""
    shared: int
    chunks: list[FileChunk]
    """The newest version's 200 largest; ``chunk_count`` counts all."""
    chunk_count: int
    other_paths: list[FileAt]
    holders: list[str]
    locations: int
    instances: int
    """Files with this content, this one included."""
    reclaim_everywhere: int


type FileDetail = FoundFile | NotFound


class SharedFile(TypedDict):
    source: str
    full_path: str
    bytes: int


class CopiesShare(TypedDict):
    bytes: int
    count: int
    paths: list[FileAt]


class OthersShare(TypedDict):
    bytes: int
    count: int
    files: list[SharedFile]


class TogetherShare(TypedDict):
    files: int
    physical: int
    frees: int


class PieceUse(TypedDict):
    files: list[str]
    n: NotRequired[int]
    """The piece's number; left out without Pro, where the key is the number."""
    copy: NotRequired[Literal[True]]
    """An identical copy of the file uses it too."""


class FoundBreakdown(TypedDict):
    found: Literal[True]
    all_versions: int
    frees: int
    copies: CopiesShare
    shared: OthersShare
    unmatched: int
    """Bytes something else uses that the index can't name yet."""
    together: TogetherShare | None
    """The figures for removing those files too; None when there are too many."""
    pieces: dict[str, PieceUse]


type StorageBreakdown = FoundBreakdown | NotFound


class PurgeItem(TypedDict):
    id: str
    """Empty without Pro."""
    retention: list[str]
    pinned: bool
    start_time: str


class PurgePlan(TypedDict):
    """Every snapshot that holds the file."""
    repo: str
    source: str
    full_path: str
    snapshot_ids: list[str]
    items: list[PurgeItem]
    commands: list[list[str]]
    executes: Literal[False]
    unknown: NotRequired[int]
    """Snapshots nobody can look into."""


# ---- Folder --------------------------------------------------------------------------------


class PolicySummary(TypedDict):
    schedule: str
    retention: str
    ignore: list[str]
    ignore_dot_files: list[str]
    ignore_cache_dirs: bool
    max_file_size: int | None
    compression: str
    ignore_identical: bool


class FolderSource(TypedDict):
    source: str
    files: int
    physical: int
    logical: int
    first_seen: str | None
    last_seen: str | None
    deleted_files: int
    relation: Literal["covers", "inside"]
    """"covers" backs up the whole folder; "inside" starts at a folder within it."""
    overlap: int
    policy: PolicySummary | None


class FolderChild(TypedDict):
    child: str
    physical: int
    files: int
    is_folder: bool


class FolderFileType(TypedDict):
    ext: str | None
    """Empty: no extension. None: all the remaining types together."""
    files: int
    physical: int
    logical: int


class FolderWindow(TypedDict):
    bytes: int
    files: int
    versions: int
    days: int


class FolderSummary(TypedDict):
    prefix: str
    files: int
    physical: int
    logical: int
    first_seen: str | None
    last_seen: str | None
    deleted_files: int
    versions: int
    source_count: int
    sources: list[FolderSource]
    children: list[FolderChild]
    """The five biggest."""
    file_types: list[FolderFileType]
    last_30_days: FolderWindow | None
    covers: int
    sub_policies: int
    max_overlap: int
    multi_source: bool
    """Several sources back up the folder itself, so deleting from one leaves it in the others."""


class FolderEntry(TypedDict):
    child: str
    is_folder: bool
    files: int
    physical: int
    logical: int
    versions: int
    last_seen: str | None
    deleted_files: int
    source: str


class FolderContents(TypedDict):
    prefix: str
    rows: list[FolderEntry]


class FolderDetail(TypedDict):
    """The folder's exact space, over every version."""
    prefix: str
    source: str | None
    logical: int
    physical: int
    physical_newest: NotRequired[int | None]
    freeable: int
    freeable_with_copies: NotRequired[int]
    """When the identical copies elsewhere go too."""
    shared: int
    files: int
    objects: int
    all_versions: bool
    stale: bool
    """Worked out on an older index; a newer answer is on its way."""
    cached: bool
    computed_at: float
    elapsed: float
    stamp: str
    rules: NotRequired[int]
    versions: NotRequired[int]
    capped: NotRequired[bool]


class FolderVersions(TypedDict):
    prefix: str
    folder_versions: int
    snapshots: int
    sources: int


class FolderPolicy(TypedDict):
    prefix: str
    source: str
    policy: PolicySummary
    found: bool


# ---- Rules and other places ----------------------------------------------------------------


class ExclusionReason(TypedDict):
    rule: str
    kind: str | None
    owner: str | None
    anchor: str | None
    name: str | None
    path: str | None
    via: NotRequired[str]
    """The folder above the path that the rule leaves out."""


class PathRules(TypedDict):
    source: str
    origin: str
    owner: str | None
    rule_count: int
    excluded: bool
    why: ExclusionReason | None


class RuleSpec(TypedDict):
    shape: Literal["exact", "name", "extension", "similar"]
    level: int
    where: str
    leaf: str | None


class RuleVariant(TypedDict):
    label: str
    spec: RuleSpec
    target: str
    patterns: list[str]
    more_targets: int
    already_excluded: bool


class RuleVariants(TypedDict):
    repo: str
    path: str
    variants: list[RuleVariant]


class PathOnDisk(TypedDict):
    checked: bool
    """False: another computer's source, so there is nothing to compare with."""
    exists: NotRequired[bool | None]
    """None: the disk could not answer (``error``)."""
    error: NotRequired[str]
    is_dir: NotRequired[bool]
    size: NotRequired[int]
    mtime: NotRequired[str]


class BackblazePathStatus(TypedDict):
    found: bool
    excluded: NotRequired[bool]
    rule: NotRequired[str | None]
    size: NotRequired[int | None]
