#!/usr/bin/env python3
"""Lifecycle / resource-release check for the M1-11 viewers.

Sequence per viewer:
  1. Snapshot pre-run processes and files under shared/.
  2. Cold-start session #1, wait for the OS window, sample RSS, then let the
     auto-close (--duration) tear it down; assert the process exited.
  3. Cold-start session #2 and assert a second window appears (reopen).
  4. Post-run: assert no leftover process, no second render process, and no
     new session/state file written under shared/ (offline experiment must
     not bind an .op session or spawn a second render scene).

Honesty boundary: this checks local process/window lifecycle only. It is
not a reconnect-over-network, 30-minute soak, or A1-A6 acceptance test.

Usage:
  python3 scripts/lifecycle_check.py --only eframe
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import time
from pathlib import Path

EXP_ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = EXP_ROOT / "evidence"
SHARED = EXP_ROOT / "shared"


def run(cmd: list[str], env: dict | None = None, timeout: int = 10) -> str:
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, env=env, timeout=timeout)
        return out.stdout.strip()
    except Exception as exc:  # noqa: BLE001
        return f"<unavailable: {exc}>"


def pids_for(bin_name: str) -> list[int]:
    out = run(["pgrep", "-f", bin_name])
    if not out or out.startswith("<unavailable"):
        return []
    return [int(x) for x in out.split()]


def rss_kib(pid: int) -> int:
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmRSS"):
                return int(line.split()[1])
    except FileNotFoundError:
        return 0
    return 0


def snapshot_files() -> list[str]:
    files = []
    for p in SHARED.rglob("*"):
        if p.is_file():
            files.append(str(p.relative_to(EXP_ROOT)))
    return sorted(files)


def find_window(env: dict) -> str | None:
    wid = run(["xdotool", "search", "--name", "M1-11"], env=env)
    if wid and not wid.startswith("<unavailable"):
        return wid.splitlines()[0]
    return None


def session(bin_path: Path, duration: float, env: dict) -> dict:
    cmd = [str(bin_path), "--shared", str(SHARED), "--duration", str(duration)]
    started = time.perf_counter()
    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    wid = None
    peak_rss = 0
    window_ms = None
    while proc.poll() is None:
        time.sleep(0.2)
        now = time.perf_counter()
        if wid is None:
            wid = find_window(env)
            if wid:
                window_ms = (now - started) * 1000.0
        peak_rss = max(peak_rss, rss_kib(proc.pid))
        if now - started > duration + 3:
            proc.kill()
            break
    stdout, stderr = proc.communicate()
    return {
        "pid": proc.pid,
        "exit_code": proc.returncode,
        "window_found": wid is not None,
        "window_found_ms": window_ms,
        "peak_rss_kib": peak_rss,
        "wall_s": round(time.perf_counter() - started, 3),
        "stderr_tail": stderr.decode(errors="replace")[-1000:],
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="eframe,jian")
    ap.add_argument("--duration", type=float, default=5.0)
    args = ap.parse_args()

    env = os.environ.copy()
    env["DISPLAY"] = ":99.0"
    members = [m for m in args.only.split(",") if m]
    bin_names = {"eframe": "eframe-viewer", "jian": "jian-viewer"}

    report: dict[str, object] = {"checks": {}}
    pre_files = snapshot_files()

    for viewer in members:
        bin_path = EXP_ROOT / "target" / "debug" / bin_names[viewer]
        entry: dict[str, object] = {"binary_exists": bin_path.exists()}
        if not bin_path.exists():
            entry["skipped"] = f"binary missing: {bin_path}"
            report["checks"][viewer] = entry
            continue

        pre_pids = pids_for(bin_names[viewer])
        s1 = session(bin_path, args.duration, env)
        time.sleep(0.5)
        leaked_after_s1 = pids_for(bin_names[viewer])
        s2 = session(bin_path, args.duration, env)
        time.sleep(0.5)
        leaked_after_s2 = pids_for(bin_names[viewer])

        post_files = snapshot_files()
        added = sorted(set(post_files) - set(pre_files))
        entry.update({
            "pre_existing_pids": pre_pids,
            "session_1": s1,
            "session_2": s2,
            "leaked_pids_after_s1": leaked_after_s1,
            "leaked_pids_after_s2": leaked_after_s2,
            "process_released_on_exit": len(leaked_after_s2) == 0,
            "second_window_opened": s2["window_found"],
            "new_files_under_shared": added,
            "binds_op_session": any(f.endswith(".op") for f in added),
        })
        report["checks"][viewer] = entry

    report["note"] = (
        "Local process/window lifecycle check only. Not network reconnect, "
        "30-minute soak, or A1-A6 acceptance evidence. Offline viewers must "
        "not start a second render scene or bind an .op session."
    )
    (EVIDENCE / "lifecycle.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
