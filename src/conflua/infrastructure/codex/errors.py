class RpcRejectedError(RuntimeError):
    """The server returned an explicit JSON-RPC error response."""

    def __init__(self, message: str, code: int | None = None, data: object = None) -> None:
        super().__init__(message)
        self.code = code
        self.data = data


class RpcDisconnectedError(RuntimeError):
    pass


class ProxyConfigurationError(OSError):
    pass
