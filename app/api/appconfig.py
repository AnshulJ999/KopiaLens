"""App-level routes: About, restart through the tray, pausing indexing, and configuration backups
(copies, restore, export/import)."""

from __future__ import annotations

import os
import platform
import signal
import sys
import threading
import time

from fastapi import APIRouter, HTTPException, Request
from fastapi.responses import FileResponse, Response
from pydantic import BaseModel

import config

from ..core import audit, configbackup, exportname, pause, tls
from ..core.applog import get_logger
from .answers import answers
from .shapes.common import Ok, Pause
from .shapes.start import About, ConfigBackup, ConfigBackups, Host
from .shapes.upkeep import Autostart, RestartAnswer, SettingsImport, SettingsRestorePlan, SettingsRestored

log = get_logger("app")
router = APIRouter(tags=["app"])


# ---------------------------------------------------------------------------- about + restart

def _notices_path() -> str | None:
    """THIRD-PARTY-NOTICES.txt, which release builds put beside the server program."""
    path = os.path.join(os.path.dirname(config.SELF_EXE), "THIRD-PARTY-NOTICES.txt")
    return path if config.COMPILED and os.path.isfile(path) else None


@router.get("/app/notices")
def notices() -> FileResponse:
    path = _notices_path()
    if not path:
        raise HTTPException(status_code=404, detail="This copy has no third-party notices file.")
    return FileResponse(path, filename="KopiaLens-third-party-notices.txt", media_type="text/plain; charset=utf-8")


@router.get("/app/about")
@answers(About)
def about() -> dict:
    from ..core import auth, dataupgrade, kopiabin
    return {
        "notices": _notices_path() is not None,
        "version": config.APP_VERSION,
        "commit": config.APP_COMMIT,
        "profile": auth.profile(),
        "data_dir": config.DATA_DIR,
        "config_dir": config.CONFIG_DIR,
        "data_format": dataupgrade.status().get("version"),
        "kopia": kopiabin.info(),        # one quick --version read per process, then cached
        "python": platform.python_version(),
        "os": f"{platform.system()} {platform.release()}",
        "compiled": config.COMPILED,
        "platform": sys.platform,
        "certificates": tls.describe(),
    }


@router.get("/app/web-check")
def web_check() -> dict:
    """One HTTPS request to the licence service: can this copy reach the internet securely? The
    release smoke test calls it on every platform; nothing else does."""
    import urllib.error
    import urllib.request
    from ..licensing.revoked import PRODUCT
    url = f"{config.LICENCE_SERVICE_URL.rstrip('/')}/v1/revoked?product={PRODUCT}"
    req = urllib.request.Request(url, headers={"User-Agent": f"KopiaLens/{config.APP_VERSION}"})
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            status = resp.status
    except urllib.error.HTTPError as err:   # the service answered, so the connection itself worked
        status = err.code
    except Exception as exc:  # noqa: BLE001
        return {"ok": False, "cert_error": tls.is_cert_error(exc), "error": str(exc)[:300],
                "certificates": tls.describe()}
    return {"ok": True, "status": status, "certificates": tls.describe()}


_restart_requested = False


def restart_requested() -> bool:
    return _restart_requested


@router.get("/app/host")
@answers(Host)
def host_info(request: Request) -> dict:
    """What this machine can do for the person using it (open folders, picker, mounts)."""
    from ..core import host
    return host.info(request.client.host if request.client else None)


@router.post("/app/restart")
@answers(RestartAnswer)
def restart() -> dict:
    """Restart KopiaLens. Under the desktop app the request is held for its status poll (every few
    seconds), which restarts this server; the control port is not needed. In Docker the server
    exits and the container's restart rule starts it again."""
    global _restart_requested
    from ..core import host
    kind = host.restart_kind()
    if kind == "desktop":
        _restart_requested = True
        log.info("restart requested: waiting for the desktop app to pick it up")
        return {"ok": True}
    if not kind:
        return {"ok": False, "reason": "no-tray"}

    def _exit() -> None:
        time.sleep(0.5)
        log.info("restart requested: exiting for the container to restart")
        os.kill(os.getpid(), signal.SIGTERM)

    threading.Thread(target=_exit, name="restart-request", daemon=True).start()
    return {"ok": True, "how": "container"}


class AutostartRequest(BaseModel):
    on: bool


@router.get("/app/autostart")
@answers(Autostart)
def autostart() -> dict:
    """Start at logon, as the desktop app last reported it (``available`` false elsewhere)."""
    from . import shell
    return shell.autostart_state()


@router.post("/app/autostart")
@answers(Autostart)
def set_autostart(body: AutostartRequest) -> dict:
    """Turn Start at logon on or off: the desktop app applies it on its next status poll."""
    from . import shell
    if not os.environ.get("KOPIALENS_SHELL_TOKEN"):
        raise HTTPException(status_code=409, detail="Only the desktop app starts at logon.")
    shell.request_autostart(body.on)
    return shell.autostart_state()


# ---------------------------------------------------------------------------- pause indexing

class PauseRequest(BaseModel):
    hours: float = 0


@router.get("/index/pause")
@answers(Pause)
def get_pause() -> dict:
    return pause.state()


@router.post("/index/pause")
@answers(Pause)
def post_pause(body: PauseRequest) -> dict:
    try:
        return pause.pause(body.hours or None)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


@router.post("/index/resume")
@answers(Pause)
def post_resume() -> dict:
    return pause.resume()


# ---------------------------------------------------------------------------- config backups

class GroupsRequest(BaseModel):
    groups: list[str] = list(configbackup.DEFAULT_RESTORE)
    keep: list[str] = []          # restore-preview item ids to leave as they are now


class ImportApply(BaseModel):
    token: str
    groups: list[str] = list(configbackup.DEFAULT_RESTORE)
    keep: list[str] = []


def _groups(groups: list[str]) -> list[str]:
    bad = [g for g in groups if g not in configbackup.GROUPS]
    if bad or not groups:
        raise HTTPException(status_code=400, detail="choose what to restore")
    return groups


@router.get("/config-backups")
@answers(ConfigBackups)
def list_backups() -> dict:
    return {"backups": configbackup.list_backups(), "notices": configbackup.notices(),
            "keep": configbackup.KEEP, "groups": list(configbackup.GROUPS)}


@router.post("/config-backups")
@answers(ConfigBackup)
def back_up_now() -> dict:
    made = configbackup.create("manual")
    if made is None:
        raise HTTPException(status_code=500, detail="The backup could not be written; see the app log.")
    return made


@router.get("/config-backups/{backup_id}/preview")
@answers(SettingsRestorePlan)
def restore_preview(backup_id: str, groups: str = "settings,repos,accounts,keys") -> dict:
    """What restoring this backup would change, item by item. Nothing is written."""
    try:
        return configbackup.restore_plan(backup_id, [g for g in groups.split(",") if g in configbackup.GROUPS])
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


@router.post("/config-backups/{backup_id}/restore")
@answers(SettingsRestored)
def restore(backup_id: str, body: GroupsRequest) -> dict:
    try:
        out = configbackup.restore(backup_id, _groups(body.groups), body.keep)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    audit.audit("config", "restore", summary={"backup": backup_id, "files": out["restored"], "kept": body.keep})
    return out


@router.get("/config-backups/export")
def export(groups: str = "settings,repos") -> Response:
    chosen = _groups([g for g in groups.split(",") if g])
    data = configbackup.export_zip(chosen)
    name = exportname.export_name("config-backup", ext="zip")
    audit.audit("config", "export", summary={"groups": chosen})
    return Response(data, media_type="application/zip",
                    headers={"Content-Disposition": f'attachment; filename="{name}"'})


@router.post("/config-backups/import")
@answers(SettingsImport)
async def import_preview(request: Request) -> dict:
    data = await request.body()
    if len(data) > 60 * 1024 * 1024:
        raise HTTPException(status_code=413, detail="That file is too large to be a settings export.")
    try:
        return configbackup.import_preview(data)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


@router.post("/config-backups/import/apply")
@answers(SettingsRestored)
def import_apply(body: ImportApply) -> dict:
    try:
        out = configbackup.import_apply(body.token, _groups(body.groups), body.keep)
    except ValueError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc
    audit.audit("config", "import", summary={"files": out["restored"], "kept": body.keep})
    return out


@router.post("/config-backups/notices/{notice_id}/dismiss")
@answers(Ok)
def dismiss(notice_id: str) -> dict:
    configbackup.dismiss(notice_id)
    return {"ok": True}
