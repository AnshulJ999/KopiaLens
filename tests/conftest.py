"""The tests of KopiaLens: the finished program from outside, on throwaway repositories, with kopia as the judge. See README.md."""
from __future__ import annotations

import random
import subprocess
import sys
from pathlib import Path

import pytest

from support import build
from support.kopia import KOPIA, Repository
from support.server import Gate, KopiaLens

PROGRAMS, KEYCHAIN = pytest.StashKey[Path](), pytest.StashKey[set]()


def keychain() -> set[str]:
    """The connections of kopia whose password Windows keeps."""
    if sys.platform != "win32":
        return set()
    said = subprocess.run(["cmdkey", "/list"], capture_output=True, text=True, errors="replace").stdout
    return {line.strip() for line in said.splitlines() if ".config-" in line}


def pytest_configure(config):
    if hasattr(config, "workerinput"):
        config.stash[PROGRAMS] = Path(config.workerinput["programs"])
        return
    if not KOPIA:
        raise pytest.UsageError("The tests need kopia on the PATH: https://kopia.io/docs/installation/")
    config.stash[PROGRAMS] = build.build()
    config.stash[KEYCHAIN] = keychain()


def pytest_sessionfinish(session):
    if KEYCHAIN in session.config.stash and (more := keychain() - session.config.stash[KEYCHAIN]):
        print(f"\nA test left passwords in this computer's keychain: {sorted(more)}")
        session.exitstatus = pytest.ExitCode.TESTS_FAILED


def pytest_collection_modifyitems(items):
    items.sort(key=lambda item: item.get_closest_marker("waits") is None)


@pytest.hookimpl(optionalhook=True)
def pytest_configure_node(node):
    node.workerinput["programs"] = str(node.config.stash[PROGRAMS])


class Box:
    """A test's own corner: repositories, installs of KopiaLens, and everything they leave behind."""

    def __init__(self, root: Path, programs: Path):
        self.root, self.programs, self.installs = root, programs, []

    def repository(self, name: str = "one") -> Repository:
        return Repository(self.root / name).create()

    def usual(self, name: str = "one") -> Repository:
        """Documents with small files over four snapshots, and one folder with a larger file."""
        repo, some = self.repository(name), random.Random(7)
        first = some.randbytes(5000)
        for path, content in {"docs/a.txt": first, "docs/b.txt": some.randbytes(700), "docs/größe & maß.txt": some.randbytes(900), "docs/sub/deep.dat": some.randbytes(200_000),
                              "docs/sub/copy of a.txt": first, "media/film.bin": some.randbytes(9_000_000), "media/copy of a.txt": first}.items():
            repo.write(path, content)
        repo.kopia("policy", "set", "--global", "--keep-latest", "30", "--add-ignore", "*.bak")
        for i in range(4):
            if i:
                repo.write("docs/new.txt", some.randbytes(1000 * i))
            repo.back_up("docs")
        repo.back_up("media")
        return repo

    def gate(self, name: str = "gate") -> Gate:
        return Gate(self.root / name)

    def kopialens(self, *repositories: Repository, name: str = "kopialens", gate: Gate | None = None, pro: bool = True, env: dict | None = None, **settings) -> KopiaLens:
        install = KopiaLens(self.programs, self.root / name, list(repositories), settings, gate, pro, **(env or {}))
        self.installs.append(install)
        return install


@pytest.fixture
def box(tmp_path, request):
    it = Box(tmp_path, request.config.stash[PROGRAMS])
    yield it
    for gate in tmp_path.glob("*/*.hold"):
        gate.unlink()
    for install in it.installs:
        install.stop()


@pytest.hookimpl(wrapper=True)
def pytest_runtest_makereport(item, call):
    """A failure shows what KopiaLens wrote into its log."""
    report = yield
    if report.when == "call" and report.failed:
        for install in getattr(item.funcargs.get("box"), "installs", []):
            if install.log.exists():
                report.sections.append((f"log of {install.root.name}", install.log.read_text(encoding="utf-8", errors="replace")[-3000:]))
    return report
