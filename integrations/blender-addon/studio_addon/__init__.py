"""AI-3D-Studio Blender add-on (GPL-3.0-or-later, standalone).

Connects Blender to the local ``studiod`` host over the protocol v1 NDJSON
transport (Unix domain socket / Windows named pipe). Provides:

* **Send to Blender** — export the current selection (glTF/OBJ) and push the
  object manifest + asset path to the host.
* **Pull from Blender** — request the latest server-side capture/result and
  load any returned image into Blender.

This add-on is a standalone GPL component of the AI-3D-Studio project. It does
not bundle, link against, or redistribute any Rust crate; it talks only to the
host over its public IPC protocol. See ``LICENSE`` and ``README.md`` next to this
file.
"""

from __future__ import annotations

bl_info = {
    "name": "AI-3D Studio Bridge",
    "author": "AI-3D-Studio contributors",
    "version": (0, 1, 0),
    "blender": (4, 0, 0),
    "location": "3D Viewport → Sidebar → AI-3D Studio",
    "description": "Send selected objects to and pull host results from the local AI-3D-Studio daemon.",
    "category": "3D View",
    "license": "GPL-3.0-or-later",
    "support": "COMMUNITY",
}

# The package init tolerates a plain-Python interpreter (no ``bpy``) so the
# transport / scene-IO modules can be unit tested without Blender installed.
# Inside Blender the bpy-dependent classes are registered below.
try:
    import bpy

    if "operators" in locals():  # pragma: no cover - Blender reload hook
        import importlib
        from . import operators, preferences, scene_io, transport
        importlib.reload(operators)
        importlib.reload(preferences)
        importlib.reload(scene_io)
        importlib.reload(transport)

    from . import operators, preferences

    def register() -> None:
        bpy.utils.register_class(preferences.StudioAddonPreferences)
        for cls in operators.CLASSES:
            bpy.utils.register_class(cls)

    def unregister() -> None:
        for cls in reversed(operators.CLASSES):
            bpy.utils.unregister_class(cls)
        bpy.utils.unregister_class(preferences.StudioAddonPreferences)

except ImportError:  # pragma: no cover - plain Python test runner
    register = None  # type: ignore[assignment]
    unregister = None  # type: ignore[assignment]
