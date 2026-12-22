"""Add-on registration and operator behavior tests with a stubbed ``bpy``."""

from __future__ import annotations

import sys
import types
import unittest
from pathlib import Path
from unittest import mock

ADDON_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ADDON_ROOT))


def make_bpy():
    bpy = types.ModuleType("bpy")

    class Operator:
        pass

    class Panel:
        pass

    class AddonPreferences:
        pass

    bpy.types = types.SimpleNamespace(
        Operator=Operator, Panel=Panel, AddonPreferences=AddonPreferences)
    bpy.props = types.SimpleNamespace(
        EnumProperty=lambda **kw: None,
        FloatProperty=lambda **kw: None,
        StringProperty=lambda **kw: None,
    )
    registry = []
    bpy.utils = types.SimpleNamespace(
        register_class=lambda cls: registry.append(cls),
        unregister_class=lambda cls: registry.remove(cls),
    )
    return bpy, registry


# Install the stubbed bpy before importing the operators module, which imports
# bpy at module top (standard add-on layout).
_bpy, _registry = make_bpy()
sys.modules["bpy"] = _bpy

from studio_addon import operators  # noqa: E402
from studio_addon.transport import StudioTransportError  # noqa: E402


class FakePrefs:
    def __init__(self):
        self.endpoint = ""
        self.instance = "default"
        self.session_id = ""
        self.timeout = 5.0
        self.export_format = "glb"


class FakeOperator:
    """Stand-in for an Operator instance capturing reports."""

    def __init__(self):
        self.reports = []

    def report(self, level, message):
        self.reports.append((set(level), message))


class FakeClient:
    def __init__(self, result=None, error=None):
        self.payload = result or {}
        self.error = error
        self.calls = []

    def hello(self):
        self.calls.append("hello")
        if self.error:
            raise self.error
        return self.payload

    def send_objects(self, **kwargs):
        self.calls.append(("send_objects", kwargs))
        if self.error:
            raise self.error
        return self.payload

    def capture(self, session_id):
        self.calls.append(("capture", session_id))
        return {"task_id": "t-1"}

    def result(self, task_id=None):
        self.calls.append(("result", task_id))
        return self.payload


def make_context(prefs, selected):
    return types.SimpleNamespace(
        selected_objects=selected,
        preferences=types.SimpleNamespace(
            addons={"studio_addon": types.SimpleNamespace(preferences=prefs)}),
    )


class RegistrationTests(unittest.TestCase):
    def test_register_and_unregister_all_classes(self):
        bpy, registry = make_bpy()
        with mock.patch.dict(sys.modules, {"bpy": bpy}):
            for cls in operators.CLASSES:
                bpy.utils.register_class(cls)
            self.assertEqual(len(registry), len(operators.CLASSES))
            for cls in reversed(operators.CLASSES):
                bpy.utils.unregister_class(cls)
            self.assertEqual(registry, [])


class OperatorTests(unittest.TestCase):
    def setUp(self):
        self.bpy, self.registry = make_bpy()
        self.prefs = FakePrefs()

    def _run(self, operator_cls, context, client):
        with mock.patch.dict(sys.modules, {"bpy": self.bpy}), \
             mock.patch.object(operators, "_client_from_prefs", lambda p: client):
            op = operator_cls()
            op.report = lambda level, msg: op.reports.append((set(level), msg))
            op.reports = []
            status = op.execute(context)
            return op, status

    def test_hello_success(self):
        client = FakeClient(result={"ok": True})
        context = make_context(self.prefs, [])
        op, status = self._run(operators.STUDIO_OT_hello, context, client)
        self.assertEqual(status, {"FINISHED"})
        self.assertIn("Host connected", op.reports[0][1])

    def test_hello_unreachable(self):
        client = FakeClient(error=StudioTransportError("daemon_unavailable", "refused"))
        context = make_context(self.prefs, [])
        op, status = self._run(operators.STUDIO_OT_hello, context, client)
        self.assertEqual(status, {"CANCELLED"})
        self.assertIn("Host unreachable", op.reports[0][1])

    def test_send_without_selection_warns(self):
        client = FakeClient()
        context = make_context(self.prefs, [])
        op, status = self._run(operators.STUDIO_OT_send_to_blender, context, client)
        self.assertEqual(status, {"CANCELLED"})
        self.assertIn("No objects selected", op.reports[0][1])

    def test_send_to_blender_happy_path(self):
        selected = [types.SimpleNamespace(name="Cube", type="MESH",
                                          data=types.SimpleNamespace(name="CubeMesh"),
                                          material_slots=[])]
        context = make_context(self.prefs, selected)
        client = FakeClient(result={"accepted": 1})
        with mock.patch.object(operators.scene_io, "export_selection",
                               return_value=Path("/tmp/selection.glb")):
            op, status = self._run(operators.STUDIO_OT_send_to_blender, context, client)
        self.assertEqual(status, {"FINISHED"})
        self.assertEqual(client.calls[0][0], "send_objects")
        self.assertEqual(client.calls[0][1]["export_format"], "glb")
        self.assertIn("Sent 1 object", op.reports[0][1])

    def test_pull_loads_returned_image(self):
        client = FakeClient(result={"image_path": "/tmp/frame.png"})
        context = make_context(self.prefs, [])
        with mock.patch.object(operators.scene_io, "load_image_into_blender",
                               return_value=types.SimpleNamespace(name="frame.png")):
            op, status = self._run(operators.STUDIO_OT_pull_from_blender, context, client)
        self.assertEqual(status, {"FINISHED"})
        self.assertIn("Loaded image", op.reports[0][1])

    def test_pull_without_image_payload_reports_result(self):
        client = FakeClient(result={"status": "idle"})
        context = make_context(self.prefs, [])
        op, status = self._run(operators.STUDIO_OT_pull_from_blender, context, client)
        self.assertEqual(status, {"FINISHED"})
        self.assertIn("no image payload", op.reports[0][1])


if __name__ == "__main__":
    unittest.main()
