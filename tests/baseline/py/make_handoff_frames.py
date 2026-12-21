#!/usr/bin/env python3
"""Generate the M1-11 offline frame handoff samples (display-cost comparison only).

These frames are decoded from committed published original images. They exist
solely so the M1-11 window experiment (Jian vs egui) can read fixed-size RGBA8
frames and measure window display/transfer cost. They are:

  * historical_release references, NOT this-run live captures;
  * NOT motion evidence and NOT real-machine FPS evidence;
  * the same source image is intentionally reused across several frame
    numbers/timestamps to exercise slow-consumer and reconnect paths.

Repository policy: raw RGBA8 frames are large binaries and are NOT committed.
They are written to an independent run directory under ``work/studio-runs/``
(ignored by the root ``.gitignore``). Only the small JSON metadata, the
manifest, this script and the evidence summary are tracked. Re-run this script
to regenerate the raw frames on demand.

Contract (studio-handoff-frame/v1):
  * pixel format: RGBA8, 4 bytes per pixel, channel order R,G,B,A
  * layout: row-major, top-to-bottom; byte length = width * height * 4
  * color space: sRGB (no gamma or color-space conversion is applied here)
  * decode: numpy.frombuffer(raw, dtype=uint8).reshape(height, width, 4)

Usage:
    python3 tests/baseline/py/make_handoff_frames.py [--repo PATH] \
        [--frames-dir DIR] [--meta-dir DIR] [--evidence-dir DIR]

Exit codes: 0 ok; 1 unexpected error.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image

SCHEMA = "studio-handoff-frame/v1"

# Fixed, deterministic sample timeline. Frame numbers/timestamps are sample
# metadata only; they do not represent a real recorded motion sequence.
FRAME_SPECS = [
    {
        "frameNumber": 1,
        "timestampUtc": "2026-12-21T06:00:00.000Z",
        "monotonicSeconds": 0.0,
        "stage": "physics_ready",
        "action": "idle",
        "source": "output/Lilia-Contact-views/front.png",
    },
    {
        "frameNumber": 2,
        "timestampUtc": "2026-12-21T06:00:01.000Z",
        "monotonicSeconds": 1.0,
        "stage": "running",
        "action": "idle",
        "source": "output/Lilia-Contact-views/front.png",
    },
    {
        "frameNumber": 3,
        "timestampUtc": "2026-12-21T06:00:02.000Z",
        "monotonicSeconds": 2.0,
        "stage": "running",
        "action": "idle",
        "source": "output/Garden-check/portrait.png",
    },
]

PROVENANCE_NOTE = (
    "Historical release image committed to the repository; offline display-cost "
    "reference only. Not a this-run live capture, not motion evidence, and not "
    "real-machine FPS evidence."
)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def build_frame(repo: Path, spec: dict[str, Any], frames_dir: Path,
                meta_dir: Path) -> dict[str, Any]:
    src = repo / spec["source"]
    if not src.is_file():
        raise FileNotFoundError(f"source frame missing: {src}")

    src_bytes = src.read_bytes()
    with Image.open(src) as im:
        im = im.convert("RGBA")
        arr = np.asarray(im, dtype=np.uint8)
    height, width = arr.shape[:2]

    raw = arr.tobytes()  # row-major RGBA8
    frame_name = f"frame-{spec['frameNumber']:04d}.rgba8"
    frame_path = frames_dir / frame_name
    frame_path.write_bytes(raw)

    # Roundtrip verification: decode the written raw file and compare exactly.
    decoded = np.frombuffer(frame_path.read_bytes(), dtype=np.uint8).reshape(height, width, 4)
    if not np.array_equal(decoded, arr):
        raise AssertionError(f"roundtrip mismatch on {frame_name}")

    frame_rel = frame_path.relative_to(repo)
    frame_json: dict[str, Any] = {
        "schema": SCHEMA,
        "frameNumber": spec["frameNumber"],
        "timestampUtc": spec["timestampUtc"],
        "monotonicSeconds": spec["monotonicSeconds"],
        "stage": spec["stage"],
        "action": spec["action"],
        "metadataOnly": True,
        "size": {"width": width, "height": height},
        "pixelFormat": "RGBA8",
        "colorSpace": "sRGB",
        "layout": "row-major, top-to-bottom, 4 bytes per pixel (R,G,B,A)",
        "frameFile": str(frame_rel),
        "frameBytes": len(raw),
        "frameSha256": sha256_bytes(raw),
        "committedToRepo": False,
        "source": {
            "path": spec["source"],
            "bytes": len(src_bytes),
            "sha256": sha256_bytes(src_bytes),
            "provenance": "historical_release",
            "note": PROVENANCE_NOTE,
        },
        "generation": {
            "script": "tests/baseline/py/make_handoff_frames.py",
            "command": "python3 tests/baseline/py/make_handoff_frames.py",
            "reusedSourceAcrossFrames": True,
            "note": "Same source image reused for multiple frame numbers/timestamps; "
            "only for window display-cost comparison, slow-consumer and reconnect tests.",
        },
    }
    (meta_dir / "frames" / f"frame-{spec['frameNumber']:04d}.json").write_text(
        json.dumps(frame_json, ensure_ascii=False, indent=2), encoding="utf-8")
    return frame_json


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[3])
    ap.add_argument("--frames-dir", type=Path, default=None,
                    help="raw RGBA8 output dir (default <repo>/work/studio-runs/handoff-frames)")
    ap.add_argument("--meta-dir", type=Path, default=None,
                    help="tracked JSON metadata dir (default tests/baseline/handoff)")
    ap.add_argument("--evidence-dir", type=Path, default=None)
    args = ap.parse_args()

    repo = args.repo.resolve()
    base = Path(__file__).resolve().parents[1]
    frames_dir = args.frames_dir or (repo / "work" / "studio-runs" / "handoff-frames")
    meta_dir = args.meta_dir or (base / "handoff")
    evidence_dir = args.evidence_dir or (base / "evidence")
    frames_dir.mkdir(parents=True, exist_ok=True)
    (meta_dir / "frames").mkdir(parents=True, exist_ok=True)
    evidence_dir.mkdir(parents=True, exist_ok=True)

    frames = [build_frame(repo, spec, frames_dir, meta_dir) for spec in FRAME_SPECS]

    manifest: dict[str, Any] = {
        "schema": SCHEMA,
        "purpose": "M1-11 window display-cost comparison (Jian vs egui). Not motion or FPS evidence.",
        "repositoryPolicy": "Raw RGBA8 frames are not committed; they live in the ignored "
            "work/studio-runs run directory and are regenerated by this script. Tracked "
            "artifacts are this manifest, the per-frame JSON metadata, the script and evidence.",
        "contract": {
            "pixelFormat": "RGBA8",
            "colorSpace": "sRGB",
            "layout": "row-major, top-to-bottom, 4 bytes per pixel (R,G,B,A)",
            "byteLengthFormula": "width * height * 4",
            "decodePython": "numpy.frombuffer(raw, dtype=np.uint8).reshape(height, width, 4)",
        },
        "provenance": PROVENANCE_NOTE,
        "frames": [
            {
                "frameNumber": f["frameNumber"],
                "timestampUtc": f["timestampUtc"],
                "monotonicSeconds": f["monotonicSeconds"],
                "stage": f["stage"],
                "action": f["action"],
                "size": f["size"],
                "frameFile": f["frameFile"],
                "frameBytes": f["frameBytes"],
                "frameSha256": f["frameSha256"],
                "committedToRepo": False,
                "source": f["source"],
            }
            for f in frames
        ],
        "realFrameExport": {
            "when": "After the Windows real-machine baseline run (M1-02 live collection).",
            "how": "Decode the collector's original-size PNG to RGBA8 row-major raw, then fill the same fields:",
            "fields": {
                "frameNumber": "game.g.frames at capture",
                "timestampUtc": "ISO-8601 UTC from physics sample time",
                "monotonicSeconds": "game.g.time",
                "stage": "collector milestone (material_ready / first_draw / physics_ready / running)",
                "action": "game.g.action",
                "size": "renderer output width/height",
                "pixelFormat": "RGBA8",
                "colorSpace": "sRGB",
                "source": "live collector frame file path + SHA-256",
            },
            "note": "Real frames must keep original resolution; do not downscale for the handoff.",
        },
    }
    manifest_path = meta_dir / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")

    evidence = {
        "schema": SCHEMA,
        "generatedAt": "deterministic fixed timeline (see frame timestamps)",
        "frames": manifest["frames"],
        "manifest": str(manifest_path.relative_to(repo)),
        "framesDir": str(frames_dir.relative_to(repo)),
    }
    (evidence_dir / "handoff-frames.json").write_text(
        json.dumps(evidence, ensure_ascii=False, indent=2), encoding="utf-8")

    lines = ["M1-11 handoff frames", "=" * 40]
    for f in frames:
        lines.append(
            f"frame {f['frameNumber']:04d}  {f['size']['width']}x{f['size']['height']} "
            f"RGBA8  {f['frameBytes']} bytes  sha256={f['frameSha256'][:16]}…  "
            f"src={f['source']['path']}"
        )
    lines.append(f"raw frames dir (not committed): {frames_dir.relative_to(repo)}")
    lines.append(f"manifest: {manifest_path.relative_to(repo)}")
    report = "\n".join(lines) + "\n"
    (evidence_dir / "handoff-frames.txt").write_text(report, encoding="utf-8")
    print(report)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
