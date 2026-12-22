"""Operators: Send to Blender, Pull from Blender, connectivity check.

Wire protocol: protocol v1 NDJSON over Unix domain socket / Windows named
pipe (see ``transport.py``). The host-side asset import and live scene sync are
completed in Phase 4; this add-on implements the client, local export and
result-pull path against the existing protocol methods.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any, Dict, List, Optional

import bpy

from . import scene_io
from .transport import StudioClient, StudioTransportError


def _prefs(context: bpy.context) -> Any:
    addon = context.preferences.addons.get(__package__)
    return addon.preferences if addon is not None else None


def _client_from_prefs(prefs: Any) -> StudioClient:
    endpoint = getattr(prefs, "endpoint", "") or None
    instance = getattr(prefs, "instance", "default") or "default"
    timeout = getattr(prefs, "timeout", 10.0)
    return StudioClient(endpoint=endpoint, timeout=timeout, instance=instance)


def _session_id(prefs: Any) -> Optional[str]:
    value = getattr(prefs, "session_id", "") or ""
    return value.strip() or None


def _first_image_path(result: Any) -> Optional[str]:
    """Best-effort extraction of an image file path from a host result doc."""
    if not isinstance(result, dict):
        return None
    for key in ("image_path", "path", "frame_path", "render_path"):
        value = result.get(key)
        if isinstance(value, str) and value.strip():
            return value.strip()
    frames = result.get("frames")
    if isinstance(frames, list):
        for frame in frames:
            if isinstance(frame, dict):
                for key in ("image_path", "path", "frame_path"):
                    value = frame.get(key)
                    if isinstance(value, str) and value.strip():
                        return value.strip()
    return None


class STUDIO_OT_hello(bpy.types.Operator):
    """Check connectivity to the AI-3D-Studio host."""

    bl_idname = "studio.hello"
    bl_label = "Connect to Host"
    bl_options = {"REGISTER"}

    def execute(self, context: bpy.context) -> set:
        prefs = _prefs(context)
        client = _client_from_prefs(prefs)
        try:
            result = client.hello()
        except StudioTransportError as exc:
            self.report({"ERROR"}, f"Host unreachable: {exc.code} — {exc.message}")
            return {"CANCELLED"}
        self.report({"INFO"}, f"Host connected: {result}")
        return {"FINISHED"}


class STUDIO_OT_send_to_blender(bpy.types.Operator):
    """Export the selected objects and send them to the AI-3D-Studio host."""

    bl_idname = "studio.send_to_blender"
    bl_label = "Send to Blender"
    bl_options = {"REGISTER"}

    def execute(self, context: bpy.context) -> set:
        prefs = _prefs(context)
        selection: List[Dict[str, Any]] = scene_io.selected_object_summary(context)
        if not selection:
            self.report({"WARNING"}, "No objects selected; select at least one object.")
            return {"CANCELLED"}

        export_format = getattr(prefs, "export_format", "glb")
        try:
            out_path: Path = scene_io.export_selection(context, export_format)
        except Exception as exc:  # Blender operator errors surface as reports
            self.report({"ERROR"}, f"Export failed: {exc}")
            return {"CANCELLED"}

        client = _client_from_prefs(prefs)
        try:
            result = client.send_objects(
                session_id=_session_id(prefs),
                objects=selection,
                export_format=export_format,
                export_path=str(out_path),
            )
        except StudioTransportError as exc:
            self.report({"ERROR"}, f"Send failed: {exc.code} — {exc.message}")
            return {"CANCELLED"}

        self.report({"INFO"},
                     f"Sent {len(selection)} object(s), {out_path.name} → host: {result}")
        return {"FINISHED"}


class STUDIO_OT_pull_from_blender(bpy.types.Operator):
    """Pull the latest server-side capture/result from the host into Blender."""

    bl_idname = "studio.pull_from_blender"
    bl_label = "Pull from Blender"
    bl_options = {"REGISTER"}

    def execute(self, context: bpy.context) -> set:
        prefs = _prefs(context)
        client = _client_from_prefs(prefs)
        session_id = _session_id(prefs)
        try:
            if session_id:
                capture = client.capture(session_id)
                task_id = capture.get("task_id") if isinstance(capture, dict) else None
                result = client.result(task_id=task_id)
            else:
                result = client.result()
        except StudioTransportError as exc:
            self.report({"ERROR"}, f"Pull failed: {exc.code} — {exc.message}")
            return {"CANCELLED"}

        image_path = _first_image_path(result)
        if image_path:
            try:
                image = scene_io.load_image_into_blender(image_path)
                self.report({"INFO"}, f"Loaded image: {getattr(image, 'name', image_path)}")
            except OSError as exc:
                self.report({"WARNING"}, f"Result reported, but image could not be loaded: {exc}")
        else:
            self.report({"INFO"}, f"Host result (no image payload): {result}")
        return {"FINISHED"}


class STUDIO_PT_panel(bpy.types.Panel):
    """Sidebar panel in the 3D Viewport."""

    bl_label = "AI-3D Studio"
    bl_idname = "STUDIO_PT_panel"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "AI-3D Studio"

    def draw(self, context: bpy.context) -> None:
        layout = self.layout
        layout.operator("studio.hello", text="Connect to Host")
        layout.separator()
        layout.operator("studio.send_to_blender", text="Send to Blender")
        layout.operator("studio.pull_from_blender", text="Pull from Blender")
        layout.separator()
        prefs = _prefs(context)
        if prefs is not None:
            layout.label(text=f"Instance: {prefs.instance or 'default'}")
            layout.label(text=f"Format: {prefs.export_format}")


CLASSES = (
    STUDIO_OT_hello,
    STUDIO_OT_send_to_blender,
    STUDIO_OT_pull_from_blender,
    STUDIO_PT_panel,
)
