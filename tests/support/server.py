"""KopiaLens as a person has it: the finished program, a data folder of its own, and its answers."""
from __future__ import annotations

import http.cookiejar
import json
import os
import socket
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timedelta, timezone
from pathlib import Path

import psutil
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

from . import build
from .kopia import KOPIA, NO_WINDOW, Repository, environment

NOWHERE = "http://127.0.0.1:9/"
# How much longer than usual to wait for something, on a slow machine
PATIENCE = float(os.environ.get("KOPIALENS_TEST_PATIENCE", 1))


def until(look, fits=bool, seconds: float = 30.0, every: float = 0.05):
    """Asks again until the answer fits, and returns the last one."""
    end = time.monotonic() + seconds * PATIENCE
    while True:
        seen = look()
        if fits(seen) or time.monotonic() > end:
            return seen
        time.sleep(every)


def holding(folder: Path, *words: bytes) -> list[str]:
    """The files in a folder with one of these words in them. KopiaLens may be replacing some at this moment."""
    def content(path: Path) -> bytes | None:
        try:
            return path.read_bytes() if path.is_file() else b""
        except FileNotFoundError:
            return b""
        except OSError:
            return None

    found = []
    for path in folder.rglob("*"):
        raw = until(lambda: content(path), lambda raw: raw is not None, 10)
        assert raw is not None, f"{path} can't be read"
        if any(word in raw for word in words):
            found.append(str(path.relative_to(folder)))
    return found


def end(programs: list[psutil.Process]) -> None:
    """Ends programs of which some may be over already."""
    for p in programs:
        try:
            p.kill()
        except psutil.Error:
            pass
    psutil.wait_procs(programs, timeout=20)


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def licence(programs: Path, is_forged: bool = False) -> str:
    """A licence for Pro, signed with the key this build trusts (a PASETO, version 4), or with another one of the same name."""
    key = build.signer(programs)
    if is_forged:
        key["key"] = Ed25519PrivateKey.generate()
    then = (datetime.now(timezone.utc) - timedelta(days=1)).strftime("%Y-%m-%dT%H:%M:%SZ")
    said = json.dumps({"v": 1, "id": "TEST-0001", "to": "Ada Test", "em": "ada@example.com", "p": {"kopialens": ["reclaim"]}, "plan": "Pro", "iat": then, "src": "manual"}).encode()
    foot, head = json.dumps({"kid": key["id"]}).encode(), b"v4.public."
    parts = (head, said, foot, b"")
    signed = len(parts).to_bytes(8, "little") + b"".join(len(p).to_bytes(8, "little") + p for p in parts)
    return f"v4.public.{build.text64(said + key['key'].sign(signed))}.{build.text64(foot)}"


class Gate:
    """Holds kopia's commands by a word in them."""

    def __init__(self, folder: Path):
        self.folder = folder
        folder.mkdir()

    def hold(self, *words: str) -> None:
        for word in words:
            (self.folder / f"{word}.held").unlink(missing_ok=True)
            (self.folder / f"{word}.hold").touch()

    def wait(self, word: str) -> None:
        assert until((self.folder / f"{word}.held").exists), f"no kopia command with {word!r} was started"

    def release(self, *words: str) -> None:
        for word in words:
            (self.folder / f"{word}.hold").unlink()

    def step(self, word: str) -> None:
        """Lets the command that waits go, and holds the next one."""
        self.wait(word)
        self.release(word)
        assert until(lambda: not (self.folder / f"{word}.held").exists()), f"the kopia command with {word!r} still waits"
        self.hold(word)

    def fail(self, word: str) -> None:
        (self.folder / f"{word}.fail").touch()

    def mend(self, word: str) -> None:
        (self.folder / f"{word}.fail").unlink()

    def calls(self, word: str = "") -> list[str]:
        path = self.folder / "calls.txt"
        return [line for line in path.read_text(encoding="utf-8").splitlines() if word in line] if path.exists() else []


class KopiaLens:
    """One install. It can be started, stopped, and started again."""

    def __init__(self, programs: Path, root: Path, repositories: list[Repository], settings: dict, gate: Gate | None = None, pro: bool = True, **env):
        self.programs, self.root, self.data, self.port, self.process = programs, root, root / "data", free_port(), None
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(self.jar))
        self.data.mkdir(parents=True, exist_ok=True)
        if repositories:
            rows = [{"id": str(i), "kind": "kopia", "name": r.name, "short_name": f"R{i}", "config_file": str(r.config), "write_mode": "full"} for i, r in enumerate(repositories, 1)]
            (self.data / "repos.json").write_text(json.dumps({"version": 1, "cache_dir": None, "repos": rows}), encoding="utf-8")
            (self.data / "data_version.json").write_text(json.dumps({"version": 5, "app": 5, "at": time.time()}), encoding="utf-8")
        if pro:
            (self.data / "licence" / "licences").mkdir(parents=True, exist_ok=True)
            (self.data / "licence" / "licences" / "TEST-0001.license").write_text(licence(programs) + "\n", encoding="utf-8")
        # Nothing happens by itself unless a test wants it to
        self.set({"index_mode": "off", "light_mode": "off", "startup_delay": 0, "disk_show_local": False, **settings})
        self.env = environment(root / "home", KOPIALENS_DATA_DIR=self.data, KOPIALENS_PORT=self.port, KOPIALENS_TRAY_PORT=free_port(), KOPIALENS_PROFILE="desktop", KOPIALENS_HTTPS="off", KOPIALENS_KEYCHAIN="off",
                               KOPIALENS_NO_UPDATE_CHECK=1, KOPIALENS_NO_USAGE_STATS=1, KOPIALENS_DEV_ADDONS="", KOPIALENS_CHECKIN_URL=NOWHERE, KOPIALENS_LICENCE_SERVICE=NOWHERE, KOPIALENS_FEEDBACK_URL=NOWHERE,
                               KOPIALENS_DOCS=build.ROOT / "docs", KOPIALENS_KOPIA=programs / build.GATE if gate else KOPIA, GATE=gate.folder if gate else "", GATE_KOPIA=KOPIA, **env)

    @property
    def log(self) -> Path:
        return self.root / "server.log"

    def set(self, values: dict) -> None:
        """Settings, as the file has them. Only while it isn't running."""
        path = self.data / "settings.json"
        now = json.loads(path.read_text(encoding="utf-8")) if path.exists() else {}
        now.setdefault("kopialens", {}).update(values)
        path.write_text(json.dumps(now), encoding="utf-8")

    def start(self) -> KopiaLens:
        with open(self.log, "a", encoding="utf-8") as log:
            self.process = subprocess.Popen([str(self.programs / build.SERVER)], cwd=self.root, env=self.env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
        assert until(self.answers, lambda up: up or self.process.poll() is not None, 60), f"it didn't start: {self.log.read_text(encoding='utf-8', errors='replace')[-2000:]}"
        return self

    def answers(self) -> bool:
        try:
            return self.ask("/health", timeout=5)[0] == 200
        except OSError:
            return False

    def children(self) -> list[psutil.Process]:
        try:
            return psutil.Process(self.process.pid).children(recursive=True)
        except psutil.Error:
            return []

    def kopias(self, word: str) -> list[psutil.Process]:
        """What it has started with this word among the arguments."""
        found = []
        for p in self.children():
            try:
                if word in p.cmdline():
                    found.append(p)
            except psutil.Error:
                pass
        return found

    def die(self) -> list[psutil.Process]:
        """Ends it as a crash does. What it had started stays, and is returned."""
        left = self.children()
        self.process.kill()
        self.process.wait()
        return left

    def stop(self) -> None:
        if self.process and self.process.poll() is None:
            end(self.die())

    __enter__ = start

    def __exit__(self, *_) -> None:
        self.stop()

    def ask(self, address: str, body=None, /, *, method: str | None = None, token: str = "", form: dict | None = None, shell: str = "", timeout: float = 120, **query) -> tuple[int, dict]:
        """(status, answer)"""
        if query:
            address += ("&" if "?" in address else "?") + urllib.parse.urlencode(query)
        data = urllib.parse.urlencode(form).encode() if form is not None else None if body is None else json.dumps(body).encode()
        headers = {"Content-Type": "application/x-www-form-urlencoded" if form is not None else "application/json", **({"Authorization": f"Bearer {token}"} if token else {}), **({"X-KopiaLens-Shell": shell} if shell else {})}
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({})) if token else self.opener
        try:
            with opener.open(urllib.request.Request(f"http://127.0.0.1:{self.port}{address}", data, headers, method=method), timeout=timeout) as r:
                status, content = r.status, r.read()
        except urllib.error.HTTPError as e:
            status, content = e.code, e.read()
        try:
            return status, json.loads(content)
        except ValueError:
            return status, {"text": content.decode("utf-8", "replace")}

    def get(self, address: str, /, **query) -> dict:
        status, said = self.ask(address, **query)
        assert status == 200, f"{address}: {status} {str(said)[:600]}"
        return said

    def post(self, address: str, body=None, /, **query) -> dict:
        status, said = self.ask(address, {} if body is None else body, **query)
        assert status == 200, f"{address}: {status} {str(said)[:600]}"
        return said

    # ---- index runs and jobs

    def is_indexing(self, repo: str = "1") -> bool:
        return next(r for r in self.get("/api/index/freshness")["repos"] if r["repo"] == repo)["running"]

    def index(self, repo: str = "1", full: bool = False) -> None:
        self.post("/api/index/build", repo=repo, full=str(full).lower())
        until(lambda: self.is_indexing(repo), lambda on: not on, 120)
        run = next(r for r in self.get("/api/index/runs")["runs"] if r["repo"] == repo)
        assert run["ok"], run

    def begin(self, kind: str, params: dict, repo: str = "1") -> str:
        return self.post("/api/jobs/start", {"kind": kind, "repo": repo, "params": params})["job_id"]

    def job(self, job_id: str) -> dict:
        return self.get("/api/jobs/status", job_id=job_id)

    def end_of(self, job_id: str, seconds: float = 90) -> dict:
        return until(lambda: self.job(job_id), lambda j: j["state"] != "running", seconds)

    def do(self, kind: str, params: dict, repo: str = "1") -> dict:
        """A job to its end, which has to be a good one."""
        j = self.end_of(self.begin(kind, params, repo))
        assert j["state"] == "done", {k: j.get(k) for k in ("state", "error", "lines")}
        return j

    def alerts(self) -> list[dict]:
        return self.get("/api/engine/alerts", after=0)["alerts"]

    def audit(self) -> list[dict]:
        return self.get("/api/audit", limit=200)["records"]

    def run_backups(self, repo: str = "1") -> None:
        """KopiaLens makes this repository's backups from now on."""
        self.post("/api/engine/choice", {"repo": repo, "choice": "kopialens", "how": "share", "password": "throwaway"})
        assert self.backups(repo, "running"), self.get("/api/engine/repo", repo=repo)["status"]

    def backups(self, repo: str, state: str, seconds: float = 60) -> bool:
        return until(lambda: self.get("/api/engine/repo", repo=repo)["status"]["state"], lambda now: now == state, seconds) == state
