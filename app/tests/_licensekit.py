"""Where LicenseKit's own source is, for the tests that compare with it or use its public test licence.

KOPIALENS_LICENSEKIT_DIR names the folder, in the environment or in the git-ignored ``.env.dev``. Without
it, two levels above the checkout is tried; the tests skip when it isn't there.
"""

from __future__ import annotations

import os
from pathlib import Path

_ROOT = Path(__file__).resolve().parents[2]


def licensekit_folder() -> Path:
    named = os.environ.get("KOPIALENS_LICENSEKIT_DIR", "")
    settings = _ROOT / ".env.dev"
    if not named and settings.is_file():
        for line in settings.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            if key.strip() == "KOPIALENS_LICENSEKIT_DIR":
                named = value.strip().strip('"')
    return Path(named) if named else Path(os.path.abspath(_ROOT / ".." / ".." / "LicenseKit"))
