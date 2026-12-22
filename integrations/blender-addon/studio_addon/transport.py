"""NDJSON protocol v1 transport to the AI-3D-Studio host (studiod).

This module mirrors the endpoint resolution and wire rules implemented in
``crates/studio-transport/src/lib.rs``, ``crates/studio-cli/src/endpoint.rs``
and ``sdk/python/ai3d_studio/client.py``:

* Endpoint resolution order:
  1. explicit endpoint (add-on preference / argument);
  2. ``STUDIO_ENDPOINT`` environment variable;
  3. discovery file ``<runtime>/<instance>.json`` (field ``endpoint``);
  4. default endpoint:
     - Unix: ``<runtime>/<instance>.sock``;
     - Windows: named pipe ``\\\\.\\pipe\\ai3d-studio-<sanitized-user>-<instance>``.
* Runtime directory: ``STUDIO_RUNTIME_DIR`` > ``$XDG_RUNTIME_DIR/ai3d-studio``
  > ``/tmp/ai3d-studio-<uid>`` (Unix); ``%LOCALAPPDATA%\\AI-3D-Studio\\run`` (Windows).
* Request envelope (one NDJSON line):
  ``{protocol_version, request_id, method, session_id?, params}``.
* Response: one NDJSON line; ``ok: true`` carries ``result``; ``ok: false``
  carries ``error:{code, message, details}``.

The module intentionally does **not** import ``bpy`` so the transport layer can
be exercised in plain-Python unit tests (with a mock socket / pipe opener).

License: GPL-3.0-or-later (see ``LICENSE`` in this add-on directory).
"""

from __future__ import annotations

import builtins
import json
import os
import re
import socket
import time
from pathlib import Path
from typing import Any, Callable, Dict, Optional

PROTOCOL_VERSION = 1
DEFAULT_INSTANCE = "default"


class StudioTransportError(RuntimeError):
    """Raised when the host cannot be reached or returns a bad envelope."""

    def __init__(self, code: str, message: str, details: Optional[Dict[str, Any]] = None):
        super().__init__(f"{code}: {message}")
        self.code = code
        self.message = message
        self.details = details or {}


def is_named_pipe(endpoint: str) -> bool:
    """True when the endpoint string is a Windows named pipe path."""
    s = (endpoint or "").strip()
    return s.startswith("\\\\.\\pipe\\") or s.startswith("\\\\?\\pipe\\")


def sanitize_pipe_component(name: str) -> str:
    """Lowercase alphanumeric; everything else becomes ``-`` (host/CLI parity)."""
    mapped = re.sub(r"[^A-Za-z0-9]", "-", name or "").lower()
    return mapped if mapped.strip("-") else "user"


def named_pipe_name(user: str, instance: str = DEFAULT_INSTANCE) -> str:
    inst = re.sub(r"[^A-Za-z0-9_-]", "", instance or "") or "default"
    return r"\\.\pipe\ai3d-studio-%s-%s" % (sanitize_pipe_component(user), inst)


def _posix_uid() -> int:
    raw = os.environ.get("UID")
    if raw:
        try:
            return int(raw)
        except ValueError:
            pass
    try:
        status = Path("/proc/self/status").read_text(encoding="utf-8")
        for line in status.splitlines():
            if line.startswith("Uid:"):
                return int(line.split()[1])
    except (OSError, ValueError, IndexError):
        pass
    return 1000


def runtime_dir() -> Path:
    """Resolve the host runtime directory (parity with studio-transport)."""
    env = os.environ.get("STUDIO_RUNTIME_DIR")
    if env and env.strip():
        return Path(env)
    if os.name != "nt":
        xdg = os.environ.get("XDG_RUNTIME_DIR")
        if xdg and xdg.strip():
            return Path(xdg) / "ai3d-studio"
        return Path(f"/tmp/ai3d-studio-{_posix_uid()}")
    local = os.environ.get("LOCALAPPDATA") or "."
    return Path(local) / "AI-3D-Studio" / "run"


def discovery_path(runtime: Path, instance: str) -> Path:
    return runtime / f"{instance}.json"


def default_endpoint(instance: str = DEFAULT_INSTANCE) -> str:
    if os.name == "nt":
        return named_pipe_name(os.environ.get("USERNAME", "user"), instance)
    return str(runtime_dir() / f"{instance}.sock")


def resolve_endpoint(explicit: Optional[str] = None,
                     instance: str = DEFAULT_INSTANCE) -> str:
    """Resolve the active endpoint following the documented order."""
    if explicit and explicit.strip():
        return explicit.strip()
    env = os.environ.get("STUDIO_ENDPOINT")
    if env and env.strip():
        return env.strip()
    runtime = runtime_dir()
    discovery = discovery_path(runtime, instance)
    try:
        text = discovery.read_text(encoding="utf-8")
        doc = json.loads(text)
        endpoint = doc.get("endpoint")
        if isinstance(endpoint, str) and endpoint.strip():
            return endpoint.strip()
    except (OSError, ValueError, AttributeError):
        pass
    return default_endpoint(instance)


def build_envelope(method: str,
                   params: Optional[Dict[str, Any]] = None,
                   session_id: Optional[str] = None,
                   request_id: Optional[str] = None) -> Dict[str, Any]:
    """Assemble the protocol v1 request envelope."""
    if request_id is None:
        request_id = f"req-blender{os.getpid():d}-{time.time_ns()}"
    envelope: Dict[str, Any] = {
        "protocol_version": PROTOCOL_VERSION,
        "request_id": request_id,
        "method": method,
        "params": params or {},
    }
    if session_id is not None:
        envelope["session_id"] = session_id
    return envelope


class StudioClient:
    """Synchronous NDJSON client. One connection per call (parity with SDK).

    :param endpoint: explicit endpoint; falls back to env / discovery / default.
    :param timeout: socket/pipe read timeout in seconds.
    :param instance: host instance name (used for discovery/default paths).
    :param socket_factory: injectable AF_UNIX factory (tests only).
    :param pipe_opener: injectable named-pipe opener (tests only).
    """

    def __init__(self,
                 endpoint: Optional[str] = None,
                 timeout: float = 10.0,
                 instance: str = DEFAULT_INSTANCE,
                 socket_factory: Optional[Callable[[], Any]] = None,
                 pipe_opener: Optional[Callable[[str], Any]] = None):
        self.endpoint = endpoint or resolve_endpoint(None, instance)
        self.timeout = timeout
        self.instance = instance
        self._socket_factory = socket_factory
        self._pipe_opener = pipe_opener

    # -- response decoding -------------------------------------------------

    @staticmethod
    def _decode_response(buf: bytes) -> Dict[str, Any]:
        line = buf.split(b"\n", 1)[0].strip()
        if not line:
            raise StudioTransportError("daemon_unavailable", "empty response from host")
        try:
            resp = json.loads(line.decode("utf-8"))
        except (ValueError, UnicodeDecodeError) as exc:
            raise StudioTransportError("malformed_response",
                                       f"host response is not valid JSON: {exc}") from exc
        if resp.get("protocol_version") != PROTOCOL_VERSION:
            raise StudioTransportError("protocol_version_mismatch",
                                       f"unsupported protocol {resp.get('protocol_version')}")
        if not resp.get("ok"):
            err = resp.get("error") or {}
            raise StudioTransportError(err.get("code", "internal"),
                                       err.get("message", "host error"),
                                       err.get("details"))
        return resp.get("result") or {}

    # -- transports --------------------------------------------------------

    def _unix_request(self, envelope: Dict[str, Any]) -> Dict[str, Any]:
        if not self.endpoint:
            raise StudioTransportError("daemon_unavailable", "no endpoint configured")
        if not hasattr(socket, "AF_UNIX"):
            raise StudioTransportError("unsupported_platform", "Unix domain socket not available")
        factory = self._socket_factory or (lambda: socket.socket(socket.AF_UNIX, socket.SOCK_STREAM))
        try:
            sock = factory()
            sock.settimeout(self.timeout)
            sock.connect(self.endpoint)
            sock.sendall((json.dumps(envelope, ensure_ascii=False) + "\n").encode("utf-8"))
            buf = b""
            while b"\n" not in buf:
                chunk = sock.recv(65536)
                if not chunk:
                    break
                buf += chunk
            sock.close()
        except OSError as exc:
            raise StudioTransportError("daemon_unavailable",
                                       f"cannot connect {self.endpoint}: {exc}") from exc
        return self._decode_response(buf)

    def _pipe_request(self, envelope: Dict[str, Any]) -> Dict[str, Any]:
        if not self.endpoint:
            raise StudioTransportError("daemon_unavailable", "no endpoint configured")
        opener = self._pipe_opener or (lambda name: builtins.open(name, "r+b", buffering=0))
        try:
            pipe = opener(self.endpoint)
            pipe.write((json.dumps(envelope, ensure_ascii=False) + "\n").encode("utf-8"))
            buf = b""
            while b"\n" not in buf:
                chunk = pipe.read(65536)
                if not chunk:
                    break
                buf += chunk
            pipe.close()
        except OSError as exc:
            raise StudioTransportError("daemon_unavailable",
                                       f"cannot connect named pipe {self.endpoint}: {exc}") from exc
        return self._decode_response(buf)

    def _request_envelope(self, envelope: Dict[str, Any]) -> Dict[str, Any]:
        if is_named_pipe(self.endpoint or ""):
            return self._pipe_request(envelope)
        return self._unix_request(envelope)

    # -- public API ---------------------------------------------------------

    def request(self, method: str,
                params: Optional[Dict[str, Any]] = None,
                session_id: Optional[str] = None,
                request_id: Optional[str] = None) -> Any:
        return self._request_envelope(build_envelope(method, params, session_id, request_id))

    def hello(self) -> Any:
        return self.request("hello", {
            "client_protocol_version": PROTOCOL_VERSION,
            "client": {"name": "ai3d-studio-blender-addon", "version": "0.1.0"},
        })

    def status(self, session_id: str) -> Any:
        return self.request("status", {}, session_id=session_id)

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

    def result(self, task_id: Optional[str] = None, request_id: Optional[str] = None) -> Any:
        params: Dict[str, Any] = {}
        if task_id is not None:
            params["task_id"] = task_id
        if request_id is not None:
            params["request_id"] = request_id
        return self.request("result", params)

    def send_objects(self, session_id: Optional[str], objects: list,
                     export_format: str, export_path: Optional[str],
                     source: str = "blender") -> Any:
        """Push a selected-object manifest plus an exported asset to the host.

        The host-side import endpoint is wired during Phase 4; the add-on
        always sends a protocol v1 envelope with a stable method name so the
        wire format can be validated against ``studio-transport`` now.
        """
        params: Dict[str, Any] = {
            "source": source,
            "export_format": export_format,
            "objects": objects,
        }
        if export_path:
            params["export_path"] = export_path
        return self.request("send_objects", params, session_id=session_id)
