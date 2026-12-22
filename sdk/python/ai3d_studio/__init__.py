"""AI-3D-Studio M3 Python SDK (stdio / Unix socket protocol v1 + shared command registry)."""

from .commands import COMMANDS, COMMANDS_PATH, registry
from .client import StudioClient, StudioError

__all__ = ["COMMANDS", "COMMANDS_PATH", "registry", "StudioClient", "StudioError"]
