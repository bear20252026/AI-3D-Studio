#!/usr/bin/env python3
"""Probe and record the measurement environment for M1-11 viewer-lab.

Writes evidence/env.json. Read-only; does not build or launch windows.
"""
from __future__ import annotations

import json
import os
import platform
import subprocess
from pathlib import Path

EXP_ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = EXP_ROOT / "evidence"


def run(cmd: list[str]) -> str:
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=15)
        return (out.stdout + out.stderr).strip()
    except Exception as exc:  # noqa: BLE001
        return f"<unavailable: {exc}>"


def read_meminfo() -> dict:
    info: dict[str, int] = {}
    for line in Path("/proc/meminfo").read_text().splitlines():
        k, _, v = line.partition(":")
        parts = v.strip().split()
        if parts:
            info[k] = int(parts[0])
    return info


def cpu_info() -> dict:
    model = ""
    cores = 0
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("model name"):
            model = line.split(":", 1)[1].strip()
        if line.startswith("processor"):
            cores += 1
    return {"model": model, "logical_cores": cores}


def cjk_fonts() -> list[str]:
    out = run(["fc-list", ":lang=zh", "file"])
    return [ln.split(":")[0].strip() for ln in out.splitlines() if ln.strip()][:10]


def x_server_summary() -> dict:
    out = run(["xdpyinfo", "-display", os.environ.get("DISPLAY", ":99.0")])
    if out.startswith("<unavailable"):
        return {"raw": out}
    summary: dict[str, object] = {}
    for line in out.splitlines():
        if "vendor string:" in line:
            summary["vendor"] = line.split(":", 1)[1].strip()
        elif "dimensions:" in line:
            summary["dimensions"] = line.split(":", 1)[1].strip()
        elif "depth of root window:" in line:
            summary["root_depth"] = line.split(":", 1)[1].strip()
        elif "resolution:" in line:
            summary["dpi"] = line.split(":", 1)[1].strip()
    return summary


def main() -> None:
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    mem = read_meminfo()
    env = {
        "os": platform.platform(),
        "os_release": Path("/etc/os-release").read_text().split("PRETTY_NAME=")[1].split("\n")[0].strip('"')
        if Path("/etc/os-release").exists()
        else "unknown",
        "kernel": platform.release(),
        "arch": platform.machine(),
        "cpu": cpu_info(),
        "mem_total_kib": mem.get("MemTotal"),
        "mem_avail_kib": mem.get("MemAvailable"),
        "display": os.environ.get("DISPLAY", ""),
        "wayland_display": os.environ.get("WAYLAND_DISPLAY", ""),
        "rustc": run(["rustc", "-Vv"]),
        "cargo": run(["cargo", "-V"]),
        "cargo_target_dir": str(EXP_ROOT / "target"),
        "build_jobs": os.environ.get("CARGO_BUILD_JOBS", "default"),
        "cjk_fonts": cjk_fonts(),
        "glxinfo": run(["which", "glxinfo"]),
        "gpu_note": (
            "No hardware GPU detected by probe; Mesa/llvmpipe software GL likely. "
            "GPU utilization is not measured; renderer backend recorded per app "
            "(software rendering must not be read as real-frame-rate evidence)."
        ),
        "x_server": x_server_summary(),
    }
    (EVIDENCE / "env.json").write_text(
        json.dumps(env, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    print(json.dumps(env, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
