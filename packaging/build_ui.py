"""Build the new UI (frontend-v2) into frontend-v2/dist. Needs Node.js with npm.

    python packaging/build_ui.py           build when its sources changed since the last build
    python packaging/build_ui.py --force   build anyway

The result is never committed, so everything that ships the UI (the server build, the Docker image,
the web demo) calls ``ensure`` first."""
from __future__ import annotations

import hashlib
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UI = ROOT / "frontend-v2"
DIST = UI / "dist"
STAMP = DIST / ".built-from"
# Used by the new UI while the classic one still owns them.
SHARED = [ROOT / "frontend" / "css" / "tokens.css", ROOT / "frontend" / "favicon.svg",
          ROOT / "frontend" / "vendor" / "fonts"]


def _digest(paths: list[Path]) -> str:
    out = hashlib.sha256()
    files = [f for p in paths for f in (sorted(p.rglob("*")) if p.is_dir() else [p]) if f.is_file()]
    for f in files:
        rel = f.relative_to(ROOT)
        if "node_modules" in rel.parts or "dist" in rel.parts or ".gen.d." in f.name:
            continue
        out.update(rel.as_posix().encode() + b"\0" + f.read_bytes() + b"\0")
    return out.hexdigest()


def _npm(npm: str, *args: str) -> None:
    res = subprocess.run([npm, *args], cwd=UI, stdin=subprocess.DEVNULL, capture_output=True,
                         text=True, encoding="utf-8", errors="replace")
    if res.returncode != 0:
        sys.exit(f"npm {' '.join(args)} failed:\n{(res.stdout + res.stderr)[-4000:]}")


def ensure(force: bool = False) -> Path:
    """The folder with an up-to-date build."""
    wanted = _digest([UI, *SHARED])
    if not force and STAMP.is_file() and STAMP.read_text(encoding="utf-8") == wanted:
        return DIST
    npm = shutil.which("npm")
    if not npm:
        if (DIST / "index.html").is_file():   # the Docker build brings its own from a Node stage
            return DIST
        sys.exit("The new UI isn't built, and npm isn't installed. Install Node.js, then run this again.")
    lock, installed = UI / "package-lock.json", UI / "node_modules" / ".installed-from"
    lock_digest = _digest([lock])
    if not installed.is_file() or installed.read_text(encoding="utf-8") != lock_digest:
        _npm(npm, "ci", "--no-fund", "--no-audit")
        installed.write_text(lock_digest, encoding="utf-8")
    _npm(npm, "run", "build")
    STAMP.write_text(wanted, encoding="utf-8")
    return DIST


if __name__ == "__main__":
    print(f"new UI ready: {ensure(force='--force' in sys.argv[1:])}")
