"""Which server a build ships: the Rust one where the commit has it (backend/), the Python one elsewhere.
KOPIALENS_SERVER=rust or =python says otherwise. And whether the copies both keep of a few values are the same."""
import hashlib
import os
import re
import runpy

KL_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RUST_CODE = os.path.join(KL_ROOT, "backend", "server", "src")
PYTHON_CODE = os.path.join(KL_ROOT, "app", "core")
# What the program and its page are built from, and the folders in there that a build makes.
SOURCES = ["backend", "frontend-v2"]
MADE = {"target", "node_modules", "dist"}


def is_rust() -> bool:
    asked = (os.environ.get("KOPIALENS_SERVER") or "").strip().lower()
    return asked == "rust" if asked else os.path.isfile(os.path.join(KL_ROOT, "backend", "Cargo.toml"))


def sources_hash() -> str:
    """Changes with every change to the server or its page. "" for the Python server."""
    if not is_rust():
        return ""
    h = hashlib.sha256()
    for source in SOURCES:
        for at, folders, files in os.walk(os.path.join(KL_ROOT, source)):
            folders[:] = sorted(f for f in folders if f not in MADE)
            for name in sorted(f for f in files if ".gen.d." not in f):
                path = os.path.join(at, name)
                with open(path, "rb") as fh:
                    h.update(os.path.relpath(path, KL_ROOT).replace("\\", "/").encode() + b"\0" + fh.read() + b"\0")
    return h.hexdigest()


def _python(*path: str) -> str:
    with open(os.path.join(KL_ROOT, *path), encoding="utf-8") as fh:
        return fh.read()


def _found(pattern: str, text: str) -> str:
    m = re.search(pattern, text, re.M)
    return m.group(1) if m else ""


def python_copies() -> dict:
    """The values the Python code has."""
    return {
        "the updater's public key": _found(r'^UPDATE_PUBKEY = "([^"]*)"', _python("app", "core", "checkin.py")),
        "kopia's tested version": _found(r'^TESTED_VERSION\s*=\s*"([^"]+)"', _python("app", "core", "kopiabin.py")),
        "the licence service's address": _found(r'^LICENCE_SERVICE_URL\b.*"(https?://[^"]+)"', _python("config.py")),
        "the licence keys": runpy.run_path(os.path.join(KL_ROOT, "app", "licensing", "keys.py"))["PUBLIC_KEYS"],
    }


def rust_copies() -> dict:
    """The same of the Rust server; empty where there is none."""
    if not os.path.isdir(RUST_CODE):
        return {}
    code = {name: _python("backend", "server", "src", f"{name}.rs") for name in ("checkin", "programs", "licence")}
    return {
        "the updater's public key": _found(r'^const KEY: &str = "([^"]*)"', code["checkin"]),
        "kopia's tested version": _found(r'^const TESTED: &str = "([^"]+)"', code["programs"]),
        "the licence service's address": _found(r'^const SERVICE: &str = "([^"]+)"', code["licence"]),
        "the licence keys": dict(re.findall(r'\("(\w+)", "(k4\.public\.[\w-]+)"\)', code["licence"])),
    }


def differences() -> list[str]:
    """What the two servers don't agree on, in words. Nothing where only one of them is there, as in an image's build."""
    if not os.path.isdir(PYTHON_CODE):
        return []
    ours, theirs = python_copies(), rust_copies()
    return [f"{name}: {ours[name] or 'not found'} in the Python code, {theirs[name] or 'not found'} in the Rust code" for name in theirs if not theirs[name] or theirs[name] != ours[name]]
