from __future__ import annotations

import io
import os
import shutil
import signal
import subprocess
import sys
import urllib.request
from collections.abc import Callable
from pathlib import Path
from threading import Event, Thread
from typing import Any
from unittest.mock import Mock

import pytest

from conflua.application.agent_setup.ports import InstallCancellation
from conflua.application.dto.agent_setup import AgentSetupPlatform
from conflua.application.errors.agent_setup import (
    InstallerUnavailableError,
    LoginTerminalUnavailableError,
)
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.acp.errors import AcpConfigurationError
from conflua.infrastructure.acp.rpc import resolve_acp_command
from conflua.infrastructure.agent_setup.catalog import (
    AGENT_RUNTIMES,
    build_install_guide,
    check_prerequisites,
    get_platform_spec,
)
from conflua.infrastructure.agent_setup.locator import (
    parse_version_output,
    probe_agent_version,
    resolve_agent_executable,
)
from conflua.infrastructure.agent_setup.runner import (
    LocalAgentEnvironmentInspector,
    LocalAgentInstaller,
    build_install_env,
    build_proxy_env,
    build_windows_wrapper_script,
)
from conflua.infrastructure.claude.errors import ClaudeConfigurationError
from conflua.infrastructure.claude.protocol import resolve_claude_command
from conflua.infrastructure.codex.errors import ProxyConfigurationError
from conflua.infrastructure.codex.rpc import resolve_codex_command


@pytest.mark.parametrize("platform", ["windows", "macos", "linux"])
@pytest.mark.parametrize("runtime", AGENT_RUNTIMES)
def test_catalog_guides_match_static_whitelist_and_no_node_required(
    runtime: AgentRuntime, platform: AgentSetupPlatform
) -> None:
    guide = build_install_guide(runtime, platform)
    spec = get_platform_spec(runtime, platform)
    assert spec.script_url.startswith("https://")
    assert guide.recommended.id == "native"
    assert guide.recommended.requires_node is False
    assert guide.recommended.source_domain in spec.script_url
    assert guide.recommended.command == spec.display_command
    assert guide.docs_url.startswith("https://")
    assert guide.login_command
    assert guide.verify_command


def test_catalog_windows_claude_git_bash_prerequisite(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(shutil, "which", lambda _cmd: None)
    empty_env = {"ProgramFiles": str(tmp_path / "pf"), "LOCALAPPDATA": str(tmp_path / "local")}
    prereqs = check_prerequisites("claude", "windows", env=empty_env)
    assert len(prereqs) == 1
    assert prereqs[0].id == "git-bash"
    assert prereqs[0].satisfied is False
    assert prereqs[0].required is True
    assert prereqs[0].docs_url == "https://git-scm.com/downloads/win"

    # Satisfied when Git Bash exists under ProgramFiles\Git\bin\bash.exe
    git_bash = tmp_path / "pf" / "Git" / "bin" / "bash.exe"
    git_bash.parent.mkdir(parents=True)
    git_bash.touch()
    satisfied = check_prerequisites("claude", "windows", env=empty_env)
    assert satisfied[0].satisfied is True

    # Non-windows or non-claude has no prerequisites
    assert check_prerequisites("claude", "macos", env=empty_env) == ()
    assert check_prerequisites("codex", "windows", env=empty_env) == ()


def test_locator_explicit_invalid_path_detects_default_executable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    local_app_data = tmp_path / "Local"
    default_codex = local_app_data / "Programs" / "OpenAI" / "Codex" / "bin" / "codex.exe"
    custom_missing = str(tmp_path / "missing" / "codex.exe")

    monkeypatch.setattr(
        shutil,
        "which",
        lambda target: str(default_codex) if target == str(default_codex) else None,
    )

    probe = resolve_agent_executable(
        "codex",
        custom_missing,
        platform="windows",
        home=tmp_path,
        env={"LOCALAPPDATA": str(local_app_data)},
    )
    assert probe.status == "invalid_path"
    assert probe.resolved_path is None
    assert probe.detected_default_path == str(default_codex)


def test_locator_bare_command_falls_back_to_refreshed_registry_path_and_default_dirs(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    registry_bin = tmp_path / "Profile" / "custom-bin"
    registry_codex = registry_bin / "codex.exe"
    monkeypatch.setattr(
        "conflua.infrastructure.agent_setup.locator._read_windows_registry_path",
        lambda: [f"%USERPROFILE%{os.sep}custom-bin"],
    )
    monkeypatch.setenv("USERPROFILE", str(tmp_path / "Profile"))
    monkeypatch.setattr(
        shutil,
        "which",
        lambda target: str(registry_codex) if target == str(registry_codex) else None,
    )

    probe = resolve_agent_executable("codex", "codex", platform="windows", home=tmp_path)
    assert probe.status == "installed"
    assert probe.resolved_path == str(registry_codex)

    # Without registry match, falls back to official Windows default dir for agy
    local_app_data = tmp_path / "Local"
    default_agy = local_app_data / "agy" / "bin" / "agy.exe"
    monkeypatch.setattr(
        shutil,
        "which",
        lambda target: str(default_agy) if target == str(default_agy) else None,
    )
    agy_probe = resolve_agent_executable(
        "antigravity",
        "agy",
        platform="windows",
        home=tmp_path,
        env={"LOCALAPPDATA": str(local_app_data)},
    )
    assert agy_probe.status == "installed"
    assert agy_probe.resolved_path == str(default_agy)


def test_runtime_command_resolvers_share_fallback_and_preserve_shim_security(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    local_app_data = tmp_path / "Local"
    codex_exe = local_app_data / "Programs" / "OpenAI" / "Codex" / "bin" / "codex.exe"
    agy_exe = local_app_data / "agy" / "bin" / "agy.exe"
    claude_exe = tmp_path / ".local" / "bin" / "claude.exe"

    monkeypatch.setattr(sys, "platform", "win32")
    monkeypatch.setattr(Path, "home", lambda: tmp_path)
    monkeypatch.setenv("LOCALAPPDATA", str(local_app_data))
    monkeypatch.setattr(
        "conflua.infrastructure.agent_setup.locator._read_windows_registry_path",
        lambda: [],
    )
    known = {str(codex_exe), str(agy_exe), str(claude_exe)}
    monkeypatch.setattr(shutil, "which", lambda target: target if target in known else None)

    assert resolve_codex_command(["codex", "app-server", "proxy"]) == [
        str(codex_exe),
        "app-server",
        "proxy",
    ]
    assert resolve_acp_command(["agy", "acp", "--stdio"], runtime_label="Antigravity") == [
        str(agy_exe),
        "acp",
        "--stdio",
    ]
    assert resolve_claude_command(["claude", "-p"]) == [str(claude_exe), "-p"]

    # Security checks on .bat / .ps1 / untrusted shims remain intact
    with pytest.raises(ProxyConfigurationError):
        resolve_codex_command([str(tmp_path / "evil.bat")])
    with pytest.raises(AcpConfigurationError):
        resolve_acp_command([str(tmp_path / "agy.ps1")], runtime_label="Antigravity")
    with pytest.raises(ClaudeConfigurationError):
        resolve_claude_command([str(tmp_path / "claude.ps1")])


def test_version_probe_extracts_semver_truncates_fallback_and_ignores_failures(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    assert parse_version_output("codex-cli v0.118.0-beta.1\n") == "0.118.0-beta.1"
    assert parse_version_output("", "agy 1.4.2 (build 9)") == "1.4.2"
    long_line = "custom-build " + ("a" * 120)
    parsed_long = parse_version_output(long_line)
    assert parsed_long is not None and len(parsed_long) == 80
    assert parse_version_output("   \n") is None

    monkeypatch.setenv("ORCA_PANE_KEY", "pane-leak")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "0.9.0")
    monkeypatch.setenv("CONFLUA_PROBE_KEEP", "yes")
    monkeypatch.setattr(
        "conflua.infrastructure.agent_setup.locator._wrap_runtime_command",
        lambda _rt, cmd: cmd,
    )
    run_mock = Mock(
        return_value=subprocess.CompletedProcess([], 0, stdout="codex 0.118.0\n", stderr="")
    )
    monkeypatch.setattr(subprocess, "run", run_mock)
    assert probe_agent_version("codex", "/bin/codex") == "0.118.0"
    codex_probe_env = run_mock.call_args.kwargs["env"]
    assert isinstance(codex_probe_env, dict)
    assert not any(key.upper().startswith("ORCA_") for key in codex_probe_env)
    assert not any(
        key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in codex_probe_env
    )
    assert codex_probe_env["CONFLUA_PROBE_KEEP"] == "yes"

    run_mock.reset_mock()
    assert probe_agent_version("antigravity", "/bin/agy") == "0.118.0"
    agy_probe_env = run_mock.call_args.kwargs["env"]
    assert isinstance(agy_probe_env, dict)
    assert agy_probe_env["AGY_CLI_DISABLE_AUTO_UPDATE"] == "true"
    assert not any(key.upper().startswith("ORCA_") for key in agy_probe_env)

    # Failure or timeout returns None without raising
    monkeypatch.setattr(
        subprocess,
        "run",
        Mock(side_effect=subprocess.TimeoutExpired(["codex", "--version"], 3.0)),
    )
    assert probe_agent_version("codex", "/bin/codex") is None


def test_build_install_env_sets_non_interactive_and_proxy() -> None:
    codex_env = build_install_env(
        "codex",
        https_proxy="http://127.0.0.1:7897",
        base_env={
            "EXISTING": "1",
            "PATH": "/usr/bin",
            "ORCA_PANE_KEY": "pane-1",
            "orca_tab_id": "tab-1",
            "TERM_PROGRAM": "Orca",
            "TERM_PROGRAM_VERSION": "0.9.0",
        },
    )
    assert codex_env["EXISTING"] == "1"
    assert codex_env["PATH"] == "/usr/bin"
    assert "ORCA_PANE_KEY" not in codex_env
    assert "orca_tab_id" not in codex_env
    assert "TERM_PROGRAM" not in codex_env
    assert "TERM_PROGRAM_VERSION" not in codex_env
    assert codex_env["NO_COLOR"] == "1"
    assert codex_env["CI"] == "1"
    assert codex_env["CODEX_NON_INTERACTIVE"] == "1"
    assert codex_env["HTTPS_PROXY"] == "http://127.0.0.1:7897"
    assert codex_env["https_proxy"] == "http://127.0.0.1:7897"
    assert codex_env["HTTP_PROXY"] == "http://127.0.0.1:7897"
    assert codex_env["http_proxy"] == "http://127.0.0.1:7897"

    claude_env = build_install_env("claude", https_proxy="", base_env={})
    assert "CODEX_NON_INTERACTIVE" not in claude_env
    assert "HTTPS_PROXY" not in claude_env

    proxy_env = build_proxy_env(
        "http://127.0.0.1:8888",
        base_env={
            "PATH": "/usr/bin",
            "ORCA_AGENT_PANE": "pane-2",
            "TERM_PROGRAM": "WezTerm",
            "TERM_PROGRAM_VERSION": "2026",
        },
    )
    assert proxy_env["PATH"] == "/usr/bin"
    assert "ORCA_AGENT_PANE" not in proxy_env
    assert proxy_env["TERM_PROGRAM"] == "WezTerm"
    assert proxy_env["TERM_PROGRAM_VERSION"] == "2026"
    assert proxy_env["HTTPS_PROXY"] == "http://127.0.0.1:8888"


def test_windows_wrapper_script_sets_tls12_proxy_and_escapes_single_quotes() -> None:
    script = build_windows_wrapper_script(Path(r"C:\Users\O'Brien\temp\install.ps1"))
    assert (
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12" in script
    )
    assert (
        "[System.Net.WebRequest]::DefaultWebProxy = "
        "New-Object System.Net.WebProxy($env:HTTPS_PROXY)" in script
    )
    assert r"& 'C:\Users\O''Brien\temp\install.ps1'" in script


class FakePopen:
    def __init__(
        self,
        argv: list[str],
        *,
        lines: list[str] | None = None,
        returncode: int = 0,
        block_event: Event | None = None,
        on_kill: Callable[[], None] | None = None,
        pid: int = 43210,
    ) -> None:
        self.argv = argv
        self.pid = pid
        self._returncode = returncode
        self._finished = False
        self._block_event = block_event
        self._on_kill = on_kill
        self.stdout = self._iter_lines(lines or [])

    def _iter_lines(self, lines: list[str]) -> Any:
        class _Stream:
            def __init__(self, owner: FakePopen, items: list[str]) -> None:
                self._owner = owner
                self._items = list(items)
                self._closed = False

            def __iter__(self) -> _Stream:
                return self

            def __next__(self) -> str:
                if self._items:
                    return self._items.pop(0)
                if self._owner._block_event is not None:
                    self._owner._block_event.wait(timeout=5.0)
                    self._owner._block_event = None
                raise StopIteration

            def close(self) -> None:
                self._closed = True

        return _Stream(self, lines)

    def poll(self) -> int | None:
        return self._returncode if self._finished else None

    def wait(self, timeout: float | None = None) -> int:
        if self._block_event is not None and not self._block_event.wait(timeout=timeout):
            raise subprocess.TimeoutExpired(self.argv, timeout or 0)
        self._finished = True
        return self._returncode

    def kill(self) -> None:
        if self._on_kill is not None:
            self._on_kill()
        if self._block_event is not None:
            self._block_event.set()
        self._finished = True


def test_windows_installer_uses_curl_and_pwsh_wrapper_with_proxy(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    which_map = {
        "pwsh": r"C:\Program Files\PowerShell\7\pwsh.exe",
        "powershell.exe": r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        "curl.exe": r"C:\Windows\System32\curl.exe",
    }
    monkeypatch.setattr(shutil, "which", lambda cmd: which_map.get(cmd))

    invocations: list[tuple[list[str], dict[str, Any]]] = []
    wrapper_contents: list[str] = []

    def fake_popen(argv: list[str], **kwargs: Any) -> FakePopen:
        invocations.append((list(argv), kwargs))
        if argv[0] == which_map["curl.exe"]:
            output_path = Path(argv[argv.index("--output") + 1])
            output_path.write_text("Write-Output 'ok'\n", encoding="utf-8")
            return FakePopen(argv, lines=[], returncode=0)
        wrapper_path = Path(argv[argv.index("-File") + 1])
        wrapper_contents.append(wrapper_path.read_text(encoding="utf-8-sig"))
        return FakePopen(argv, lines=["Installing Codex...\n", "Done!\n"], returncode=0)

    monkeypatch.setattr(subprocess, "Popen", fake_popen)

    logs: list[str] = []
    installer = LocalAgentInstaller(platform="windows", env={"PATH": ""}, temp_root=tmp_path)
    result = installer.run_install(
        "codex",
        https_proxy="http://127.0.0.1:7897",
        timeout=30.0,
        on_log=logs.append,
        cancellation=InstallCancellation(),
    )

    assert result.exit_code == 0
    assert result.cancelled is False
    assert result.timed_out is False
    assert len(invocations) == 2

    curl_argv, curl_kwargs = invocations[0]
    assert curl_argv[:3] == [which_map["curl.exe"], "-fsSL", "--output"]
    assert curl_argv[-1] == "https://chatgpt.com/codex/install.ps1"
    assert curl_kwargs["env"]["HTTPS_PROXY"] == "http://127.0.0.1:7897"
    assert curl_kwargs["env"]["CODEX_NON_INTERACTIVE"] == "1"

    ps_argv, ps_kwargs = invocations[1]
    assert ps_argv[:5] == [
        which_map["pwsh"],
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
    ]
    assert ps_argv[5] == "-File"
    assert ps_kwargs["env"]["HTTPS_PROXY"] == "http://127.0.0.1:7897"
    assert len(wrapper_contents) == 1
    assert "DefaultWebProxy" in wrapper_contents[0]
    assert any("Installing Codex..." in line for line in logs)
    # Temporary install directory was cleaned up
    assert list(tmp_path.iterdir()) == []


def test_windows_installer_falls_back_to_urllib_when_curl_missing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    which_map = {"powershell.exe": r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"}
    monkeypatch.setattr(shutil, "which", lambda cmd: which_map.get(cmd))

    opened_urls: list[str] = []
    proxy_handlers: list[urllib.request.ProxyHandler] = []

    class FakeOpener:
        def open(self, request: urllib.request.Request, timeout: float = 0) -> io.BytesIO:
            del timeout
            opened_urls.append(request.full_url)
            return io.BytesIO(b"Write-Output 'downloaded'\n")

    def fake_build_opener(*handlers: urllib.request.BaseHandler) -> FakeOpener:
        for h in handlers:
            if isinstance(h, urllib.request.ProxyHandler):
                proxy_handlers.append(h)
        return FakeOpener()

    monkeypatch.setattr(urllib.request, "build_opener", fake_build_opener)
    monkeypatch.setattr(
        subprocess, "Popen", lambda argv, **_kw: FakePopen(argv, lines=["ok\n"], returncode=0)
    )

    installer = LocalAgentInstaller(platform="windows", env={}, temp_root=tmp_path)
    result = installer.run_install(
        "claude",
        https_proxy="http://127.0.0.1:7897",
        timeout=30.0,
        on_log=lambda _line: None,
        cancellation=InstallCancellation(),
    )

    assert result.exit_code == 0
    assert opened_urls == ["https://claude.ai/install.ps1"]
    assert len(proxy_handlers) == 1
    assert getattr(proxy_handlers[0], "proxies", {})["https"] == "http://127.0.0.1:7897"


def test_posix_installer_runs_curl_and_runtime_shell_with_new_session(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    which_map = {"curl": "/usr/bin/curl", "sh": "/bin/sh", "bash": "/bin/bash"}
    monkeypatch.setattr(shutil, "which", lambda cmd: which_map.get(cmd))
    invocations: list[tuple[list[str], dict[str, Any]]] = []

    def fake_popen(argv: list[str], **kwargs: Any) -> FakePopen:
        invocations.append((list(argv), kwargs))
        return FakePopen(argv, lines=["installed\n"], returncode=0)

    monkeypatch.setattr(subprocess, "Popen", fake_popen)

    installer = LocalAgentInstaller(platform="linux", env={}, temp_root=tmp_path)
    result = installer.run_install(
        "codex",
        https_proxy="",
        timeout=30.0,
        on_log=lambda _line: None,
        cancellation=InstallCancellation(),
    )
    assert result.exit_code == 0
    assert invocations[0][0][:3] == ["/usr/bin/curl", "-fsSL", "--output"]
    assert invocations[0][0][-1] == "https://chatgpt.com/codex/install.sh"
    assert invocations[0][1]["start_new_session"] is True
    assert invocations[1][0][0] == "/bin/sh"
    assert invocations[1][1]["start_new_session"] is True

    invocations.clear()
    installer.run_install(
        "antigravity",
        https_proxy="",
        timeout=30.0,
        on_log=lambda _line: None,
        cancellation=InstallCancellation(),
    )
    assert invocations[1][0][0] == "/bin/bash"


def test_installer_cancellation_terminates_process_tree_on_windows_and_posix(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # Windows cancellation calls taskkill /T /F /PID
    which_map = {"pwsh": "pwsh.exe", "curl.exe": "curl.exe"}
    monkeypatch.setattr(shutil, "which", lambda cmd: which_map.get(cmd))

    block = Event()
    started = Event()
    taskkill_calls: list[list[str]] = []

    def fake_run(argv: list[str], **_kwargs: Any) -> subprocess.CompletedProcess[str]:
        taskkill_calls.append(list(argv))
        block.set()
        return subprocess.CompletedProcess(argv, 0)

    def fake_popen(argv: list[str], **_kwargs: Any) -> FakePopen:
        if argv[0] == "curl.exe":
            return FakePopen(argv, returncode=0)
        started.set()
        return FakePopen(argv, lines=["working...\n"], returncode=1, block_event=block, pid=9876)

    monkeypatch.setattr(subprocess, "run", fake_run)
    monkeypatch.setattr(subprocess, "Popen", fake_popen)

    cancellation = InstallCancellation()
    installer = LocalAgentInstaller(platform="windows", env={}, temp_root=tmp_path)
    results: list[Any] = []
    worker = Thread(
        target=lambda: results.append(
            installer.run_install(
                "grok",
                https_proxy="",
                timeout=30.0,
                on_log=lambda _line: None,
                cancellation=cancellation,
            )
        )
    )
    worker.start()
    assert started.wait(timeout=5.0)
    cancellation.cancel()
    worker.join(timeout=5.0)

    assert len(results) == 1
    assert results[0].cancelled is True
    assert results[0].error_code == "install_cancelled"
    assert taskkill_calls == [["taskkill", "/T", "/F", "/PID", "9876"]]

    # POSIX cancellation invokes os.killpg(pid, SIGTERM)
    posix_which = {"curl": "/usr/bin/curl", "bash": "/bin/bash"}
    monkeypatch.setattr(shutil, "which", lambda cmd: posix_which.get(cmd))
    posix_block = Event()
    posix_started = Event()
    killpg_calls: list[tuple[int, int]] = []

    def fake_killpg(pid: int, sig: int) -> None:
        killpg_calls.append((pid, sig))
        posix_block.set()

    monkeypatch.setattr(os, "killpg", fake_killpg, raising=False)

    def fake_posix_popen(argv: list[str], **_kwargs: Any) -> FakePopen:
        if argv[0] == "/usr/bin/curl":
            return FakePopen(argv, returncode=0)
        posix_started.set()
        return FakePopen(argv, returncode=1, block_event=posix_block, pid=2468)

    monkeypatch.setattr(subprocess, "Popen", fake_posix_popen)
    posix_cancel = InstallCancellation()
    posix_installer = LocalAgentInstaller(platform="linux", env={}, temp_root=tmp_path)
    posix_results: list[Any] = []
    posix_worker = Thread(
        target=lambda: posix_results.append(
            posix_installer.run_install(
                "claude",
                https_proxy="",
                timeout=30.0,
                on_log=lambda _line: None,
                cancellation=posix_cancel,
            )
        )
    )
    posix_worker.start()
    assert posix_started.wait(timeout=5.0)
    posix_cancel.cancel()
    posix_worker.join(timeout=5.0)

    assert posix_results[0].cancelled is True
    assert killpg_calls == [(2468, signal.SIGTERM)]


def test_installer_timeout_terminates_process_and_reports_install_timeout(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    which_map = {"pwsh": "pwsh.exe", "curl.exe": "curl.exe"}
    monkeypatch.setattr(shutil, "which", lambda cmd: which_map.get(cmd))
    block = Event()

    def fake_taskkill(argv: list[str], **_kw: Any) -> subprocess.CompletedProcess[str]:
        block.set()
        return subprocess.CompletedProcess(argv, 0)

    monkeypatch.setattr(subprocess, "run", fake_taskkill)
    monkeypatch.setattr(
        subprocess,
        "Popen",
        lambda argv, **_kw: (
            FakePopen(argv, returncode=0)
            if argv[0] == "curl.exe"
            else FakePopen(argv, returncode=1, block_event=block, pid=5555)
        ),
    )

    installer = LocalAgentInstaller(platform="windows", env={}, temp_root=tmp_path)
    result = installer.run_install(
        "codex",
        https_proxy="",
        timeout=0.1,
        on_log=lambda _line: None,
        cancellation=InstallCancellation(),
    )
    assert result.timed_out is True
    assert result.error_code == "install_timeout"


def test_ensure_install_available_raises_when_tools_missing(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(shutil, "which", lambda _cmd: None)
    with pytest.raises(InstallerUnavailableError):
        LocalAgentInstaller(platform="windows").ensure_install_available("codex")
    with pytest.raises(InstallerUnavailableError):
        LocalAgentInstaller(platform="linux").ensure_install_available("codex")


def test_open_login_terminal_windows_macos_and_linux(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    launched: list[tuple[list[str], dict[str, Any]]] = []
    monkeypatch.setattr(
        subprocess,
        "Popen",
        lambda argv, **kwargs: launched.append((list(argv), kwargs)),
    )

    # Windows with wt.exe + pwsh
    win_which = {"wt.exe": r"C:\Apps\wt.exe", "pwsh": r"C:\Apps\pwsh.exe"}
    monkeypatch.setattr(shutil, "which", lambda cmd: win_which.get(cmd))
    win_installer = LocalAgentInstaller(platform="windows", env={}, temp_root=tmp_path)
    cmd = win_installer.open_login_terminal(
        "codex", r"C:\Tools\codex.exe", https_proxy="http://127.0.0.1:7897"
    )
    assert cmd == "codex login"
    assert launched[-1][0][:4] == [r"C:\Apps\wt.exe", "new-tab", "--", r"C:\Apps\pwsh.exe"]
    assert launched[-1][1]["env"]["HTTPS_PROXY"] == "http://127.0.0.1:7897"
    script_text = (tmp_path / "conflua-login-codex.ps1").read_text(encoding="utf-8-sig")
    assert r"& 'C:\Tools\codex.exe' 'login'" in script_text
    assert "http://127.0.0.1:7897" in script_text

    # macOS with open -a Terminal
    monkeypatch.setattr(shutil, "which", lambda cmd: "/usr/bin/open" if cmd == "open" else None)
    mac_installer = LocalAgentInstaller(platform="macos", env={}, temp_root=tmp_path)
    cmd = mac_installer.open_login_terminal(
        "grok", "/Users/demo/.grok/bin/grok", https_proxy="http://127.0.0.1:8888"
    )
    assert cmd == "grok login"
    assert launched[-1][0][:3] == ["/usr/bin/open", "-a", "Terminal"]
    command_script = (tmp_path / "conflua-login-grok.command").read_text(encoding="utf-8")
    assert "export HTTPS_PROXY=http://127.0.0.1:8888" in command_script
    assert "/Users/demo/.grok/bin/grok login" in command_script

    # Linux headless without DISPLAY / WAYLAND_DISPLAY raises 503
    monkeypatch.setattr(shutil, "which", lambda cmd: "/usr/bin/xterm" if cmd == "xterm" else None)
    headless_inspector = LocalAgentEnvironmentInspector(platform="linux", env={})
    assert headless_inspector.can_open_login_terminal() is False
    headless_installer = LocalAgentInstaller(platform="linux", env={}, temp_root=tmp_path)
    with pytest.raises(LoginTerminalUnavailableError) as headless_err:
        headless_installer.open_login_terminal("claude", "/usr/bin/claude", https_proxy="")
    assert headless_err.value.code == "login_terminal_unavailable"

    # Linux with DISPLAY and gnome-terminal succeeds
    monkeypatch.setattr(
        shutil,
        "which",
        lambda cmd: "/usr/bin/gnome-terminal" if cmd == "gnome-terminal" else None,
    )
    linux_installer = LocalAgentInstaller(
        platform="linux", env={"DISPLAY": ":0"}, temp_root=tmp_path
    )
    cmd = linux_installer.open_login_terminal(
        "claude", "/home/demo/.local/bin/claude", https_proxy="http://127.0.0.1:9000"
    )
    assert cmd == "claude"
    assert launched[-1][0][:4] == ["/usr/bin/gnome-terminal", "--", "sh", "-c"]
    assert launched[-1][1]["env"]["HTTPS_PROXY"] == "http://127.0.0.1:9000"
