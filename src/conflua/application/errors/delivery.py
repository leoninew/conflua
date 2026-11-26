from conflua.domain.rooms.models import SubmissionMethod


class QueueRejectedError(RuntimeError):
    pass


class ActivationRejectedError(RuntimeError):
    pass


class InputHistoryUnavailableError(RuntimeError):
    pass


class SubmissionRejectedError(RuntimeError):
    def __init__(self, message: str, method: SubmissionMethod | None = None) -> None:
        super().__init__(message)
        self.method = method


class SubmissionUnknownError(RuntimeError):
    def __init__(self, message: str, method: SubmissionMethod | None = None) -> None:
        super().__init__(message)
        self.method = method


class SubmissionDeferredError(RuntimeError):
    pass


class TargetSessionUnavailableError(QueueRejectedError):
    pass
