"""Make the file behind "Try with sample data": an invented repository, already indexed.

    python packaging/sample_data.py --server <kopialens-server> --out <file.zip> [--files 50000]

The repository comes from the generator in ``app/core/sampledata.py``, and the server makes its index. The file is
published once, on kopialens.com under /downloads, with a number in its name; its address and its SHA-256 stand in
``backend/server/src/sample.rs``. It has to be made again only when the format of the index changes: the server refuses one of
another format. The new one gets the next number, and the old one stays for the versions that ask for it.
"""
import argparse
import datetime as dt
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
# The generator's task history names this computer's folders, and isn't part of the file
NOT_PACKED = {"audit.jsonl", "engine_tasks.jsonl", "jobs_history.jsonl"}


def generate(folder: Path, files: int) -> None:
    """The generator runs in a process of its own, with an empty data folder, so that nothing of this computer gets in."""
    code = ("import json, sys; from app.core import sampledata; "
            "made = sampledata.build(sys.argv[1], files=int(sys.argv[2]), backblaze=False); "
            "print(json.dumps({k: made.get(k) for k in ('files', 'snapshots', 'warnings', 'errors')}))")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as empty:
        env = {k: v for k, v in os.environ.items() if not k.startswith("KOPIALENS_")}
        env.update(KOPIALENS_DATA_DIR=empty, KOPIALENS_KEYCHAIN="off", PYTHONIOENCODING="utf-8")
        done = subprocess.run([sys.executable, "-c", code, str(folder), str(files)], cwd=ROOT, env=env, capture_output=True, text=True, encoding="utf-8", creationflags=NO_WINDOW)
    if done.returncode:
        raise SystemExit(f"the sample couldn't be generated:\n{done.stderr[-2000:]}")
    said = json.loads(done.stdout.strip().splitlines()[-1])
    found = said["warnings"] or {}
    if said["errors"] or found.get("unknown_words") or found.get("screens") or set(found.get("files", [])) - NOT_PACKED:
        raise SystemExit(f"names of this computer, or errors, in the sample: {said}")
    print(f"generated: {said['files']} files, {said['snapshots']} snapshots", flush=True)


def index(folder: Path, server: Path) -> Path:
    """The server takes over the generator's index at its start, as it does after an update."""
    made = folder / "engine" / "repo1"
    env = {k: v for k, v in os.environ.items() if not k.startswith("KOPIALENS_")}
    env.update(KOPIALENS_DATA_DIR=str(folder), KOPIALENS_PORT="18977", KOPIALENS_TRAY_PORT="18978", KOPIALENS_KEYCHAIN="off", KOPIALENS_NO_UPDATE_CHECK="1", KOPIALENS_NO_USAGE_STATS="1")
    run = subprocess.Popen([str(server)], cwd=ROOT, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=NO_WINDOW)
    try:
        for _ in range(600):
            if (made / "manifest.json").is_file():
                return made
            if run.poll() is not None:
                break
            time.sleep(0.1)
    finally:
        run.kill()
        run.wait()
    raise SystemExit("the server made no index of the sample")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--server", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--files", type=int, default=50_000)
    a = ap.parse_args()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temporary:
        folder = Path(temporary) / "sample"
        generate(folder, a.files)
        made = index(folder, a.server.resolve())
        manifest = json.loads((made / "manifest.json").read_text(encoding="utf-8"))
        record = json.loads((folder / "repos.json").read_text(encoding="utf-8"))["repos"][0]
        about = {
            "format": manifest["format"],
            "made": dt.datetime.fromisoformat(json.loads((folder / "demo.json").read_text(encoding="utf-8"))["created_at"]).timestamp(),
            "record": {"name": "Sample data", "short_name": "Sample", "kind": "kopia", **{k: record[k] for k in ("unique_id", "storage", "capacity")}},
        }
        a.out.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(a.out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as out:
            out.writestr("sample.json", json.dumps(about, indent=1))
            out.write(folder / "demo_replies_repo1.json", "replies.json")
            out.write(made / "manifest.json", "index/manifest.json")
            for file in sorted(name for names in manifest["tables"].values() for name in names):
                out.write(made / file, f"index/{file}")
    content = a.out.read_bytes()
    print(f"{a.out}: {len(content) / 1e6:.1f} MB, index format {about['format']}\nSHA-256 {hashlib.sha256(content).hexdigest()}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
