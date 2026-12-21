#!/usr/bin/env python3
"""Cold-start / runtime measurement driver for the M1-11 viewer-lab.

Alternates the two viewers, cold-starts each at least 3 times, samples
CPU / RSS from /proc, reads the per-app metrics JSON, and saves raw run
records under evidence/runs/ plus a summary CSV/JSON.

Honesty notes:
  - Offline comparison frames only; numbers are window-display overhead,
    not character motion, original runtime framerate, or A1-A6 evidence.
  - No hardware GPU; GPU utilization is not measured. Software rendering
    frame times must not be read as real target-device frame rate.
  - Page cache stays warm between runs; a true cold-cache cold start is a
    separate environment-level measurement.

Usage:
  python3 scripts/measure.py --runs 3 --duration 6 --profile debug
  python3 scripts/measure.py --only eframe --runs 3 --duration 6 --tag baseline
  python3 scripts/measure.py --only eframe --runs 1 --duration 6 --slow 40 --tag slow
"""
from __future__ import annotations

import argparse
import csv
import json
import os
import subprocess
import sys
import time
from pathlib import Path

EXP_ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = EXP_ROOT / "evidence"
RUNS_DIR = EVIDENCE / "runs"
SHARED = EXP_ROOT / "shared"
HZ = os.sysconf("SC_CLK_TCK")


def run(cmd: list[str], env: dict | None = None, timeout: int = 10) -> str:
    try:
        out = subprocess.run(cmd, capture_output=True, text=True,
                              env=env, timeout=timeout)
        return out.stdout.strip()
    except Exception as exc:  # noqa: BLE001
        return f"<unavailable: {exc}>"


def read_proc(pid: int) -> dict:
    stat = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    utime, stime = int(stat[11]), int(stat[12])
    status = Path(f"/proc/{pid}/status").read_text().splitlines()
    rss_kib = 0
    for line in status:
        if line.startswith("VmRSS"):
            rss_kib = int(line.split()[1])
    return {"cpu_ticks": utime + stime, "rss_kib": rss_kib}


def find_window(env: dict) -> str | None:
    wid = run(["xdotool", "search", "--name", "M1-11"], env=env)
    if wid and not wid.startswith("<unavailable"):
        return wid.splitlines()[0]
    return None


def sample_run(viewer: str, bin_path: Path, run_idx: int, duration: float,
               slow_ms: int, profile: str, click: bool, tag: str) -> dict:
    run_dir = RUNS_DIR / f"{tag}-{viewer}-{run_idx}"
    metrics_path = run_dir / "metrics.json"
    run_dir.mkdir(parents=True, exist_ok=True)
    shot_path = EVIDENCE / "shots" / f"{tag}-{viewer}-{run_idx}.png"
    shot_path.parent.mkdir(parents=True, exist_ok=True)

    cmd = [
        str(bin_path),
        "--shared", str(SHARED),
        "--metrics", str(metrics_path),
        "--duration", str(duration),
        "--slow", str(slow_ms),
    ]
    env = os.environ.copy()
    env["DISPLAY"] = ":99.0"
    started = time.perf_counter()
    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE)

    samples = []
    peak_rss = 0
    peak_cpu = 0.0
    prev = None
    shot_taken = False
    wid: str | None = None
    window_found_ms: float | None = None
    clicked = False
    click_after = 1.5  # seconds after window appears before injecting click
    watchdog = duration + 2.0  # hard stop if the app does not auto-close
    try:
        while proc.poll() is None:
            time.sleep(0.2)
            now = time.perf_counter()
            if now - started > watchdog:
                proc.terminate()
                break
            if wid is None:
                wid = find_window(env)
                if wid:
                    window_found_ms = (now - started) * 1000.0
            if wid is not None and click and not clicked:
                if now - started > window_found_ms / 1000.0 + click_after:
                    # Toolbar second row, first button (暂停/继续).
                    run(["xdotool", "mousemove", "--window", wid, "28", "56",
                         "click", "1"], env=env)
                    clicked = True
            try:
                cur = read_proc(proc.pid)
            except FileNotFoundError:
                break
            if prev is not None:
                dt = now - prev["t"]
                cpu_inst = (cur["cpu_ticks"] - prev["cpu_ticks"]) / HZ / dt
                cpu_pct = cpu_inst * 100.0  # 100% = one full core
                peak_cpu = max(peak_cpu, cpu_pct)
                samples.append({"t": round(now - started, 3),
                                "cpu_pct": round(cpu_pct, 1),
                                "rss_kib": cur["rss_kib"]})
            peak_rss = max(peak_rss, cur["rss_kib"])
            prev = {"t": now, "cpu_ticks": cur["cpu_ticks"]}
            if not shot_taken and now - started > duration * 0.4:
                run(["import", "-window", "root", str(shot_path)], env=env, timeout=10)
                shot_taken = True
        stdout, stderr = proc.communicate(timeout=15)
        exit_code = proc.returncode
    except subprocess.TimeoutExpired:
        proc.kill()
        stdout, stderr = proc.communicate()
        exit_code = proc.returncode
    wall = time.perf_counter() - started

    app_metrics = {}
    if metrics_path.exists():
        app_metrics = json.loads(metrics_path.read_text())

    record = {
        "viewer": viewer,
        "tag": tag,
        "run": run_idx,
        "profile": profile,
        "cmd": cmd,
        "exit_code": exit_code,
        "wall_s": round(wall, 3),
        "window_found_ms": window_found_ms,
        "clicked": clicked,
        "peak_rss_kib": peak_rss,
        "peak_cpu_pct_one_core": round(peak_cpu, 1),
        "samples": samples,
        "screenshot": str(shot_path.relative_to(EXP_ROOT)) if shot_path.exists() else None,
        "app_metrics": app_metrics,
        "stderr_tail": stderr.decode(errors="replace")[-2000:],
        "present_blocked": (
            "8-bit format" in stderr.decode(errors="replace")
            or "surface attach failed" in stderr.decode(errors="replace")
        ),
    }
    (run_dir / "record.json").write_text(
        json.dumps(record, ensure_ascii=False, indent=2), encoding="utf-8")
    return record


def summarize(records: list[dict]) -> dict:
    by: dict[str, list[dict]] = {}
    for r in records:
        by.setdefault(r["viewer"], []).append(r)
    summary: dict[str, dict] = {}
    for viewer, rows in by.items():
        def col(key):
            vals = []
            for r in rows:
                m = r["app_metrics"]
                v = m.get(key)
                if isinstance(v, (int, float)):
                    vals.append(v)
            return vals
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
        }
    return summary


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--duration", type=float, default=6.0)
    ap.add_argument("--slow", type=int, default=0)
    ap.add_argument("--profile", default="debug", choices=["debug", "release"])
    ap.add_argument("--only", default="", help="comma: eframe,jian")
    ap.add_argument("--tag", default="baseline")
    ap.add_argument("--click", action="store_true", help="inject one synthetic click")
    args = ap.parse_args()

    members = ["eframe", "jian"]
    if args.only:
        members = [m for m in args.only.split(",") if m]

    bin_names = {"eframe": "eframe-viewer", "jian": "jian-viewer"}
    records = []
    for i in range(1, args.runs + 1):
        for viewer in members:
            bin_path = EXP_ROOT / "target" / args.profile / bin_names[viewer]
            if not bin_path.exists():
                records.append({"viewer": viewer, "tag": args.tag, "run": i,
                                "error": f"binary missing: {bin_path}"})
                continue
            print(f"== {viewer} [{args.tag}] run {i} ==", flush=True)
            records.append(sample_run(viewer, bin_path, i, args.duration,
                                       args.slow, args.profile, args.click,
                                       args.tag))

    summary = summarize(records)
    (EVIDENCE / f"measure-summary-{args.tag}.json").write_text(
        json.dumps({"records": records, "summary": summary}, ensure_ascii=False, indent=2),
        encoding="utf-8")

    csv_path = EVIDENCE / f"measure-summary-{args.tag}.csv"
    with csv_path.open("w", newline="") as fh:
        w = csv.writer(fh)
        w.writerow(["viewer", "tag", "run", "exit", "wall_s", "window_found_ms",
                    "peak_rss_kib", "peak_cpu%_one_core",
                    "first_interactive_ms", "first_frame_ms", "first_input_ms",
                    "frame_median_ms", "frame_p95_ms", "frame_count"])
        for r in records:
            m = r.get("app_metrics", {})
            ft = m.get("frame_time_ms", {})
            w.writerow([r.get("viewer"), r.get("tag"), r.get("run"), r.get("exit_code"),
                        r.get("wall_s"), r.get("window_found_ms"),
                        r.get("peak_rss_kib"), r.get("peak_cpu_pct_one_core"),
                        m.get("first_interactive_ms"), m.get("first_frame_ms"),
                        m.get("first_input_ms"), ft.get("median"), ft.get("p95"),
                        m.get("frame_count")])
    print(json.dumps(summary, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    sys.exit(main())
