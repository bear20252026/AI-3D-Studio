"""Add-on preferences for the AI-3D-Studio Blender add-on."""

from __future__ import annotations

import bpy
from bpy.props import EnumProperty, FloatProperty, StringProperty


class StudioAddonPreferences(bpy.types.AddonPreferences):
    """Connection and export preferences exposed in Blender's add-on dialog."""

    bl_idname = __package__

    endpoint: StringProperty(
        name="Host endpoint",
        description="Override the studiod endpoint (Unix socket path or Windows named pipe). "
                    "Leave empty to resolve via STUDIO_ENDPOINT / discovery file / default.",
        default="",
    )
    instance: StringProperty(
        name="Instance",
        description="Host instance name (discovery file and default socket/pipe suffix).",
        default="default",
    )
    session_id: StringProperty(
        name="Session ID",
        description="Optional reused session id; leave empty for a stateless call.",
        default="",
    )
    timeout: FloatProperty(
        name="Timeout (s)",
        description="Socket / named-pipe request timeout in seconds.",
        default=10.0,
        min=1.0,
        max=120.0,
    )
    export_format: EnumProperty(
        name="Export format",
        description="Format used when sending selected objects to the host.",
        items=[
            ("glb", "glTF Binary (.glb)", "Binary glTF 2.0"),
            ("obj", "Wavefront OBJ (.obj)", "Wavefront OBJ geometry"),
        ],
        default="glb",
    )

    def draw(self, context: bpy.context) -> None:
        layout = self.layout
        layout.prop(self, "endpoint")
        layout.prop(self, "instance")
        layout.prop(self, "session_id")
        layout.prop(self, "timeout")
        layout.prop(self, "export_format")
