"""Unified command definitions shared with CLI and MCP.

The single source of truth is ``crates/studio-commands/commands.json`` in this
repository. CLI ``studio commands`` and MCP ``tools/list`` read the same file
from Rust; the SDK loads it at import time so tool names, transports, mutation
flags and input schemas cannot drift between layers.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any, Dict

COMMANDS_PATH = Path(__file__).resolve().parents[3] / "crates" / "studio-commands" / "commands.json"


def registry() -> Dict[str, Any]:
    return json.loads(COMMANDS_PATH.read_text(encoding="utf-8"))


_REG = registry()
COMMANDS: Dict[str, Dict[str, Any]] = {c["name"]: c for c in _REG["commands"]}

# These protocol methods are available both as CLI subcommands and as MCP tools.
PROTOCOL_METHODS = ("hello", "open", "status", "motion", "capture", "stop", "result", "metrics")
LOCAL_TOOL_PREFIXES = ("geometry.", "revision.", "script.", "demo.", "scene.")


def command_names():
    return list(COMMANDS.keys())


def local_commands():
    return [name for name, c in COMMANDS.items() if c.get("transport") == "local"]


def validate_arguments(name: str, arguments: Dict[str, Any]) -> None:
    spec = COMMANDS.get(name)
    if spec is None:
        raise ValueError(f"unknown command: {name}")
    missing = [k for k in spec.get("input_schema", {}).get("required", []) if arguments.get(k) is None]
    if missing:
        raise ValueError(f"command {name} missing required arguments: {', '.join(missing)}")
