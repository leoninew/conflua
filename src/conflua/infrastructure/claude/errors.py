class ClaudeConfigurationError(RuntimeError):
    pass


class ClaudeDisconnectedError(ConnectionError):
    pass


class ClaudeRejectedError(RuntimeError):
    pass
