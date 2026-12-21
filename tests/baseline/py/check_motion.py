#!/usr/bin/env python3
"""Motion and physical-evidence validation for the M1-02 baseline.

Validates the A2-style evidence recorded by tests/baseline/node/collect.mjs:
walk/run horizontal displacement, jump rise and landing, cloth ticks and
contact steps advancing between observations, finite values everywhere, and an
airborne frame plus a landing record.

Usage:
    python3 tests/baseline/py/check_motion.py --run-manifest run-manifest.json
    python3 tests/baseline/py/check_motion.py --cases-dir cases/ [--out motion-check.json]

Exit codes: 0 all checks passed; 4 one or more checks failed; 1 unexpected error.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

# A4 / A2 reference counts (docs/M1-RUST.md A4).
EXPECT_BONES = 71
EXPECT_ITEMS = 24
EXPECT_BODY = 54412
EXPECT_CLOTH = 3290


def load_cases(args: argparse.Namespace) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    if args.run_manifest:
        manifest = json.loads(args.run_manifest.read_text(encoding="utf-8"))
        return manifest.get("cases", []), manifest
    cases = []
    for name in ("idle", "walk", "run", "jump", "land"):
        f = args.cases_dir / f"{name}.json"
        if f.is_file():
            cases.append(json.loads(f.read_text(encoding="utf-8")))
    return cases, {}


def by_tag(cases: list[dict[str, Any]], tag: str) -> dict[str, Any] | None:
    for c in cases:
        if c.get("tag") == tag:
            return c
    return None


def check(cases: list[dict[str, Any]], manifest: dict[str, Any]) -> dict[str, Any]:
    checks: list[dict[str, Any]] = []

    def add(name: bool, detail: str) -> None:
        checks.append({"name": name, "pass": bool(name), "detail": detail})

    idle = by_tag(cases, "idle")
    walk = by_tag(cases, "walk")
    run = by_tag(cases, "run")
    jump = by_tag(cases, "jump")
    land = by_tag(cases, "land")

    add(idle is not None, "idle baseline case recorded")
    if idle is None:
        return {"pass": False, "checks": checks, "cases": cases}

    add(idle["physics"]["ticks"] > 0 and idle["physics"]["peak"] > 0,
        f"idle physics ticks={idle['physics']['ticks']} peak={idle['physics']['peak']:.5f}")
    add(idle["bones"] == EXPECT_BONES, f"extra bones={idle['bones']} (expect {EXPECT_BONES})")
    add(idle["items"] == EXPECT_ITEMS, f"wardrobe items={idle['items']} (expect {EXPECT_ITEMS})")
    add(idle["body"] == EXPECT_BODY, f"body vertices={idle['body']} (expect {EXPECT_BODY})")
    add(idle["physics"]["count"] == EXPECT_CLOTH,
        f"cloth control points={idle['physics']['count']} (expect {EXPECT_CLOTH})")

    if walk is not None:
        add(walk["speed"] > 1, f"walk speed={walk['speed']:.3f} (>1)")
        add(walk["z"] < idle["z"] - 0.25, f"walk z={walk['z']:.3f} < idle z={idle['z']:.3f}-0.25")
    else:
        add(False, "walk case missing")

    if run is not None and walk is not None:
        add(run["speed"] > walk["speed"] + 1,
            f"run speed={run['speed']:.3f} > walk speed={walk['speed']:.3f}+1")
    else:
        add(False, "run case missing")

    events = manifest.get("events", {})
    peak = events.get("peakHeight")
    jump_y = jump["y"] if jump else None
    peak_eff = max([v for v in (jump_y, peak) if v is not None], default=None)
    add(peak_eff is not None and peak_eff > 0.3, f"jump peak height={peak_eff:.3f} (>0.3)")
    add(bool(events.get("airFrame")), "airborne frame captured")

    if land is not None:
        add(land["y"] == 0 and land["speed"] < 0.05,
            f"land y={land['y']} speed={land['speed']:.3f} (y==0, speed<0.05)")
    else:
        add(False, "land case missing")

    add(all(c["finite"] for c in cases), "all mesh values finite")
    add(all(c["face"] for c in cases), "anime face active in every case")
    add(all(c["body"] == idle["body"] for c in cases), "body vertex count stable across cases")

    # Physics advance between two observation points (idle -> run).
    if run is not None:
        add(run["physics"]["ticks"] > idle["physics"]["ticks"],
            f"cloth ticks advance {idle['physics']['ticks']} -> {run['physics']['ticks']}")
        add(run["contact"]["steps"] > idle["contact"]["steps"],
            f"contact steps advance {idle['contact']['steps']} -> {run['contact']['steps']}")

    return {"pass": all(c["pass"] for c in checks), "checks": checks, "cases": cases}


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--run-manifest", type=Path, default=None)
    ap.add_argument("--cases-dir", type=Path, default=None)
    ap.add_argument("--out", type=Path, default=None)
    args = ap.parse_args()

    if not args.run_manifest and not args.cases_dir:
        ap.error("provide --run-manifest or --cases-dir")

    cases, manifest = load_cases(args)
    result = check(cases, manifest)

    out = args.out or (Path.cwd() / "motion-check.json")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")

    for c in result["checks"]:
        print(f"{'PASS' if c['pass'] else 'FAIL'} {c['name']}: {c['detail']}")
    print(f"\nOverall: {'PASS' if result['pass'] else 'FAIL'}")
    print(f"JSON: {out}")
    return 0 if result["pass"] else 4


if __name__ == "__main__":
    raise SystemExit(main())
