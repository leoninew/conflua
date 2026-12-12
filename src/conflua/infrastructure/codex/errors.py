from conflua.application.errors.members import ExpectedRuntimeUnavailableError


class RpcRejectedError(RuntimeError):
    """The server returned an explicit JSON-RPC error response."""

    def __init__(self, message: str, code: int | None = None, data: object = None) -> None:
        super().__init__(message)
        self.code = code
        self.data = data


class RpcDisconnectedError(RuntimeError, ExpectedRuntimeUnavailableError):
    pass


class CodexDaemonNotRunningError(RpcDisconnectedError):
    """The shared Codex app-server daemon socket is unavailable or refused connection."""


class ProxyConfigurationError(OSError, ExpectedRuntimeUnavailableError):
    pass
