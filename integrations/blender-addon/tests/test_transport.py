"""Transport layer tests: endpoint resolution, envelope, mock socket/pipe."""

from __future__ import annotations

import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ADDON_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ADDON_ROOT))

from studio_addon.transport import (  # noqa: E402
    PROTOCOL_VERSION,
    StudioClient,
    StudioTransportError,
    build_envelope,
    default_endpoint,
    discovery_path,
    is_named_pipe,
    named_pipe_name,
    resolve_endpoint,
    runtime_dir,
)


class FakeSocket:
    def __init__(self, response: bytes):
        self.response = response
        self.sent = b""
        self.connected = None
        self.closed = False

    def settimeout(self, timeout):
        self.timeout = timeout

    def connect(self, endpoint):
        self.connected = endpoint

    def sendall(self, data):
        self.sent += data

    def recv(self, size):
        chunk, self.response = self.response, b""
        return chunk

    def close(self):
        self.closed = True


class FakePipe:
    def __init__(self, response: bytes):
        self.response = response
        self.written = b""
        self.closed = False

    def write(self, data):
        self.written += data

    def read(self, size):
        chunk, self.response = self.response, b""
        return chunk

    def close(self):
        self.closed = True


def ok_response(result) -> bytes:
    return (json.dumps({"protocol_version": PROTOCOL_VERSION, "ok": True,
                        "result": result}) + "\n").encode("utf-8")


class EndpointResolutionTests(unittest.TestCase):
    def test_named_pipe_detection(self):
        self.assertTrue(is_named_pipe(r"\\.\pipe\ai3d-studio-user-default"))
        self.assertTrue(is_named_pipe(r"\\?\pipe\ai3d-studio-x-default"))
        self.assertFalse(is_named_pipe("/tmp/ai3d-studio-default.sock"))

    def test_pipe_name_sanitization(self):
        self.assertEqual(named_pipe_name("Alice_99", "default"),
                         r"\\.\pipe\ai3d-studio-alice-99-default")

    def test_explicit_endpoint_wins(self):
        with mock.patch.dict(os.environ, {"STUDIO_ENDPOINT": "/tmp/env.sock"}, clear=False):
            self.assertEqual(resolve_endpoint("/tmp/explicit.sock"), "/tmp/explicit.sock")

    def test_env_endpoint_used(self):
        with mock.patch.dict(os.environ, {"STUDIO_ENDPOINT": "/tmp/env.sock"}, clear=False):
            self.assertEqual(resolve_endpoint(None), "/tmp/env.sock")

    def test_discovery_file_overrides_default(self):
        with tempfile.TemporaryDirectory() as tmp:
            with mock.patch.dict(os.environ, {"STUDIO_RUNTIME_DIR": tmp,
                                              "STUDIO_ENDPOINT": ""}, clear=False):
                discovery = discovery_path(Path(tmp), "default")
                discovery.write_text(json.dumps({"endpoint": "/tmp/discovery.sock"}),
                                     encoding="utf-8")
                self.assertEqual(resolve_endpoint(None), "/tmp/discovery.sock")

    def test_default_unix_socket_under_runtime_dir(self):
        with tempfile.TemporaryDirectory() as tmp:
            with mock.patch.dict(os.environ, {"STUDIO_RUNTIME_DIR": tmp,
                                              "STUDIO_ENDPOINT": ""}, clear=False):
                self.assertEqual(default_endpoint("default"), str(Path(tmp) / "default.sock"))
                self.assertEqual(runtime_dir(), Path(tmp))


class EnvelopeTests(unittest.TestCase):
    def test_build_envelope_fields(self):
        env = build_envelope("status", {"a": 1}, session_id="s1", request_id="r1")
        self.assertEqual(env["protocol_version"], PROTOCOL_VERSION)
        self.assertEqual(env["request_id"], "r1")
        self.assertEqual(env["method"], "status")
        self.assertEqual(env["session_id"], "s1")
        self.assertEqual(env["params"], {"a": 1})

    def test_envelope_without_session_id(self):
        env = build_envelope("hello")
        self.assertNotIn("session_id", env)
        self.assertTrue(env["request_id"].startswith("req-blender"))


class ClientTransportTests(unittest.TestCase):
    def test_unix_roundtrip_decodes_result(self):
        sock = FakeSocket(ok_response({"echo": "hello"}))
        client = StudioClient(endpoint="/tmp/test.sock", socket_factory=lambda: sock)
        result = client.hello()
        self.assertEqual(result, {"echo": "hello"})
        sent_env = json.loads(sock.sent.decode("utf-8"))
        self.assertEqual(sent_env["method"], "hello")
        self.assertTrue(sock.closed)

    def test_pipe_roundtrip_decodes_result(self):
        pipe = FakePipe(ok_response({"task_id": "t-1"}))
        client = StudioClient(endpoint=r"\\.\pipe\ai3d-studio-user-default",
                              pipe_opener=lambda name: pipe)
        result = client.result(task_id="t-1")
        self.assertEqual(result, {"task_id": "t-1"})
        self.assertIn("task_id", json.loads(pipe.written.decode("utf-8"))["params"])

    def test_host_error_raises_transport_error(self):
        body = (json.dumps({"protocol_version": PROTOCOL_VERSION, "ok": False,
                            "error": {"code": "missing_assets", "message": "no assets",
                                      "details": {"asset": "face"}}}) + "\n").encode("utf-8")
        sock = FakeSocket(body)
        client = StudioClient(endpoint="/tmp/test.sock", socket_factory=lambda: sock)
        with self.assertRaises(StudioTransportError) as ctx:
            client.status("s1")
        self.assertEqual(ctx.exception.code, "missing_assets")
        self.assertEqual(ctx.exception.details["asset"], "face")

    def test_protocol_version_mismatch(self):
        body = (json.dumps({"protocol_version": 999, "ok": True, "result": {}}) + "\n").encode("utf-8")
        sock = FakeSocket(body)
        client = StudioClient(endpoint="/tmp/test.sock", socket_factory=lambda: sock)
        with self.assertRaises(StudioTransportError) as ctx:
            client.hello()
        self.assertEqual(ctx.exception.code, "protocol_version_mismatch")

    def test_empty_response_is_daemon_unavailable(self):
        sock = FakeSocket(b"\n")
        client = StudioClient(endpoint="/tmp/test.sock", socket_factory=lambda: sock)
        with self.assertRaises(StudioTransportError) as ctx:
            client.hello()
        self.assertEqual(ctx.exception.code, "daemon_unavailable")

    def test_malformed_json_response(self):
        sock = FakeSocket(b"not-json\n")
        client = StudioClient(endpoint="/tmp/test.sock", socket_factory=lambda: sock)
        with self.assertRaises(StudioTransportError) as ctx:
            client.hello()
        self.assertEqual(ctx.exception.code, "malformed_response")

    def test_connection_failure_maps_to_daemon_unavailable(self):
        def boom():
            raise OSError("connect refused")
        client = StudioClient(endpoint="/tmp/test.sock", socket_factory=boom)
        with self.assertRaises(StudioTransportError) as ctx:
            client.hello()
        self.assertEqual(ctx.exception.code, "daemon_unavailable")

    def test_send_objects_payload(self):
        sock = FakeSocket(ok_response({"accepted": 2}))
        client = StudioClient(endpoint="/tmp/test.sock", socket_factory=lambda: sock)
        result = client.send_objects("s1", [{"name": "Cube"}], "glb", "/tmp/selection.glb")
        self.assertEqual(result, {"accepted": 2})
        sent = json.loads(sock.sent.decode("utf-8"))
        self.assertEqual(sent["method"], "send_objects")
        self.assertEqual(sent["session_id"], "s1")
        self.assertEqual(sent["params"]["export_format"], "glb")
        self.assertEqual(sent["params"]["objects"], [{"name": "Cube"}])
        self.assertEqual(sent["params"]["export_path"], "/tmp/selection.glb")


if __name__ == "__main__":
    unittest.main()
