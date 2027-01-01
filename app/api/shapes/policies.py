"""The Policies tab and the exclusion dialog."""

from typing import Any, Literal, NotRequired, TypedDict

from .panels import PolicySummary
from .start import KopiaClient

type KopiaPolicy = dict[str, Any]
"""A policy as kopia writes it: only what is set, in kopia's own nesting ("retention.keepLatest")."""
type RuleOrigin = Literal["own", "inherited", "global", "none"]


class BasicPolicySummary(TypedDict):
    schedule: str
    retention: str
    ignore: list[str]
    compression: str
    # Left out when the policy sets nothing
    ignore_dot_files: NotRequired[list[str]]
    ignore_cache_dirs: NotRequired[bool]
    max_file_size: NotRequired[int | None]
    ignore_identical: NotRequired[bool]


class GlobalPolicyEntry(TypedDict):
    target: Literal["global"]
    defined: bool
    rule_count: int
    no_parent_ignore: bool
    summarized: BasicPolicySummary


class SourcePolicyEntry(TypedDict):
    source: str
    root: str
    defined: bool
    has_own_rules: bool
    rule_count: int
    effective_origin: RuleOrigin
    effective_origin_target: str | None
    effective_rule_count: int
    global_shadowed: bool
    """Its own rules replace the global ones."""
    no_parent_ignore: bool
    no_parent_dot_files: bool
    summarized: PolicySummary | None


class OtherPolicyEntry(TypedDict):
    """A policy on a folder, user or computer that is not a source itself."""
    target: str
    kind: Literal["folder", "computer"]
    root: str
    rule_count: int


PoliciesOverview = TypedDict("PoliciesOverview", {
    "repo": str,
    "stale": bool,
    "global": GlobalPolicyEntry,
    "sources": list[SourcePolicyEntry],
    "others": list[OtherPolicyEntry],
})


class PolicyRules(TypedDict):
    own: list[str]
    inherited: list[str]
    inherited_origin: str | None
    inherited_active: bool


class PolicyDetail(TypedDict):
    repo: str
    target: str
    is_global: bool
    defined: KopiaPolicy
    effective: KopiaPolicy
    rules: PolicyRules
    summarized: PolicySummary | None
    stale: bool


# ---- Editor --------------------------------------------------------------------------------


class PolicyField(TypedDict):
    path: str
    section: Literal["retention", "schedule", "files", "compression", "advanced"]
    label: str
    help: str
    type: Literal["int", "bool", "flag", "interval", "tod", "cron", "strlist", "bytes", "select", "action",
                  "vss", "loglevel"]
    kind: Literal["optional", "plain", "list", "concat", "local"]
    """How it inherits: "optional" can be set back to inherited, "plain" can be changed but not
    cleared, "list" replaces the list above it, "concat" adds to it, "local" is never inherited."""
    group: NotRequired[str]
    default: NotRequired[bool | int]
    flag: NotRequired[str]
    """The field that stops adding to the list above."""
    options: NotRequired[Literal["compressors", "splitters"]]
    global_only: NotRequired[bool]


class PolicyFields(TypedDict):
    fields: list[PolicyField]
    compressors: list[str]
    splitters: list[str]
    client: KopiaClient


class CronLine(TypedDict):
    line: str
    error: str
    meaning: str
    next: list[str]


class RetentionChange(TypedDict):
    source: str
    total: int
    kept_before: int
    kept_after: int


class PolicyDraft(TypedDict):
    """The policy with the unsaved changes applied, and what it was."""
    target: str
    exists: bool
    chain: list[str]
    """The policies it inherits from, nearest first, itself included."""
    global_defined: KopiaPolicy
    cron: list[CronLine]
    defined: KopiaPolicy
    draft: KopiaPolicy
    effective: KopiaPolicy
    definition: dict[str, str]
    """Which policy sets each field, by field path."""
    effective_before: KopiaPolicy
    definition_before: dict[str, str]
    errors: list[str]
    next_snapshots: list[str]
    next_snapshots_before: list[str]
    inheritors: list[str]
    retention_impact: NotRequired[list[RetentionChange]]


FieldPlanRow = TypedDict("FieldPlanRow", {
    "target": str,
    "own": Any,
    "effective": Any,
    "from": str,
    "inherits": bool,
    "creates_policy": bool,
    "no_effect": bool,
})


class FieldPlan(TypedDict):
    field: str
    value: Any
    rows: list[FieldPlanRow]
    common_parent: str | None
    """The one policy every target takes the value from, where a single edit would do."""


class MultiPolicyPlan(TypedDict):
    plans: list[FieldPlan]


class PolicyFieldChange(TypedDict):
    field: str
    before: Any
    after: Any
    effective_before: Any
    from_before: str
    effective_after: Any
    from_after: str


# ---- What rules keep out -------------------------------------------------------------------


class RuleExample(TypedDict):
    path: str
    size: int


class RulePrice(TypedDict):
    pattern: str
    files: int
    bytes: int
    dirs: int
    examples: list[RuleExample]
    """Biggest first."""
    total_examples: int
    capped: bool
    error: str | None
    negated: bool
    """A "!" rule, which brings files back."""


class PriceTotals(TypedDict):
    files: int
    bytes: int
    dirs: int


class SourcePrice(TypedDict):
    source: str
    anchor: str | None
    """The folder the rules start from, when it is inside the source."""
    layer: str | None
    results: dict[str, PriceTotals]
    """By rule."""


class PriceLayers(TypedDict, total=False):
    root: list[str]
    folder: list[str]


class PriceScope(TypedDict):
    sources: list[str]
    layers: PriceLayers
    inheriting_global: NotRequired[int]


class RulePrices(TypedDict):
    target: str
    scope: PriceScope
    results: list[RulePrice]
    breakdown: list[SourcePrice]
    slow_path: NotRequired[bool]


class StoredRulePrices(TypedDict):
    """The figures the last index run worked out."""
    repo: str
    target: str
    stored: bool
    ts: float | None
    results: list[RulePrice]
    scope: NotRequired[PriceScope]
    breakdown: NotRequired[list[SourcePrice]]
    detail: NotRequired[str]


class RuleMatch(TypedDict):
    path: str
    size: int | None
    is_dir: bool


class RulePreview(TypedDict):
    target: str
    pattern: str
    mode: str
    """"index" for a new rule, "disk" for one already in use."""
    scope: list[str]
    source: str | None
    items: list[RuleMatch]
    total: int
    bytes: int
    capped: bool
    note: str
    dirs: NotRequired[int]
    error: NotRequired[str | None]
    provider: NotRequired[Literal["everything", "scan"] | None]


class IgnoreFileShare(TypedDict):
    source: str
    anchor: str | None
    files: int
    bytes: int


IgnoreFile = TypedDict("IgnoreFile", {
    "path": str,
    "name": str | None,
    "folder": str,
    "source": str,
    "from": str | None,
    "readable": bool,
    "error": str | None,
    "rules": list[str],
    "rule_count": int,
    "in_effect": bool,
    "files": int,
    "bytes": int,
    "dirs": int,
    "by_source": list[IgnoreFileShare],
    "priced": bool,
    "ts": float,
})


class IgnoreFiles(TypedDict):
    repo: str
    target: str | None
    stored: bool
    ts: float | None
    count: int
    files: list[IgnoreFile]
    detail: NotRequired[str]
    budget_hit: NotRequired[bool]
    stopped_early: NotRequired[list[str]]


# ---- Exclusion dialog ----------------------------------------------------------------------


class ExclusionSource(TypedDict):
    source: str
    root: str
    origin: RuleOrigin
    owner: str | None
    already_excluded: bool


class ExclusionCover(TypedDict):
    source: str
    root: str
    rel_path: str
    matches: bool
    already_excluded: bool


class PatternRoots(TypedDict):
    pattern: str
    roots: list[str]


class SourceImpact(TypedDict):
    source: str
    files: int
    bytes: int


class ExclusionImpact(TypedDict):
    files: int
    bytes: int
    by_source: list[SourceImpact]


class ExclusionTarget(TypedDict):
    """A policy that can take the rule."""
    target: str
    role: Literal["owner", "start", "child", "folder", "global"]
    is_global: bool
    existing_rule_count: int
    will_create_policy: bool
    inherits_from: str | None
    inherited_rules: list[str]
    """Copied into the new policy, which would otherwise replace them."""
    uses_count: int
    pattern: str | None
    patterns: list[str]
    pattern_roots: list[PatternRoots]
    pattern_anchored: bool
    covers: list[ExclusionCover]
    protects: int
    """Sources it newly leaves the path out of."""
    smart: bool
    impact: ExclusionImpact | None


class ExclusionLevel(TypedDict):
    level: int
    name: str
    folder: bool
    root: bool


class ExclusionTargets(TypedDict):
    repo: str
    path: str
    shape: str
    sources: list[ExclusionSource]
    targets: list[ExclusionTarget]
    """The suggested ones first."""
    smart_shape: str | None
    levels: list[ExclusionLevel]
    """The path and each folder above it."""
    similar_default: str | None
    sep: str | None
    note: NotRequired[str]


# ---- Saving and backups --------------------------------------------------------------------


class PolicyChangeImpact(TypedDict):
    added: list[RulePrice | None]
    removed: list[RulePrice | None]


class PolicyDiff(TypedDict):
    repo: str
    target: str
    current_rules: list[str]
    resulting_rules: list[str]
    added: list[str]
    removed: list[str]
    order_changed: bool
    field_changes: list[PolicyFieldChange]
    errors: list[str]
    retention_impact: list[RetentionChange]
    impact: PolicyChangeImpact
    will_create_policy: bool
    command: str
    """Empty when no single command does it."""
    backup_dir: str


class NewPolicyBackup(TypedDict):
    name: str
    path: str
    verified: bool
    size: int


class PolicySave(TypedDict):
    ok: bool
    returncode: int | None
    output_tail: str
    command: str
    backup: NewPolicyBackup
    diff: PolicyDiff
    stored_rules: list[str]
    """What kopia has now, read back after saving."""
    stored_matches: bool


class PolicyBackup(TypedDict):
    name: str
    ts: str
    trigger: Literal["pre-write", "pre-restore", "nightly", "manual"]
    size: int


class PolicyBackups(TypedDict):
    repo: str
    dir: str
    backups: list[PolicyBackup]
    """Newest first."""


class PolicyBackupFile(TypedDict):
    repo: str
    name: str
    content: str


class PolicyRestoreCommand(TypedDict):
    repo: str
    name: str
    mode: Literal["merge", "mirror"]
    command: str
    encrypted: bool
    note: str


class PolicyRestore(TypedDict):
    ok: bool
    returncode: int | None
    output_tail: str
    command: str
    pre_restore_backup: NewPolicyBackup | None


class ScriptsChange(TypedDict):
    enable_actions: bool
    restarted: bool
    restart_apps: list[str]
    """Other apps that use the connection file and need a restart."""
