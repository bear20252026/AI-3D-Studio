#!/usr/bin/env python3
"""PNG comparison for the M1-02 baseline (read-only against inputs).

Compares two PNG frames and writes a difference map plus desensitized metrics:
per-channel / overall mean and max absolute difference, changed-pixel ratio,
and the bounding box of changed pixels.

Usage:
    python3 tests/baseline/py/compare_png.py --a first.png --b second.png \
        [--out-dir DIR] [--threshold 8] [--metrics metrics.json]

Exit codes: 0 compared; 3 image sizes differ; 1 unexpected error.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image


def load_rgb(path: Path) -> np.ndarray:
    with Image.open(path) as im:
        im = im.convert("RGBA")
        arr = np.asarray(im, dtype=np.int16)
    # Composite over white so alpha differences do not dominate the diff.
    alpha = arr[..., 3:4] / 255.0
    rgb = arr[..., :3] * alpha + 255 * (1 - alpha)
    return rgb.astype(np.int16)


def compare(a: np.ndarray, b: np.ndarray, threshold: int) -> dict[str, Any]:
    if a.shape != b.shape:
        return {"size_mismatch": True, "shape_a": list(a.shape), "shape_b": list(b.shape)}

    diff = np.abs(a - b)  # H x W x C
    per_channel_mean = diff.mean(axis=(0, 1)).round(4).tolist()
    per_channel_max = diff.max(axis=(0, 1)).tolist()
    overall = diff.max(axis=2)
    changed = overall > threshold
    ys, xs = np.where(changed)
    bbox = None
    if len(xs):
        bbox = [int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1]

    metrics = {
        "size_mismatch": False,
        "width": int(a.shape[1]),
        "height": int(a.shape[0]),
        "threshold": threshold,
        "mean_abs_diff_per_channel": per_channel_mean,
        "mean_abs_diff_overall": round(float(overall.mean()), 4),
        "max_abs_diff_per_channel": per_channel_max,
        "max_abs_diff_overall": int(overall.max()),
        "changed_pixels": int(changed.sum()),
        "changed_pixel_ratio": round(float(changed.mean()), 6),
        "changed_bbox": bbox,
    }

    # Diff map: grayscale magnitude clipped to 0..255, saved next to metrics.
    heat = np.clip(overall, 0, 255).astype(np.uint8)
    metrics["_diff_map"] = heat
    return metrics


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--a", required=True, type=Path)
    ap.add_argument("--b", required=True, type=Path)
    ap.add_argument("--out-dir", type=Path, default=None)
    ap.add_argument("--threshold", type=int, default=8)
    ap.add_argument("--metrics", type=Path, default=None)
    args = ap.parse_args()

    if not args.a.is_file() or not args.b.is_file():
        print(f"ERROR: missing input image: {args.a} / {args.b}", file=sys.stderr)
        return 1

    a = load_rgb(args.a)
    b = load_rgb(args.b)
    metrics = compare(a, b, args.threshold)

    out_dir = args.out_dir or Path.cwd()
    out_dir.mkdir(parents=True, exist_ok=True)
    if not metrics["size_mismatch"]:
        diff_map = metrics.pop("_diff_map")
        Image.fromarray(diff_map, mode="L").save(out_dir / "diff-map.png")
    else:
        metrics.pop("_diff_map", None)

    metrics_path = args.metrics or out_dir / "png-compare.json"
    metrics_path.write_text(json.dumps(metrics, ensure_ascii=False, indent=2), encoding="utf-8")

    if metrics["size_mismatch"]:
        print(f"SIZE MISMATCH: {metrics['shape_a']} vs {metrics['shape_b']}")
        return 3

    print(json.dumps({k: v for k, v in metrics.items()}, ensure_ascii=False, indent=2))
    print(f"\nMetrics: {metrics_path}")
    print(f"Diff map: {out_dir / 'diff-map.png'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
