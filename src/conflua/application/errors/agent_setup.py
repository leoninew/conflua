from __future__ import annotations


class AgentSetupError(RuntimeError):
    code: str

    def __init__(self, code: str, message: str) -> None:
        self.code = code
        super().__init__(message)


class LocalOnlyOperationError(AgentSetupError):
    def __init__(
        self, message: str = "This operation is only available on the local Conflua host"
    ) -> None:
        super().__init__("local_only_operation", message)


class AgentInstallConflictError(AgentSetupError):
    def __init__(self, runtime: str, message: str | None = None) -> None:
        self.runtime = runtime
        super().__init__(
            "agent_install_in_progress",
            message or f"An installation job is already running for {runtime}",
        )


class AgentInstallNotFoundError(AgentSetupError):
    def __init__(self, runtime: str, message: str | None = None) -> None:
        self.runtime = runtime
        super().__init__(
            "agent_install_not_found",
            message or f"No installation job found for {runtime}",
        )


class AgentNotInstalledError(AgentSetupError):
    def __init__(self, runtime: str, message: str | None = None) -> None:
        self.runtime = runtime
        super().__init__(
            "agent_not_installed",
            message or f"Agent runtime {runtime} is not installed",
        )


class InstallerUnavailableError(AgentSetupError):
    def __init__(self, message: str) -> None:
        super().__init__("installer_unavailable", message)


class LoginTerminalUnavailableError(AgentSetupError):
    def __init__(self, message: str) -> None:
        super().__init__("login_terminal_unavailable", message)
