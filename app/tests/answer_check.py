"""Compare a real answer with the shape its route declares (``app/api/answers.py``).

Reports where the two disagree, naming fields and never values: an answer can hold the paths of
whoever's data it came from."""

from __future__ import annotations

import collections
import functools
import re

from pydantic import TypeAdapter, ValidationError

from app.api.answers import shapes_in

_FIELD = re.compile(r"[A-Za-z_][\w-]{0,40}")
_SAYS = {"extra_forbidden": "is sent but not described", "missing": "is described but not sent"}


@functools.cache
def _adapter(shape) -> TypeAdapter:
    for tp in shapes_in(shape):
        tp.__pydantic_config__ = {"extra": "allow" if getattr(tp, "__open_shape__", False) else "forbid"}
    return TypeAdapter(shape)


def _where(loc: tuple) -> str:
    out = ""
    for part in loc:
        if isinstance(part, int):
            out += "[]"
        else:
            out += ("." if out else "") + (part if _FIELD.fullmatch(part) else "<key>")
    return out or "the answer"


def _closest(errors: list[tuple], names: set[str]) -> list[tuple]:
    """Where an answer can have one of several shapes, only what separates it from the closest one."""
    out, unions = [], collections.defaultdict(lambda: collections.defaultdict(list))
    for loc, kind in errors:
        at = next((i for i, part in enumerate(loc) if part in names), None)
        if at is None:
            out.append((loc, kind))
        else:
            unions[loc[:at]][loc[at]].append((loc[:at] + loc[at + 1:], kind))
    for shapes in unions.values():
        out += _closest(min(shapes.values(), key=len), names)
    return out


def problems(shape, body: bytes | str) -> list[str]:
    """Each disagreement once, with how many places have it. Empty when the shape fits."""
    try:
        _adapter(shape).validate_json(body, strict=True)
        return []
    except ValidationError as exc:
        errors = [(e["loc"], e["type"]) for e in
                  exc.errors(include_url=False, include_context=False, include_input=False)]
        found = collections.Counter(
            f"{_where(loc)} {_SAYS.get(kind, 'has another type: ' + kind)}"
            for loc, kind in _closest(errors, {tp.__name__ for tp in shapes_in(shape)}))
        return [f"{text} (x{n})" if n > 1 else text for text, n in found.items()]
