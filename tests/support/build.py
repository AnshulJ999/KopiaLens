"""Builds the programs the tests run: `python tests/support/build.py`

The server is built from a copy of the source that trusts one more thing less: the product's licence keys are replaced by a
key made here, on this computer, at the first build. So the tests can use Pro features, a test licence works in no other
program, and the product has no switch for it. The key stays beside the program, in the ignored `backend/target` folder.

KOPIALENS_TEST_SERVER names a folder with programs that were built before, to run the tests against those.
"""
from __future__ import annotations

import base64
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BACKEND = ROOT / "backend"
PLACE = BACKEND / "target" / "tests"
SUFFIX = ".exe" if os.name == "nt" else ""
SERVER, GATE, SIGNER = f"kopialens-server{SUFFIX}", f"kopia{SUFFIX}", "signer.json"
KEYS = re.compile(r"const KEYS: \[\(&str, &str\); \d+\] =\s*\[.*?\];", re.S)
# What the server's source includes from outside its own folder
ALSO = ("CHANGELOG.md", "frontend-v2/src/screens/newbackup/ready.json")


def text64(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()


def signer(folder: Path) -> dict:
    """The key of this computer's test licences, made once."""
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

    path = folder / SIGNER
    if not path.exists():
        path.write_text(json.dumps({"id": "tests", "seed": Ed25519PrivateKey.generate().private_bytes_raw().hex()}), encoding="utf-8")
    said = json.loads(path.read_text(encoding="utf-8"))
    said["key"] = Ed25519PrivateKey.from_private_bytes(bytes.fromhex(said["seed"]))
    return said


def put(path: Path, content: bytes) -> None:
    """Writes only what is new, so that cargo builds only what has changed."""
    if not path.exists() or path.read_bytes() != content:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)


def copy_source(to: Path, key: dict) -> None:
    wanted = {p.relative_to(ROOT) for p in BACKEND.rglob("*") if p.is_file() and "target" not in p.relative_to(BACKEND).parts} | {Path(p) for p in ALSO}
    for path in wanted:
        content = (ROOT / path).read_bytes()
        if path.name == "licence.rs" and b"const KEYS" in content:
            public = "k4.public." + text64(key["key"].public_key().public_bytes_raw())
            content, found = KEYS.subn(lambda _: f'const KEYS: [(&str, &str); 1] = [("{key["id"]}", "{public}")];', content.decode())
            if found != 1:
                raise SystemExit("The licence keys in licence.rs aren't where they were.")
            content = content.encode()
        put(to / path, content)
    for path in to.rglob("*"):
        if path.is_file() and path.relative_to(to) not in wanted:
            path.unlink()


def cargo(*words: str, **env: str) -> None:
    if subprocess.run(["cargo", *words], cwd=PLACE / "source" / "backend", env={**os.environ, **env}).returncode:
        raise SystemExit("The test server wasn't built.")


def build() -> Path:
    """The folder with both programs."""
    if named := os.environ.get("KOPIALENS_TEST_SERVER"):
        return Path(named).resolve()
    PLACE.mkdir(parents=True, exist_ok=True)
    copy_source(PLACE / "source", signer(PLACE))
    version = subprocess.run([sys.executable, "-c", "import appversion; print(appversion.version())"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    cargo("build", "--locked", "--quiet", "--profile", "quick", "-p", "kopialens-server", CARGO_TARGET_DIR=str(PLACE / "out"), KOPIALENS_BUILD_VERSION=version or "0.0.0")
    built = PLACE / "out" / "quick" / SERVER
    if not (PLACE / SERVER).exists() or (PLACE / SERVER).stat().st_mtime < built.stat().st_mtime:
        shutil.copy2(built, PLACE / SERVER)
    source = Path(__file__).with_name("gate.rs")
    if not (PLACE / GATE).exists() or (PLACE / GATE).stat().st_mtime < source.stat().st_mtime:
        subprocess.run(["rustc", "-O", str(source), "-o", str(PLACE / GATE)], check=True, cwd=PLACE)
    return PLACE


if __name__ == "__main__":
    print(build())
