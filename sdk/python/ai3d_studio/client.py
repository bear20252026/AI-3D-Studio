"""Minimal protocol v1 client for AI-3D-Studio host (Unix domain socket)."""

from __future__ import annotations

import json
import os
import socket
import subprocess
import time
from typing import Any, Dict, Optional

from .commands import COMMANDS, validate_arguments

PROTOCOL_VERSION = 1


class StudioError(RuntimeError):
    def __init__(self, code: str, message: str, details: Optional[Dict[str, Any]] = None):
        super().__init__(f"{code}: {message}")
        self.code = code
        self.message = message
        self.details = details or {}


class StudioClient:
    """Synchronous NDJSON protocol v1 client.

    Each call opens a fresh Unix socket connection (except callers may hold one
    connection explicitly with ``connect``). Windows named pipes are handled by
    the Rust CLI today; this SDK targets Linux/macOS automation.
    """

    def __init__(self, endpoint: Optional[str] = None, timeout: float = 10.0):
        self.endpoint = endpoint or os.environ.get("STUDIO_ENDPOINT")
        if not self.endpoint:
            runtime = os.environ.get("XDG_RUNTIME_DIR") or f"/tmp/ai3d-studio-{os.getuid()}"
            instance = os.environ.get("STUDIO_INSTANCE", "default")
            self.endpoint = os.path.join(runtime, "ai3d-studio", f"{instance}.sock")
        self.timeout = timeout

    @staticmethod
    def build_envelope(method: str, params: Optional[Dict[str, Any]] = None,
                       session_id: Optional[str] = None,
                       request_id: Optional[str] = None) -> Dict[str, Any]:
        if request_id is None:
            request_id = f"req-py{os.getpid():d}-{time.time_ns()}"
        env: Dict[str, Any] = {
            "protocol_version": PROTOCOL_VERSION,
            "request_id": request_id,
            "method": method,
            "params": params or {},
        }
        if session_id is not None:
            env["session_id"] = session_id
        return env

    def _unix_request(self, envelope: Dict[str, Any]) -> Dict[str, Any]:
        if not self.endpoint:
            raise StudioError("daemon_unavailable", "no endpoint configured")
        if not hasattr(socket, "AF_UNIX"):
            raise StudioError("unsupported_platform", "Unix domain socket not available")
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
                sock.settimeout(self.timeout)
                sock.connect(self.endpoint)
                sock.sendall((json.dumps(envelope, ensure_ascii=False) + "\n").encode("utf-8"))
                buf = b""
                while b"\n" not in buf:
                    chunk = sock.recv(65536)
                    if not chunk:
                        break
                    buf += chunk
        except OSError as exc:
            raise StudioError("daemon_unavailable", f"cannot connect {self.endpoint}: {exc}") from exc
        line = buf.split(b"\n", 1)[0].strip()
        if not line:
            raise StudioError("daemon_unavailable", "empty response from host")
        resp = json.loads(line.decode("utf-8"))
        if resp.get("protocol_version") != PROTOCOL_VERSION:
            raise StudioError("protocol_version_mismatch", f"unsupported protocol {resp.get('protocol_version')}")
        if not resp.get("ok"):
            err = resp.get("error") or {}
            raise StudioError(err.get("code", "internal"), err.get("message", "host error"), err.get("details"))
        return resp.get("result")

    def request(self, method: str, params: Optional[Dict[str, Any]] = None,
                session_id: Optional[str] = None, request_id: Optional[str] = None) -> Any:
        return self._unix_request(self.build_envelope(method, params, session_id, request_id))

    def hello(self) -> Any:
        return self.request("hello", {"client_protocol_version": PROTOCOL_VERSION,
                                      "client": {"name": "ai3d-studio-python", "version": "0.1.0"}})

    def metrics(self, include_tasks: bool = True, history_limit: int = 100) -> Any:
        return self.request("metrics", {"include_tasks": include_tasks, "history_limit": history_limit})

    def open(self, project_path: str, session_id: str, accepted_consents: Optional[list] = None) -> Any:
        return self.request("open", {"project_path": project_path,
                                     "accepted_consents": accepted_consents or []}, session_id=session_id)

    def status(self, session_id: str) -> Any:
        return self.request("status", {}, session_id=session_id)

    def motion(self, session_id: str, sequence: list, seed: Optional[int] = None) -> Any:
        params: Dict[str, Any] = {"sequence": sequence}
        if seed is not None:
            params["seed"] = seed
        return self.request("motion", params, session_id=session_id)

    def capture(self, session_id: str, view: Optional[str] = None,
                width: Optional[int] = None, height: Optional[int] = None) -> Any:
        params: Dict[str, Any] = {"target_object_ids": []}
        if view is not None:
            params["view"] = view
        if width is not None:
            params["width"] = width
        if height is not None:
            params["height"] = height
        return self.request("capture", params, session_id=session_id)

    def stop(self, session_id: str, reason: Optional[str] = None) -> Any:
        params: Dict[str, Any] = {}
        if reason is not None:
            params["reason"] = reason
        return self.request("stop", params, session_id=session_id)

    def result(self, task_id: Optional[str] = None, request_id: Optional[str] = None) -> Any:
        params: Dict[str, Any] = {}
        if task_id is not None:
            params["task_id"] = task_id
        if request_id is not None:
            params["request_id"] = request_id
        return self.request("result", params)

    def run_tool(self, name: str, arguments: Optional[Dict[str, Any]] = None,
                 root: Optional[str] = None, studio_bin: Optional[str] = None) -> Any:
        """Invoke a local unified command through the Rust CLI (same commands.json)."""
        if name in COMMANDS and COMMANDS[name].get("transport") == "host":
            raise ValueError(f"{name} is a host protocol command; use the typed method instead")
        args = arguments or {}
        validate_arguments(name, args)
        exe = studio_bin or os.environ.get("STUDIO_BIN") or "studio"
        cmd = [exe, "tool", name, "--params", json.dumps(args, ensure_ascii=False)]
        if root:
            cmd += ["--root", root]
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
        try:
            envelope = json.loads(proc.stdout.strip().splitlines()[-1])
        except Exception as exc:  # noqa: BLE001
            raise StudioError("cli_error", f"studio tool failed ({proc.returncode}): {proc.stderr}") from exc
        if not envelope.get("ok"):
            err = envelope.get("error") or {}
            raise StudioError(err.get("code", "internal"), err.get("message", "tool failed"), err.get("details"))
        return envelope.get("result")
