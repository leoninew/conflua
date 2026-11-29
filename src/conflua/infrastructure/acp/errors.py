from typing import Any


class AcpConfigurationError(RuntimeError):
    """Raised when an ACP executable or launch configuration is invalid."""


class AcpDisconnectedError(RuntimeError):
    """Raised when an ACP stdio transport closes or returns malformed data."""


class AcpRejectedError(RuntimeError):
    """Raised when an ACP server returns a JSON-RPC error object."""

    def __init__(self, message: str, code: int, data: Any = None) -> None:
        super().__init__(message)
        self.code = code
        self.data = data
