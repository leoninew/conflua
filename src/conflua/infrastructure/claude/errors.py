from conflua.application.errors.members import ExpectedRuntimeUnavailableError


class ClaudeConfigurationError(RuntimeError, ExpectedRuntimeUnavailableError):
    pass


class ClaudeDisconnectedError(ConnectionError, ExpectedRuntimeUnavailableError):
    pass


class ClaudeRejectedError(RuntimeError, ExpectedRuntimeUnavailableError):
    pass
