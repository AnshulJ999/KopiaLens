"""Deleting: the panel for files, the plan for folders and filters, and snapshots."""

from typing import Literal, NotRequired, TypedDict

type MatchBy = Literal["object-id", "filename"]
"""Exact content, or every file with that name."""


class MatchedFile(TypedDict):
    source: str
    sources: list[str]
    full_path: str
    size: int | None
    physical: int | None
    in_latest: bool


# ---- The file panel's delete ---------------------------------------------------------------


class PickedFile(TypedDict):
    source: str
    full_path: str
    holders: list[str]


class PlanMatch(MatchedFile):
    selected: bool
    """One of the picked files, not a copy or a namesake that goes with them."""


class RemovalPlan(TypedDict):
    """Take the files out of the snapshots."""
    method: Literal["remove"]
    repo: str
    by: MatchBy
    files: list[PickedFile]
    holders: list[str]
    content_sources: list[str]
    candidates: list[str]
    """The backups the user can tick; ``scope`` holds the ticked ones."""
    versions: int
    object_count: int
    names: list[str]
    scope: list[str]
    matches: list[PlanMatch]
    match_total: int
    other_count: int
    capped: bool
    command: str
    """Empty without Pro."""


class HoldingSnapshot(TypedDict):
    snapshot_id: str
    """Empty without Pro."""
    source: str
    start_time: str
    pinned: bool
    retention: list[str]
    paths: list[str]


class HoldingSnapshotsPlan(TypedDict):
    """Delete every snapshot that holds the files."""
    method: Literal["snapshots"]
    repo: str
    by: MatchBy
    files: list[PickedFile]
    holders: list[str]
    content_sources: list[str]
    candidates: list[str]
    versions: int
    object_count: int
    names: list[str]
    scope: list[str]
    snapshots: list[HoldingSnapshot]
    pinned_count: int
    retained_count: int
    capped: bool
    command: str
    """Empty without Pro."""


type DeletePlan = RemovalPlan | HoldingSnapshotsPlan


class DeleteStats(TypedDict):
    freeable: int
    physical: int
    capped: bool
    alt_freeable: int
    """The same with the other way of matching."""
    # By file name: identical files under other names keep these pieces
    kept: NotRequired[int]
    kept_files: NotRequired[list[MatchedFile]]
    kept_count: NotRequired[int]


# ---- The plan for folders and filters ------------------------------------------------------


class PlanFolder(TypedDict):
    folder: str
    files: int
    size: int
    physical: int
    direct: bool
    """The files lying directly in the picked folder."""


class PlanFileType(TypedDict):
    ext: str
    files: int
    size: int
    physical: int


class PlanSource(TypedDict):
    source: str
    files: int
    size: int
    physical: int


class PlanBreakdown(TypedDict):
    folders: list[PlanFolder]
    types: list[PlanFileType]
    sources: list[PlanSource]
    folder_count: int
    type_count: int


class PlanFilePreview(TypedDict):
    host: str
    source: str
    sources: list[str]
    full_path: str
    ext: str | None
    size: int | None
    physical: int | None


class RemovePlan(TypedDict):
    by: MatchBy
    all_versions: bool
    file_count: int
    object_count: int
    name_count: int
    item_count: int
    logical: int
    physical: int
    total_file_count: int
    """Before a "largest N" limit, as are the other totals."""
    total_physical: int
    total_logical: int
    capped: bool
    sources_scope: list[str]
    sources_matched: list[str]
    everywhere: bool
    batches: int
    preview: list[PlanFilePreview]
    breakdown: PlanBreakdown
    commit: str
    """The commands; empty without Pro, as is ``dry_run``."""
    dry_run: str
    # Matching by name also removes namesakes outside the plan
    filename_match_total: int | None
    filename_extra_count: int
    filename_extra: list[MatchedFile]
    filename_extra_capped: bool
    filename_extra_logical: int
    filename_extra_physical: int
    # Matching by content also removes identical copies outside it. Left out when nothing matched.
    content_extra_count: NotRequired[int]
    content_extra: NotRequired[list[MatchedFile]]
    content_extra_capped: NotRequired[bool]
    content_extra_logical: NotRequired[int]
    content_extra_physical: NotRequired[int]
    plan_token: NotRequired[str | None]
    """Pass it to the job, which then removes exactly this list. None without Pro."""
    index_generation: NotRequired[int | None]


class RemoveDetail(TypedDict):
    """What the plan frees. ``found`` False means nothing matched, and nothing else is sent."""
    found: NotRequired[bool]
    scope: NotRequired[Literal["folder", "selection", "filename"]]
    logical: NotRequired[int]
    physical: NotRequired[int]
    physical_newest: NotRequired[int]
    freeable: NotRequired[int]
    shared: NotRequired[int]
    alt_freeable: NotRequired[int | None]
    """The same with the other way of matching. None when it can't be worked out."""
    files: NotRequired[int]
    objects: NotRequired[int]
    distinct_content: NotRequired[int]
    sources: NotRequired[list[str]]
    source_count: NotRequired[int]
    versions: NotRequired[int]
    chunk_count: NotRequired[int]
    all_versions: NotRequired[bool]
    capped: NotRequired[bool]
    kept: NotRequired[int]
    kept_files: NotRequired[list[MatchedFile]]
    kept_count: NotRequired[int]


class SelectionSpace(TypedDict):
    """The space several files take together."""
    found: bool
    files: NotRequired[int]
    distinct_content: NotRequired[int]
    sources: NotRequired[list[str]]
    source_count: NotRequired[int]
    versions: NotRequired[int]
    chunk_count: NotRequired[int]
    logical: NotRequired[int]
    physical: NotRequired[int]
    freeable: NotRequired[int]
    shared: NotRequired[int]
    all_versions: NotRequired[bool]


class RemoveList(TypedDict):
    filename: str
    content: str
    """CSV."""
    rows: int


class RemoveScript(TypedDict):
    filename: str
    content: str
    batches: int
    items: int


# ---- Snapshots -----------------------------------------------------------------------------


class SnapshotsReclaim(TypedDict):
    reclaim: int
    reclaim_gb: float
    delete_snapshots: int
    kept_snapshots: NotRequired[int]
    sources: list[str]
    exact: bool
    """False across several sources: an upper bound."""


class ReclaimedFile(TypedDict):
    full_path: str
    source: NotRequired[str]
    size: int | None


class SnapshotDeletePreview(TypedDict):
    files: list[ReclaimedFile]
    precise: bool
    exact: bool
