#!/usr/bin/env python3
"""Assemble the M1-02 baseline summary (desensitized) from a run directory.

Reads run-manifest.json, motion-check.json and png-compare.json written by the
collector/analysis scripts, and emits a desensitized metrics JSON plus a
human-readable summary. Absolute local paths are replaced by repo-relative
paths; digests and numeric metrics are kept.

Usage:
    python3 tests/baseline/py/summarize.py --run-dir work/studio-runs/<run-id> \
        [--out-dir DIR]
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path
from typing import Any


def load_json(path: Path) -> dict[str, Any]:
    if not path.is_file():
        return {}
    return json.loads(path.read_text(encoding="utf-8"))


def rel(path_str: str, repo: Path) -> str:
    if not path_str:
        return path_str
    p = Path(path_str)
    try:
        return str(p.relative_to(repo))
    except ValueError:
        return p.name


def build_summary(run_dir: Path, repo: Path) -> dict[str, Any]:
    manifest = load_json(run_dir / "run-manifest.json")
    motion = load_json(run_dir / "motion-check.json")
    compare = load_json(run_dir / "png-compare.json")
    blocked = load_json(run_dir / "blocked.json")

    env = manifest.get("environment") or blocked.get("probe", {})
    project = manifest.get("project", {})
    cases = manifest.get("cases", [])

    case_rows = []
    for c in cases:
        case_rows.append({
            "tag": c.get("tag"),
            "action": c.get("action"),
            "frame": c.get("frame"),
            "fps": c.get("fps"),
            "speed": round(c.get("speed", 0), 4),
            "x": round(c.get("x", 0), 4),
            "y": round(c.get("y", 0), 4),
            "z": round(c.get("z", 0), 4),
            "physics_ticks": c.get("physics", {}).get("ticks"),
            "contact_steps": c.get("contact", {}).get("steps"),
            "cloth_count": c.get("physics", {}).get("count"),
            "finite": c.get("finite"),
            "face": c.get("face"),
            "body": c.get("body"),
            "display": c.get("display"),
            "bones": c.get("bones"),
        })

    status = manifest.get("status", "blocked" if blocked else "unknown")
    summary: dict[str, Any] = {
        "task": "M1-02 original baseline summary",
        "status": status,
        "collectedAt": manifest.get("collectedAt"),
        "environment": {
            "platform": env.get("node", {}).get("platform"),
            "arch": env.get("node", {}).get("arch"),
            "node": env.get("node", {}).get("version"),
            "python": env.get("python", {}).get("version"),
            "browser": manifest.get("browser"),
            "gpu": (cases[0].get("gpu") if cases else None),
        },
        "project": {
            "path": rel(project.get("path", ""), repo),
            "bytes": project.get("bytes"),
            "sha256": project.get("sha256"),
        },
        "viewport": manifest.get("viewport"),
        "milestones": manifest.get("milestones"),
        "cases": case_rows,
        "events": manifest.get("events"),
        "repeats": [
            {
                "camera": r.get("camera"),
                "image": rel(r.get("image", {}).get("path", ""), repo),
                "sha256": r.get("image", {}).get("sha256"),
            }
            for r in manifest.get("repeats", [])
        ],
        "imageComparison": compare,
        "motionCheck": (
            {"pass": None, "checks": [], "note": "not run: original run blocked in this environment"}
            if status == "blocked"
            else {"pass": motion.get("pass"), "checks": motion.get("checks", [])}
        ),
        "checks": manifest.get("checks"),
        "blockers": blocked.get("blockers", []),
        "provenance": (
            "Live fields above were captured by this run. Committed output/ images "
            "and qa.json are historical release data and are not this-run measurements."
        ),
    }
    return summary


def render_text(summary: dict[str, Any]) -> str:
    lines = ["M1-02 baseline summary", "=" * 60]
    lines.append(f"status: {summary['status']}")
    env = summary["environment"]
    lines.append(f"environment: {env['platform']}/{env['arch']} node={env['node']} "
                 f"python={env['python']} browser={env['browser']}")
    lines.append(f"gpu: {env['gpu']}")
    proj = summary["project"]
    lines.append(f"project: {proj['path']} bytes={proj['bytes']} sha256={proj['sha256']}")
    if summary.get("viewport"):
        lines.append(f"viewport: {summary['viewport']['width']}x{summary['viewport']['height']}")

    if summary["cases"]:
        lines.append("")
        lines.append("motion cases:")
        for c in summary["cases"]:
            lines.append(f"  - {c['tag']}: action={c['action']} fps={c['fps']} "
                         f"speed={c['speed']} y={c['y']} z={c['z']} "
                         f"ticks={c['physics_ticks']} contactSteps={c['contact_steps']} "
                         f"cloth={c['cloth_count']} finite={c['finite']} face={c['face']}")

    if summary.get("events"):
        ev = summary["events"]
        lines.append(f"events: peakHeight={ev.get('peakHeight')} land={ev.get('land')} "
                     f"airFrame={bool(ev.get('airFrame'))}")

    mc = summary.get("motionCheck", {})
    if mc:
        lines.append("")
        if mc.get("pass") is None:
            lines.append(f"motion check: NOT RUN ({mc.get('note', '')})")
        else:
            lines.append(f"motion check: {'PASS' if mc.get('pass') else 'FAIL'}")
        for ch in mc.get("checks", []):
            lines.append(f"  - {'PASS' if ch['pass'] else 'FAIL'} {ch['name']}: {ch['detail']}")

    comp = summary.get("imageComparison")
    if comp and not comp.get("size_mismatch"):
        lines.append("")
        lines.append(f"image comparison: meanAbs={comp['mean_abs_diff_overall']} "
                     f"maxAbs={comp['max_abs_diff_overall']} "
                     f"changedRatio={comp['changed_pixel_ratio']} bbox={comp['changed_bbox']}")

    if summary.get("blockers"):
        lines.append("")
        lines.append("blockers:")
        for b in summary["blockers"]:
            lines.append(f"  - [{b['code']}] {b['detail']}")

    lines.append("")
    lines.append(summary["provenance"])
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--run-dir", type=Path, required=True)
    ap.add_argument("--out-dir", type=Path, default=None)
    ap.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[3])
    args = ap.parse_args()

    out_dir = args.out_dir or args.run_dir
    out_dir.mkdir(parents=True, exist_ok=True)
    summary = build_summary(args.run_dir, args.repo)
    (out_dir / "baseline-summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    (out_dir / "baseline-summary.txt").write_text(render_text(summary), encoding="utf-8")
    print(render_text(summary).strip())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
