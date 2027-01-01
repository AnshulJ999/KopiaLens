"""Where this computer's user keeps their own files: Documents, Pictures and the like, which can have
been moved to another drive or into a cloud folder."""

from __future__ import annotations

import os
import re
import sys

_WINDOWS = {
    "documents": "FDD39AD0-238F-46AF-ADB4-6C85480369C7", "pictures": "33E28130-4E1E-4676-835A-98395C3BC3BB",
    "desktop": "B4BFCC3A-DB2C-424C-B029-7FE99A87C641", "music": "4BD8D571-6D19-48D3-BE97-422220080E43",
    "videos": "18989B1D-99B5-455B-841C-AB7C74E4DDFC", "saves": "4C5C32FF-BB9D-43B0-B5B4-2D72E54EAAA4",
    "downloads": "374DE290-123F-4565-9164-39C4925E467B", "apps": "3EB685DB-65F9-4CF6-A03A-E3EF65729F3D",
}
_MAC = {"documents": "Documents", "pictures": "Pictures", "desktop": "Desktop", "music": "Music", "videos": "Movies",
        "downloads": "Downloads", "apps": "Library/Application Support"}
_LINUX = {"documents": "Documents", "pictures": "Pictures", "desktop": "Desktop", "music": "Music", "videos": "Videos",
          "downloads": "Downloads", "apps": ".config"}


def _known_folder(guid: str) -> str | None:
    import ctypes
    from uuid import UUID
    shell, ole = ctypes.windll.shell32, ctypes.windll.ole32
    found = ctypes.c_wchar_p()
    name = (ctypes.c_byte * 16).from_buffer_copy(UUID(guid).bytes_le)
    try:
        if shell.SHGetKnownFolderPath(ctypes.byref(name), 0, None, ctypes.byref(found)) != 0:
            return None
        return found.value
    finally:
        ole.CoTaskMemFree(found)


def _xdg(home: str) -> dict[str, str]:
    """What the desktop calls the folders on Linux, in the user's language."""
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.join(home, ".config")
    try:
        with open(os.path.join(base, "user-dirs.dirs"), encoding="utf-8") as fh:
            text = fh.read()
    except OSError:
        return {}
    return {key.lower(): path.replace("$HOME", home) for key, path in re.findall(r'^XDG_(\w+)_DIR="([^"]+)"', text, re.MULTILINE)}


def user_folders() -> dict:
    """The user's own folders that exist: {home, folders: [{id, path}]}. In a container there are none,
    since its home isn't anyone's."""
    from . import host
    if host.in_docker():
        return {"home": "", "folders": []}
    home = os.path.expanduser("~")
    if sys.platform == "win32":
        paths = {name: _known_folder(guid) for name, guid in _WINDOWS.items()}
    elif sys.platform == "darwin":
        paths = {name: os.path.join(home, part) for name, part in _MAC.items()}
    else:
        paths = {name: os.path.join(home, part) for name, part in _LINUX.items()}
        paths.update((name, path) for name, path in _xdg(home).items() if name in paths)
    folders = [{"id": name, "path": path.rstrip("\\/")} for name, path in paths.items() if path and os.path.isdir(path) and path.rstrip("\\/") != home]
    return {"home": home if os.path.isdir(home) else "", "folders": folders}
