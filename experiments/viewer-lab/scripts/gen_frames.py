#!/usr/bin/env python3
"""Generate the offline comparison frames for the M1-11 viewer-lab.

Honesty boundary (see docs/reports/m1-viewer-choice.md):
  These frames are converted from *previously published* reference PNGs in
  output/. They are window-display-overhead inputs only. They are NOT
  character motion, real original-runtime framerate, or A1-A6 acceptance
  evidence. #2 handoff offline RGBA frames were not present on this branch at
  authoring time, so we derive them from published release images and record
  the source path + SHA-256 for every frame.

Outputs (under experiments/viewer-lab/shared/):
  frames/<id>.rgba   raw RGBA8, W*H*4 bytes, row-major, sRGB
  frames/<id>.png    normalized RGBA8 PNG (embedding / comparison copy)
  frames/<id>.json   per-frame metadata + provenance digests
  manifest.json      shared input manifest consumed by both viewers
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path

from PIL import Image

REPO_ROOT = Path(__file__).resolve().parents[3]
EXP_ROOT = Path(__file__).resolve().parents[1]
SHARED_DIR = EXP_ROOT / "shared"
FRAME_DIR = SHARED_DIR / "frames"

# (frame id, source published image relative to repo root, synthetic ts,
#  stage, action, dropped-frame flag)
#
# Headless renderer texture-side limit observed in this environment is 2048 px
# (egui/wgpu under llvmpipe). The Contact-views 1840x2392 images exceed that
# on the long edge and are therefore NOT used as offline texture inputs; the
# three Garden-check frames below are native 1340x830 and fit without resample.
FRAMES = [
    (
        "frame-001",
        "output/Garden-check/portrait.png",
        "2026-12-21T10:00:00.000Z",
        "running",
        "idle",
        False,
    ),
    (
        "frame-002",
        "output/Garden-check/start.png",
        "2026-12-21T10:00:00.167Z",
        "running",
        "idle",
        False,
    ),
    (
        "frame-003",
        "output/Garden-check/rear.png",
        "2026-12-21T10:00:00.333Z",
        "running",
        "idle",
        False,
    ),
]


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def main() -> None:
    FRAME_DIR.mkdir(parents=True, exist_ok=True)
    manifest = {
        "protocolVersion": "1.0",
        "pixelFormat": "RGBA8",
        "colorSpace": "sRGB",
        "channelOrder": "R,G,B,A",
        "alpha": 255,
        "note": (
            "Offline comparison frames converted from previously published "
            "release images. Window-display overhead experiment only; not "
            "character motion, original runtime framerate, or A1-A6 evidence."
        ),
        "sourceBranch": "m1/11-viewer-lab",
        "frames": [],
    }

    for fid, src_rel, ts, stage, action, dropped in FRAMES:
        src = REPO_ROOT / src_rel
        if not src.is_file():
            raise SystemExit(f"missing source image: {src}")
        src_bytes = src.read_bytes()
        src_digest = sha256_bytes(src_bytes)

        im = Image.open(src)
        im.load()
        rgba = im.convert("RGBA")
        w, h = rgba.size
        raw = rgba.tobytes("raw", "RGBA")
        rgba_digest = sha256_bytes(raw)

        png_path = FRAME_DIR / f"{fid}.png"
        rgba_path = FRAME_DIR / f"{fid}.rgba"
        rgba_path.write_bytes(raw)
        rgba.save(png_path, format="PNG")
        png_digest = sha256_bytes(png_path.read_bytes())

        meta = {
            "id": fid,
            "index": int(fid.split("-")[1]) - 1,
            "timestamp": ts,
            "stage": stage,
            "action": action,
            "frameCounter": int(fid.split("-")[1]),
            "dropped": dropped,
            "width": w,
            "height": h,
            "rgbaFile": f"frames/{fid}.rgba",
            "pngFile": f"frames/{fid}.png",
            "rgbaSha256": rgba_digest,
            "pngSha256": png_digest,
            "source": {
                "path": src_rel,
                "sha256": src_digest,
                "bytes": len(src_bytes),
                "kind": "historical_release_image",
            },
        }
        (FRAME_DIR / f"{fid}.json").write_text(
            json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        manifest["frames"].append(meta)
        print(f"{fid}: {w}x{h}  rgba={len(raw)}B  src={src_rel}")

    (SHARED_DIR / "manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    print(f"manifest -> {SHARED_DIR / 'manifest.json'}")


if __name__ == "__main__":
    main()
