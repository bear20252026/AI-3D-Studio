#!/usr/bin/env python3
"""M1-02 baseline static check (read-only against the repository).

This script performs only checks that do NOT require launching the original
Humanoit game. It reads the committed original project ``.humanoit`` archive,
the historical ``qa.json`` release record, and the published PNGs listed in
``SHA256SUMS.txt``.

Provenance rules (see REPORT.md):
  * ``this_run_static``  - values actually measured by this script just now.
  * ``historical_release`` - values recorded in committed release artifacts
    (qa.json / summary.json / diagnose.json). They are NOT re-measured here and
    must not be presented as this-run live measurements.

Usage:
    python3 tests/baseline/py/static_check.py \
        [--repo PATH] [--out-json PATH] [--out-text PATH]

Defaults: repo = two parents above this file; outputs go to
``tests/baseline/evidence/static-check.json`` and ``static-check.txt``.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path
from typing import Any

A4_EXPECT = {
    "render_style": "anime",
    "anime_face": True,
    "layers": 24,
    "extra_bones": 71,
    "body_vertices": 54412,
    "display_attachment_vertices": 225638,
    "cloth_control_points": 3290,
}

# Fields of qa.json that are runtime-only and cannot be confirmed from the
# committed .humanoit archive (Epic base body / runtime subdivision live in
# local authorized assets that are absent in this environment).
RUNTIME_ONLY_FIELDS = {
    "extra_bones",
    "body_vertices",
    "display_attachment_vertices",
    "cloth_control_points",
}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for block in iter(lambda: fh.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def probe_environment() -> dict[str, Any]:
    """Record the real environment facts observed in this run."""
    env: dict[str, Any] = {
        "platform": platform.platform(),
        "machine": platform.machine(),
        "python": sys.version.split()[0],
        "node": None,
        "node_path": shutil.which("node"),
        "browser_binaries": {
            "chromium": shutil.which("chromium") or shutil.which("chromium-browser"),
            "google_chrome": shutil.which("google-chrome"),
            "msedge": shutil.which("msedge"),
        },
        "packages": {},
        "gpu": {},
    }
    node = env["node_path"]
    if node:
        try:
            env["node"] = subprocess.run(
                [node, "--version"], capture_output=True, text=True, check=True
            ).stdout.strip().lstrip("v")
        except (OSError, subprocess.SubprocessError) as exc:
            env["node"] = f"probe failed: {exc}"

    # Python optional deps
    for mod in ("numpy", "PIL"):
        try:
            mod_obj = __import__(mod)
            env["packages"][mod] = getattr(mod_obj, "__version__", "unknown")
        except ImportError:
            env["packages"][mod] = "missing"

    # GPU / software renderer probes that are cheap and read-only
    env["gpu"]["lspci"] = shutil.which("lspci")
    env["gpu"]["glxinfo"] = shutil.which("glxinfo")
    home = Path(os.path.expanduser("~"))
    env["local_humanoit_dir"] = str(home / "Humanoit")
    env["local_humanoit_exists"] = (home / "Humanoit").is_dir()
    env["env_vars"] = {
        "HUMANOIT_PACKAGES_ROOT": os.environ.get("HUMANOIT_PACKAGES_ROOT"),
        "HUMANOIT_EPIC_ROOT": os.environ.get("HUMANOIT_EPIC_ROOT"),
    }
    return env


def check_project(repo: Path) -> dict[str, Any]:
    proj = repo / "output" / "Lilia-Contact.humanoit"
    result: dict[str, Any] = {
        "path": str(proj.relative_to(repo)),
        "exists": proj.is_file(),
        "provenance": "this_run_static",
    }
    if not proj.is_file():
        result["blocked"] = "project file missing"
        return result

    data = proj.read_bytes()
    result["bytes"] = len(data)
    result["sha256"] = hashlib.sha256(data).hexdigest()

    with zipfile.ZipFile(proj) as zf:
        names = zf.namelist()
        result["zip_entries"] = len(names)
        result["assets"] = [n for n in names if n.startswith("assets/")]
        project = json.loads(zf.read("project.json"))
        wardrobe = json.loads(zf.read("wardrobe.json"))

    look = project.get("look", {})
    items = wardrobe.get("items", [])
    result["project_json"] = {
        "version": project.get("version"),
        "engine": project.get("engine"),
        "preset": project.get("preset"),
        "name": project.get("name"),
        "renderStyle": look.get("renderStyle"),
        "animeFace": look.get("animeFace"),
        "shade": look.get("shade"),
        "light": look.get("light"),
    }

    raw_positions = 0
    raw_indices = 0
    parts_total = 0
    per_item = []
    for item in items:
        geom = item.get("geometry")
        if not geom:
            per_item.append({"type": item.get("type"), "name": item.get("name"),
                             "visible": item.get("visible"), "parts": 0,
                             "raw_vertices": 0, "note": "no geometry in archive"})
            continue
        verts = 0
        for part in geom.get("parts", []):
            pos = part.get("positions") or part.get("positions") or []
            verts += len(pos) // 3
            raw_indices += len(part.get("indices", []))
        parts_total += len(geom.get("parts", []))
        raw_positions += verts
        per_item.append({"type": item.get("type"), "name": item.get("name"),
                         "visible": item.get("visible"), "parts": len(geom.get("parts", [])),
                         "raw_vertices": verts})

    result["wardrobe"] = {
        "items": len(items),
        "visible": sum(1 for i in items if i.get("visible")),
        "hidden": sum(1 for i in items if not i.get("visible")),
        "parts_total": parts_total,
        "raw_archive_positions": raw_positions,
        "raw_archive_indices": raw_indices,
        "items_detail": per_item,
    }
    result["reference_images"] = len(result["assets"])

    # A4 expectations: split statically-checkable vs runtime-only.
    checks: dict[str, Any] = {}
    static_map = {
        "render_style": result["project_json"]["renderStyle"],
        "anime_face": result["project_json"]["animeFace"],
        "layers": result["wardrobe"]["items"],
    }
    for key, expect in A4_EXPECT.items():
        entry: dict[str, Any] = {"expected": expect}
        if key in RUNTIME_ONLY_FIELDS:
            entry["status"] = "runtime_only"
            entry["note"] = "cannot be read from the committed archive; confirm on a live original run"
        else:
            entry["observed"] = static_map.get(key)
            entry["status"] = "match" if static_map.get(key) == expect else "mismatch"
        checks[key] = entry
    result["a4_expectations"] = checks
    return result


def check_qa_json(repo: Path) -> dict[str, Any]:
    qa_path = repo / "output" / "Garden-check" / "qa.json"
    result: dict[str, Any] = {"path": str(qa_path.relative_to(repo)),
                              "exists": qa_path.is_file(),
                              "provenance": "historical_release"}
    if not qa_path.is_file():
        result["blocked"] = "qa.json missing"
        return result
    qa = json.loads(qa_path.read_text())
    cases = qa.get("cases", [])
    result["case_count"] = len(cases)
    result["tags"] = [c.get("tag") for c in cases]
    result["pass"] = qa.get("pass")
    result["errors"] = qa.get("errors")

    def vals(field: str) -> list[Any]:
        return [c.get(field) for c in cases if field in c]

    result["summary"] = {
        "fps_min": min(vals("fps"), default=None),
        "fps_max": max(vals("fps"), default=None),
        "body_vertices": sorted(set(vals("body"))),
        "display_vertices": sorted(set(vals("display"))),
        "extra_bones": sorted(set(vals("bones"))),
        "cloth_control_points": sorted(set(c.get("physics", {}).get("count") for c in cases)),
        "all_finite": all(c.get("finite") for c in cases),
        "all_face": all(c.get("face") for c in cases),
        "items_per_case": sorted(set(vals("items"))),
    }
    # A4 expectation cross-check against the historical release record.
    result["a4_crosscheck"] = {
        "extra_bones_match": A4_EXPECT["extra_bones"] in result["summary"]["extra_bones"],
        "body_vertices_match": A4_EXPECT["body_vertices"] in result["summary"]["body_vertices"],
        "display_vertices_match": A4_EXPECT["display_attachment_vertices"]
        in result["summary"]["display_vertices"],
        "cloth_control_points_match": A4_EXPECT["cloth_control_points"]
        in result["summary"]["cloth_control_points"],
    }
    result["note"] = ("These qa.json numbers were captured on the historical Windows "
                      "release run; this run did not re-run the original game.")
    return result


def check_published_images(repo: Path) -> dict[str, Any]:
    sums = repo / "SHA256SUMS.txt"
    result: dict[str, Any] = {"provenance": "this_run_static", "images": [], "mismatches": []}
    if not sums.is_file():
        result["blocked"] = "SHA256SUMS.txt missing"
        return result
    targets = ("output/Garden-check/", "output/Lilia-Contact-views/")
    try:
        from PIL import Image
        pil_ok = True
    except ImportError:
        pil_ok = False

    for line in sums.read_text().splitlines():
        if not line.strip():
            continue
        expected, name = line.split("  ", 1)
        if not name.startswith(targets) or not name.lower().endswith(".png"):
            continue
        path = repo / name
        entry: dict[str, Any] = {"path": name, "exists": path.is_file()}
        if path.is_file():
            entry["bytes"] = path.stat().st_size
            entry["sha256"] = sha256_file(path)
            entry["sha_match"] = entry["sha256"] == expected
            if pil_ok:
                with Image.open(path) as im:
                    entry["width"], entry["height"] = im.size
            else:
                entry["width"] = None
                entry["height"] = None
            if not entry["sha_match"]:
                result["mismatches"].append(name)
        result["images"].append(entry)
    result["count"] = len(result["images"])
    return result


def format_text(report: dict[str, Any]) -> str:
    lines: list[str] = []
    lines.append("M1-02 baseline static check")
    lines.append("=" * 60)
    env = report["environment"]
    lines.append(f"platform : {env['platform']} ({env['machine']})")
    lines.append(f"python   : {env['python']}")
    lines.append(f"node     : {env['node']} ({env['node_path']})")
    lines.append(f"packages : {env['packages']}")
    lines.append(f"local ~/Humanoit exists: {env['local_humanoit_exists']}")
    lines.append("")
    proj = report["project"]
    lines.append(f"project  : {proj['path']}")
    lines.append(f"bytes    : {proj.get('bytes')}")
    lines.append(f"sha256   : {proj.get('sha256')}")
    lines.append(f"zip entries: {proj.get('zip_entries')}  references: {proj.get('reference_images')}")
    pj = proj.get("project_json", {})
    lines.append(f"preset/renderStyle/animeFace/shade: "
                 f"{pj.get('preset')}/{pj.get('renderStyle')}/{pj.get('animeFace')}/{pj.get('shade')}")
    wd = proj.get("wardrobe", {})
    lines.append(f"wardrobe items: {wd.get('items')} (visible {wd.get('visible')}, hidden {wd.get('hidden')})")
    lines.append("")
    lines.append("A4 expectations (static check):")
    for key, entry in proj.get("a4_expectations", {}).items():
        lines.append(f"  - {key}: expected={entry['expected']} status={entry['status']}"
                     + (f" observed={entry.get('observed')}" if "observed" in entry else ""))
    lines.append("")
    qa = report["qa_json"]
    lines.append(f"qa.json (historical release): {qa.get('case_count')} cases, pass={qa.get('pass')}")
    if qa.get("summary"):
        s = qa["summary"]
        lines.append(f"  fps range: {s['fps_min']}..{s['fps_max']}  all_finite={s['all_finite']}")
        lines.append(f"  body={s['body_vertices']} display={s['display_vertices']} "
                     f"bones={s['extra_bones']} cloth={s['cloth_control_points']}")
    imgs = report["published_images"]
    lines.append("")
    lines.append(f"published images checked: {imgs.get('count')}, mismatches={len(imgs.get('mismatches', []))}")
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[3])
    ap.add_argument("--out-json", type=Path, default=None)
    ap.add_argument("--out-text", type=Path, default=None)
    args = ap.parse_args()

    repo = args.repo.resolve()
    evidence_dir = Path(__file__).resolve().parents[1] / "evidence"
    out_json = args.out_json or evidence_dir / "static-check.json"
    out_text = args.out_text or evidence_dir / "static-check.txt"

    report: dict[str, Any] = {
        "task": "M1-02 baseline static check",
        "provenance_legend": {
            "this_run_static": "measured by this script in the current run",
            "historical_release": "committed release artifact; not re-measured this run",
        },
        "environment": probe_environment(),
        "project": check_project(repo),
        "qa_json": check_qa_json(repo),
        "published_images": check_published_images(repo),
    }

    out_json.parent.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    out_text.write_text(format_text(report), encoding="utf-8")
    print(format_text(report).strip())
    print(f"\nJSON: {out_json}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
