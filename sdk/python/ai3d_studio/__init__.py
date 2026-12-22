"""AI-3D-Studio M3 Python SDK (Unix socket / Windows named pipe protocol v1 + shared command registry)."""

from .commands import COMMANDS, COMMANDS_PATH, registry
from .client import StudioClient, StudioError, default_endpoint, is_named_pipe, named_pipe_name

__all__ = ["COMMANDS", "COMMANDS_PATH", "registry", "StudioClient", "StudioError", "default_endpoint", "is_named_pipe", "named_pipe_name"]
