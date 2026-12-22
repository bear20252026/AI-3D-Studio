"""Scene IO tests with a stubbed ``bpy`` module (no Blender install needed)."""

from __future__ import annotations

import sys
import types
import unittest
from pathlib import Path
from unittest import mock

ADDON_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ADDON_ROOT))

from studio_addon import scene_io  # noqa: E402


class FakeMaterial:
    def __init__(self, name):
        self.name = name


class FakeSlot:
    def __init__(self, material):
        self.material = material


class FakeMesh:
    def __init__(self, name, vertices, polygons):
        self.name = name
        self.vertices = list(vertices)
        self.polygons = list(polygons)


class FakeObject:
    def __init__(self, name, obj_type, mesh=None, materials=()):
        self.name = name
        self.type = obj_type
        self.data = mesh
        self.material_slots = [FakeSlot(m) for m in materials]


def make_bpy() -> types.ModuleType:
    bpy = types.ModuleType("bpy")
    bpy.ops = types.SimpleNamespace(
        export_scene=types.SimpleNamespace(),
        wm=types.SimpleNamespace(),
    )
    bpy.data = types.SimpleNamespace(images=types.SimpleNamespace(load=lambda path, check_existing=True:
                                                                   types.SimpleNamespace(name=Path(path).name)))
    bpy.ops.export_scene.gltf = mock.Mock()
    bpy.ops.wm.obj_export = mock.Mock()
    bpy.ops.export_scene.obj = mock.Mock()
    return bpy


class SummaryTests(unittest.TestCase):
    def test_selected_object_summary_counts_materials(self):
        mesh = FakeMesh("CubeMesh", range(8), range(6))
        obj = FakeObject("Cube", "MESH", mesh=mesh,
                         materials=[FakeMaterial("MatA"), FakeMaterial("MatB")])
        context = types.SimpleNamespace(selected_objects=[obj])
        summary = scene_io.selected_object_summary(context)
        self.assertEqual(summary, [{
            "name": "Cube",
            "type": "MESH",
            "data": "CubeMesh",
            "vertices": 8,
            "polygons": 6,
            "materials": ["MatA", "MatB"],
        }])

    def test_summary_without_mesh_data(self):
        obj = FakeObject("Light", "LIGHT")
        context = types.SimpleNamespace(selected_objects=[obj])
        summary = scene_io.selected_object_summary(context)
        self.assertEqual(summary[0]["type"], "LIGHT")
        self.assertNotIn("vertices", summary[0])


class ExportTests(unittest.TestCase):
    def test_export_glb_uses_gltf_operator(self):
        bpy = make_bpy()
        with mock.patch.dict(sys.modules, {"bpy": bpy}):
            context = types.SimpleNamespace(selected_objects=[])
            out = scene_io.export_selection(context, "glb")
        self.assertTrue(out.name.endswith(".glb"))
        bpy.ops.export_scene.gltf.assert_called_once()
        kwargs = bpy.ops.export_scene.gltf.call_args.kwargs
        self.assertTrue(kwargs["use_selection"])
        self.assertEqual(kwargs["export_format"], "GLB")

    def test_export_obj_prefers_wm_obj_export(self):
        bpy = make_bpy()
        with mock.patch.dict(sys.modules, {"bpy": bpy}):
            context = types.SimpleNamespace(selected_objects=[])
            out = scene_io.export_selection(context, "obj")
        self.assertTrue(out.name.endswith(".obj"))
        bpy.ops.wm.obj_export.assert_called_once()
        bpy.ops.export_scene.obj.assert_not_called()

    def test_unsupported_format_rejected(self):
        bpy = make_bpy()
        with mock.patch.dict(sys.modules, {"bpy": bpy}):
            with self.assertRaises(ValueError):
                scene_io.export_selection(types.SimpleNamespace(), "fbx")


class ImageLoadTests(unittest.TestCase):
    def test_load_image_returns_blender_image(self):
        bpy = make_bpy()
        with mock.patch.dict(sys.modules, {"bpy": bpy}):
            image = scene_io.load_image_into_blender("/tmp/frame.png")
        self.assertEqual(image.name, "frame.png")


if __name__ == "__main__":
    unittest.main()
