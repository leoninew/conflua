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


class GatewayNotFoundError(RemoteAccessError):
    def __init__(self, gateway_id: str) -> None:
        super().__init__("gateway_not_found", f"Gateway not found: {gateway_id}")


class GatewayAlreadyExistsError(RemoteAccessError):
    def __init__(self, url: str) -> None:
        super().__init__("gateway_already_exists", f"Gateway already exists: {url}")


class GatewayInUseError(RemoteAccessError):
    def __init__(self, gateway_id: str) -> None:
        super().__init__("gateway_in_use", f"Active gateway cannot be deleted: {gateway_id}")


class DeviceAuthError(RemoteAccessError):
    def __init__(self, status_code: int, code: str, message: str | None = None) -> None:
        self.status_code = status_code
        super().__init__(code, message or code)
