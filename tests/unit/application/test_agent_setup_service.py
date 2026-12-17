from __future__ import annotations

from collections.abc import Callable
from datetime import UTC, datetime
from threading import Event

import pytest
from pydantic import ValidationError

from conflua.application.agent_setup.ports import (
    InstallCancellation,
    InstallExecutionResult,
    ProbeSnapshot,
)
from conflua.application.agent_setup.service import AgentSetupService
from conflua.application.dto.agent_setup import (
    AgentInstallGuide,
    AgentPrerequisite,
    AgentSetupPlatform,
    StartAgentInstallRequest,
)
from conflua.application.dto.preferences import (
    AgentPreferences,
    AntigravityAgentPreferences,
    ClaudeAgentPreferences,
    CodexAgentPreferences,
    GrokAgentPreferences,
    Preferences,
)
from conflua.application.errors.agent_setup import (
    AgentInstallConflictError,
    AgentInstallNotFoundError,
    AgentNotInstalledError,
    InstallerUnavailableError,
    LoginTerminalUnavailableError,
)
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.agent_setup.catalog import build_install_guide


class FakePreferencesProvider:
    def __init__(self, preferences: Preferences | None = None) -> None:
        self.preferences = preferences or Preferences(
            language="zh-CN",
            resolvedLanguage="zh-CN",
            theme="system",
            userName="",
            agents=AgentPreferences(
                codex=CodexAgentPreferences(path="codex", HTTPS_PROXY="http://127.0.0.1:7897"),
                antigravity=AntigravityAgentPreferences(path="agy"),
                grok=GrokAgentPreferences(path="grok"),
                claude=ClaudeAgentPreferences(path="claude"),
            ),
        )

    def get(self) -> Preferences:
        return self.preferences


class FakeInspector:
    def __init__(
        self,
        *,
        platform: AgentSetupPlatform = "windows",
        can_install: bool = True,
        can_open_terminal: bool = True,
    ) -> None:
        self._platform: AgentSetupPlatform = platform
        self._can_install = can_install
        self._can_open_terminal = can_open_terminal
        self.probe_calls: list[tuple[AgentRuntime, str]] = []
        self.snapshots: dict[AgentRuntime, ProbeSnapshot] = {
            "codex": ProbeSnapshot(
                runtime="codex",
                status="missing",
                configured_path="codex",
            ),
            "antigravity": ProbeSnapshot(
                runtime="antigravity",
                status="installed",
                configured_path="agy",
                resolved_path=r"C:\Users\demo\AppData\Local\agy\bin\agy.exe",
                version="1.2.3",
            ),
            "grok": ProbeSnapshot(
                runtime="grok",
                status="invalid_path",
                configured_path=r"C:\missing\grok.exe",
                detected_default_path=r"C:\Users\demo\.grok\bin\grok.exe",
            ),
            "claude": ProbeSnapshot(
                runtime="claude",
                status="missing",
                configured_path="claude",
                prerequisites=(
                    AgentPrerequisite(
                        id="git-bash",
                        satisfied=False,
                        required=True,
                        docsUrl="https://git-scm.com/downloads/win",
                    ),
                ),
            ),
        }

    @property
    def platform(self) -> AgentSetupPlatform:
        return self._platform

    def can_install(self) -> bool:
        return self._can_install

    def can_open_login_terminal(self) -> bool:
        return self._can_open_terminal

    def build_guide(self, runtime: AgentRuntime) -> AgentInstallGuide:
        return build_install_guide(runtime, self._platform)

    def probe(self, runtime: AgentRuntime, configured_path: str) -> ProbeSnapshot:
        self.probe_calls.append((runtime, configured_path))
        template = self.snapshots[runtime]
        return ProbeSnapshot(
            runtime=runtime,
            status=template.status,
            configured_path=configured_path,
            resolved_path=template.resolved_path,
            detected_default_path=template.detected_default_path,
            version=template.version,
            prerequisites=template.prerequisites,
        )


class FakeInstaller:
    def __init__(self) -> None:
        self.available_error: Exception | None = None
        self.run_handler: (
            Callable[
                [AgentRuntime, str, float, Callable[[str], None], InstallCancellation],
                InstallExecutionResult,
            ]
            | None
        ) = None
        self.login_calls: list[tuple[AgentRuntime, str, str]] = []
        self.login_error: Exception | None = None

    def ensure_install_available(self, runtime: AgentRuntime) -> None:
        del runtime
        if self.available_error is not None:
            raise self.available_error

    def run_install(
        self,
        runtime: AgentRuntime,
        *,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        if self.run_handler is not None:
            return self.run_handler(runtime, https_proxy, timeout, on_log, cancellation)
        on_log("==> Installing...")
        return InstallExecutionResult(exit_code=0)

    def open_login_terminal(
        self,
        runtime: AgentRuntime,
        resolved_path: str,
        *,
        https_proxy: str,
    ) -> str:
        self.login_calls.append((runtime, resolved_path, https_proxy))
        if self.login_error is not None:
            raise self.login_error
        return f"{runtime} login"


def _wait_for_terminal(service: AgentSetupService, runtime: AgentRuntime) -> None:
    for _ in range(200):
        status = service.get_install_status(runtime)
        if status.job is not None and status.job.status != "running":
            return
        Event().wait(0.01)
    raise AssertionError(f"Install job for {runtime} did not reach terminal state in time")


def test_start_install_request_strict_validation() -> None:
    req = StartAgentInstallRequest.model_validate({"confirmed": True})
    assert req.confirmed is True
    for payload in (
        {},
        {"confirmed": False},
        {"confirmed": 1},
        {"confirmed": "true"},
        {"confirmed": True, "url": "https://evil.example/install.sh"},
    ):
        with pytest.raises(ValidationError):
            StartAgentInstallRequest.model_validate(payload)


def test_dto_json_camel_case_contract_and_remote_access_masking() -> None:
    prefs = FakePreferencesProvider()
    inspector = FakeInspector(platform="windows")
    installer = FakeInstaller()
    service = AgentSetupService(
        prefs,
        inspector,
        installer,
        now=lambda: datetime(2026, 12, 17, 1, 0, 0, tzinfo=UTC),
    )

    snapshot = service.get_all_setup(local_access=True)
    dumped = snapshot.model_dump(mode="json", by_alias=True)
    assert set(dumped.keys()) == {"platform", "canInstall", "canOpenLoginTerminal", "agents"}
    assert dumped["platform"] == "windows"
    assert dumped["canInstall"] is True
    assert dumped["canOpenLoginTerminal"] is True
    assert list(dumped["agents"].keys()) == ["codex", "antigravity", "grok", "claude"]

    codex_json = dumped["agents"]["codex"]
    assert set(codex_json.keys()) == {
        "runtime",
        "status",
        "configuredPath",
        "resolvedPath",
        "detectedDefaultPath",
        "version",
        "httpsProxy",
        "prerequisites",
        "guide",
        "installJob",
    }
    assert codex_json["httpsProxy"] == "http://127.0.0.1:7897"
    assert set(codex_json["guide"].keys()) == {
        "docsUrl",
        "recommended",
        "alternatives",
        "loginCommand",
        "verifyCommand",
    }
    assert set(codex_json["guide"]["recommended"].keys()) == {
        "id",
        "shell",
        "command",
        "sourceDomain",
        "targetDir",
        "requiresNode",
    }
    assert dumped["agents"]["claude"]["prerequisites"] == [
        {
            "id": "git-bash",
            "satisfied": False,
            "required": True,
            "docsUrl": "https://git-scm.com/downloads/win",
        }
    ]

    # Run a local install so an install job exists, then verify remote view masks it.
    service.start_install("codex")
    _wait_for_terminal(service, "codex")

    remote_snapshot = service.get_all_setup(local_access=False)
    assert remote_snapshot.can_install is False
    assert remote_snapshot.can_open_login_terminal is False
    assert remote_snapshot.agents["codex"].install_job is None

    remote_detail = service.get_agent_setup("codex", local_access=False)
    assert remote_detail.can_install is False
    assert remote_detail.can_open_login_terminal is False
    assert remote_detail.agent.install_job is None

    remote_status = service.get_install_status("codex", local_access=False)
    assert remote_status.job is None
    assert remote_status.agent is None


def test_probe_ttl_cache_refresh_and_configured_path_change() -> None:
    current_time = [100.0]
    prefs = FakePreferencesProvider()
    inspector = FakeInspector()
    service = AgentSetupService(
        prefs,
        inspector,
        FakeInstaller(),
        cache_ttl_seconds=15.0,
        clock=lambda: current_time[0],
    )

    service.get_agent_setup("codex")
    assert len(inspector.probe_calls) == 1

    # Within TTL: uses cache.
    current_time[0] = 110.0
    service.get_agent_setup("codex")
    assert len(inspector.probe_calls) == 1

    # Explicit refresh bypasses cache.
    service.get_agent_setup("codex", refresh=True)
    assert len(inspector.probe_calls) == 2

    # Changing configured path automatically invalidates cache.
    prefs.preferences = prefs.preferences.model_copy(
        update={
            "agents": prefs.preferences.agents.model_copy(
                update={"codex": CodexAgentPreferences(path=r"C:\custom\codex.exe")}
            )
        }
    )
    service.get_agent_setup("codex")
    assert len(inspector.probe_calls) == 3
    assert inspector.probe_calls[-1] == ("codex", r"C:\custom\codex.exe")

    # After TTL expires: re-probes.
    current_time[0] = 130.0
    service.get_agent_setup("codex")
    assert len(inspector.probe_calls) == 4

    # Manual invalidation forces re-probe.
    service.invalidate_cache("codex")
    service.get_agent_setup("codex")
    assert len(inspector.probe_calls) == 5


def test_install_lifecycle_reprobes_triggers_plugin_sync_and_streams_bounded_logs() -> None:
    prefs = FakePreferencesProvider()
    inspector = FakeInspector()
    installer = FakeInstaller()
    synced_runtimes: list[AgentRuntime] = []
    started = Event()
    proceed = Event()
    seen_proxy: list[str] = []

    def handler(
        runtime: AgentRuntime,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        del timeout, cancellation
        seen_proxy.append(https_proxy)
        on_log("line-0")
        on_log("x" * 600)  # exceeds 500-char line limit
        started.set()
        assert proceed.wait(timeout=5.0)
        for idx in range(2, 410):
            on_log(f"line-{idx}")
        # Simulate binary becoming installed before installer exits
        inspector.snapshots[runtime] = ProbeSnapshot(
            runtime=runtime,
            status="installed",
            configured_path="codex",
            resolved_path=r"C:\Users\demo\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe",
            version="0.118.0",
        )
        return InstallExecutionResult(exit_code=0)

    def record_sync(runtime: AgentRuntime) -> bool:
        synced_runtimes.append(runtime)
        return True

    installer.run_handler = handler
    service = AgentSetupService(
        prefs,
        inspector,
        installer,
        on_install_succeeded=record_sync,
        max_log_lines=400,
        max_log_line_length=500,
    )

    resp = service.start_install("codex")
    assert resp.job is not None
    assert resp.job.status == "running"
    assert resp.job.using_proxy is True
    assert started.wait(timeout=5.0)

    # Concurrent install on same runtime raises conflict (409).
    with pytest.raises(AgentInstallConflictError) as conflict_exc:
        service.start_install("codex")
    assert conflict_exc.value.code == "agent_install_in_progress"

    # Incremental polling while running returns agent=None.
    mid = service.get_install_status("codex", after=0)
    assert mid.agent is None
    assert mid.job is not None
    assert mid.job.status == "running"
    assert mid.job.log_cursor == 2
    assert mid.job.logs[0] == "line-0"
    assert len(mid.job.logs[1]) == 500

    proceed.set()
    _wait_for_terminal(service, "codex")

    # Incremental poll from previous cursor gets only remaining buffered lines.
    final = service.get_install_status("codex", after=405)
    assert final.job is not None
    assert final.job.status == "succeeded"
    assert final.job.exit_code == 0
    assert final.job.log_cursor == 410
    assert final.job.logs_truncated is True
    assert final.job.logs == [f"line-{idx}" for idx in range(405, 410)]
    assert final.job.plugin_sync_triggered is True
    assert synced_runtimes == ["codex"]
    assert seen_proxy == ["http://127.0.0.1:7897"]

    # Terminal status embeds fresh agent probe snapshot.
    assert final.agent is not None
    assert final.agent.status == "installed"
    assert final.agent.version == "0.118.0"
    assert final.agent.resolved_path == (
        r"C:\Users\demo\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe"
    )

    # Full snapshot without after returns capped 400 lines.
    full = service.get_install_status("codex")
    assert full.job is not None
    assert len(full.job.logs) == 400
    assert full.job.logs[0] == "line-10"
    assert full.job.logs[-1] == "line-409"

    # Verify camelCase serialization of AgentInstallJob.
    job_json = final.job.model_dump(mode="json", by_alias=True)
    assert set(job_json.keys()) == {
        "jobId",
        "runtime",
        "status",
        "usingProxy",
        "startedAt",
        "finishedAt",
        "exitCode",
        "errorCode",
        "errorMessage",
        "logCursor",
        "logs",
        "logsTruncated",
        "pluginSyncTriggered",
    }


def test_install_exit_zero_but_still_missing_does_not_fake_installed_or_trigger_sync() -> None:
    prefs = FakePreferencesProvider()
    inspector = FakeInspector()
    installer = FakeInstaller()
    sync_calls: list[AgentRuntime] = []

    def record_sync(runtime: AgentRuntime) -> bool:
        sync_calls.append(runtime)
        return True

    service = AgentSetupService(
        prefs,
        inspector,
        installer,
        on_install_succeeded=record_sync,
    )

    service.start_install("codex")
    _wait_for_terminal(service, "codex")

    status = service.get_install_status("codex")
    assert status.job is not None
    assert status.job.status == "succeeded"
    assert status.job.exit_code == 0
    assert status.job.plugin_sync_triggered is False
    assert any("not detected" in line for line in status.job.logs)
    assert status.agent is not None
    assert status.agent.status == "missing"
    assert sync_calls == []


def test_install_failure_timeout_and_unavailable_errors() -> None:
    prefs = FakePreferencesProvider()
    inspector = FakeInspector()
    installer = FakeInstaller()
    installer.available_error = InstallerUnavailableError("missing powershell")
    service = AgentSetupService(prefs, inspector, installer)

    with pytest.raises(InstallerUnavailableError) as unavailable:
        service.start_install("codex")
    assert unavailable.value.code == "installer_unavailable"
    assert service.get_install_status("codex").job is None

    # Non-zero exit -> failed
    installer.available_error = None
    installer.run_handler = lambda *_args: InstallExecutionResult(exit_code=2)
    service.start_install("codex")
    _wait_for_terminal(service, "codex")
    failed = service.get_install_status("codex")
    assert failed.job is not None
    assert failed.job.status == "failed"
    assert failed.job.exit_code == 2
    assert failed.job.error_code == "install_failed"

    # Timeout -> failed with install_timeout
    installer.run_handler = lambda *_args: InstallExecutionResult(
        exit_code=None,
        timed_out=True,
        error_code="install_timeout",
        error_message="Installation timed out",
    )
    service.start_install("codex")
    _wait_for_terminal(service, "codex")
    timed_out = service.get_install_status("codex")
    assert timed_out.job is not None
    assert timed_out.job.status == "failed"
    assert timed_out.job.error_code == "install_timeout"


def test_cancel_install_and_close_terminate_running_jobs() -> None:
    prefs = FakePreferencesProvider()
    inspector = FakeInspector()
    installer = FakeInstaller()
    started = Event()
    terminated = Event()

    def blocking_install(
        runtime: AgentRuntime,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        del runtime, https_proxy, timeout
        on_log("running...")
        cancellation.register(terminated.set)
        started.set()
        terminated.wait(timeout=5.0)
        return InstallExecutionResult(exit_code=1, cancelled=cancellation.is_cancelled)

    installer.run_handler = blocking_install
    service = AgentSetupService(prefs, inspector, installer)

    with pytest.raises(AgentInstallNotFoundError) as not_found:
        service.cancel_install("codex")
    assert not_found.value.code == "agent_install_not_found"

    service.start_install("codex")
    assert started.wait(timeout=5.0)

    cancelled = service.cancel_install("codex")
    assert terminated.is_set()
    assert cancelled.job is not None
    assert cancelled.job.status == "cancelled"
    assert cancelled.job.error_code == "install_cancelled"

    # Verify close() cancels any active job on shutdown.
    started.clear()
    terminated.clear()
    service.start_install("grok")
    assert started.wait(timeout=5.0)
    service.close(wait_timeout=2.0)
    assert terminated.is_set()
    grok_status = service.get_install_status("grok")
    assert grok_status.job is not None
    assert grok_status.job.status == "cancelled"


def test_open_login_terminal_checks_installation_and_forwards_proxy() -> None:
    prefs = FakePreferencesProvider(
        Preferences(
            language="en",
            resolvedLanguage="en",
            theme="dark",
            userName="",
            agents=AgentPreferences(
                codex=CodexAgentPreferences(path="codex", HTTPS_PROXY="http://127.0.0.1:7897"),
                antigravity=AntigravityAgentPreferences(
                    path="agy", HTTPS_PROXY="http://127.0.0.1:8080"
                ),
            ),
        )
    )
    inspector = FakeInspector()
    installer = FakeInstaller()
    service = AgentSetupService(prefs, inspector, installer)

    # Missing codex raises 409 agent_not_installed
    with pytest.raises(AgentNotInstalledError) as not_installed:
        service.open_login_terminal("codex")
    assert not_installed.value.code == "agent_not_installed"

    # Installed antigravity launches with proxy
    result = service.open_login_terminal("antigravity")
    assert result.launched is True
    assert result.command == "antigravity login"
    assert installer.login_calls == [
        (
            "antigravity",
            r"C:\Users\demo\AppData\Local\agy\bin\agy.exe",
            "http://127.0.0.1:8080",
        )
    ]

    # Terminal unavailable propagates 503 error
    installer.login_error = LoginTerminalUnavailableError("no terminal")
    with pytest.raises(LoginTerminalUnavailableError) as unavailable:
        service.open_login_terminal("antigravity")
    assert unavailable.value.code == "login_terminal_unavailable"
