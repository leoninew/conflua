class ConfluaClientError(Exception):
    def __init__(
        self,
        exit_code: int,
        code: str,
        message: str,
        *,
        request_id: str | None = None,
        http_status: int | None = None,
        outcome: str | None = None,
    ) -> None:
        super().__init__(message)
        self.exit_code = exit_code
        self.request_id = request_id
        self.error: dict[str, object] = {"code": code, "message": message}
        if http_status is not None:
            self.error["httpStatus"] = http_status
        if outcome is not None:
            self.error["outcome"] = outcome
