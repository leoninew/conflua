class WorkspaceFilesError(RuntimeError):
    """Classified error raised by workspace file and Git operations."""

    def __init__(self, message: str, *, code: str, status_code: int) -> None:
        super().__init__(message)
        self.code = code
        self.status_code = status_code
