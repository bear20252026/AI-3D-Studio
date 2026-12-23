import json
import subprocess
import sys
import tempfile
import io
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "sdk" / "python"))

from ai3d_studio import COMMANDS, COMMANDS_PATH, StudioClient, default_endpoint, is_named_pipe, named_pipe_name  # noqa: E402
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
            "scene.load", "scene.inspect", "scene.export_glb", "scene.render_headless",
            "scene.revision_fork", "scene.revision_edit_object", "scene.revision_commit",
            "scene.revision_rollback", "scene.revision_show",
        ]:
            self.assertIn(required, names)
        self.assertIn("geometry.add_sword", local_commands())
        self.assertIn("scene.load", local_commands())
        self.assertEqual(COMMANDS["geometry.add_sword"]["input_schema"]["type"], "object")
        self.assertEqual(COMMANDS["scene.load"]["input_schema"]["type"], "object")
        validate_arguments("scene.load", {"path": "x.humanoit"})
        with self.assertRaises(ValueError):
            validate_arguments("scene.load", {})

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


    def test_cli_scene_load_inspect_and_headless_branch(self):
        studio = ROOT / "target" / "debug" / "studio"
        if not studio.is_file():
            self.skipTest("studio binary not built; run cargo build -p studio-cli first")
        lilia = ROOT / "output" / "Lilia-Contact.humanoit"
        if not lilia.is_file():
            self.skipTest("Lilia 归档不存在")

        def cli(name, params, root):
            proc = subprocess.run(
                [str(studio), "tool", name, "--root", root, "--params", json.dumps(params)],
                capture_output=True, text=True, check=True,
            )
            return json.loads(proc.stdout.strip().splitlines()[-1])

        with tempfile.TemporaryDirectory() as tmp:
            load = cli("scene.load", {"path": str(lilia)}, tmp)
            self.assertTrue(load["ok"], load)
            self.assertEqual(load["result"]["summary"]["mesh_count"], 156)
            self.assertEqual(load["result"]["summary"]["vertex_count"], 196_920)
            self.assertIn("elapsed_ms", load["result"]["load"])
            self.assertIn("rss_bytes", load["result"]["load"])

            # 新进程从工作根恢复 SceneStore（跨进程持久化）。
            inspect = cli("scene.inspect", {}, tmp)
            self.assertTrue(inspect["ok"], inspect)
            self.assertEqual(inspect["result"]["summary"]["mesh_count"], 156)
            self.assertEqual(inspect["result"]["summary"]["vertex_count"], 196_920)

            shot = cli("scene.render_headless", {"width": 64, "height": 64}, tmp)
            if shot["ok"]:
                self.assertEqual(shot["result"]["status"], "executed")
                self.assertEqual(shot["result"]["width"], 64)
                self.assertEqual(shot["result"]["height"], 64)
                self.assertTrue(Path(shot["result"]["path"]).is_file())
                self.assertTrue(shot["result"]["adapter"]["name"])
            else:
                self.assertEqual(shot["error"]["code"], "no_adapter")

            # SceneStore 状态文件已落盘，可验证。
            self.assertTrue((Path(tmp) / "scene-state.json").is_file())
            self.assertTrue((Path(tmp) / "scene-revisions.json").is_file())

    def test_cli_scene_revision_show_and_rollback_across_processes(self):
        studio = ROOT / "target" / "debug" / "studio"
        if not studio.is_file():
            self.skipTest("studio binary not built; run cargo build -p studio-cli first")
        lilia = ROOT / "output" / "Lilia-Contact.humanoit"
        if not lilia.is_file():
            self.skipTest("Lilia 归档不存在")

        def cli(name, params, root):
            proc = subprocess.run(
                [str(studio), "tool", name, "--root", root, "--params", json.dumps(params)],
                capture_output=True, text=True, check=True,
            )
            return json.loads(proc.stdout.strip().splitlines()[-1])

        with tempfile.TemporaryDirectory() as tmp:
            load = cli("scene.load", {"path": str(lilia)}, tmp)["result"]
            baseline = load["revision"]["baseline_revision"]
            self.assertTrue(baseline.startswith("rev-"))

            # 新进程：revision_show 可见基准 revision 与全部网格对象。
            show = cli("scene.revision_show", {}, tmp)["result"]
            self.assertEqual(show["baseline_revision"], baseline)
            baseline_rev = next(r for r in show["revisions"] if r["id"] == baseline)
            self.assertEqual(len(baseline_rev["object_ids"]), 156)

            # 新进程：回滚到基准 revision（生成新 revision，不删除历史），inspect 恢复基准网格集。
            cli("scene.revision_rollback", {"revision_id": baseline}, tmp)
            restored = cli("scene.inspect", {}, tmp)["result"]
            self.assertEqual(restored["summary"]["mesh_count"], 156)


class TransportTests(unittest.TestCase):
    def test_named_pipe_endpoint_naming(self):
        self.assertTrue(is_named_pipe(r"\\.\pipe\ai3d-studio-user-default"))
        self.assertTrue(is_named_pipe(r"\\?\pipe\x"))
        self.assertFalse(is_named_pipe("/tmp/ai3d-studio-1000/default.sock"))
        self.assertEqual(named_pipe_name("Alice_99", "default"), r"\\.\pipe\ai3d-studio-alice-99-default")
        self.assertEqual(named_pipe_name(" 张 三 ", "default"), r"\\.\pipe\ai3d-studio-user-default")
        with mock.patch.dict(os.environ, {"STUDIO_RUNTIME_DIR": "/tmp/studio-rt", "STUDIO_INSTANCE": "inst"}, clear=False):
            if os.name != "nt":
                self.assertEqual(default_endpoint("inst"), "/tmp/studio-rt/inst.sock")

    def test_unix_socket_end_to_end_hello(self):
        if not hasattr(socket, "AF_UNIX"):
            self.skipTest("AF_UNIX unavailable")
        with tempfile.TemporaryDirectory() as tmp:
            sock_path = os.path.join(tmp, "host.sock")
            server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            server.bind(sock_path)
            server.listen(1)
            seen = {}

            def run_server():
                conn, _ = server.accept()
                with conn:
                    buf = b""
                    while b"\n" not in buf:
                        buf += conn.recv(65536)
                    seen["req"] = json.loads(buf.split(b"\n", 1)[0])
                    resp = {"protocol_version": 1, "request_id": seen["req"]["request_id"], "ok": True,
                            "result": {"server_version": "mock-0.1", "protocol_version": 1}}
                    conn.sendall((json.dumps(resp) + "\n").encode("utf-8"))

            th = threading.Thread(target=run_server, daemon=True)
            th.start()
            try:
                client = StudioClient(endpoint=sock_path, timeout=2)
                out = client.hello()
                self.assertEqual(out["server_version"], "mock-0.1")
                self.assertEqual(seen["req"]["method"], "hello")
                self.assertEqual(seen["req"]["protocol_version"], 1)
            finally:
                th.join(timeout=2)
                server.close()

    def test_windows_named_pipe_branch_uses_pipe_path(self):
        endpoint = r"\\.\pipe\ai3d-studio-test-default"
        seen = {}

        class FakePipe:
            def __init__(self):
                self.read_buf = io.BytesIO((json.dumps({"protocol_version": 1, "ok": True, "result": {"ok": True, "via": "pipe"}}) + "\n").encode())
            def __enter__(self): return self
            def __exit__(self, *args): return False
            def write(self, data):
                seen["written"] = data
                return len(data)
            def read(self, n):
                return self.read_buf.read(n)

        fake = FakePipe()
        with mock.patch("builtins.open", return_value=fake) as patched:
            client = StudioClient(endpoint=endpoint, timeout=2)
            out = client.status("sess-1")
            self.assertEqual(out["via"], "pipe")
            self.assertEqual(patched.call_args[0][0], endpoint)
            req = json.loads(seen["written"].split(b"\n", 1)[0])
            self.assertEqual(req["method"], "status")
            self.assertEqual(req["session_id"], "sess-1")


if __name__ == "__main__":
    unittest.main()
