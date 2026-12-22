"""Minimal protocol v1 client for AI-3D-Studio host (Unix domain socket / Windows named pipe)."""

from __future__ import annotations

import builtins
import json
import os
import re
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


def is_named_pipe(endpoint: str) -> bool:
    """与 Rust studio-transport / CLI 一致：Windows named pipe 前缀视为命名管道。"""
    s = (endpoint or "").strip()
    return s.startswith("\\\\.\\pipe\\") or s.startswith("\\\\?\\pipe\\")


def sanitize_pipe_component(name: str) -> str:
    mapped = re.sub(r"[^A-Za-z0-9]", "-", name or "").lower()
    return mapped if mapped.strip("-") else "user"


def named_pipe_name(user: str, instance: str = "default") -> str:
    inst = re.sub(r"[^A-Za-z0-9_-]", "", instance or "") or "default"
    return r"\\.\pipe\ai3d-studio-%s-%s" % (sanitize_pipe_component(user), inst)


def default_endpoint(instance: str = "default") -> str:
    if os.name == "nt":
        return named_pipe_name(os.environ.get("USERNAME", "user"), instance)
    if os.environ.get("STUDIO_RUNTIME_DIR"):
        runtime = os.environ["STUDIO_RUNTIME_DIR"]
    elif os.environ.get("XDG_RUNTIME_DIR"):
        runtime = os.path.join(os.environ["XDG_RUNTIME_DIR"], "ai3d-studio")
    else:
        runtime = f"/tmp/ai3d-studio-{os.getuid()}"
    return os.path.join(runtime, f"{instance}.sock")


class StudioClient:
    """Synchronous NDJSON protocol v1 client.

    Each call opens a fresh connection. Linux/macOS uses Unix domain socket;
    Windows named-pipe endpoint uses the Win32 named-pipe path
    named-pipe filesystem path. Timeout is enforced by socket on Unix; named
    pipe reads use the OS pipe handle (Windows runtime verification pending).
    """

    def __init__(self, endpoint: Optional[str] = None, timeout: float = 10.0):
        self.endpoint = endpoint or os.environ.get("STUDIO_ENDPOINT") or default_endpoint(os.environ.get("STUDIO_INSTANCE", "default"))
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

    def _decode_response(self, buf: bytes) -> Dict[str, Any]:
        line = buf.split(b"\n", 1)[0].strip()
        if not line:
            raise StudioError("daemon_unavailable", "empty response from host")
        try:
            resp = json.loads(line.decode("utf-8"))
        except (ValueError, UnicodeDecodeError) as exc:
            raise StudioError("malformed_response", f"host response is not valid JSON: {exc}") from exc
        if resp.get("protocol_version") != PROTOCOL_VERSION:
            raise StudioError("protocol_version_mismatch", f"unsupported protocol {resp.get('protocol_version')}")
        if not resp.get("ok"):
            err = resp.get("error") or {}
            raise StudioError(err.get("code", "internal"), err.get("message", "host error"), err.get("details"))
        return resp.get("result")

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
        return self._decode_response(buf)

    def _pipe_request(self, envelope: Dict[str, Any]) -> Dict[str, Any]:
        if not self.endpoint:
            raise StudioError("daemon_unavailable", "no endpoint configured")
        try:
            with builtins.open(self.endpoint, "r+b", buffering=0) as pipe:
                pipe.write((json.dumps(envelope, ensure_ascii=False) + "\n").encode("utf-8"))
                buf = b""
                while b"\n" not in buf:
                    chunk = pipe.read(65536)
                    if not chunk:
                        break
                    buf += chunk
        except OSError as exc:
            raise StudioError("daemon_unavailable", f"cannot connect named pipe {self.endpoint}: {exc}") from exc
        return self._decode_response(buf)

    def _request_envelope(self, envelope: Dict[str, Any]) -> Dict[str, Any]:
        if is_named_pipe(self.endpoint or ""):
            return self._pipe_request(envelope)
        return self._unix_request(envelope)

    def request(self, method: str, params: Optional[Dict[str, Any]] = None,
                session_id: Optional[str] = None, request_id: Optional[str] = None) -> Any:
        return self._request_envelope(self.build_envelope(method, params, session_id, request_id))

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
