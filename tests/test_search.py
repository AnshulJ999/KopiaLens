"""What can be typed into the search box, held against the files a repository was made with."""
from __future__ import annotations

import pytest

FILES = {
    "docs/Year Report 2025.txt": 10, "docs/report of the year.pdf": 2_000, "docs/notes.txt": 20, "program files/app/setup.iso": 3_000_000, "program files/app/readme.txt": 30,
    "files of a program/old setup.iso": 1_500_000, "music/year.mp3": 5_000, "music/size of things.mp3": 40, "gone/last year.txt": 50, "copies/one.bin": 7_000, "copies/two.bin": 7_000,
}
SAME = {"copies/one.bin", "copies/two.bin"}
VERSIONS = {"docs/notes.txt": 3}

# What is typed, with several words in any order -> the files it finds
FINDS = {
    "year report": {"docs/Year Report 2025.txt", "docs/report of the year.pdf"},
    '"year report"': {"docs/Year Report 2025.txt"},
    "year -report": {"music/year.mp3", "gone/last year.txt"},
    "-ext:txt,mp3,bin": {"docs/report of the year.pdf", "program files/app/setup.iso", "files of a program/old setup.iso"},
    'setup -"old setup"': {"program files/app/setup.iso"},
    "report OR notes": {"docs/Year Report 2025.txt", "docs/report of the year.pdf", "docs/notes.txt"},
    "year ext:pdf OR ext:mp3": {"docs/report of the year.pdf", "music/year.mp3"},
    "ext:iso size:>2mb": {"program files/app/setup.iso"},
    "size:1.5mb..2mb": {"files of a program/old setup.iso"},
    "size:<=20": {"docs/Year Report 2025.txt", "docs/notes.txt"},
    "versions:>2": {"docs/notes.txt"},
    "versions:3": {"docs/notes.txt"},
    "is:deleted": {"gone/last year.txt"},
    "-is:deleted last": set(),
    "name:year": {"docs/Year Report 2025.txt", "docs/report of the year.pdf", "music/year.mp3", "gone/last year.txt"},
    "name:program": set(),
    "copies:2": SAME,
    "seen:1d docs": {"docs/Year Report 2025.txt", "docs/report of the year.pdf", "docs/notes.txt"},
    "first:<2020": set(),
    "re*t ye*r": {"docs/report of the year.pdf", "docs/Year Report 2025.txt"},
    # Not filters, or not finished: text
    "size of": {"music/size of things.mp3"},
    "size:>1gbb": set(),
    "-size:>1gbb": set(),
    "colour:red": set(),
    "OR notes OR": {"docs/notes.txt"},
    '"last year': {"gone/last year.txt"},
}
TOGETHER = {
    "year report": {"docs/Year Report 2025.txt"},
    "program files": {f for f in FILES if f.startswith("program files/")},
    "program files ext:iso": {"program files/app/setup.iso"},
    "old setup OR last year": {"files of a program/old setup.iso", "gone/last year.txt"},
}


@pytest.fixture(scope="module")
def searched(tmp_path_factory, request):
    from conftest import PROGRAMS, Box

    box = Box(tmp_path_factory.mktemp("search"), request.config.stash[PROGRAMS])
    repo = box.repository()
    for n, (path, size) in enumerate(FILES.items()):
        repo.write(path, (b"s" if path in SAME else bytes([65 + n])) * size)
    repo.kopia("snapshot", "create", repo.files)
    (repo.files / "gone/last year.txt").unlink()
    for n in range(1, 3):
        repo.write("docs/notes.txt", b"n" * (20 - n))
        repo.kopia("snapshot", "create", repo.files)
    with box.kopialens(repo) as k:
        k.index()
        yield k, repo


def below(repo, rows) -> set[str]:
    return {r["full_path"][len(str(repo.files)) + 1:].replace("\\", "/") for r in rows}


@pytest.mark.parametrize("words", ["any", "together"])
def test_what_is_typed_finds_what_it_says(searched, words):
    k, repo = searched
    wanted = FINDS if words == "any" else TOGETHER
    found = {text: below(repo, k.get("/api/search", repo="1", q=text, words=words, limit=100)["results"]) for text in wanted}
    assert found == wanted


def test_without_the_choice_a_text_is_only_a_text(searched):
    """Scripts that use the API keep getting what they got."""
    k, repo = searched
    ask = lambda text: k.get("/api/search", repo="1", q=text)
    assert below(repo, ask("year report")["results"]) == {"docs/Year Report 2025.txt"} and not ask("ext:iso")["total"] and ask("ext:iso")["typed"] is None


def test_a_delete_takes_what_the_search_shows(searched):
    k, repo = searched
    for text in ("year -report", "ext:iso size:>2mb", "-size:>1gbb", "copies:2"):
        plan = k.post("/api/actions/remove-plan", {"repo": "1", "query": text, "words": "any"})
        assert below(repo, plan["preview"]) == FINDS[text] and plan["total_file_count"] == len(FINDS[text]), (text, plan)
