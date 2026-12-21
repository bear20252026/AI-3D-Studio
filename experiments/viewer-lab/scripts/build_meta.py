#!/usr/bin/env python3
"""Collect build / dependency / license / artifact metadata for M1-11 viewers.

Writes evidence/build-meta.json. Read-only with respect to the source tree;
records binary sizes, resolved dependency count, license breakdown, and the
dev-build elapsed time parsed from the saved build log.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
from pathlib import Path

EXP_ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = EXP_ROOT / "evidence"


def cargo_metadata() -> dict:
    out = subprocess.run(["cargo", "metadata", "--format-version", "1"],
                         capture_output=True, text=True, check=True,
                         cwd=EXP_ROOT)
    return json.loads(out.stdout)


def dir_size(path: Path) -> int:
    total = 0
    for p in path.rglob("*"):
        if p.is_file():
            try:
                total += p.stat().st_size
            except OSError:
                pass
    return total


def main() -> None:
    meta = cargo_metadata()
    packages = meta["packages"]
    by_name = {p["name"]: p for p in packages}

    license_counts: dict[str, int] = {}
    for p in packages:
        lic = (p.get("license") or "UNKNOWN").strip() or "UNKNOWN"
        license_counts[lic] = license_counts.get(lic, 0) + 1

    members = [p for p in packages if p["name"] in ("eframe-viewer", "jian-viewer")]
    bins: dict[str, object] = {}
    for m in members:
        name = m["name"]
        dep_names = [d["name"] for d in m["dependencies"]]
        debug_bin = EXP_ROOT / "target" / "debug" / name
        release_bin = EXP_ROOT / "target" / "release" / name
        bins[name] = {
            "direct_dependencies": sorted(dep_names),
            "direct_dependency_count": len(dep_names),
            "debug_binary": {
                "path": str(debug_bin.relative_to(EXP_ROOT)),
                "exists": debug_bin.exists(),
                "size_bytes": debug_bin.stat().st_size if debug_bin.exists() else None,
            },
            "release_binary": {
                "path": str(release_bin.relative_to(EXP_ROOT)),
                "exists": release_bin.exists(),
                "size_bytes": release_bin.stat().st_size if release_bin.exists() else None,
            },
        }

    # Parse dev build elapsed from saved logs.
    build_times: dict[str, str | None] = {}
    for viewer, log in (("eframe", "build-eframe-dev.log"), ("jian", "build-jian-dev.log")):
        log_path = EVIDENCE / log
        elapsed = None
        if log_path.exists():
            txt = log_path.read_text(errors="replace")
            m = re.search(r"Finished .* in (.+)", txt)
            if m:
                elapsed = m.group(1).strip()
            if "EXIT=" in txt:
                elapsed = f"{elapsed} (exit line present)"
        build_times[viewer] = elapsed

    # Release build elapsed (only eframe release was built in this environment).
    release_times: dict[str, str | None] = {}
    release_log = EVIDENCE / "build-eframe-release.log"
    if release_log.exists():
        txt = release_log.read_text(errors="replace")
        m = re.search(r"Finished .* in (.+)", txt)
        release_times["eframe"] = m.group(1).strip() if m else None
    release_times["jian"] = None

    target_dir = EXP_ROOT / "target"
    report = {
        "workspace_members": [m["name"] for m in members],
        "resolved_package_count": len(packages),
        "license_breakdown": dict(sorted(license_counts.items())),
        "target_dir_size_bytes": dir_size(target_dir) if target_dir.exists() else 0,
        "build_dev_elapsed": build_times,
        "build_release_elapsed": release_times,
        "note": (
            "Dev (unoptimized + debuginfo) build elapsed. Release timing here is "
            "incremental (deps were cached from a prior interrupted run); a clean "
            "release wall-clock was not measured. Only the eframe release binary was "
            "built; jian release was not built in this environment. Offline window "
            "overhead experiment; not runtime framerate evidence."
        ),
        "bins": bins,
    }
    (EVIDENCE / "build-meta.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
