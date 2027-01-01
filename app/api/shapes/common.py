"""Pieces several screen groups share."""

from typing import Literal, NotRequired, TypedDict

type RepoKind = Literal["backblaze", "kopia"]
type WriteMode = Literal["read_only", "restores", "non_destructive", "full"]
type ProFeature = Literal["remove", "purge", "prune", "exclude_smart", "exclude_delete"]


def open_shape(shape):
    """Mark a shape whose answer can carry keys nobody can list, such as a settings file edited by
    hand. Its known keys are still described and checked."""
    shape.__open_shape__ = True
    return shape


class Ok(TypedDict):
    ok: bool


class Pause(TypedDict):
    paused: bool
    since: float | None
    until: float | None
    """None with ``paused``: until resumed."""


class Counter(TypedDict):
    """One of kopia's own task counters, keyed by kopia's name for it."""
    value: int
    units: NotRequired[str]
    """"bytes"; empty or left out for a plain count."""
    level: str
    """"error", "warning", "notice" or empty."""


class IndexStop(TypedDict):
    """Whether a running index was asked to stop."""
    stopped: bool
    pid: NotRequired[int]
    reason: NotRequired[str]
    """Why there was nothing to stop."""


class IndexAllStart(TypedDict):
    """The repositories that are indexed one after another now."""
    ok: bool
    queued: list[str]


class IndexStart(TypedDict):
    """Whether an index run began."""
    started: bool
    repo: NotRequired[str]
    full: NotRequired[bool]
    reason: NotRequired[str]
    """Why it did not start."""
