"""Makes the frozen data folders of older versions: `python tests/old_data/make.py v1.1.2`

It runs that version from its tag on a small new repository with invented names, and keeps its data folder twice, plain and
encrypted, together with what it answered (`answers.json`). test_upgrade.py opens them with the version of today. Needs the
Python packages of that version. The files are only made again when a new older version is added.
"""
from __future__ import annotations

import getpass
import io
import json
import platform
import random
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

from support import build  # noqa: E402
from support.kopia import KOPIA, Repository  # noqa: E402
from support.server import NOWHERE, KopiaLens, free_port, until  # noqa: E402

PASSWORD = "a password for the tests"
SETTINGS = {"theme": "dark", "startup_delay": 0, "index_mode": "off", "index_keep_versions": 3, "disk_paths": [{"path": "/data", "backup_path": "C:\\Users\\Ada\\Documents", "computer": "laptop"}]}
QUESTIONS = {"search": ("/api/search", {"repo": "1", "limit": 100, "sort": "full_path", "dir": "asc"}), "folders": ("/api/search/group-by-folder", {"repo": "1", "sort": "physical", "min_files": 1}), "repositories": ("/api/repos", {})}


class Old(KopiaLens):
    """An older version, started from its source."""

    def __init__(self, source: Path, root: Path, repository: Repository):
        super().__init__(build.PLACE, root, [repository], SETTINGS, pro=False)
        self.source = source
        # Its own Python packages lie in this person's folder, and it may not reach the keychain
        import site
        self.env.update(PYTHONUSERBASE=site.getuserbase(), PYTHON_KEYRING_BACKEND="keyring.backends.fail.Keyring", KOPIALENS_KOPIA=KOPIA, KOPIALENS_LICENCE_SERVICE=NOWHERE, KOPIALENS_PORT=str(self.port), KOPIALENS_TRAY_PORT=str(free_port()))

    def start(self) -> KopiaLens:
        with open(self.log, "a", encoding="utf-8") as log:
            self.process = subprocess.Popen([sys.executable, "main.py"], cwd=self.source, env=self.env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        assert until(self.answers, seconds=60), self.log.read_text(encoding="utf-8", errors="replace")[-2000:]
        return self

    __enter__ = start


def repository(root: Path) -> Repository:
    """Two people's folders, on Windows and on Linux, whichever system this runs on."""
    repo, some = Repository(root / "Family backup").create(), random.Random(11)
    for i in range(3):
        repo.write("a/Letters/to grandma.txt", some.randbytes(900 + i))
        repo.write("a/Größe & Maß.txt", b"always the same" * 30)
        repo.write(f"a/Photos/picture {i}.jpg", some.randbytes(40_000))
        repo.write("b/music/song.flac", some.randbytes(300_000) if i != 1 else (repo.files / "b/music/song.flac").read_bytes())
        at = time.strftime("%Y-%m-%d %H:%M:%S UTC", time.gmtime(1_790_000_000 + i * 86400))
        repo.back_up("a", "--override-source", "ada@laptop:C:\\Users\\Ada\\Documents", "--start-time", at, "--end-time", at)
        repo.back_up("b", "--override-source", "ben@server:/home/ben", "--start-time", at, "--end-time", at)
    return repo


def keep(name: str, data: Path, answers: dict, root: Path) -> None:
    """Without anything that names this computer or the person it belongs to."""
    ours = [getpass.getuser().lower(), platform.node().lower()]

    def clean(raw: bytes) -> bytes:
        for folder in (str(root), root.as_posix()):
            raw = raw.replace(json.dumps(folder)[1:-1].encode(), b"/home/ada").replace(folder.encode(), b"/home/ada")
        found = [w for w in ours if w.encode() in raw.lower() or w.encode("utf-16-le") in raw.lower()]
        if found:
            raise SystemExit(f"{name} would tell about this computer: {found}")
        return raw

    with zipfile.ZipFile(HERE / f"{name}.zip", "w", zipfile.ZIP_DEFLATED) as z:
        for path in sorted(p for p in data.rglob("*") if p.is_file()):
            top = path.relative_to(data).parts[0]
            if not top.startswith("duck_tmp") and top not in ("logs", "cache", "server.json", "licence", "config-backups", "audit.jsonl"):
                z.writestr(f"data/{path.relative_to(data).as_posix()}", clean(path.read_bytes()))
        z.writestr("answers.json", clean(json.dumps(answers, indent=1, ensure_ascii=False).encode()))
        print(*sorted(((i.compress_size, i.filename) for i in z.infolist()), reverse=True)[:5], sep="\n")
    print(name, (HERE / f"{name}.zip").stat().st_size, "bytes")


def main(tag: str) -> None:
    root = Path(tempfile.mkdtemp(prefix="kopialens-old-"))
    source = root / "source"
    packed = subprocess.run(["git", "archive", tag], cwd=build.ROOT, capture_output=True, check=True).stdout
    with tarfile.open(fileobj=io.BytesIO(packed)) as tar:
        tar.extractall(source, filter="data")
    repo = repository(root)
    install = Old(source, root / "install", repo)
    ask = lambda k: {name: k.get(path, **query) for name, (path, query) in QUESTIONS.items()}  # noqa: E731
    with install as k:
        k.index(full=True)
        answers = ask(k)
    keep(f"{tag}-plain", install.data, answers, root)
    with install as k:
        k.post("/api/encryption/setup", {"password": PASSWORD, "level": "index", "remember": False, "recovery": False})
        started = k.post("/api/encryption/level", {"level": "index", "password": PASSWORD})
        k.end_of(started["started"])
        k.index(full=True)
        answers = ask(k)
    keep(f"{tag}-encrypted", install.data, answers, root)
    shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    main(sys.argv[1])
