"""The frontend's types follow the backend (app/api/answers.py). The browser suite compares real answers
with their shapes; here is what it cannot see."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import pytest

from app.api.shapes.settings import BackblazeSettings, KopiaLensSettings, Settings
from app.settings import DEFAULT_SETTINGS

ROOT = Path(__file__).resolve().parents[2]


def test_every_setting_is_described():
    """A settings file may hold unknown keys, so an undescribed setting passes every other check."""
    for shape, defaults in ((Settings, DEFAULT_SETTINGS), (KopiaLensSettings, DEFAULT_SETTINGS["kopialens"]),
                            (BackblazeSettings, DEFAULT_SETTINGS["backblaze"])):
        missing = defaults.keys() - shape.__annotations__.keys()
        assert not missing, f"describe in app/api/shapes/settings.py {shape.__name__}: {sorted(missing)}"


def test_the_generated_types_match_the_routes():
    if not (ROOT / "packaging" / "api-types" / "node_modules").is_dir():
        pytest.skip("the type generator is not installed (npm ci in packaging/api-types)")
    done = subprocess.run([sys.executable, str(ROOT / "packaging" / "api_types.py"), "--check"], cwd=ROOT,
                          capture_output=True, text=True, timeout=120)
    assert done.returncode == 0, (done.stdout + done.stderr)[-800:]
