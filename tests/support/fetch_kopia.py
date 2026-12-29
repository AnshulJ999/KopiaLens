"""Downloads kopia for a machine that has none: `python tests/support/fetch_kopia.py <version> <folder>`

The archive is checked against the checksums of kopia's release. The program ends up in the folder itself.
"""
from __future__ import annotations

import hashlib
import io
import platform
import sys
import tarfile
import urllib.request
import zipfile
from pathlib import Path


def main(version: str, folder: Path) -> None:
    arch = "arm64" if platform.machine().lower() in ("arm64", "aarch64") else "x64"
    name = f"kopia-{version}-" + {"win32": "windows-x64.zip", "darwin": f"macOS-{arch}.tar.gz"}.get(sys.platform, f"linux-{arch}.tar.gz")

    def get(file: str) -> bytes:
        with urllib.request.urlopen(f"https://github.com/kopia/kopia/releases/download/v{version}/{file}", timeout=120) as r:
            return r.read()

    packed = get(name)
    wanted = next(line.split()[0] for line in get("checksums.txt").decode().splitlines() if line.endswith(name))
    if hashlib.sha256(packed).hexdigest() != wanted:
        raise SystemExit(f"{name} isn't what kopia released.")
    folder.mkdir(parents=True, exist_ok=True)
    if name.endswith(".zip"):
        with zipfile.ZipFile(io.BytesIO(packed)) as z:
            member = next(n for n in z.namelist() if n.endswith("/kopia.exe"))
            (folder / "kopia.exe").write_bytes(z.read(member))
    else:
        with tarfile.open(fileobj=io.BytesIO(packed)) as t:
            member = next(m for m in t.getmembers() if m.isfile() and m.name.endswith("/kopia"))
            (folder / "kopia").write_bytes(t.extractfile(member).read())
        (folder / "kopia").chmod(0o755)


if __name__ == "__main__":
    main(sys.argv[1], Path(sys.argv[2]))
