"""Settings -> Licence, and what the frontend needs to mark Pro buttons.

GET /api/licence answers both: the stored licence, the Pro features this install has not
unlocked, and each feature's upgrade line."""

from __future__ import annotations

from urllib.parse import urlparse

from fastapi import APIRouter, HTTPException
from pydantic import BaseModel

from config import DEMO_INSTANCE, DEMO_SHOW, LICENCE_SERVICE_URL, PRICING_URL

from ..licensing import features, licence
from .answers import answers
from .shapes.start import Licence
from .shapes.upkeep import PatreonClaim, PatreonSignIn

router = APIRouter(tags=["licence"])


class TextBody(BaseModel):
    text: str = ""


class KeyBody(BaseModel):
    key: str = ""


class SessionBody(BaseModel):
    session: str = ""


def _state() -> dict:
    return {**licence.status(), "locked": features.locked(), "features": features.PRO,
            "pricing_url": PRICING_URL, "offline_url": LICENCE_SERVICE_URL.rstrip("/") + "/offline",
            "check_host": urlparse(LICENCE_SERVICE_URL).netloc,
            # A showcase copy shows PRO tags and the "free to try" hint only when switched on.
            "demo": DEMO_INSTANCE and (DEMO_SHOW is None or DEMO_SHOW["pro_tags"]),
            "demo_hint": DEMO_INSTANCE and (DEMO_SHOW is None or DEMO_SHOW["pro_hint"])}


def _run(fn, *args):
    try:
        return fn(*args)
    except licence.LicenceError as exc:
        raise HTTPException(status_code=400, detail=str(exc)) from exc


@router.get("/licence")
@answers(Licence)
def get_licence() -> dict:
    return _state()


@router.post("/licence")
@answers(Licence)
def add_licence(body: TextBody) -> dict:
    _run(licence.add, body.text)
    return _state()


@router.post("/licence/activate")
@answers(Licence)
def activate(body: KeyBody) -> dict:
    _run(licence.activate, body.key)
    return _state()


@router.post("/licence/renew")
@answers(Licence)
def renew_licence() -> dict:
    _run(licence.renew_now)
    return _state()


@router.post("/licence/patreon/start")
@answers(PatreonSignIn)
def patreon_start() -> dict:
    return _run(licence.patreon_start)


@router.post("/licence/patreon/claim")
@answers(PatreonClaim)
def patreon_claim(body: SessionBody) -> dict:
    if not body.session:
        raise HTTPException(status_code=400, detail="No sign-in in progress.")
    r = _run(licence.patreon_claim, body.session)
    return {"pending": True} if r.get("pending") else {"pending": False, **_state()}


@router.delete("/licence")
@answers(Licence)
def remove_licence(id: str = "") -> dict:
    licence.remove(id)
    return _state()
