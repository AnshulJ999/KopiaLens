"""What each route answers, described beside the route.

``@answers(Shape)``, placed under the route's own decorator, names the shape of its successful
answer (``app/api/shapes``). The running app never reads it: an answer is sent exactly as the route
returns it, and a field missing from a shape is still sent. ``packaging/api_types.py`` turns the
shapes into the frontend's TypeScript types, and the browser tests compare every answer with its
shape.

In a shape, ``NotRequired`` marks a field that some answers leave out, and ``| None`` a field that
is sent as null."""

from __future__ import annotations

import typing
from collections.abc import Callable, Iterator
from typing import Any, TypeVar

F = TypeVar("F", bound=Callable)


def answers(shape: Any) -> Callable[[F], F]:
    def mark(endpoint: F) -> F:
        endpoint.answer_shape = shape
        return endpoint
    return mark


def shapes_in(shape: Any, _seen: set | None = None) -> Iterator[type]:
    """Every TypedDict a shape is made of, itself included, each once."""
    seen = _seen if _seen is not None else set()
    if isinstance(shape, typing.TypeAliasType):
        yield from shapes_in(shape.__value__, seen)
        return
    if typing.is_typeddict(shape):
        if shape in seen:
            return
        seen.add(shape)
        yield shape
        for hint in typing.get_type_hints(shape, include_extras=True).values():
            yield from shapes_in(hint, seen)
    for part in typing.get_args(shape):
        yield from shapes_in(part, seen)
