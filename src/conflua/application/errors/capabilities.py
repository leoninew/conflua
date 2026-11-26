class CapabilityUnavailableError(RuntimeError):
    def __init__(self, message: str, *, code: str = "service_unavailable") -> None:
        super().__init__(message)
        self.code = code
