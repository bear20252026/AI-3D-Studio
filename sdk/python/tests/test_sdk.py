import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "sdk" / "python"))

from ai3d_studio import COMMANDS, COMMANDS_PATH, StudioClient  # noqa: E402
from ai3d_studio.commands import command_names, local_commands, validate_arguments  # noqa: E402


class CommandDefinitionTests(unittest.TestCase):
    def test_sdk_loads_same_commands_json_as_rust(self):
        raw = json.loads(COMMANDS_PATH.read_text(encoding="utf-8"))
        self.assertEqual(len(raw["commands"]), len(COMMANDS))
        for item in raw["commands"]:
            self.assertEqual(COMMANDS[item["name"]], item)
            self.assertIn(item["transport"], ("host", "local"))
            self.assertEqual(item["input_schema"]["type"], "object")

    def test_required_command_surface(self):
        names = set(command_names())
        for required in [
            "hello", "open", "status", "motion", "capture", "stop", "result", "metrics",
            "geometry.read", "geometry.write_mesh", "geometry.add_sword", "geometry.bind_bone",
            "revision.fork", "revision.commit", "revision.rollback", "script.run", "demo.sword_lifecycle",
        ]:
            self.assertIn(required, names)
        self.assertIn("geometry.add_sword", local_commands())
        self.assertEqual(COMMANDS["geometry.add_sword"]["input_schema"]["type"], "object")

    def test_validate_arguments(self):
        validate_arguments("geometry.add_sword", {"path": "x.geom.json"})
        with self.assertRaises(ValueError):
            validate_arguments("geometry.add_sword", {})
        with self.assertRaises(ValueError):
            validate_arguments("no.such.command", {})

    def test_build_envelope(self):
        env = StudioClient.build_envelope("status", {}, session_id="s1", request_id="req-pytest1")
        self.assertEqual(env["protocol_version"], 1)
        self.assertEqual(env["method"], "status")
        self.assertEqual(env["session_id"], "s1")
        env2 = StudioClient.build_envelope("metrics", {"include_tasks": False}, request_id="req-pytest2")
        self.assertNotIn("session_id", env2)

    def test_cli_commands_matches_sdk_definition(self):
        studio = ROOT / "target" / "debug" / "studio"
        if not studio.is_file():
            self.skipTest("studio binary not built; run cargo build -p studio-cli first")
        proc = subprocess.run([str(studio), "commands"], capture_output=True, text=True, check=True)
        envelope = json.loads(proc.stdout.strip().splitlines()[-1])
        self.assertTrue(envelope["ok"])
        cli = {c["name"]: c for c in envelope["result"]["commands"]}
        self.assertEqual(set(cli), set(COMMANDS))
        for name, spec in cli.items():
            self.assertEqual(spec["description"], COMMANDS[name]["description"])
            self.assertEqual(spec["input_schema"], COMMANDS[name]["input_schema"])

    def test_cli_tool_demo_sword_lifecycle(self):
        studio = ROOT / "target" / "debug" / "studio"
        if not studio.is_file():
            self.skipTest("studio binary not built; run cargo build -p studio-cli first")
        with tempfile.TemporaryDirectory() as tmp:
            proc = subprocess.run(
                [str(studio), "tool", "demo.sword_lifecycle", "--root", tmp, "--params", "{}"],
                capture_output=True, text=True, check=True,
            )
            envelope = json.loads(proc.stdout.strip().splitlines()[-1])
            self.assertTrue(envelope["ok"], envelope)
            self.assertTrue(envelope["result"]["ok"])
            self.assertFalse(envelope["result"]["sword_present_after_rollback"])
            self.assertEqual(envelope["result"]["bone_deps"], ["bone:hand_r"])
            # run_tool via SDK shares the same CLI/tool path
            client = StudioClient(endpoint="/nonexistent")
            out = client.run_tool("geometry.list_objects", {"path": "character.geom.json"}, root=tmp, studio_bin=str(studio))
            self.assertTrue(any(o["id"] == "obj:weapon:sword" for o in out["objects"]))


if __name__ == "__main__":
    unittest.main()
