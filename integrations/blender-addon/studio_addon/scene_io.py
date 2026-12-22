"""Blender scene / export helpers for the AI-3D-Studio add-on.

``bpy`` is imported lazily inside each function so the module can be loaded
and unit-tested in plain Python (tests stub ``bpy``).
"""

from __future__ import annotations

import os
import tempfile
from pathlib import Path
from typing import Any, Dict, List, Optional

from .transport import runtime_dir

EXPORT_FORMATS = ("glb", "obj")


def export_dir() -> Path:
    """Directory for exported assets: ``STUDIO_RUNTIME_DIR``/blender-export or temp."""
    base = os.environ.get("STUDIO_RUNTIME_DIR")
    if base and base.strip():
        target = Path(base) / "blender-export"
    else:
        target = Path(tempfile.gettempdir()) / "ai3d-studio-blender-export"
    target.mkdir(parents=True, exist_ok=True)
    return target


def selected_object_summary(context: Any) -> List[Dict[str, Any]]:
    """Build a JSON-safe manifest of the selected objects.

    Counts are best-effort; objects without mesh data only carry type/name.
    """
    summary: List[Dict[str, Any]] = []
    selected = getattr(context, "selected_objects", []) or []
    for obj in selected:
        entry: Dict[str, Any] = {
            "name": obj.name,
            "type": getattr(obj, "type", "UNKNOWN"),
            "data": getattr(getattr(obj, "data", None), "name", None),
        }
        mesh = getattr(obj, "data", None)
        if mesh is not None and hasattr(mesh, "vertices"):
            entry["vertices"] = len(mesh.vertices)
            entry["polygons"] = len(mesh.polygons)
        materials = []
        for slot in getattr(obj, "material_slots", []) or []:
            mat = getattr(slot, "material", None)
            if mat is not None:
                materials.append(getattr(mat, "name", "?"))
        entry["materials"] = materials
        summary.append(entry)
    return summary


def export_selection(context: Any, export_format: str,
                     target_dir: Optional[Path] = None) -> Path:
    """Export the current selection to glTF/OBJ and return the output path.

    :param export_format: ``glb`` (binary glTF) or ``obj``.
    """
    import bpy  # local import: absent in plain-Python test runs

    if export_format not in EXPORT_FORMATS:
        raise ValueError(f"unsupported export format: {export_format}")
    target_dir = Path(target_dir) if target_dir else export_dir()
    target_dir.mkdir(parents=True, exist_ok=True)
    stem = "selection"
    extension = "glb" if export_format == "glb" else "obj"
    out_path = target_dir / f"{stem}.{extension}"

    if export_format == "glb":
        bpy.ops.export_scene.gltf(
            filepath=str(out_path),
            use_selection=True,
            export_format="GLB",
        )
    else:
        # Blender 4.x: bpy.ops.wm.obj_export; fall back to legacy export_scene.obj.
        if hasattr(bpy.ops.wm, "obj_export"):
            bpy.ops.wm.obj_export(
                filepath=str(out_path),
                export_selected_objects=True,
            )
        else:
            bpy.ops.export_scene.obj(
                filepath=str(out_path),
                use_selection=True,
            )
    return out_path


def load_image_into_blender(path: str) -> Any:
    """Load an image from disk (server-side capture / result) into Blender."""
    import bpy  # local import

    image = bpy.data.images.load(path, check_existing=True)
    return image
