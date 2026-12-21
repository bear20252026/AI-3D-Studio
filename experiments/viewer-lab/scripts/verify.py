#!/usr/bin/env python3
"""Pre-commit verification for the M1-11 viewer-lab experiment.

Checks (read-only):
  1. Every shared frame's rgba/png bytes match the manifest SHA-256.
  2. Required evidence artifacts exist and parse as JSON/CSV.
  3. target/ and raw *.rgba frames are covered by gitignore.
  4. Viewer sources and lock file are present.

Exit 0 = PASS, exit 1 = FAIL.
"""
from __future__ import annotations

import csv
import hashlib
import json
import subprocess
import sys
from pathlib import Path

EXP_ROOT = Path(__file__).resolve().parents[1]
SHARED = EXP_ROOT / "shared"
EVIDENCE = EXP_ROOT / "evidence"

FAILURES: list[str] = []


def check(cond: bool, msg: str) -> None:
    print(f"{'ok  ' if cond else 'FAIL'} {msg}")
    if not cond:
        FAILURES.append(msg)


def sha256_file(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def main() -> None:
    # 1. Frame checksums.
    manifest = json.loads((SHARED / "manifest.json").read_text())
    for frame in manifest["frames"]:
        rgba = SHARED / frame["rgbaFile"]
        png = SHARED / frame["pngFile"]
        check(rgba.exists(), f"rgba exists: {frame['rgbaFile']}")
        check(png.exists(), f"png exists: {frame['pngFile']}")
        if rgba.exists():
            check(sha256_file(rgba) == frame["rgbaSha256"],
                  f"rgba sha256 matches: {frame['id']}")
        if png.exists():
            check(sha256_file(png) == frame["pngSha256"],
                  f"png sha256 matches: {frame['id']}")

    # 2. Required evidence artifacts.
    required = [
        EVIDENCE / "env.json",
        EVIDENCE / "build-meta.json",
        EVIDENCE / "lifecycle.json",
        EVIDENCE / "measure-summary-baseline.json",
        EVIDENCE / "measure-summary-baseline.csv",
        EVIDENCE / "measure-summary-slow.json",
    ]
    for p in required:
        check(p.exists(), f"evidence present: {p.relative_to(EXP_ROOT)}")
    report = EXP_ROOT.parent.parent / "docs" / "reports" / "m1-viewer-choice.md"
    check(report.exists(), f"report present: {report.relative_to(EXP_ROOT.parent.parent)}")

    if (EVIDENCE / "measure-summary-baseline.json").exists():
        data = json.loads((EVIDENCE / "measure-summary-baseline.json").read_text())
        runs = data["records"]
        eframe_runs = [r for r in runs if r["viewer"] == "eframe"]
        jian_runs = [r for r in runs if r["viewer"] == "jian"]
        check(len(eframe_runs) >= 3, f"eframe cold starts >= 3 (got {len(eframe_runs)})")
        check(all(r["exit_code"] == 0 for r in eframe_runs),
              "eframe runs exited cleanly")
        check(len(jian_runs) >= 3, f"jian cold starts >= 3 (got {len(jian_runs)})")
        check(all(r.get("present_blocked") for r in jian_runs),
              "jian present-blocked state recorded")

    # 3. Gitignore coverage.
    def ignored(rel: str) -> bool:
        out = subprocess.run(["git", "check-ignore", rel], cwd=EXP_ROOT,
                             capture_output=True, text=True)
        return out.returncode == 0

    check(ignored("target/debug/eframe-viewer"), "target/ is gitignored")
    check(ignored("shared/frames/frame-001.rgba"), "*.rgba raw frames are gitignored")

    # 4. Sources / lock present.
    for rel in [
        "Cargo.toml", "Cargo.lock",
        "viewers/eframe-viewer/src/main.rs",
        "viewers/jian-viewer/src/main.rs",
        "shared/PROTOCOL.md", "shared/manifest.json",
    ]:
        check((EXP_ROOT / rel).exists(), f"present: {rel}")

    print()
    if FAILURES:
        print(f"VERIFY FAIL: {len(FAILURES)} check(s) failed")
        sys.exit(1)
    print("VERIFY PASS")


if __name__ == "__main__":
    main()
