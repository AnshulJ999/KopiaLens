"""The desktop shell's feed: one status call for the tray, and the tray-owned preferences.

The shell authenticates with the per-launch secret it handed the server (``auth.shell_request_ok``),
so these work while sign-in is on. Only the paths in ``auth.SHELL_PATHS`` accept that secret.
"""
from __future__ import annotations

import sys

from fastapi import APIRouter, HTTPException

from config import APP_VERSION, DATA_DIR
from ..core import checkin, engine, jobs, netaccess
from ..core.applog import LOG_DIR
from . import appconfig
from ..settings import drop_defaults, load_settings, mutate_settings

router = APIRouter(prefix="/shell")

# Preferences the tray itself can change, with their allowed values (first = default).
PREFS = {
    "tray_click": ("window", "menu"),
    "tray_double_click": ("window", "none"),
    "notifications": ("warnings", "all", "off"),
    "tray_icon": ("k3g", "k6s", "k3a", "tile", "mono", "q3", "q1", "s3", "r4", "slice", "q"),
}


# Start at logon belongs to the desktop app: it reports the real setting on its status poll, and a
# change asked for in Settings waits here until the app applies it.
_AUTOSTART: dict = {"on": None, "request": None}


def autostart_state() -> dict:
    return {"available": _AUTOSTART["on"] is not None, "on": bool(_AUTOSTART["on"]),
            "pending": _AUTOSTART["request"] is not None}


def request_autostart(on: bool) -> None:
    _AUTOSTART["request"] = bool(on)


def _prefs(kl: dict) -> dict:
    out = {k: (kl.get(k) if kl.get(k) in allowed else allowed[0]) for k, allowed in PREFS.items()}
    out["quit_indexing"] = "stop" if kl.get("quit_indexing") == "stop" else "finish"
    out["control_api"] = bool(kl.get("control_api"))
    return out


@router.get("/state")
def state() -> dict:
    from .dashboard import index_freshness
    settings = load_settings()
    kl = settings.get("kopialens") or {}
    fresh = index_freshness()
    # Running jobs first: the updater waits on this list, so one must never fall past the cut.
    listed = sorted((j for j in jobs.list_jobs() if not j.get("dry")), key=lambda j: j.get("state") != "running")
    recent = [
        {k: j.get(k) for k in ("job_id", "kind_label", "label", "repo", "state", "error", "finished")}
        for j in listed[:20]
    ]
    return {
        "version": APP_VERSION, "beta": checkin.is_beta(), "platform": sys.platform,
        "data_dir": DATA_DIR, "log_dir": LOG_DIR,
        "prefs": _prefs(kl), "last_repo": settings.get("last_repo"),
        "repos": fresh["repos"], "pause": fresh["pause"], "jobs": recent,
        "access": netaccess.STARTED.get("mode") or netaccess.mode(),
        "update": _update(),
        "restart_requested": appconfig.restart_requested(),
        "autostart": _AUTOSTART["on"], "autostart_request": _AUTOSTART["request"],
        "backups": _backups(),
        "alerts": engine.alerts()[-20:],
    }


def _backups() -> dict:
    """Per repository: who runs its backups, KopiaLens's state, the next scheduled snapshot."""
    import config
    out = {}
    for repo in config.REPOS:
        if config.repo_kind(repo) != "kopia" or config.is_demo(repo):
            continue
        try:
            st = engine.repo_status(repo)
        except Exception:  # noqa: BLE001 - the tray must still get its state
            continue
        row = {k: st.get(k) for k in ("choice", "state", "engine", "conflict")}
        row["next_ts"] = engine._ts(st.get("next"))
        row["paused"] = bool((st.get("pause") or {}).get("on"))
        out[str(repo)] = row
    return {"pause": engine.pause_state(None), "repos": out}


def _update() -> dict | None:
    from ..core import checkin
    st = checkin.status()
    requested = checkin.install_requested()
    under_way = requested or (st["install"] or {}).get("state") in ("waiting", "checking", "downloading", "installing")
    if not st["available"] or (st["skipped"] and not under_way):
        return None
    return {"latest": st["latest"], "beta": st["latest_beta"], "url": st["url"], "can_install": st["can_install"], "install": st["install"],
            "install_requested": requested, "channel": st["channel"]}


@router.post("/update-progress")
def update_progress(payload: dict) -> dict:
    """The desktop app reports an in-app install's progress (it also takes up the request)."""
    from ..core import checkin
    state = payload.get("state")
    if state not in ("waiting", "checking", "downloading", "installing", "failed", "none"):
        raise HTTPException(status_code=400, detail="Unknown update state")
    pct = payload.get("pct")
    error = payload.get("error")
    checkin.set_install_progress(state, pct if isinstance(pct, int) else None,
                                 str(error)[:300] if error else None)
    return {"ok": True}


@router.post("/autostart")
def autostart_report(payload: dict) -> dict:
    """The desktop app reports Start at logon (after applying any request)."""
    _AUTOSTART["on"] = bool(payload.get("on"))
    _AUTOSTART["request"] = None
    return {"ok": True}


@router.post("/open-code")
def open_code() -> dict:
    """A one-time code for the app's window (``/shell/open``); the window-only mode needs it."""
    return {"code": netaccess.issue_code()}


@router.post("/prefs")
def set_prefs(payload: dict) -> dict:
    bad = [k for k, v in payload.items() if k not in PREFS or v not in PREFS[k]]
    if bad:
        raise HTTPException(status_code=400, detail=f"Not a tray preference value: {', '.join(bad)}")
    def _apply(s: dict) -> None:
        s.setdefault("kopialens", {}).update(payload)
        drop_defaults(s, {("kopialens", k) for k in payload})   # a default is not kept, as in Settings

    mutate_settings(_apply)
    return _prefs(load_settings().get("kopialens") or {})
