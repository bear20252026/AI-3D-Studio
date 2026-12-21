#!/usr/bin/env python3
"""Aggregate on-disk per-run records into combined baseline/slow summaries.

measure.py writes one summary per invocation; this scans evidence/runs/ and
rebuilds a combined measure-summary-<tag>.json/.csv so the report can compare
both viewers side by side from the raw records.
"""
from __future__ import annotations

import csv
import json
from pathlib import Path

EXP_ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = EXP_ROOT / "evidence"
RUNS_DIR = EVIDENCE / "runs"


def load_records(tag: str) -> list[dict]:
    out = []
    for rec in sorted(RUNS_DIR.glob(f"{tag}-*/record.json")):
        out.append(json.loads(rec.read_text(encoding="utf-8")))
    return out


def summarize(records: list[dict]) -> dict:
    by: dict[str, list[dict]] = {}
    for r in records:
        by.setdefault(r["viewer"], []).append(r)
    summary: dict[str, dict] = {}
    for viewer, rows in by.items():
        def col(key):
            return [m[key] for m in (r["app_metrics"] for r in rows)
                    if isinstance(m.get(key), (int, float))]
        ft = [r["app_metrics"].get("frame_time_ms", {}) for r in rows]
        summary[viewer] = {
            "runs": len(rows),
            "exit_codes": [r["exit_code"] for r in rows],
            "peak_rss_kib_max": max(r["peak_rss_kib"] for r in rows),
            "peak_cpu_pct_one_core_max": max(r["peak_cpu_pct_one_core"] for r in rows),
            "first_frame_ms": col("first_frame_ms"),
            "first_interactive_ms": col("first_interactive_ms"),
            "first_input_ms": col("first_input_ms"),
            "frame_time_median_ms": [f.get("median") for f in ft],
            "frame_time_p95_ms": [f.get("p95") for f in ft],
            "frame_counts": [r["app_metrics"].get("frame_count") for r in rows],
            "present_blocked": [r.get("present_blocked", False) for r in rows],
        }
    return summary


def write(tag: str) -> None:
    records = load_records(tag)
    if not records:
        return
    (EVIDENCE / f"measure-summary-{tag}.json").write_text(
        json.dumps({"records": records, "summary": summarize(records)},
                   ensure_ascii=False, indent=2), encoding="utf-8")
    with (EVIDENCE / f"measure-summary-{tag}.csv").open("w", newline="") as fh:
        w = csv.writer(fh)
        w.writerow(["viewer", "tag", "run", "exit", "wall_s", "window_found_ms",
                    "present_blocked", "peak_rss_kib", "peak_cpu%_one_core",
                    "first_interactive_ms", "first_frame_ms", "first_input_ms",
                    "frame_median_ms", "frame_p95_ms", "frame_count"])
        for r in records:
            m = r.get("app_metrics", {})
            ft = m.get("frame_time_ms", {})
            w.writerow([r["viewer"], r.get("tag", tag), r["run"], r["exit_code"],
                        r["wall_s"], r.get("window_found_ms"), r.get("present_blocked", False),
                        r["peak_rss_kib"], r["peak_cpu_pct_one_core"],
                        m.get("first_interactive_ms"), m.get("first_frame_ms"),
                        m.get("first_input_ms"), ft.get("median"), ft.get("p95"),
                        m.get("frame_count")])
    print(f"{tag}: {len(records)} records")


if __name__ == "__main__":
    write("baseline")
    write("slow")
