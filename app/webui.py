"""The new UI's page: the files built from ``frontend-v2``, stamped for the browser that asks.

``/next`` always serves it. The ``ui`` setting decides what ``/`` serves: with "new", the page's own
addresses (``/<repository>/<tab>``) answer at the root as well, and the classic page moves to
``/classic``. Everything here works without a build; the new page is then simply not offered."""
from __future__ import annotations

import html as _html
import json
from collections.abc import Callable
from pathlib import Path

from fastapi import FastAPI, Request
from fastapi.responses import HTMLResponse, Response
from fastapi.staticfiles import StaticFiles
from starlette.exceptions import HTTPException

from .core import basepath, host
from .settings import load_settings

DIST = Path(__file__).resolve().parent.parent / "frontend-v2" / "dist"

_THEMES = ("daylight", "parchment", "slate", "lilac", "kopia", "sky", "teal", "ember",
           "midnight", "obsidian", "lens", "graphite", "ink")
_DENSITY = ("comfortable", "normal", "compact", "dense", "custom")
_FONTS = ("inter", "geist", "plex", "system")
_FILE_ICONS = ("material", "filled", "outline", "fluent", "emoji")
# First words of addresses that are never a page, so a wrong one stays a plain 404.
_NOT_PAGES = frozenset({"api", "static", "assets", "login", "shell", "health", "docs", "redoc",
                        "openapi.json", "devnotes"})

_finish: Callable[[str], str] = str


def _kl() -> dict:
    return load_settings().get("kopialens", {})


def script_json(value) -> str:
    """JSON that is safe inside a <script> element."""
    return json.dumps(value).replace("</", "<\\/")


def appearance() -> dict:
    """The saved look, stamped onto <html> so the page paints right before any script runs. Values
    are checked against the known lists: they become markup."""
    kl = _kl()

    def pick(key: str, known: tuple, fallback: str) -> str:
        return kl.get(key) if kl.get(key) in known else fallback

    def percent(key: str, low: int, high: int) -> int:
        try:
            return min(high, max(low, int(kl.get(key, 100))))
        except (TypeError, ValueError):
            return 100

    return {
        "theme": "lens" if kl.get("theme") == "pine" else pick("theme", _THEMES, "system"),   # Pine was removed
        "density": pick("density", _DENSITY, "normal"),
        "density_pct": percent("density_pct", 70, 140),
        "density_space": percent("density_space", 40, 160),
        "font": pick("font", _FONTS, "inter"),
        "sortarrows": "all" if kl.get("sort_arrows") == "all" else "sorted",
        "fileicons": pick("file_icons", _FILE_ICONS, "material"),
    }


def formats(client_host: str | None) -> dict:
    """This computer's own number, date and clock formats."""
    return host.info(client_host)["formats"]


def available() -> bool:
    return (DIST / "index.html").is_file()


def at_root() -> bool:
    """Whether ``/`` is the new page."""
    return _kl().get("ui") == "new" and available()


def render(client_host: str | None, at: str = "") -> str:
    """The page, living at ``at`` ("/next", or "" for the root)."""
    look = appearance()
    base = basepath.current()
    attrs = "".join(f' data-{k}="{look[k]}"' for k in ("theme", "density", "font", "sortarrows", "fileicons"))
    if look["density"] == "custom":
        attrs += f' style="--kl-density-pct:{look["density_pct"]};--kl-density-space:{look["density_space"]}"'
    boot = {"base": base, "page": base + at, "homeAssistant": basepath.from_ingress(client_host),
            "addresses": _kl().get("page_address") is not False, "formats": formats(client_host)}
    page = (DIST / "index.html").read_text(encoding="utf-8")
    page = page.replace('<html lang="en">', f'<html lang="en"{attrs}>', 1)
    page = page.replace("<!--kl-boot-->", f"<script>window.KL_BOOT = {script_json(boot)};</script>", 1)
    page = page.replace('"./assets/', f'"{_html.escape(base, quote=True)}/assets/')
    return _finish(page)


def response(request: Request, at: str = "") -> Response:
    if not available():
        raise HTTPException(404, "The new UI isn't built. Run: python packaging/build_ui.py")
    # Never cached: a stale page would ask for files an update has replaced.
    return HTMLResponse(render(request.client.host if request.client else None, at),
                        headers={"Cache-Control": "no-store"})


def address(request: Request) -> Response | None:
    """The page for one of its own addresses, or None when this isn't one."""
    first = request.url.path.lstrip("/").split("/", 1)[0]
    if (request.method != "GET" or first in _NOT_PAGES or "text/html" not in request.headers.get("accept", "")
            or not at_root()):
        return None
    return response(request)


class _Assets(StaticFiles):
    """Built files. Their names change with their content, so a browser may keep them for good."""

    async def check_config(self) -> None:
        if not Path(str(self.directory)).is_dir():   # built after the server started, or not at all
            raise HTTPException(404)

    def file_response(self, *args, **kwargs) -> Response:
        resp = super().file_response(*args, **kwargs)
        resp.headers["Cache-Control"] = "public, max-age=31536000, immutable"
        return resp


def register(app: FastAPI, finish: Callable[[str], str]) -> None:
    """``finish`` adds what every page of the app carries (dev add-ons, the demo's clock)."""
    global _finish
    _finish = finish
    app.mount("/assets", _Assets(directory=DIST / "assets", check_dir=False), name="assets")

    @app.get("/next", include_in_schema=False)
    @app.get("/next/{place:path}", include_in_schema=False)
    def next_page(request: Request) -> Response:
        return response(request, "/next")
