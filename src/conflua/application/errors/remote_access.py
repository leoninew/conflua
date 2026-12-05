class RemoteAccessError(RuntimeError):
    code: str

    def __init__(self, code: str, message: str) -> None:
        self.code = code
        super().__init__(message)


class InvalidRemoteConfigError(RemoteAccessError):
    def __init__(self, message: str) -> None:
        super().__init__("invalid_remote_config", message)


class PairingNotFoundError(RemoteAccessError):
    def __init__(self, request_id: str) -> None:
        super().__init__("pairing_not_found", f"Pairing request not found: {request_id}")


class PairingExpiredError(RemoteAccessError):
    def __init__(self, request_id: str) -> None:
        super().__init__("pairing_expired", f"Pairing request expired: {request_id}")


class PairingAlreadyDecidedError(RemoteAccessError):
    def __init__(self, request_id: str) -> None:
        super().__init__(
            "pairing_already_decided", f"Pairing request already decided: {request_id}"
        )


class GrantNotFoundError(RemoteAccessError):
    def __init__(self, grant_id: str) -> None:
        super().__init__("grant_not_found", f"Device grant not found: {grant_id}")
