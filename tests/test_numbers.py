"""Every figure of Snapshots, Search, Tree, and Sources, worked out again from kopia's own listing.

kopia says which snapshots there are, what lies in each, which pieces a file consists of, and how much room each piece takes. From
that alone come the expected figures, by the definitions in docs/glossary.md.
"""
from __future__ import annotations

import json
import os
import random
import re
from collections import Counter, defaultdict
from datetime import datetime

import pytest

LINE = re.compile(r"^(\S+) +(\d+) \d{4}-\d\d-\d\d \d\d:\d\d:\d\d \S+ +")
SEP = os.sep


class Truth:
    def __init__(self, repo):
        self.repo, self.snaps, self.known, self.links = repo, repo.snapshots(), {}, defaultdict(list)
        self.packed = {c["contentID"]: c["length"] for c in json.loads(repo.kopia("content", "list", "-l", "--json"))}
        self.inside = {root: self.walk(root) for root in {s["rootEntry"]["obj"] for s in self.snaps}}
        self.of_source = defaultdict(list)
        for s in self.snaps:
            self.of_source["{userName}@{host}:{path}".format(**s["source"])].append(s)
        # (source, path) -> [(number of the snapshot, object, size)]
        self.files = defaultdict(list)
        for source, snaps in self.of_source.items():
            for n, s in enumerate(snaps):
                for path, is_folder, obj, size in self.inside[s["rootEntry"]["obj"]]:
                    if not is_folder:
                        self.files[source, s["source"]["path"] + SEP + path.replace("/", SEP)].append((n, obj, size))
        self.ever = {key: self.pieces(*(o for _, o, _ in held)) for key, held in self.files.items()}
        self.users = defaultdict(set)
        for key, pieces in self.ever.items():
            for piece in pieces:
                self.users[piece].add(key)

    def walk(self, root):
        """(path below the root, whether it is a folder, object, size)"""
        out = []
        for line in self.repo.kopia("ls", "-l", "-r", root).splitlines():
            if m := LINE.match(line):
                rest = line[m.end():]
                obj = rest.split(" ", 1)[0]
                path = rest[max(34, len(obj)) + 1:]
                if line[0].upper() == "L":
                    self.links[root].append(obj)
                else:
                    out.append((path.rstrip("/"), path.endswith("/"), obj, int(m.group(2))))
        return out

    def pieces(self, *objects) -> frozenset:
        """The contents these objects are stored in, each once."""
        for obj in objects:
            if obj not in self.known:
                self.known[obj] = self.split(obj)
        return frozenset().union(*(self.known[o] for o in objects))

    def split(self, obj) -> frozenset:
        if not obj.startswith("I"):
            return frozenset([obj.lstrip("DZ")])
        # A larger file's object names a list of its pieces, and that is stored, too
        inner = obj[1:]
        said = json.loads(self.repo.kopia("show", inner) if inner.startswith("I") else self.repo.kopia("content", "show", inner.lstrip("DZ")))
        return self.split(inner).union(*(self.split(e["o"]) for e in said["entries"]))

    def takes(self, pieces) -> int:
        return sum(self.packed.get(p, 0) for p in pieces)

    def snapshot_pieces(self, s) -> frozenset:
        """A whole snapshot: its files, folders, and links."""
        root = s["rootEntry"]["obj"]
        return self.pieces(root, *(o for _, _, o, _ in self.inside[root]), *self.links[root])


def second(text: str) -> datetime:
    return datetime.fromisoformat(text[:19])


@pytest.fixture(scope="module")
def world(tmp_path_factory, request):
    """A repository with everything that once led to a wrong figure, and KopiaLens beside it."""
    from conftest import PROGRAMS, Box

    box = Box(tmp_path_factory.mktemp("numbers"), request.config.stash[PROGRAMS])
    repo, some = box.repository(), random.Random(3)
    same = some.randbytes(40_000)
    repeated = some.randbytes(1 << 20) * 24
    for path, content in {
        "docs/a.txt": some.randbytes(3000), "docs/unchanged.txt": some.randbytes(2000), "docs/one of two.dat": same, "docs/sub/two of two.dat": same, "docs/sub/below/deep.txt": b"deep" * 50,
        "docs/größe.txt": b"x" * 70, "docs/empty.txt": b"", "media/film.bin": some.randbytes(11_000_000), "media/repeats itself.bin": repeated, "media/also in docs.dat": same,
    }.items():
        repo.write(path, content)
    if os.name != "nt":
        (repo.files / "docs" / "a link").symlink_to("a.txt")
    repo.back_up("docs")
    repo.back_up("media")
    repo.write("docs/a.txt", some.randbytes(3100))
    repo.write("docs/came later.txt", some.randbytes(500))
    repo.back_up("docs")
    (repo.files / "docs" / "sub" / "below" / "deep.txt").unlink()
    repo.write("docs/a.txt", some.randbytes(2900))
    repo.back_up("docs")
    repo.write("media/film.bin", some.randbytes(6_000_000))
    repo.back_up("media")
    install = box.kopialens(repo)
    with install as k:
        k.index()
        yield k, Truth(repo)


def test_snapshots(world):
    k, t = world
    shown = {s["id"]: s for source in t.of_source for s in k.get("/api/snapshots", repo="1", source=source)["snapshots"]}
    held = {s["id"]: t.snapshot_pieces(s) for s in t.snaps}
    uses = Counter(p for pieces in held.values() for p in pieces)
    wanted = {}
    for snaps in t.of_source.values():
        before = set()
        for s in snaps:
            mine = held[s["id"]]
            wanted[s["id"]] = {"files": s["rootEntry"]["summ"]["files"], "logical": s["stats"]["totalSize"], "physical": t.takes(mine), "churn": t.takes(mine - before),
                               "reclaimable": t.takes(p for p in mine if uses[p] == 1)}
            before |= mine
    assert {i: {c: s[c] for c in next(iter(wanted.values()))} for i, s in shown.items()} == wanted


def test_search(world):
    k, t = world
    found = k.get("/api/search", repo="1", limit=5000, sort="full_path", dir="asc")
    rows = {(r["source"], r["full_path"]): r for r in found["results"]}
    last = {source: len(snaps) - 1 for source, snaps in t.of_source.items()}
    at = {source: [second(s["startTime"]) for s in snaps] for source, snaps in t.of_source.items()}
    copies = Counter(max(held)[1] for held in t.files.values())
    wanted = {key: {"size": max(held)[2], "physical": t.takes(t.pieces(max(held)[1])), "versions": len({o for _, o, _ in held}), "in_latest": max(held)[0] == last[key[0]],
                    "copies": copies[max(held)[1]], "first_seen": at[key[0]][min(held)[0]], "last_seen": at[key[0]][max(held)[0]]} for key, held in t.files.items()}
    assert found["total"] == len(wanted)
    assert {key: {"first_seen": second(r["first_seen"]), "last_seen": second(r["last_seen"]), **{c: r[c] for c in ("size", "physical", "versions", "in_latest", "copies")}} for key, r in rows.items()} == wanted


def test_what_deleting_a_file_gives_back(world):
    k, t = world
    said = k.post("/api/search/versions", {"repo": "1", "rows": [{"source": s, "full_path": p} for s, p in t.files]})["rows"]
    wanted = {key: (t.takes(pieces), t.takes(p for p in pieces if len(t.users[p]) == 1)) for key, pieces in t.ever.items()}
    assert {(r["source"], r["full_path"]): (r["stored"], r["frees"]) for r in said} == wanted


def test_sources(world):
    k, t = world
    held = {source: [t.snapshot_pieces(s) for s in snaps] for source, snaps in t.of_source.items()}
    users = defaultdict(set)
    for source, all_of_them in held.items():
        for piece in frozenset().union(*all_of_them):
            users[piece].add(source)
    wanted = {source: {"snaps": len(snaps), "logical_latest": snaps[-1]["stats"]["totalSize"], "logical_sum": sum(s["stats"]["totalSize"] for s in snaps), "files_latest": snaps[-1]["rootEntry"]["summ"]["files"],
                       "files_distinct": sum(key[0] == source for key in t.files), "physical_latest": t.takes(held[source][-1]), "physical": t.takes(frozenset().union(*held[source])),
                       "freeable": t.takes(p for p in frozenset().union(*held[source]) if len(users[p]) == 1)} for source, snaps in t.of_source.items()}
    assert {r["source"]: {c: r[c] for c in next(iter(wanted.values()))} for r in k.get("/api/dashboard", repo="1")["rows"]} == wanted


def test_tree(world):
    k, t = world
    shown, wanted = {}, {}
    for source, snaps in t.of_source.items():
        newest, top = snaps[-1], snaps[-1]["source"]["path"]
        inside = t.inside[newest["rootEntry"]["obj"]]
        for path, is_folder, obj, size in inside:
            below = [x for x in inside if not x[1] and x[0].startswith(path + "/")]
            wanted[source, top + SEP + path.replace("/", SEP)] = (size, len(below) if is_folder else None, t.takes(t.pieces(*(x[2] for x in below)) if is_folder else t.pieces(obj)))
        for folder in [top] + [top + SEP + path.replace("/", SEP) for path, is_folder, _, _ in inside if is_folder]:
            for row in k.get("/api/tree", repo="1", source=source, snapshot_id=newest["id"], mode="physical", prefix=folder)["children"]:
                is_folder = row["type"] == "folder"
                shown[source, row["path"]] = (row["size"], row["files"] if is_folder else None, row["physical"])
    # The listing leaves a folder's own figure out where it isn't worked out yet; the folder's page has it, see below
    assert {key: x[:2] for key, x in shown.items()} == {key: x[:2] for key, x in wanted.items()}
    assert {key: x for key, x in shown.items() if x[2] is not None} == {key: x for key, x in wanted.items() if shown[key][2] is not None}


def test_folders(world):
    k, t = world
    shown, wanted = {}, {}
    folders = {(source, s["source"]["path"] + SEP + path.replace("/", SEP)) for source, snaps in t.of_source.items() for s in snaps[-1:] for path, is_folder, _, _ in t.inside[s["rootEntry"]["obj"]] if is_folder}
    assert folders
    for source, folder in folders:
        said = k.post("/api/search/folder-values", {"repo": "1", "folder": folder, "source": source})
        shown[folder] = (said["physical_all"], said["freeable"], said["physical"])
        inside = {key for key in t.files if key[0] == source and key[1].startswith(folder + SEP)}
        every = frozenset().union(*(t.ever[key] for key in inside))
        wanted[folder] = (t.takes(every), t.takes(p for p in every if t.users[p] <= inside), t.takes(t.pieces(*(max(t.files[key])[1] for key in inside))))
    assert shown == wanted
