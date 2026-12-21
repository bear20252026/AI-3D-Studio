#!/usr/bin/env python3
"""模拟 studiod 的 NDJSON 服务（仅用于 M1-06 CLI 协议 / 故障测试）。

⚠️ 这不是真实 studiod，也不是原版验收环境：它只按 Studio 协议 v1 信封
回应固定 / 脚本化的结果，用来验证 CLI 的命令解析、连接、超时、错误码映射、
stdout 纯净性与写操作安全重试（响应丢失后按原 request_id 查 result，不重发）。

用法::

    python3 mock_studio_server.py --socket /tmp/x/demo.sock \
        --state-dir /tmp/x/state --scenario normal [--mode unknown] [--delay-ms 0]

场景（--scenario）：

* ``normal``：各方法返回成功样例；
* ``consent``：``open`` 返回 ``consent_required``；
* ``missing-assets``：``open`` 返回 ``missing_assets``；
* ``session-not-found``：``status`` 返回 ``session_not_found``；
* ``busy``：任意方法返回可重试的 ``busy``；
* ``conflict``：任意方法返回 ``request_conflict``；
* ``version-mismatch``：信封 ``protocol_version=99``；
* ``slow``：先休眠 ``--delay-ms`` 再按 normal 回应（用于超时测试）；
* ``drop-after-write``：写方法收到后不响应直接断连；``result`` 查询按
  ``--mode`` 返回留存记录（``recovered``）或 ``task_not_found``（``unknown``）。

收到的每条请求追加写入 ``<state-dir>/requests.json``，供测试断言
（例如“motion 只发送了一次”）。
"""

from __future__ import annotations

import argparse
import json
import os
import socket
import sys
import threading
import time
from pathlib import Path
from typing import Any

PROTOCOL_VERSION = 1
MAX_LINE_BYTES = 65536


def now() -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def success_envelope(request_id: str, result: dict[str, Any], version: int = PROTOCOL_VERSION) -> dict[str, Any]:
    return {
        "protocol_version": version,
        "request_id": request_id,
        "ok": True,
        "result": result,
    }


def error_envelope(
    request_id: str,
    code: str,
    message: str,
    retryable: bool,
    details: dict[str, Any] | None = None,
    version: int = PROTOCOL_VERSION,
) -> dict[str, Any]:
    error: dict[str, Any] = {"code": code, "message": message, "retryable": retryable}
    if details:
        error["details"] = details
    return {
        "protocol_version": version,
        "request_id": request_id,
        "ok": False,
        "error": error,
    }


class MockServer:
    def __init__(self, socket_path: Path, state_dir: Path, scenario: str, mode: str, delay_ms: int):
        self.socket_path = socket_path
        self.state_dir = state_dir
        self.scenario = scenario
        self.mode = mode
        self.delay_ms = delay_ms
        self.requests_path = state_dir / "requests.json"
        self._lock = threading.Lock()
        self._requests: list[dict[str, Any]] = []
        self._load_records()

    def _load_records(self) -> None:
        if self.requests_path.exists():
            self._requests = json.loads(self.requests_path.read_text(encoding="utf-8"))

    def _record(self, req: dict[str, Any]) -> None:
        with self._lock:
            self._requests.append(req)
            self.state_dir.mkdir(parents=True, exist_ok=True)
            self.requests_path.write_text(
                json.dumps(self._requests, ensure_ascii=False, indent=2), encoding="utf-8"
            )

    def recorded(self) -> list[dict[str, Any]]:
        with self._lock:
            return list(self._requests)

    # —— 各方法成功结果 ——

    def _hello_result(self, req: dict[str, Any]) -> dict[str, Any]:
        return {
            "protocol_version": PROTOCOL_VERSION,
            "server_version": "0.1.0-mock",
            "max_line_bytes": MAX_LINE_BYTES,
            "capabilities": [
                "capture-png",
                "subscribe",
                "worker-nodepipe",
                "idempotent-replay",
                "project-version",
                "target-object-id",
            ],
            "session_count": len({r.get("session_id") for r in self._requests if r.get("session_id")}),
        }

    def _open_result(self, req: dict[str, Any]) -> dict[str, Any]:
        params = req.get("params", {})
        path = params.get("project_path", "output/Lilia-Contact.humanoit")
        return {
            "task_id": "task-1",
            "session_id": req.get("session_id") or "demo",
            "generation": 1,
            "status": "queued",
            "project": {
                "path": path,
                "name": os.path.basename(path),
                "bytes": 4821337,
                "sha256": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
                "project_version": "pv1:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            },
        }

    def _status_result(self, req: dict[str, Any]) -> dict[str, Any]:
        return {
            "session_id": req.get("session_id") or "demo",
            "generation": 1,
            "snapshot": {
                "session_id": req.get("session_id") or "demo",
                "generation": 1,
                "worker": {
                    "pid": 4321,
                    "browser_id": "browser-mock-1",
                    "page_id": "page-mock-1",
                    "webgl_context_id": "webgl-mock-1",
                    "cloth_process_ids": ["cloth-1"],
                    "load_count": 1,
                    "active_cloth_connections": 1,
                },
                "project": {
                    "path": "output/Lilia-Contact.humanoit",
                    "name": "Lilia-Contact.humanoit",
                    "bytes": 4821337,
                    "sha256": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
                    "project_version": "pv1:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
                },
                "phase": "running",
                "collected_at": now(),
                "latest_valid_frame_at": now(),
                "ready_at": now(),
                "action": {"name": "walk", "frame": 412, "since": now()},
                "position": {"x": 1.25, "y": 0.0, "z": 0.4, "height": 0.0},
                "cloth": {"ticks": 1284, "contact_steps": 312, "all_finite": True},
                "stale": False,
                "stale_reason": None,
            },
            "stale": False,
            "collected_at": now(),
        }

    def _motion_result(self, req: dict[str, Any]) -> dict[str, Any]:
        params = req.get("params", {})
        return {
            "task_id": "task-17",
            "status": "queued",
            "sequence": params.get("sequence", []),
        }

    def _capture_result(self, req: dict[str, Any]) -> dict[str, Any]:
        params = req.get("params", {})
        view = params.get("view", "front")
        png_path = str(self.state_dir / f"capture-{view}-0001.png")
        meta_path = str(self.state_dir / f"capture-{view}-0001.json")
        width = params.get("width", 2880)
        height = params.get("height", 1800)
        return {
            "task_id": "task-18",
            "status": "succeeded",
            "image": {
                "png_path": png_path,
                "metadata_path": meta_path,
                "width": width,
                "height": height,
                "sha256": "3a7bd5f384c9f1b6e4f7b3c2d1e09876543210fedcba9876543210fedcba9876",
                "metadata": {
                    "session_id": req.get("session_id") or "demo",
                    "generation": 1,
                    "action_frame": 412,
                    "camera": {"view": view, "fov_degrees": 45.0},
                    "width": width,
                    "height": height,
                    "format": "png",
                    "render_backend": "webgl",
                    "physics_sample_time": now(),
                    "project_version": "pv1:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
                    "target_object_ids": params.get("target_object_ids", []),
                    "file_sha256": "3a7bd5f384c9f1b6e4f7b3c2d1e09876543210fedcba9876543210fedcba9876",
                    "bytes": 2914772,
                },
            },
        }

    def _stop_result(self, req: dict[str, Any]) -> dict[str, Any]:
        return {
            "session_id": req.get("session_id") or "demo",
            "generation": 1,
            "stopped": True,
            "stopped_at": now(),
        }

    def _result_record(self, req: dict[str, Any]) -> dict[str, Any]:
        params = req.get("params", {})
        by_req = params.get("request_id")
        task_id = params.get("task_id") or "task-17"
        # 找回原始写请求（用于回显任务号 / 序列）。
        original = next(
            (r for r in self._requests if r.get("request_id") == by_req), None
        )
        if original and self.mode == "recovered":
            return {
                "task_id": task_id,
                "status": "succeeded",
                "submitted_at": now(),
                "completed_at": now(),
                "result": {
                    "ticks": 1284,
                    "contact_steps": 312,
                    "all_finite": True,
                    "sequence": original.get("params", {}).get("sequence", []),
                },
                "error": None,
            }
        return {
            "task_id": task_id,
            "status": "succeeded",
            "submitted_at": now(),
            "completed_at": now(),
            "result": {"ticks": 1284, "contact_steps": 312, "all_finite": True},
            "error": None,
        }

    def _subscribe_result(self, req: dict[str, Any]) -> dict[str, Any]:
        return {
            "subscription_id": "sub-01J7SUB0001",
            "topics": req.get("params", {}).get("topics", ["state", "frame", "fault"]),
            "latest": self._status_result(req)["snapshot"],
        }

    # —— 场景决策 ——

    def respond(self, req: dict[str, Any]) -> dict[str, Any] | None:
        """返回响应信封；返回 None 表示不响应直接断连。"""
        method = req.get("method")
        request_id = req.get("request_id", "")

        if self.scenario == "slow":
            time.sleep(self.delay_ms / 1000.0)

        if self.scenario == "version-mismatch":
            return success_envelope(request_id, self._generic_result(method, req), version=99)

        if self.scenario == "consent" and method == "open":
            return error_envelope(
                request_id,
                "consent_required",
                "以下条款 / 授权尚未确认，确认前不会下载、挂载或应用预设",
                False,
                {
                    "session_id": req.get("session_id"),
                    "required_consents": [
                        {
                            "id": "epic-metahuman",
                            "title": "Epic Games · 角色基础数据",
                            "notice": "我已阅读并同意本版本适用的 Epic 条款。",
                            "source": "Epic Games",
                        }
                    ],
                },
            )

        if self.scenario == "missing-assets" and method == "open":
            return error_envelope(
                request_id,
                "missing_assets",
                "缺少必需的本机依赖或资源文件",
                False,
                {
                    "session_id": req.get("session_id"),
                    "missing_assets": [
                        {
                            "id": "epic-metahuman-runtime",
                            "kind": "package",
                            "title": "Epic MetaHuman 角色基础数据",
                            "expected": "Companion 已校验转换结果",
                            "found": "未在默认目录发现",
                        }
                    ],
                },
            )

        if self.scenario == "session-not-found" and method == "status":
            return error_envelope(
                request_id,
                "session_not_found",
                "会话不存在或已停止",
                False,
                {"session_id": req.get("session_id")},
            )

        if self.scenario == "busy":
            return error_envelope(
                request_id,
                "busy",
                "只允许一个活跃重型场景，需等待或显式切换",
                True,
                {"session_id": req.get("session_id")},
            )

        if self.scenario == "conflict":
            return error_envelope(
                request_id,
                "request_conflict",
                "同一 request_id 携带了不同的方法 / 会话 / 参数；请使用新的 request_id",
                False,
                {"session_id": req.get("session_id")},
            )

        if self.scenario == "drop-after-write":
            if method == "result":
                if self.mode == "recovered":
                    return success_envelope(request_id, self._result_record(req))
                return error_envelope(
                    request_id,
                    "task_not_found",
                    "任务号不存在或已被清理",
                    False,
                    {"task_id": req.get("params", {}).get("task_id")},
                )
            # 写方法：记录后不响应，直接断连。
            return None

        return success_envelope(request_id, self._generic_result(method, req))

    def _generic_result(self, method: str | None, req: dict[str, Any]) -> dict[str, Any]:
        handlers = {
            "hello": self._hello_result,
            "open": self._open_result,
            "status": self._status_result,
            "motion": self._motion_result,
            "capture": self._capture_result,
            "stop": self._stop_result,
            "result": self._result_record,
            "subscribe": self._subscribe_result,
        }
        handler = handlers.get(method or "")
        return handler(req) if handler else {}

    def handle_connection(self, conn: socket.socket) -> None:
        buf = b""
        try:
            while True:
                chunk = conn.recv(65536)
                if not chunk:
                    break
                buf += chunk
                while b"\n" in buf:
                    line, buf = buf.split(b"\n", 1)
                    line = line.strip()
                    if not line:
                        continue
                    try:
                        req = json.loads(line.decode("utf-8"))
                    except json.JSONDecodeError:
                        continue
                    self._record(req)
                    response = self.respond(req)
                    if response is None:
                        # 不响应，直接断连（模拟写操作响应丢失）。
                        return
                    payload = (json.dumps(response, ensure_ascii=False) + "\n").encode("utf-8")
                    conn.sendall(payload)
                    if req.get("method") == "subscribe":
                        # 握手成功后推一条 frame 事件。
                        event = {
                            "subscription_id": "sub-01J7SUB0001",
                            "seq": 1,
                            "at": now(),
                            "topic": "frame",
                            "payload": {
                                "latest_frame_at": now(),
                                "latest_png_path": str(self.state_dir / "capture-front-0001.png"),
                            },
                        }
                        conn.sendall((json.dumps(event, ensure_ascii=False) + "\n").encode("utf-8"))
        except OSError:
            pass
        finally:
            conn.close()

    def serve(self) -> None:
        self.state_dir.mkdir(parents=True, exist_ok=True)
        if self.socket_path.exists():
            self.socket_path.unlink()
        server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        server.bind(str(self.socket_path))
        server.listen(16)
        # 通知就绪：写一个就绪标记文件。
        (self.state_dir / "ready").write_text("ready", encoding="utf-8")
        try:
            while True:
                conn, _ = server.accept()
                self.handle_connection(conn)
        except KeyboardInterrupt:
            pass
        finally:
            server.close()


def main() -> int:
    parser = argparse.ArgumentParser(description="M1-06 CLI 测试用模拟 studiod")
    parser.add_argument("--socket", required=True)
    parser.add_argument("--state-dir", required=True)
    parser.add_argument("--scenario", default="normal")
    parser.add_argument("--mode", default="unknown", choices=["unknown", "recovered"])
    parser.add_argument("--delay-ms", type=int, default=0)
    args = parser.parse_args()

    server = MockServer(
        socket_path=Path(args.socket),
        state_dir=Path(args.state_dir),
        scenario=args.scenario,
        mode=args.mode,
        delay_ms=args.delay_ms,
    )
    server.serve()
    return 0


if __name__ == "__main__":
    sys.exit(main())
