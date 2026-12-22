#!/usr/bin/env python3
"""Build the distributable Blender add-on zip.

Usage:
    python3 integrations/blender-addon/scripts/build_addon.py

Output (git-ignored):
    integrations/blender-addon/dist/ai3d-studio-blender-addon-<version>.zip

The archive contains a single top-level add-on folder ready for Blender's
"Install from Disk…". Tests and the build script itself are not shipped.
"""

from __future__ import annotations

import re
import shutil
import sys
import tempfile
import zipfile
from pathlib import Path

ADDON_ROOT = Path(__file__).resolve().parents[1]
PKG_DIR = ADDON_ROOT / "studio_addon"
DIST_DIR = ADDON_ROOT / "dist"

SHIP_FILES = ("LICENSE", "README.md", "blender_manifest.toml")


def read_version() -> str:
    manifest = ADDON_ROOT / "blender_manifest.toml"
    match = re.search(r'^version\s*=\s*"([^"]+)"', manifest.read_text(encoding="utf-8"), re.M)
    if match:
        return match.group(1)
    init = PKG_DIR / "__init__.py"
    match = re.search(r'"version"\s*:\s*\((\d+),\s*(\d+),\s*(\d+)\)', init.read_text(encoding="utf-8"))
    if match:
        return ".".join(match.group(i) for i in range(1, 4))
    return "0.0.0"


def main() -> int:
    version = read_version()
    pkg_folder = f"ai3d_studio_bridge-{version}"
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    archive = DIST_DIR / f"ai3d-studio-blender-addon-{version}.zip"

    with tempfile.TemporaryDirectory() as tmp:
        stage = Path(tmp) / pkg_folder
        stage.mkdir(parents=True)
        for py in PKG_DIR.glob("*.py"):
            shutil.copy2(py, stage / py.name)
        for name in SHIP_FILES:
            src = ADDON_ROOT / name
            if src.is_file():
                shutil.copy2(src, stage / name)
        if archive.exists():
            archive.unlink()
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zf:
            for path in sorted(stage.rglob("*")):
                if path.is_file():
                    zf.write(path, path.relative_to(Path(tmp)))

    print(f"Built: {archive}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
