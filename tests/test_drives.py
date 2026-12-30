"""The lists of drives, and what Excluded says about every file, with kopia's word on what it holds and what it would take."""
from __future__ import annotations

import json
import os
import random
import time
from datetime import datetime
from pathlib import Path

from support.server import until

CACHE = b"Signature: 8a477f597d28d172789f06886806bc55\n# a cache\n"
BEST = ("backed", "changed", "new", "missed", "left_out", "nowhere", "repository")
FOLD = str.lower if os.name == "nt" else str


def listed(k) -> list[dict]:
    """Waits until nothing is read any more."""
    return until(lambda: k.get("/api/drives"), lambda d: not d["work"], 60)["drives"]


def set_up(k, **more) -> list[dict]:
    k.post("/api/drives/setup", {"drives": [{"id": d["id"], "on": True, **more} for d in k.get("/api/drives")["drives"]]})
    return listed(k)


def scan(k) -> list[dict]:
    k.post("/api/drives/scan", {})
    return listed(k)


def holds(repo, folder) -> tuple[dict[str, int], float]:
    """The files of the newest snapshot with their sizes, and when it began."""
    newest = repo.snapshots(folder)[-1]
    rows = (line.split(maxsplit=6) for line in repo.kopia("ls", "-r", "-l", newest["rootEntry"]["obj"]).splitlines())
    return {FOLD(r[6]): int(r[1]) for r in rows if len(r) == 7 and r[0].startswith("-")}, datetime.fromisoformat(newest["startTime"][:19] + "+00:00").timestamp()


def rows(k, top) -> dict[str, dict]:
    """Every file as Excluded shows it. The sums of each folder have to be those of its files."""
    out = {}

    def down(folder, way):
        said, sums = k.get("/api/excluded/list", path=str(folder)), {}
        for item in said["items"]:
            path = way + item["name"]
            if item["is_dir"]:
                below = down(folder / item["name"], path + "/")
                assert item["states"] == below, path
            else:
                out[path], below = item, {item["state"]: [1, item["disk_bytes"]]}
            for state, (n, size) in below.items():
                had = sums.get(state, [0, 0])
                sums[state] = [had[0] + n, had[1] + size]
        assert said["states"] == sums, way or "the top"
        return sums

    down(top, "")
    return out


def test_every_file_has_the_state_kopia_gives_it(box):
    """Two repositories back up the same folder by other rules. After that, files change, come, and go."""
    one, two, judges = box.repository("one"), box.repository("two"), [box.repository("judge of one"), box.repository("judge of two")]
    for r in (two, *judges):
        r.files = one.files
    old = time.time() - 90 * 86400
    for name in ("same.txt", "bigger.txt", "touched.txt", "gone.txt", "\u4f60\u597d \u201cquoted\u201d \u2013 \u00fc.txt", "one.bak", "both.never"):
        one.write(f"docs/{name}", name * 40)
    for name in ("in.txt", "a.skip", "keep.skip", "deep/b.skip"):
        one.write(f"docs/ignore/{name}", b"x" * 700)
    one.write("docs/ignore/.kopiaignore", b"*.skip\n!keep.skip\n")
    for folder in ("a cache", "a kept cache"):
        one.write(f"docs/{folder}/CACHEDIR.TAG", CACHE)
        one.write(f"docs/{folder}/data/x.bin", b"c" * 900)
    for name in ("big.dat", "below/big.dat"):
        one.write(f"docs/small only/{name}", b"b" * 5000)
    one.write("docs/sub/node_modules/m.js", b"m" * 300)
    one.write("nobody/n.txt", b"n" * 1234)
    one.kopia("policy", "set", "--global", "--add-ignore", "*.bak", "--add-ignore", "*.never", "--add-ignore", "node_modules/")
    two.kopia("policy", "set", "--global", "--add-ignore", "*.never", "--add-ignore", "node_modules/")
    for r in (one, two):
        r.kopia("policy", "set", r.path("docs/small only"), "--max-file-size", "1000")
        r.kopia("policy", "set", r.path("docs/a kept cache"), "--ignore-cache-dirs", "false")
        r.back_up("docs")
    time.sleep(2.2)             # kopia knows when a snapshot began, to the second
    with box.kopialens(one, two, disk_paths=[{"path": str(one.files)}]) as k:
        k.index("1")
        k.index("2")
        one.write("docs/bigger.txt", b"more" * 400)
        one.write("docs/touched.txt", (one.files / "docs" / "touched.txt").read_bytes()[::-1])
        (one.files / "docs" / "gone.txt").unlink()
        for name in ("fresh.txt", "fresh.never", "a cache/data/fresh.bin", "small only/fresh.dat"):
            one.write(f"docs/{name}", b"f" * 4000)
        os.utime(one.write("docs/came/with old dates.txt", b"o" * 60), (old, old))
        wanted = {}
        for r, judge in zip((one, two), judges):
            r.kopia("policy", "export", "--to-file", judge.root / "policies.json")
            judge.kopia("policy", "import", "--from-file", judge.root / "policies.json")
            judge.back_up("docs")
        words = [(*holds(r, "docs"), holds(judge, "docs")[0]) for r, judge in zip((one, two), judges)]
        for file in (p for p in one.files.rglob("*") if p.is_file()):
            path, about, says = file.relative_to(one.files).as_posix(), file.stat(), ["nowhere"]
            for has, at, would in words:
                if path.startswith("docs/"):
                    name = FOLD(path[5:])
                    born = max(about.st_mtime, getattr(about, "st_birthtime", about.st_ctime))
                    says.append("backed" if has.get(name) == about.st_size and int(about.st_mtime) <= int(at) else "changed" if name in has else "left_out" if name not in would else "new" if int(born) > int(at) else "missed")
            wanted[path] = min(says, key=BEST.index)
        assert {"backed", "changed", "new", "left_out", "nowhere"} <= set(wanted.values())
        set_up(k)
        said = rows(k, one.files)
        assert {path: row["state"] for path, row in said.items()} == wanted
        why = {path: row["rule"] or row["limit"] for path, row in said.items() if row["state"] == "left_out"}
        assert why == {"docs/both.never": "*.never", "docs/fresh.never": "*.never", "docs/sub/node_modules/m.js": "node_modules/", "docs/ignore/a.skip": "*.skip", "docs/ignore/deep/b.skip": "*.skip",
                       **{p: "cache" for p in wanted if p.startswith("docs/a cache/") and wanted[p] == "left_out"}, **{p: "too_large" for p in wanted if p.startswith("docs/small only/") and wanted[p] == "left_out"}}
        for state in ("new", "changed", "missed"):
            listed_ones = {f["path"] for f in (k.get("/api/drives/missing/files") if state == "missed" else k.get("/api/drives/files", state=state))["files"]}
            assert {one.path(p) if os.name != "nt" else str(one.files / p) for p, is_so in wanted.items() if is_so == state} == listed_ones, state
        lost = k.get("/api/drives/only-backed-up", path=one.path("docs"))["repos"]
        assert [(r["repo"], [i["name"] for i in r["items"]]) for r in lost] == [("1", ["gone.txt"]), ("2", ["gone.txt"])]


def test_a_folder_with_a_backup_of_its_own_names_its_own_rules(box):
    """The folder above leaves it out, because it is backed up by itself. What counts for its files is the closest backup."""
    repo = box.repository("one")
    for name in ("above.txt", "own/kept.txt", "own/noise.log", "own/deep/noise.log"):
        repo.write(f"docs/{name}", b"x" * 500)
    repo.kopia("policy", "set", repo.path("docs"), "--add-ignore", "own")
    repo.kopia("policy", "set", repo.path("docs/own"), "--add-ignore", "*.log")
    repo.back_up("docs")
    repo.back_up("docs/own")
    with box.kopialens(repo, disk_paths=[{"path": str(repo.files)}]) as k:
        k.index()
        set_up(k)
        assert {path: row["rule"] for path, row in rows(k, repo.files).items() if row["state"] == "left_out"} == {"docs/own/noise.log": "*.log", "docs/own/deep/noise.log": "*.log"}
        found = k.get("/api/excluded/reasons", path=repo.path("docs"))["reasons"]
        assert [(r["rule"], r["files"]) for r in found] == [("*.log", 2)]


def test_missing_files_stand_with_the_backup_that_lacks_them(box):
    """Also where the backup around it leaves the folder to its own. The reason is what kopia noted, or none."""
    repo = box.repository()
    for i in range(8):
        repo.write(f"docs/halfway/{i}.bin", random.Random(i).randbytes(1_500_000))
    for name in ("removed/kept.txt", "removed/away.zip", "ruled/kept.txt", "ruled/game.iso", "plain.txt"):
        repo.write(f"docs/{name}", name.encode() * 300)
    repo.kopia("policy", "set", repo.path("docs"), *(w for f in ("halfway", "removed", "ruled") for w in ("--add-ignore", f)))
    repo.kopia("policy", "set", repo.path("docs/ruled"), "--add-ignore", "*.iso")
    for folder in ("docs", "docs/removed", "docs/ruled"):
        repo.back_up(folder)
    repo.kopia("snapshot", "create", repo.path("docs/halfway"), "--upload-limit-mb", "3", "--parallel", "1", may_fail=True)
    repo.kopia("snapshot", "fix", "remove-files", "--filename", "away.zip", "--commit")
    repo.kopia("policy", "set", repo.path("docs/ruled"), "--remove-ignore", "*.iso")
    [half] = [s for s in json.loads(repo.kopia("snapshot", "list", "--all", "--json", "--incomplete")) if s.get("incomplete")]
    held = half["rootEntry"]["summ"]["files"]
    assert 0 < held < 8

    def groups():
        return {FOLD(g["source"].split("docs", 1)[1][1:]): g for g in k.get("/api/drives/missing")["groups"]}

    def on_the_dashboard():
        sums = until(lambda: k.get("/api/drives/sums"), lambda s: s["drives"] and not s["refreshing"], 60)["drives"]
        return [sum(s["states"].get("missed", [0])[0] for s in sums.values()), sum(s["aside"][0] for s in sums.values())]

    with box.kopialens(repo, disk_paths=[{"path": str(repo.files)}]) as k:
        k.index()
        set_up(k)
        there = groups()
        assert {name: (g["files"], (g["why"] or {}).get("kind")) for name, g in there.items()} == {"halfway": (8 - held, "stopped"), "removed": (1, "removed"), "ruled": (1, None)}
        assert there["halfway"]["why"]["last"] is None and there["halfway"]["last"] is None
        assert on_the_dashboard() == [10 - held, 0]
        # What is fine without a backup stays that way through later backups, and only another file is news
        of = {f: there["ruled"][f] for f in ("drive", "repo", "source")}
        assert k.post("/api/drives/missing/aside", {"aside": True, "items": [{**of, "paths": []}]})["files"] == 1
        assert on_the_dashboard() == [10 - held, 1]
        out = [w for rule in ("*.iso", "kept.txt") for w in ("{}", rule)]
        repo.kopia("policy", "set", repo.path("docs/ruled"), *(w.format("--add-ignore") for w in out))
        repo.back_up("docs/ruled")
        repo.kopia("policy", "set", repo.path("docs/ruled"), *(w.format("--remove-ignore") for w in out))
        k.index()
        scan(k)
        ruled = groups()["ruled"]
        assert (ruled["files"], ruled["aside"][0]) == (1, 1)
        assert [Path(f["path"]).name for f in k.get("/api/drives/missing/files", **of)["files"]] == ["kept.txt"]
        k.post("/api/drives/missing/aside", {"aside": False, "items": [{**of, "paths": [repo.path("docs/ruled/game.iso")]}]})
        assert groups()["ruled"]["files"] == 2



def test_what_rules_leave_out_is_backed_up_after_all(box):
    """In one folder only. What KopiaLens says it adds is what kopia's next backup takes, and nothing else comes with it."""
    repo = box.repository()
    for top in ("Work", "Other"):
        for name in ("x.parquet", "deep/y.parquet", "node_modules/m.js", "deep/node_modules/n.js", "out/kept.txt", "plain.txt"):
            repo.write(f"docs/{top}/{name}", f"{top} {name}")
        repo.write(f"docs/{top}/big.bin", b"b" * 5000)
        repo.write(f"docs/{top}/cached/CACHEDIR.TAG", CACHE)
        repo.write(f"docs/{top}/cached/c.txt", b"c" * 90)
    for name in ("a/one.txt", "a/b/two.txt", "c/three.txt"):
        repo.write(f"docs/Closed/{name}", name)
    repo.kopia("policy", "set", repo.path("docs"), *(w for rule in ("*.parquet", "node_modules", "out/", "/Closed/**") for w in ("--add-ignore", rule)), "--max-file-size", "2000", "--ignore-cache-dirs", "true")
    repo.back_up("docs")
    # Neither the backup around it, which leaves it to its own, nor another repository says anything about it
    repo.kopia("policy", "set", repo.files, "--add-ignore", "/docs/")
    repo.back_up("")
    other = box.repository("other")
    other.files = repo.files
    other.kopia("policy", "set", "--global", "--add-ignore", "*")
    other.back_up("docs")
    has, _ = holds(repo, "docs")
    size = lambda names: [len(names), sum((repo.files / "docs" / n).stat().st_size for n in names)]
    with box.kopialens(repo, other, disk_paths=[{"path": str(repo.files)}]) as k:
        k.index()
        k.index("2")
        set_up(k)
        for folder, rules, limits in (("Work/deep", ["node_modules"], []), ("Work", ["*.parquet", "out/"], ["cache", "too_large"]), ("Closed/a/b", ["/Closed/**"], []), ("Other/x.parquet", ["*.parquet"], [])):
            plan = k.post("/api/excluded/include-plan", {"path": repo.path(f"docs/{folder}"), "repo": "1", "rules": rules, "limits": limits, "only_here": True})
            assert plan["source"] == repo.source("docs") and plan["elsewhere"] == [0, 0], folder
            k.do("policy_write", {"writes": [{f: w[f] for f in ("target", "add", "remove", "fields")} for w in plan["writes"]]})
            repo.back_up("docs")
            now, _ = holds(repo, "docs")
            came = sorted(set(now) - set(has))
            assert came and set(has) <= set(now) and all((c + "/").startswith(FOLD(folder) + "/") for c in came), (folder, came)
            assert plan["added"] == size(came), (folder, came)
            has = now
            k.index()
            scan(k)
        assert {n for n in has if n.startswith(FOLD("Work/"))} == {FOLD(p.relative_to(repo.files / "docs").as_posix()) for p in (repo.files / "docs" / "Work").rglob("*") if p.is_file() and p.parent.name != "node_modules" or p.name == "n.js"}


def test_a_backup_that_follows_another_policy_gets_its_rules_without_one(box):
    """The policy it followed stays as it is, for whoever else follows it."""
    repo = box.repository()
    for name in ("own/x.parquet", "own/deep/y.parquet", "own/z.log", "own/plain.txt", "w.parquet"):
        repo.write(f"docs/{name}", name)
    repo.kopia("policy", "set", repo.path("docs"), "--add-ignore", "*.parquet", "--add-ignore", "*.log")
    repo.kopia("policy", "set", repo.path("docs/own"), "--keep-latest", "7")
    for folder in ("docs", "docs/own"):
        repo.back_up(folder)
    has = {f: set(holds(repo, f)[0]) for f in ("docs", "docs/own")}
    with box.kopialens(repo, disk_paths=[{"path": str(repo.files)}]) as k:
        k.index()
        set_up(k)
        plan = k.post("/api/excluded/include-plan", {"path": repo.path("docs/own"), "repo": "1", "rules": ["*.parquet"], "limits": [], "only_here": True})
        [write] = plan["writes"]
        assert (write["target"], write["copies"], write["add"], write["remove"]) == (repo.source("docs/own"), repo.source("docs"), ["*.log"], [])
        k.do("policy_write", {"writes": [{f: write[f] for f in ("target", "add", "remove", "fields")}]})
    for folder in ("docs", "docs/own"):
        repo.back_up(folder)
    assert set(holds(repo, "docs/own")[0]) - has["docs/own"] == {FOLD("x.parquet"), FOLD("deep/y.parquet")}
    assert set(holds(repo, "docs")[0]) - has["docs"] <= {FOLD("own/x.parquet"), FOLD("own/deep/y.parquet")}


def test_two_snapshots_compared(box):
    repo = box.repository()
    for name in ("same.txt", "grows at night (1 - 2).txt", "sub/goes.txt"):
        repo.write(f"docs/{name}", name)
    repo.back_up("docs")
    repo.write("docs/grows at night (1 - 2).txt", b"g" * 5000)
    repo.write("docs/sub/new at 10.txt", b"n" * 70)
    (repo.files / "docs" / "sub" / "goes.txt").unlink()
    repo.back_up("docs")
    first, second = (s["id"] for s in repo.snapshots("docs"))
    with box.kopialens(repo) as k:
        said = k.get("/api/snapshots/diff", repo="1", id1=first, id2=second, rows="true")["rows"]
    assert said["items"] == [
        {"path": "grows at night (1 - 2).txt", "what": "changed", "before": 26, "after": 5000}, {"path": "sub/new at 10.txt", "what": "added", "before": None, "after": 70}, {"path": "sub/goes.txt", "what": "removed", "before": 12, "after": None}]
    assert [said[w] for w in ("changed", "added", "removed")] == [[1, 5000], [1, 70], [1, 12]]


def test_a_repository_on_the_drive_is_one_line(box):
    repo = box.usual()
    with box.kopialens(repo, disk_paths=[{"path": str(repo.root)}]) as k:
        k.index()
        set_up(k)
        line = next(i for i in k.get("/api/excluded/list", path=str(repo.root))["items"] if i["name"] == "storage")
        assert line["status"] == "repository" and line["excluded_bytes"] == 0
        opened = k.get("/api/excluded/list", path=str(repo.storage))
        assert opened["is_repository"] and not any(i["is_dir"] for i in opened["items"])


def test_a_drive_as_it_was(box):
    """An earlier list still shows what has changed or gone since."""
    repo = box.usual()
    install = box.kopialens(repo, disk_paths=[{"path": str(repo.files)}])

    def two_hours_pass() -> None:
        """Of several lists within an hour only the newest stays."""
        for path in (install.data / "drives").glob("*/manifest.json"):
            said = json.loads(path.read_text(encoding="utf-8"))
            for s in said["snapshots"]:
                s["at"] -= 7200
            path.write_text(json.dumps(said), encoding="utf-8")

    def then(k, drive, snapshot) -> dict[str, int]:
        found = {}

        def down(way):
            for item in k.get("/api/drives/browse", drive=drive, path=way.rstrip("/"), snapshot=snapshot)["items"]:
                if item["is_dir"]:
                    down(way + item["name"] + "/")
                else:
                    found[way + item["name"]] = item["bytes"]
        down("")
        return found

    def on_disk() -> dict[str, int]:
        return {p.relative_to(repo.files).as_posix(): p.stat().st_size for p in repo.files.rglob("*") if p.is_file()}

    with install as k:
        drive = set_up(k)[0]["id"]
        first = on_disk()
    two_hours_pass()
    repo.write("docs/a.txt", b"shorter")
    (repo.files / "docs" / "sub" / "deep.dat").unlink()
    os.rename(repo.files / "media", repo.files / "films")
    with install as k:
        scan(k)
        second = on_disk()
        snapshots = sorted(s["number"] for s in k.get("/api/drives/snapshots", drive=drive)["snapshots"])
        assert len(snapshots) == 2
        assert [then(k, drive, n) for n in snapshots] == [first, second]


def test_what_changed_between_two_days(box):
    """The differences are those of the disk, also where a folder's earlier names aren't kept: its size and count still are."""
    repo = box.usual()
    install = box.kopialens(repo, disk_paths=[{"path": str(repo.files)}])
    for n in range(30):
        repo.write(f"docs/kept short/{n}.tmp", b"t" * 100)
        repo.write(f"docs/soon gone/{n}.tmp", b"g" * 10)

    def on_disk() -> dict[str, int]:
        return {p.relative_to(repo.files).as_posix(): p.stat().st_size for p in repo.files.rglob("*") if p.is_file()}

    def a_day_passes() -> None:
        for path in (install.data / "drives").glob("*/manifest.json"):
            said = json.loads(path.read_text(encoding="utf-8"))
            for s in said["snapshots"]:
                s["at"] -= 86400
            path.write_text(json.dumps(said), encoding="utf-8")

    days = []
    with install as k:
        short = [{"path": repo.path(f"docs/{name}"), "keep": "latest"} for name in ("kept short", "soon gone")]
        drive = set_up(k, folders=short)[0]["id"]
        days.append(on_disk())
    for day in (1, 2):
        a_day_passes()
        repo.write(f"docs/came {day}.txt", b"n" * 70)
        repo.write("docs/a.txt", b"other " * day)
        for n in range(5):
            repo.write(f"docs/kept short/new {day} {n}.tmp", b"t" * 1000)
        if day == 2:
            os.chmod(repo.files / "docs" / "came 1.txt", 0o444)     # not another version of it
            for p in (repo.files / "docs" / "soon gone").iterdir():
                p.unlink()
            (repo.files / "docs" / "soon gone").rmdir()
        with install as k:
            scan(k)
            days.append(on_disk())
    with install as k:
        numbers = sorted(s["number"] for s in k.get("/api/drives/snapshots", drive=drive)["snapshots"])
        # The last of them: nothing has changed since the newest list
        for old, new, to in ((0, 1, numbers[1]), (1, 2, numbers[2]), (1, 2, 0), (0, 2, 0), (2, 2, 0)):
            said = k.get("/api/drives/differences", drive=drive, **{"from": numbers[old], "to": to})["sum"]
            before, after = ({p: s for p, s in days[d].items() if "kept short" not in p} for d in (old, new))
            tell = lambda paths, sizes: [len(paths), sum(sizes[p] for p in paths)]
            assert said["came"] == tell([p for p in after if p not in before], after), (old, new)
            assert said["went"] == tell([p for p in before if p not in after], before), (old, new)
            assert said["changed"] == tell([p for p in after if p in before and before[p] != after[p]], after), (old, new)
            assert said["unnamed"] == [5 * (new - old), 5000 * (new - old)], (old, new)
        inside = {i["name"]: i for i in k.get("/api/drives/differences", drive=drive, path="docs", **{"from": numbers[0]})["items"]}
        assert (inside["soon gone"]["was"], inside["soon gone"]["is"], inside["kept short"]["names_kept"]) == (True, False, False)


def test_a_drive_that_is_gone_comes_back(box):
    """Every file as the backups had it last, whichever backup that is, and the check names just what nobody had."""
    repo = box.repository()
    for i in range(30):
        repo.write(f"docs/old/{i}.txt", f"only an older snapshot has {i}")
    for name in ("a.txt", "work/plan.txt", "work/deep/notes.txt", "single.iso", "changed.txt"):
        repo.write(f"docs/{name}", f"first {name}")
    repo.back_up("docs")
    repo.grow_old()
    repo.kopia("policy", "set", repo.path("docs"), "--add-ignore", "old", "--add-ignore", "*.iso")
    repo.write("docs/b.txt", "came later")
    repo.back_up("docs")
    # The folder inside has a newer backup than the one around it, which holds it too
    repo.write("docs/work/plan.txt", "second work/plan.txt")
    repo.back_up("docs/work")
    [work] = [s for s in repo.snapshots("docs/work")][-1:]
    assert work
    wanted = {p.relative_to(repo.files).as_posix(): p.read_bytes() for p in repo.files.rglob("*") if p.is_file()}
    repo.write("docs/changed.txt", "after the last backup")
    repo.write("other/nobody.txt", "in no backup")
    with box.kopialens(repo, disk_paths=[{"path": str(repo.files)}]) as k:
        k.index()
        drive = set_up(k)[0]["id"]
        plan = k.get("/api/recoveries/plan", drive=drive)
        assert (plan["sums"]["nowhere"][0], plan["outdated"][0], plan["older"][0], plan["left"][0]) == (1, 1, 31, 0)
        assert [Path(f["path"]).name for f in k.get("/api/drives/lost/files", drive=drive)["files"]] == ["nobody.txt"]
        # Not into itself while it is still there
        assert k.ask("/api/recoveries/start", {"drive": drive, "target": repo.path("docs")})[0] == 400
        os.rename(repo.files, repo.files.with_name("gone"))
        id = k.post("/api/recoveries/start", {"drive": drive, "target": str(repo.files)})["id"]

        def mine():
            return next(p for p in k.get("/api/recoveries")["plans"] if p["id"] == id)

        done = until(mine, lambda p: p["state"] != "running", 90)
        assert (done["state"], done["error"], done["done"]) == ("done", None, done["pieces"])
        assert {p.relative_to(repo.files).as_posix(): p.read_bytes() for p in repo.files.rglob("*") if p.is_file()} == wanted
        k.post(f"/api/recoveries/{id}", {"do": "check"})
        found = until(mine, lambda p: p["checked"], 60)["checked"]["result"]
        assert (found["missing"]["some"], [Path(p).name for p in found["different"]["some"]]) == (["other/nobody.txt"], ["changed.txt"])


def test_a_drive_comes_back_from_two_repositories(box):
    """One goes on after the other by itself, and the newer file wins although the older backup lies inside the newer one."""
    one, two = box.repository("one"), box.repository("two")
    two.files = one.files
    one.write("docs/work/plan.txt", "first version, the older backup has it")
    for i in range(40):
        one.write(f"docs/work/clip {i}.mp4", b"v" * 500 + str(i).encode())
    two.back_up("docs/work")
    time.sleep(2.2)             # kopia knows when a snapshot began, to the second
    one.write("docs/work/plan.txt", "second version, the newer backup has it")
    one.write("docs/large.bin", os.urandom(3_000_000))
    one.kopia("policy", "set", "--global", "--add-ignore", "*.mp4")
    one.back_up("docs")
    wanted = {p.relative_to(one.files).as_posix(): p.read_bytes() for p in one.files.rglob("*") if p.is_file()}
    with box.kopialens(one, two, disk_paths=[{"path": str(one.files)}]) as k:
        k.index("1")
        k.index("2")
        drive = set_up(k)[0]["id"]
        os.rename(one.files, one.files.with_name("gone"))
        id = k.post("/api/recoveries/start", {"drive": drive, "target": str(one.files)})["id"]
        seen = set()

        def mine():
            plan = next(p for p in k.get("/api/recoveries")["plans"] if p["id"] == id)
            seen.add(plan["state"])
            return plan

        done = until(mine, lambda p: p["state"] in ("done", "failed"), 60)
        assert (done["state"], done["error"], done["done"], done["not_restored"]) == ("done", None, done["pieces"], 0)
        assert len(done["repos"]) == 2 and "stopped" not in seen
    assert {p.relative_to(one.files).as_posix(): p.read_bytes() for p in one.files.rglob("*") if p.is_file()} == wanted


def test_a_damaged_list_is_made_again(box):
    repo, second = box.usual(), box.root / "second drive"
    second.mkdir()
    (second / "one.txt").write_text("1")
    install = box.kopialens(repo, disk_paths=[{"path": str(repo.files)}, {"path": str(second)}])
    with install as k:
        k.index()
        drive = next(d["id"] for d in set_up(k) if d["path"] == str(repo.files))
        before = rows(k, repo.files)
    table = max((install.data / "drives" / drive / "trees").rglob("files.parquet"), key=lambda p: p.stat().st_size)
    table.write_bytes(table.read_bytes()[:table.stat().st_size // 2])
    with install as k:
        states = {d["path"]: d["state"] for d in k.get("/api/excluded/drives")["drives"]}
        assert states[str(second)] == "counted", "the other drive isn't touched by it"
        until(lambda: k.ask("/api/excluded/list", path=str(repo.files))[0] == 200 and not k.get("/api/drives")["work"], seconds=60, every=0.2)
        assert rows(k, repo.files) == before
        assert until(lambda: [a for a in k.alerts() if "was damaged" in a["title"]]), "people are told"
