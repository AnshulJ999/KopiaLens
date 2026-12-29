"""The data folder of an older version opens with everything in it. The answers to compare with are that version's own."""
from __future__ import annotations

import json
import zipfile
from pathlib import Path

import pytest

from support.server import until

OLD = Path(__file__).parent / "old_data"
PASSWORD = "a password for the tests"


def said(answers: dict) -> dict:
    """What people see. Older versions send times in UTC without saying so."""
    time = lambda text: text[:19]  # noqa: E731
    return {"files": {(r["source"], r["full_path"]): (r["size"], r["physical"], r["copies"], r["in_latest"], time(r["first_seen"]), time(r["last_seen"])) for r in answers["search"]["results"]},
            "folders": [(r["folder"], r["phys"], r["logical"], r["files"], time(r["first_seen"]), time(r["last_seen"])) for r in answers["folders"]["rows"]],
            "repositories": [(r["id"], r["name"], r["short_name"], r["kind"]) for r in answers["repositories"]["repos"]]}


@pytest.mark.parametrize("way", ["plain", "encrypted"])
def test_data_of_1_1_2(box, way):
    """The repository itself is away, so nothing can be read from kopia again."""
    install = box.kopialens(pro=False)
    (install.data / "settings.json").unlink()
    with zipfile.ZipFile(OLD / f"v1.1.2-{way}.zip") as z:
        z.extractall(install.root)
    before = json.loads((install.root / "answers.json").read_text(encoding="utf-8"))
    assert len(before["search"]["results"]) == 6
    with install as k:
        if way == "encrypted":
            assert k.ask("/api/search", repo="1")[0] == 423
            assert k.ask("/api/encryption/unlock", {"password": "not this one"})[0] == 401
            k.post("/api/encryption/unlock", {"password": PASSWORD})
        until(lambda: k.ask("/api/search", repo="1")[0] == 200)
        after = {"search": k.get("/api/search", repo="1", limit=100, sort="full_path", dir="asc"), "folders": k.get("/api/search/group-by-folder", repo="1", sort="physical", min_files=1), "repositories": k.get("/api/repos")}
        assert said(after) == said(before)
        # 1.1.2 counted a file again whenever something else in its folder had changed
        assert {r["name"]: r["versions"] for r in after["search"]["results"]} == {"to grandma.txt": 3, "Größe & Maß.txt": 1, "picture 0.jpg": 1, "picture 1.jpg": 1, "picture 2.jpg": 1, "song.flac": 2}
        settings = json.loads((k.data / "settings.json").read_text(encoding="utf-8"))["kopialens"]
        assert settings["theme"] == "dark" and settings["index_keep_versions"] == 3 and settings["disk_paths"][0]["computer"] == "laptop"
    if way == "encrypted":
        names = [w for text in ("to grandma", "song.flac", "Größe") for w in (text.encode(), text.encode("utf-16-le"))]
        assert [str(p) for p in install.data.rglob("*") if p.is_file() and any(w in p.read_bytes() for w in names)] == []
