"""What changed in which version, from CHANGELOG.md: this copy's own, or a newer release's at its tag."""
from __future__ import annotations

import re
import threading
import time
import urllib.request
from pathlib import Path

from appversion import order_key
from config import REPO_URL

from .applog import get_logger

log = get_logger("changelog")

FILE = Path(__file__).resolve().parents[2] / "CHANGELOG.md"
_HEADING = re.compile(r"^## \[([0-9A-Za-z.+-]{1,32})\](.*)$")
_DATE = re.compile(r"\d{4}-\d{2}-\d{2}")
TIMEOUT = 10
MAX_BYTES = 1_000_000
RETRY_AFTER = 300

_lock = threading.Lock()
_fetched: dict[str, tuple[float, str | None]] = {}      # version -> (when, its CHANGELOG.md or None)


def sections(text: str) -> list[dict]:
    """The versions in the order they are listed, newest first; ``text`` is Markdown."""
    out: list[dict] = []
    lines: list[str] = []
    for line in text.splitlines():
        if m := _HEADING.match(line):
            date = _DATE.search(m.group(2))
            lines = []
            out.append({"version": m.group(1), "date": date.group(0) if date else None, "text": lines})
        else:
            lines.append(line)
    return [{**s, "text": "\n".join(s["text"]).strip()} for s in out]


def between(text: str, after: str | None, upto: str) -> list[dict]:
    """The versions newer than ``after``, up to ``upto``; without ``after`` only ``upto`` itself."""
    last = order_key(upto)
    first = order_key(after) if after else None
    return [s for s in sections(text) if s["text"]
            and (order_key(s["version"]) == last if first is None else first < order_key(s["version"]) <= last)]


def own() -> str:
    try:
        return FILE.read_text(encoding="utf-8")
    except OSError as exc:
        log.warning("CHANGELOG.md can't be read: %s", exc)
        return ""


def of_release(version: str) -> str | None:
    """CHANGELOG.md as released with ``version``, from the project's repository. Asked for only when
    somebody looks at an update, and kept while KopiaLens runs; None when it can't be read now."""
    with _lock:
        at, text = _fetched.get(version, (0.0, None))
        if text is not None or time.time() - at < RETRY_AFTER:
            return text
        try:
            req = urllib.request.Request(f"{REPO_URL}/raw/v{version}/CHANGELOG.md", headers={"User-Agent": "KopiaLens"})
            with urllib.request.urlopen(req, timeout=TIMEOUT) as resp:
                text = resp.read(MAX_BYTES).decode("utf-8", errors="replace")
        except Exception as exc:  # noqa: BLE001 - offline is normal
            from . import tls
            tls.note_failure("release notes", exc, log)
        _fetched[version] = (time.time(), text)
        return text
