#!/usr/bin/env python3
"""M1-06 studio-cli 端到端测试驱动。

用 ``tests/cli/mock_studio_server.py`` 起一个本地 Unix socket 模拟服务，
编译并驱动 ``studio`` 二进制，覆盖正常命令、参数校验、协议 / 服务错误、
超时、后台不可达、响应丢失后的安全重试（不重发 motion）、stdout 纯净性
与“CLI 退出后服务仍存活”等场景。

⚠️ 模拟服务不是真实 studiod，也不是原版验收；真实后台联调属于 M1-07。

用法::

    python3 tests/cli/run_cli_tests.py                # 全量
    python3 tests/cli/run_cli_tests.py --case motion  # 单个用例

退出码：0 全部通过；1 有用例失败。真实日志写入 ``tests/cli/evidence/``。
"""

from __future__ import annotations

import argparse
import json
import os
import socket
import subprocess
import sys
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable

REPO_ROOT = Path(__file__).resolve().parents[2]
EVIDENCE = Path(__file__).resolve().parent / "evidence"
MOCK = Path(__file__).resolve().parent / "mock_studio_server.py"
DEFAULT_TIMEOUT_MS = 3000


def ensure_binary() -> Path:
    """确保 studio 二进制已构建，返回路径。"""
    env_bin = os.environ.get("STUDIO_CLI_BIN")
    if env_bin and Path(env_bin).exists():
        return Path(env_bin)
    binary = REPO_ROOT / "target" / "debug" / "studio"
    if not binary.exists():
        env = os.environ.copy()
        env["CARGO_BUILD_JOBS"] = "1"
        subprocess.run(
            ["cargo", "build", "-p", "studio-cli"],
            cwd=REPO_ROOT,
            env=env,
            check=True,
            capture_output=True,
            text=True,
        )
    return binary


@dataclass
class Case:
    name: str
    args: list[str]
    scenario: str = "normal"
    mode: str = "unknown"
    delay_ms: int = 0
    timeout_ms: int = DEFAULT_TIMEOUT_MS
    expect_exit: int = 0
    # 不启动模拟服务（后台不可达场景）。
    no_server: bool = False
    # 服务在多个 CLI 调用间保持存活（配合 run_count > 1）。
    persistent: bool = False
    # 流式命令（subscribe）：短超时后视为正常中断。
    streaming: bool = False
    run_count: int = 1
    check: Callable[[dict[str, Any]], None] | None = None
    env_extra: dict[str, str] = field(default_factory=dict)


# —— 断言辅助 ——


def as_json(stdout: str) -> dict[str, Any]:
    line = stdout.strip().splitlines()[0]
    return json.loads(line)


def expect_code(body: dict[str, Any], code: str) -> None:
    assert body["error"]["code"] == code, f"expected code {code}, got {body['error']['code']}"


def count_method(requests: list[dict[str, Any]], method: str) -> int:
    return sum(1 for r in requests if r.get("method") == method)


# —— 用例定义 ——


def cases() -> list[Case]:
    return [
        Case(
            name="hello",
            args=["hello"],
            check=lambda b: (
                assert_true(b["ok"], "hello 应成功"),
                assert_eq(b["result"]["server_version"], "0.1.0-mock"),
                assert_true("capture-png" in b["result"]["capabilities"], "能力列表"),
            ),
        ),
        Case(
            name="status",
            args=["status", "--session", "demo"],
            check=lambda b: (
                assert_eq(b["result"]["snapshot"]["phase"], "running"),
                assert_true(b["result"]["session_id"] == "demo"),
            ),
        ),
        Case(
            name="motion-sequence",
            args=["motion", "--session", "demo", "--sequence", "walk,run,jump,land"],
            check=lambda b: (
                assert_eq([s["action"] for s in b["result"]["sequence"]],
                          ["walk", "run", "jump", "land"]),
                assert_true(all(s["duration_ms"] > 0 for s in b["result"]["sequence"])),
            ),
        ),
        Case(
            name="motion-explicit-steps",
            args=["motion", "--session", "demo",
                  "--step", "walk:1000:200", "--step", "jump:600:150"],
            check=lambda b: (
                assert_eq([s["action"] for s in b["result"]["sequence"]], ["walk", "jump"]),
                assert_eq(b["result"]["sequence"][0]["duration_ms"], 1000),
                assert_eq(b["result"]["sequence"][1]["blend_ms"], 150),
            ),
        ),
        Case(
            name="capture",
            args=["capture", "--session", "demo", "--view", "front",
                  "--width", "2880", "--height", "1800"],
            check=lambda b: (
                assert_true(b["result"]["image"]["png_path"].endswith(".png")),
                assert_eq(b["result"]["image"]["metadata"]["format"], "png"),
                assert_true("base64" not in json.dumps(b), "禁止传输 Base64"),
            ),
        ),
        Case(
            name="stop",
            args=["stop", "--session", "demo", "--reason", "cli-test"],
            check=lambda b: assert_eq(b["result"]["stopped"], True),
        ),
        Case(
            name="open-chinese-path",
            args=["open", "工程/测试 角色·Lilia.humanoit", "--session", "demo"],
            check=lambda b: (
                assert_true(b["ok"]),
            ),
        ),
        Case(
            name="result-by-task-id",
            args=["result", "--task-id", "task-17"],
            check=lambda b: (
                assert_eq(b["result"]["status"], "succeeded"),
                assert_eq(b["result"]["task_id"], "task-17"),
            ),
        ),
        Case(
            name="result-by-request-id",
            args=["result", "--request-id", "req-01J7MOTN0001"],
            check=lambda b: assert_true(b["result"]["task_id"].startswith("task-")),
        ),
        Case(
            name="error-consent",
            scenario="consent",
            args=["open", "output/Lilia-Contact.humanoit", "--session", "demo"],
            expect_exit=5,
            check=lambda b: (
                expect_code(b, "consent_required"),
                assert_true(b["error"]["details"]["required_consents"]),
            ),
        ),
        Case(
            name="error-missing-assets",
            scenario="missing-assets",
            args=["open", "output/Lilia-Contact.humanoit", "--session", "demo"],
            expect_exit=6,
            check=lambda b: (
                expect_code(b, "missing_assets"),
                assert_true(b["error"]["details"]["missing_assets"]),
            ),
        ),
        Case(
            name="error-session-not-found",
            scenario="session-not-found",
            args=["status", "--session", "demo"],
            expect_exit=7,
            check=lambda b: expect_code(b, "session_not_found"),
        ),
        Case(
            name="error-busy",
            scenario="busy",
            args=["status", "--session", "demo"],
            expect_exit=8,
            check=lambda b: (
                expect_code(b, "busy"),
                assert_true(b["error"]["retryable"]),
            ),
        ),
        Case(
            name="error-conflict",
            scenario="conflict",
            args=["motion", "--session", "demo", "--sequence", "walk"],
            expect_exit=9,
            check=lambda b: expect_code(b, "request_conflict"),
        ),
        Case(
            name="error-version-mismatch",
            scenario="version-mismatch",
            args=["hello"],
            expect_exit=4,
            check=lambda b: expect_code(b, "protocol_version_mismatch"),
        ),
        Case(
            name="daemon-unavailable",
            args=["hello"],
            no_server=True,
            expect_exit=3,
            check=lambda b: expect_code(b, "daemon_unavailable"),
        ),
        Case(
            name="timeout-slow",
            scenario="slow",
            delay_ms=1500,
            timeout_ms=300,
            args=["status", "--session", "demo"],
            expect_exit=10,
            check=lambda b: expect_code(b, "timeout"),
        ),
        Case(
            name="lost-write-unknown",
            scenario="drop-after-write",
            mode="unknown",
            args=["motion", "--session", "demo", "--sequence", "walk,run,jump,land"],
            expect_exit=13,
            check=lambda b: (
                expect_code(b, "result_unknown"),
            ),
        ),
        Case(
            name="lost-write-recovered",
            scenario="drop-after-write",
            mode="recovered",
            args=["motion", "--session", "demo", "--sequence", "walk,run,jump,land"],
            expect_exit=0,
            check=lambda b: (
                assert_true(b["ok"]),
                assert_eq(b["result"]["result"]["ticks"], 1284),
            ),
        ),
        Case(
            name="usage-missing-session",
            args=["status"],
            expect_exit=2,
            check=lambda b: expect_code(b, "invalid_argument"),
        ),
        Case(
            name="usage-result-missing-id",
            args=["result"],
            expect_exit=2,
            check=lambda b: expect_code(b, "invalid_argument"),
        ),
        Case(
            name="usage-bad-action",
            args=["motion", "--session", "demo", "--sequence", "fly"],
            expect_exit=2,
            check=lambda b: expect_code(b, "invalid_argument"),
        ),
        Case(
            name="survival-reconnect",
            args=["status", "--session", "demo"],
            persistent=True,
            run_count=2,
            check=lambda b: assert_eq(b["result"]["snapshot"]["phase"], "running"),
        ),
        Case(
            name="subscribe-stream",
            args=["subscribe", "--session", "demo", "--topics", "state,frame"],
            persistent=True,
            streaming=True,
            run_count=1,
            check=lambda b: assert_true(b["ok"]),
        ),
    ]


def assert_true(value: bool, message: str = "expected true") -> None:
    assert value, message


def assert_eq(actual: Any, expected: Any) -> None:
    assert actual == expected, f"expected {expected!r}, got {actual!r}"


class MockHandle:
    def __init__(self, proc: subprocess.Popen, socket_path: Path, state_dir: Path):
        self.proc = proc
        self.socket_path = socket_path
        self.state_dir = state_dir

    def requests(self) -> list[dict[str, Any]]:
        path = self.state_dir / "requests.json"
        if not path.exists():
            return []
        return json.loads(path.read_text(encoding="utf-8"))

    def stop(self) -> None:
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.proc.kill()


def _socket_connectable(path: Path) -> bool:
    """真实尝试一次 Unix 连接，确认后台已在 accept（而不仅是残留 socket 文件）。"""
    if not path.exists():
        return False
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(0.2)
    try:
        s.connect(str(path))
        return True
    except OSError:
        return False
    finally:
        s.close()


def start_mock(case: Case, evidence_dir: Path) -> MockHandle | None:
    if case.no_server:
        return None
    state_dir = evidence_dir / "state"
    state_dir.mkdir(parents=True, exist_ok=True)
    socket_path = evidence_dir / "demo.sock"
    # 清理上一轮终止后残留的 socket 文件与请求记录，避免就绪判断被旧文件
    # 误触发、或断言把历史记录计入本次请求次数。
    for stale in (socket_path, state_dir / "requests.json", state_dir / "ready"):
        if stale.exists():
            try:
                stale.unlink()
            except OSError:
                pass
    cmd = [
        sys.executable, str(MOCK),
        "--socket", str(socket_path),
        "--state-dir", str(state_dir),
        "--scenario", case.scenario,
        "--mode", case.mode,
        "--delay-ms", str(case.delay_ms),
    ]
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # 等待就绪：ready 标记存在且真实可连接。
    deadline = time.time() + 5
    while time.time() < deadline:
        if (state_dir / "ready").exists() and _socket_connectable(socket_path):
            break
        if proc.poll() is not None:
            raise RuntimeError("模拟服务提前退出")
        time.sleep(0.05)
    return MockHandle(proc, socket_path, state_dir)


def run_cli(binary: Path, case: Case, handle: MockHandle | None) -> tuple[int, str, str]:
    env = os.environ.copy()
    env["STUDIO_TIMEOUT_MS"] = str(case.timeout_ms)
    if handle is not None:
        env["STUDIO_ENDPOINT"] = str(handle.socket_path)
    else:
        env["STUDIO_ENDPOINT"] = str(EVIDENCE / "nonexistent.sock")
    env["STUDIO_INSTANCE"] = "demo"
    env.pop("STUDIO_SESSION", None)
    env.update(case.env_extra)
    cmd = [str(binary), *case.args]
    if case.streaming:
        proc = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            stdout, stderr = proc.communicate(timeout=3)
            code = proc.returncode
        except subprocess.TimeoutExpired:
            proc.kill()
            stdout, stderr = proc.communicate()
            code = 0  # 流式命令被短超时中断，视为正常退出
        return code, stdout, stderr
    proc = subprocess.run(
        cmd,
        env=env,
        capture_output=True,
        text=True,
        timeout=15,
    )
    return proc.returncode, proc.stdout, proc.stderr


def write_artifact(evidence_dir: Path, name: str, content: str) -> None:
    (evidence_dir / name).write_text(content, encoding="utf-8")


def run_case(binary: Path, case: Case, handle: MockHandle | None, log: list[str]) -> bool:
    evidence_dir = EVIDENCE / case.name
    evidence_dir.mkdir(parents=True, exist_ok=True)
    failures: list[str] = []
    body: dict[str, Any] = {}
    try:
        last_stdout = ""
        last_stderr = ""
        for _ in range(case.run_count):
            code, stdout, stderr = run_cli(binary, case, handle)
            last_stdout, last_stderr = stdout, stderr
            if code != case.expect_exit:
                failures.append(f"退出码 {code} != 期望 {case.expect_exit}")
            try:
                body = as_json(stdout)
            except Exception as exc:  # noqa: BLE001
                failures.append(f"stdout 不是合法 JSON: {exc}")
                body = {}
        # 先落盘原始输出（即使断言失败也保留现场）。
        recorded = handle.requests() if handle else []
        write_artifact(evidence_dir, "stdout.txt", last_stdout)
        write_artifact(evidence_dir, "stderr.txt", last_stderr)
        write_artifact(evidence_dir, "exit.txt", str(case.expect_exit))
        write_artifact(evidence_dir, "requests.json",
                       json.dumps(recorded, ensure_ascii=False, indent=2))
        # 参数 / 业务断言。
        if case.check:
            try:
                case.check(body)
            except AssertionError as exc:
                failures.append(str(exc))
        # 纯净性：stdout 第一行必须是 JSON，且不含非 JSON 杂讯。
        if last_stdout.strip() and not last_stdout.strip().startswith(("{", "[")):
            failures.append("stdout 含非 JSON 杂讯")
        # 流式：握手信封之后应至少收到一条订阅事件。
        if case.streaming:
            lines = [l for l in last_stdout.splitlines() if l.strip()]
            if len(lines) < 2:
                failures.append("订阅未收到事件流")
            else:
                try:
                    event = json.loads(lines[1])
                    if event.get("topic") != "frame":
                        failures.append(f"事件主题异常: {event.get('topic')}")
                except json.JSONDecodeError as exc:
                    failures.append(f"事件行不是 JSON: {exc}")
        summary = {
            "name": case.name,
            "scenario": case.scenario,
            "expected_exit": case.expect_exit,
            "failures": failures,
            "request_count": len(recorded),
        }
        write_artifact(evidence_dir, "summary.json",
                       json.dumps(summary, ensure_ascii=False, indent=2))

        # 丢失写场景的专项断言：motion 只能出现一次，且有一条 result 查询。
        if case.name == "lost-write-unknown":
            if count_method(recorded, "motion") != 1:
                failures.append("motion 被重复发送（违反安全重试）")
            if count_method(recorded, "result") != 1:
                failures.append("丢失响应后未调用 result 查询")
        if case.name == "lost-write-recovered":
            if count_method(recorded, "motion") != 1:
                failures.append("motion 被重复发送（违反安全重试）")
            if count_method(recorded, "result") != 1:
                failures.append("恢复路径未调用 result 查询")
        # 中文路径透传断言。
        if case.name == "open-chinese-path":
            open_req = next((r for r in recorded if r.get("method") == "open"), None)
            if not open_req or open_req["params"]["project_path"] != "工程/测试 角色·Lilia.humanoit":
                failures.append("中文路径未按原样透传")
    except Exception as exc:  # noqa: BLE001
        failures.append(f"用例异常: {exc}")
    status = "PASS" if not failures else "FAIL"
    log.append(f"[{status}] {case.name}: {'; '.join(failures) or 'ok'}")
    return not failures


def main() -> int:
    parser = argparse.ArgumentParser(description="M1-06 CLI 测试驱动")
    parser.add_argument("--case", help="只运行指定用例名")
    args = parser.parse_args()

    binary = ensure_binary()
    EVIDENCE.mkdir(parents=True, exist_ok=True)
    log: list[str] = []
    selected = [c for c in cases() if args.case is None or c.name == args.case]
    if not selected:
        print(f"没有匹配用例: {args.case}", file=sys.stderr)
        return 1

    passed = 0
    handles: list[MockHandle] = []
    for case in selected:
        handle = start_mock(case, EVIDENCE / case.name)
        if handle:
            handles.append(handle)
        if run_case(binary, case, handle, log):
            passed += 1
        if handle and not case.persistent:
            handle.stop()
            handles.remove(handle)

    for handle in handles:
        handle.stop()

    run_log = "\n".join(log)
    (EVIDENCE / "run-log.txt").write_text(run_log + "\n", encoding="utf-8")
    print(run_log)
    print(f"\n{passed}/{len(selected)} passed")
    return 0 if passed == len(selected) else 1


if __name__ == "__main__":
    sys.exit(main())
