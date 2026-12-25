"""What exclusion rules leave out of a folder on this computer, before anything was backed up.

``index/policypricing`` answers that from the index, so it knows only folders that have a backup.
Here the disk is asked, with one search for all rules at once, and every find is put under the
lists of rules it belongs to. A list's folders often lie inside another's (a cache in a temporary
folder), so the answer is in parts: how much is left out by exactly these lists. The parts whose
lists are switched on add up to what is left out, whichever those are.
"""

from __future__ import annotations

import heapq
import os
import re
import sys
from concurrent.futures import ThreadPoolExecutor

from . import disklookup
from .ignorematch import WildcardPattern, compile_pattern, tokens_to_regex

_LIMIT = 20000          # finds read from one search, the biggest first
_SEARCH_CHARS = 8000    # of one search, so that the command line holds it


def _whole(rule: str) -> str:
    """``X/**`` leaves out all that is in X, so X is looked for, in one piece. A rule with a slash in
    its middle starts at the backed-up folder; it still has to when that slash is gone."""
    for end in ("/**", "/*"):
        head = rule.removesuffix(end)
        if head != rule and head.strip("/*"):
            return (head if "/" in head else "/" + head) + "/"
    return rule


def _name_regex(rule: str) -> str | None:
    """The last part of a rule as a regular expression for a file or folder name; None when it says
    nothing about the name."""
    name = rule.rstrip("/").rsplit("/", 1)[-1]
    if not name.strip("*"):
        return None
    out, i = [], 0
    while i < len(name):
        c = name[i]
        end = name.find("]", i + 2) if c == "[" else -1
        if c == "\\" and i + 1 < len(name):
            i += 1
            out.append(re.escape(name[i]))
        elif end > 0:
            out.append("[" + name[i + 1:end].replace("!", "^", 1) + "]")
            i = end
        else:
            out.append(".*" if c == "*" else "." if c == "?" else re.escape(c))
        i += 1
    return "".join(out)


class _Rules:
    """One list of rules, as kopia reads them."""

    def __init__(self, rules: list[str]) -> None:
        self.unread: list[str] = []
        self.names: list[str] = []      # what to search for, as globs
        self.folder_names: list[str] = []   # the same as regular expressions: names of folders,
        self.file_names: list[str] = []     # and of files, where a rule means those too
        self.is_whole = True            # every rule can be searched for
        self.compiled: list[WildcardPattern] = []
        anything, folders = [], []
        for rule in rules:
            text = _whole(rule.strip())
            try:
                pattern = compile_pattern(text)
            except ValueError:
                self.unread.append(rule)
                continue
            self.compiled.append(pattern)
            if pattern.negated:
                self.is_whole = False
                continue
            path, name = tokens_to_regex(pattern.tokens), _name_regex(text)
            if not path or name is None:
                self.is_whole = False
                continue
            (folders if pattern.dir_only else anything).append(path)
            self.folder_names.append(name)
            if not pattern.dir_only:
                self.file_names.append(name)
            self.names.append(text.rstrip("/").rsplit("/", 1)[-1])
        self._anything = re.compile("|".join(f"(?:{p})" for p in anything), re.DOTALL) if anything else None
        self._folders = re.compile("|".join(f"(?:{p})" for p in folders), re.DOTALL) if folders else None
        self._undone = any(p.negated for p in self.compiled)

    def leaves_out(self, path: str, is_dir: bool) -> bool:
        hit = bool(self._anything and self._anything.fullmatch(path)) or bool(is_dir and self._folders and self._folders.fullmatch(path))
        if not hit or not self._undone:
            return hit
        from ..index.policypricing import _machine
        return _machine(self.compiled, path, is_dir)[0]


def _search(root: str, lists: list[_Rules]) -> tuple[list[dict], bool]:
    """Everything under ``root`` with a name that one of the rules asks for, and whether that is all."""
    if disklookup.provider() != "everything":
        names = list(dict.fromkeys(n for one in lists for n in one.names))
        return disklookup.find(root, names, limit=_LIMIT)
    from . import everything
    asks = [(names, folders) for folders in (True, False)
            for names in _together(dict.fromkeys(n for one in lists for n in (one.folder_names if folders else one.file_names)))]
    if not asks:
        return [], True
    with ThreadPoolExecutor(max_workers=2) as pool:
        got = list(pool.map(lambda a: everything.find_named(root, f"^({'|'.join(a[0])})$", a[1], _LIMIT), asks))
    rows = {r["path"]: r for part in got for r in part}
    return list(rows.values()), all(len(part) < _LIMIT for part in got)


def _together(names) -> list[list[str]]:
    """The names in as few searches as a command line has room for."""
    out: list[list[str]] = []
    size = _SEARCH_CHARS
    for name in names:
        if size + len(name) >= _SEARCH_CHARS:
            out.append([])
            size = 0
        out[-1].append(name)
        size += len(name) + 1
    return out


def measure(path: str, lists: list[tuple[str, list[str]]], samples: int = 40) -> dict:
    """How big ``path`` is and what each list of rules leaves out of it.

    ``parts``: bytes by the exact set of lists they fall under. ``found``: per list how many files
    and folders its rules name, and the biggest. ``complete`` is false when there was more than one
    search returns, or a rule that can't be searched for. ``sized`` is false where the disk lookup
    doesn't know how big a folder is."""
    status = disklookup.status()
    rules = {name: _Rules(patterns) for name, patterns in lists}
    out: dict = {"provider": status["provider"], "available": status["available"], "note": status["note"],
                 "size": None, "files": None, "complete": True, "sized": True, "parts": [], "found": {},
                 "unread": [r for one in rules.values() for r in one.unread]}
    if not status["available"]:
        return out
    if not os.path.isdir(path):
        out.update(size=os.path.getsize(path), files=1)
        return out
    out.update(size=disklookup.recursive_size(path), files=disklookup.recursive_count(path))
    rows, complete = _search(path, list(rules.values()))
    sep = os.sep
    base = path.rstrip(sep)
    fold = str.lower if sys.platform == "win32" else str
    start = fold(base + sep)

    hits: list[dict] = []
    above: list[dict] = []      # the finds that the row looked at lies in, the innermost last
    for row in sorted((r for r in rows if fold(r["path"]).startswith(start)), key=lambda r: fold(r["path"]).split(sep)):
        full = fold(row["path"])
        while above and not full.startswith(above[-1]["within"]):
            above.pop()
        rel = "/" + row["path"][len(base) + 1:].replace(sep, "/")
        own = {name for name, one in rules.items() if one.leaves_out(rel, row["is_dir"])}
        known = above[-1]["lists"] if above else frozenset()
        if own <= known:
            continue
        if row["size"] is None:
            out["sized"] = False
        hit = {"row": row, "own": own - known, "lists": known | own, "size": row["size"] or 0, "inner": 0, "within": full + sep}
        if above:
            above[-1]["inner"] += hit["size"]
        hits.append(hit)
        if row["is_dir"]:
            above.append(hit)

    parts: dict[frozenset, int] = {}
    for hit in hits:
        parts[hit["lists"]] = parts.get(hit["lists"], 0) + max(0, hit["size"] - hit["inner"])
    found = {}
    for name in rules:
        mine = [h["row"] for h in hits if name in h["own"]]
        found[name] = {"count": len(mine), "examples": heapq.nlargest(samples, mine, key=lambda r: r["size"] or 0)}
    out.update(complete=complete and all(one.is_whole for one in rules.values()), found=found,
               parts=[{"lists": sorted(names), "bytes": size} for names, size in parts.items()])
    return out
