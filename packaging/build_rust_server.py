"""Build the Rust server (backend/) and lay out the folder an install ships (Windows, Linux, macOS).

    python packaging/build_rust_server.py [--quick]     --quick: for trying it out, less optimised

Output: <OUT_DIR>/kopialens.dist/, the same place and program name as build_server.py uses for the Python server:

    kopialens-server(.exe)    the server, the index worker, the disk scanner, and the command line
    ui/  docs/  static/       what it serves
    devnotes/                 the Notes widget, when its sources are there (packaging/notes_bundle.py)
    VERSION  COMMIT           for whoever looks into the folder; the program has both compiled in

packaging/release.py runs this instead of build_server.py when KOPIALENS_SERVER=rust, and adds kopia and the notices.
Needs Rust, and Node.js for the UI.
"""
import argparse
import os
import re
import runpy
import shutil
import subprocess
import sys
import time

KL_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [KL_ROOT, os.path.join(KL_ROOT, "packaging")]
import appversion  # noqa: E402
import build_server  # noqa: E402
import build_ui  # noqa: E402

OUT_DIR = build_server.OUT_DIR
DIST = os.path.join(OUT_DIR, "kopialens.dist")
TARGET = os.environ.get("KOPIALENS_BUILD_TARGET") or os.path.join(OUT_DIR, "server-target")
# Pictures the page asks for by name, from the old page's folder.
PICTURES = ("vendor/icons/material", "vendor/icons/fluent-emoji", "logos/tray")


def revoked() -> str:
    """The licence ids `release.py banned` keeps in app/licensing/keys.py. The keys there and in the Rust code must be the same."""
    here = runpy.run_path(os.path.join(KL_ROOT, "app", "licensing", "keys.py"))
    with open(os.path.join(KL_ROOT, "backend", "server", "src", "licence.rs"), encoding="utf-8") as fh:
        theirs = dict(re.findall(r'\("(\w+)", "(k4\.public\.[\w-]+)"\)', fh.read()))
    if theirs != here["PUBLIC_KEYS"]:
        sys.exit("the licence keys in backend/server/src/licence.rs differ from app/licensing/keys.py")
    return ",".join(sorted(here["BANNED_IDS"]))


def c_flags() -> str:
    """Windows: C libraries put the path of their source files into the program. The compiler leaves the folder out when it is
    named as it was called with, which can be the short form. Elsewhere the libraries see to it themselves."""
    import ctypes
    home = os.environ.get("CARGO_HOME") or os.path.join(os.path.expanduser("~"), ".cargo")
    room = ctypes.create_unicode_buffer(1024)
    ctypes.windll.kernel32.GetShortPathNameW(home, room, len(room))
    return " ".join([os.environ.get("CFLAGS", ""), *(f"/d1trimfile:{p}\\" for p in dict.fromkeys((home, room.value)) if p and " " not in p)]).strip()


def compile_server(profile: str) -> str:
    """The compiled program. Windows: with the C runtime inside, since a fresh Windows has none. The builder's own folders
    don't stand in it, as in release.py."""
    flags = ["-C", "target-feature=+crt-static"] if build_server.WINDOWS else []
    flags += [f"--remap-path-prefix={os.path.expanduser('~')}=~", f"--remap-path-prefix={KL_ROOT}=."]
    env = {**os.environ, "CARGO_TARGET_DIR": TARGET, "KOPIALENS_BUILD_VERSION": appversion.version(), "KOPIALENS_COMMIT": appversion.commit() or "",
           "KOPIALENS_REVOKED": revoked(), "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags)}
    if build_server.WINDOWS:
        env["CFLAGS"] = c_flags()
    command = ["cargo", "build", "--profile", profile, "--locked", "-p", "kopialens-server"]
    log = os.path.join(OUT_DIR, "build.log")
    began = time.time()
    with open(log, "w", encoding="utf-8") as out:
        code = subprocess.run(command, cwd=os.path.join(KL_ROOT, "backend"), env=env, stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL).returncode
    if code != 0:
        with open(log, encoding="utf-8", errors="replace") as said:
            sys.exit(f"cargo ended with {code}, log: {log}\n" + "".join(said.readlines()[-40:]))
    print(f"compiled in {time.time() - began:.0f} s")
    return os.path.join(TARGET, profile, build_server.SERVER_EXE)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--quick", action="store_true", help="the quick build profile")
    args = ap.parse_args()
    ui = build_ui.ensure()
    os.makedirs(OUT_DIR, exist_ok=True)
    appversion.stamp()
    program = compile_server("quick" if args.quick else "ship")
    shutil.rmtree(DIST, ignore_errors=True)   # our own output from an earlier run
    os.makedirs(DIST)
    shutil.copy2(program, DIST)
    shutil.copytree(ui, os.path.join(DIST, "ui"), ignore=shutil.ignore_patterns(".built-from", "*.map"))
    for pictures in PICTURES:
        shutil.copytree(os.path.join(KL_ROOT, "frontend", pictures), os.path.join(DIST, "static", pictures))
    shutil.copytree(build_server.tracked("docs"), os.path.join(DIST, "docs"))
    notes = build_server.notes_folder()
    if notes:
        shutil.copytree(os.path.join(notes, "web"), os.path.join(DIST, "devnotes"))
    shutil.copy2(os.path.join(KL_ROOT, "VERSION"), DIST)
    if appversion.commit():
        with open(os.path.join(DIST, "COMMIT"), "w", encoding="utf-8", newline="\n") as fh:
            fh.write(f"{appversion.commit()}\n")
    exe = os.path.join(DIST, build_server.SERVER_EXE)
    said = subprocess.run([exe, "--version"], capture_output=True, text=True, timeout=30)
    if said.returncode != 0 or appversion.version() not in said.stdout:
        sys.exit(f"{exe} --version: {said.returncode} {said.stdout} {said.stderr}")
    size = sum(os.path.getsize(os.path.join(at, f)) for at, _, files in os.walk(DIST) for f in files)
    print(f"{said.stdout.strip()} in {DIST}: {size / 1e6:.0f} MB, the program {os.path.getsize(exe) / 1e6:.0f} MB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
