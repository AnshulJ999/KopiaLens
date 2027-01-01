"""A throwaway repository, and kopia's own word about what is in it."""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

KOPIA = shutil.which("kopia") or ""
# A throwaway password never goes into the keychain of the person whose computer it is
NO_KEYCHAIN = {"win32": "--no-use-credential-manager", "darwin": "--no-use-keychain"}.get(sys.platform, "--no-use-keyring")
PASSWORD = "throwaway"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
LINE = re.compile(r"^(\S+) +(\d+) (\d{4}-\d\d-\d\d \d\d:\d\d:\d\d) \S+ +")


def environment(home: Path, **more) -> dict[str, str]:
    """This computer's variables without anything of KopiaLens, kopia, or the person whose computer it is."""
    env = {k: v for k, v in os.environ.items() if not k.startswith(("KOPIALENS_", "KOPIA_"))}
    places = {"HOME": home, "USERPROFILE": home, "APPDATA": home / "roaming", "LOCALAPPDATA": home / "local", "ProgramData": home / "shared",
              "TEMP": home / "temp", "TMP": home / "temp", "TMPDIR": home / "temp", "XDG_CONFIG_HOME": home / ".config", "XDG_CACHE_HOME": home / ".cache", "XDG_DATA_HOME": home / ".local" / "share"}
    for place in places.values():
        place.mkdir(parents=True, exist_ok=True)
    env.update({k: str(v) for k, v in places.items()}, KOPIA_CHECK_FOR_UPDATES="false", KOPIA_LOG_DIR=str(home / "kopia-logs"))
    return {**env, **{k: str(v) for k, v in more.items()}}


class Repository:
    """One repository in a folder, with a connection as KopiaLens gets it, and the files that are backed up into it."""

    def __init__(self, root: Path):
        self.root, self.name = root, root.name
        self.home, self.storage, self.files = root / "home", root / "storage", root / "files"
        self.config = root / "connection" / "repository.config"
        self.cache = root / "cache"

    def create(self) -> Repository:
        for folder in (self.storage, self.files, self.config.parent):
            folder.mkdir(parents=True)
        self.kopia("repository", "create", "filesystem", "--path", self.storage, "--cache-directory", self.cache, "--override-username=ada", "--override-hostname=desk")
        return self

    def kopia(self, *words, password: str = PASSWORD, config: Path | None = None, may_fail: bool = False) -> str:
        done = subprocess.run([KOPIA, NO_KEYCHAIN, "--config-file", str(config or self.config), *map(str, words)], env=environment(self.home, KOPIA_PASSWORD=password), capture_output=True, text=True,
                              encoding="utf-8", errors="replace", stdin=subprocess.DEVNULL, creationflags=NO_WINDOW, timeout=120)
        if done.returncode and not may_fail:
            raise AssertionError(f"kopia {' '.join(map(str, words))}: {done.stderr[-600:]}")
        return done.stdout if done.returncode == 0 else ""

    def opens_with(self, password: str) -> bool:
        """Whether a computer that never saw this repository gets in."""
        there = self.root / f"elsewhere-{len(list(self.root.glob('elsewhere-*')))}"
        there.mkdir()
        done = subprocess.run([KOPIA, "--config-file", str(there / "repository.config"), "repository", "connect", "filesystem", "--path", str(self.storage), "--cache-directory", str(there / "cache"), "--no-persist-credentials"],
                              env=environment(self.home, KOPIA_PASSWORD=password), capture_output=True, stdin=subprocess.DEVNULL, creationflags=NO_WINDOW, timeout=60)
        return done.returncode == 0

    def write(self, path: str, content: bytes | str) -> Path:
        file = self.files / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_bytes(content.encode() if isinstance(content, str) else content)
        return file

    def back_up(self, folder: str, *more) -> None:
        self.kopia("snapshot", "create", self.files / folder, *more)

    def snapshots(self, folder: str | None = None) -> list[dict]:
        """Whole ones, oldest first."""
        rows = json.loads(self.kopia("snapshot", "list", "--all", "--json"))
        return sorted((s for s in rows if not s.get("incomplete") and (folder is None or Path(s["source"]["path"]) == self.files / folder)), key=lambda s: s["startTime"])

    def inside(self, root: str) -> dict[str, str]:
        """Every file below an object, and which content it has."""
        found = {}
        for line in self.kopia("ls", "-l", "-r", root).splitlines():
            m = LINE.match(line)
            if m and line[0] not in "dD":
                content = line[m.end():].split(" ", 1)[0]
                found[line[m.end():][max(34, len(content)) + 1:]] = content
        return found

    def held(self, folder: str) -> dict[str, dict[str, str]]:
        """The files of every snapshot, by the time it was taken: the time stays when a snapshot is written anew."""
        return {s["startTime"]: self.inside(s["rootEntry"]["obj"]) for s in self.snapshots(folder)}

    def object_of(self, snapshot: dict, name: str) -> str:
        entries = json.loads(self.kopia("show", snapshot["rootEntry"]["obj"]))["entries"]
        return next(e["obj"] for e in entries if e["name"] == name)

    def source(self, folder: str) -> str:
        """As KopiaLens names it."""
        return f"ada@desk:{self.files / folder}"

    def path(self, name: str) -> str:
        return str(self.files / name)

    def policy(self, target) -> dict:
        return json.loads(self.kopia("policy", "show", target, "--json"))

    def stored(self) -> dict[str, bytes]:
        """The repository as it lies on the disk, without the logs kopia leaves there even when it only looks."""
        return {p.relative_to(self.storage).as_posix(): p.read_bytes() for p in self.storage.rglob("*") if p.is_file() and not p.relative_to(self.storage).as_posix().startswith("_")}

    def grow_old(self, seconds: float = 7200) -> None:
        """As if nothing had been written here for a while, on Windows also by the time the files were created."""
        then = time.time() - seconds
        for path in self.storage.rglob("*.f"):
            os.utime(path, (then, then))
            if sys.platform == "win32":
                import ctypes
                from ctypes import wintypes

                kernel, at = ctypes.WinDLL("kernel32"), int((then + 11644473600) * 10**7)
                kernel.CreateFileW.restype = wintypes.HANDLE
                created, handle = wintypes.FILETIME(at & 0xFFFFFFFF, at >> 32), wintypes.HANDLE(kernel.CreateFileW(str(path), 0x100, 7, None, 3, 0, None))
                kernel.SetFileTime(handle, ctypes.byref(created), None, None)
                kernel.CloseHandle(handle)

    def verify(self) -> None:
        """kopia reads every file back, from the storage."""
        shutil.rmtree(self.cache, ignore_errors=True)
        self.kopia("snapshot", "verify", "--verify-files-percent=100")

    def damage(self, *objects: str) -> None:
        """Overwrites these contents in the storage."""
        about = {c["contentID"]: c for c in json.loads(self.kopia("content", "list", "--json", "-l"))}
        for one in objects:
            c = about[one]
            blob = next(p for p in self.storage.rglob("*.f") if "".join(p.relative_to(self.storage).parts)[:-2] == c["packFile"])
            raw = bytearray(blob.read_bytes())
            raw[c["packOffset"]:c["packOffset"] + c["length"]] = bytes(c["length"])
            blob.chmod(0o666)
            blob.write_bytes(raw)
        shutil.rmtree(self.cache, ignore_errors=True)
