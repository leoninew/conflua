from __future__ import annotations

import os
import shlex
import shutil
import signal
import subprocess
import tempfile
import urllib.error
import urllib.request
from collections.abc import Callable, Mapping
from contextlib import suppress
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Event, Timer
from time import monotonic
from typing import Any

from conflua import __version__
from conflua.application.agent_setup.ports import (
    InstallCancellation,
    InstallExecutionResult,
    ProbeSnapshot,
)
from conflua.application.dto.agent_setup import AgentInstallGuide, AgentSetupPlatform
from conflua.application.errors.agent_setup import (
    InstallerUnavailableError,
    LoginTerminalUnavailableError,
)
from conflua.domain.rooms.models import AgentRuntime
from conflua.infrastructure.agent_setup.catalog import (
    build_install_guide,
    check_prerequisites,
    detect_platform,
    get_catalog_entry,
    get_platform_spec,
)
from conflua.infrastructure.agent_setup.locator import (
    VERSION_PROBE_TIMEOUT_SECONDS,
    probe_agent_version,
    resolve_agent_executable,
)
from conflua.infrastructure.runtimes.network import sanitize_host_terminal_env

LINUX_TERMINAL_CANDIDATES: tuple[str, ...] = (
    "x-terminal-emulator",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "xterm",
)


def _ps_single_quote(value: str) -> str:
    return "'" + value.replace("'", "''") + "'"


def build_install_env(
    runtime: AgentRuntime,
    *,
    https_proxy: str,
    base_env: Mapping[str, str] | None = None,
) -> dict[str, str]:
    env = sanitize_host_terminal_env(base_env)
    env["NO_COLOR"] = "1"
    env["CI"] = "1"
    entry = get_catalog_entry(runtime)
    for key, value in entry.extra_install_env.items():
        env[key] = value
    proxy = https_proxy.strip()
    if proxy:
        env["HTTPS_PROXY"] = proxy
        env["https_proxy"] = proxy
        env["HTTP_PROXY"] = proxy
        env["http_proxy"] = proxy
    return env


def build_proxy_env(
    https_proxy: str, *, base_env: Mapping[str, str] | None = None
) -> dict[str, str]:
    env = sanitize_host_terminal_env(base_env)
    proxy = https_proxy.strip()
    if proxy:
        env["HTTPS_PROXY"] = proxy
        env["https_proxy"] = proxy
        env["HTTP_PROXY"] = proxy
        env["http_proxy"] = proxy
    return env


def build_windows_wrapper_script(downloaded_script: Path) -> str:
    quoted_target = _ps_single_quote(str(downloaded_script))
    return (
        "$ErrorActionPreference = 'Stop'\n"
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n"
        "if ($env:HTTPS_PROXY) {\n"
        "  [System.Net.WebRequest]::DefaultWebProxy = "
        "New-Object System.Net.WebProxy($env:HTTPS_PROXY)\n"
        "}\n"
        f"& {quoted_target}\n"
        "if ($null -ne $LASTEXITCODE) {\n"
        "  exit $LASTEXITCODE\n"
        "}\n"
    )


def build_windows_login_script(
    resolved_path: str, login_args: tuple[str, ...], *, https_proxy: str
) -> str:
    lines = [
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12",
    ]
    proxy = https_proxy.strip()
    if proxy:
        quoted_proxy = _ps_single_quote(proxy)
        lines.extend(
            (
                f"$env:HTTPS_PROXY = {quoted_proxy}",
                f"$env:https_proxy = {quoted_proxy}",
                f"$env:HTTP_PROXY = {quoted_proxy}",
                f"$env:http_proxy = {quoted_proxy}",
                "[System.Net.WebRequest]::DefaultWebProxy = "
                "New-Object System.Net.WebProxy($env:HTTPS_PROXY)",
            )
        )
    parts = [_ps_single_quote(resolved_path), *(_ps_single_quote(arg) for arg in login_args)]
    lines.append("& " + " ".join(parts))
    return "\n".join(lines) + "\n"


def terminate_process_tree(process: subprocess.Popen[Any], *, platform: AgentSetupPlatform) -> None:
    if process.poll() is not None:
        return
    if platform == "windows":
        try:
            subprocess.run(
                ["taskkill", "/T", "/F", "/PID", str(process.pid)],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=5.0,
                check=False,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
            return
        except OSError:
            pass
        with suppress(OSError):
            process.kill()
        return

    killpg = getattr(os, "killpg", None)
    sigkill = getattr(signal, "SIGKILL", signal.SIGTERM)
    if callable(killpg):
        with suppress(OSError):
            killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=2.0)
            return
        except subprocess.TimeoutExpired:
            pass
        with suppress(OSError):
            killpg(process.pid, sigkill)
    with suppress(OSError):
        process.kill()


def _find_windows_powershell() -> str | None:
    return shutil.which("pwsh") or shutil.which("powershell.exe") or shutil.which("powershell")


def _find_linux_terminal() -> tuple[str, str] | None:
    for candidate in LINUX_TERMINAL_CANDIDATES:
        resolved = shutil.which(candidate)
        if resolved is not None:
            return candidate, resolved
    return None


class LocalAgentEnvironmentInspector:
    def __init__(
        self,
        *,
        platform: AgentSetupPlatform | None = None,
        home: Path | None = None,
        env: Mapping[str, str] | None = None,
        version_timeout: float = VERSION_PROBE_TIMEOUT_SECONDS,
    ) -> None:
        self._platform_override = platform
        self._home = home
        self._env = env
        self._version_timeout = version_timeout

    @property
    def platform(self) -> AgentSetupPlatform:
        return detect_platform() if self._platform_override is None else self._platform_override

    def can_install(self) -> bool:
        platform = self.platform
        if platform == "windows":
            return _find_windows_powershell() is not None
        return shutil.which("curl") is not None and (
            shutil.which("bash") is not None or shutil.which("sh") is not None
        )

    def can_open_login_terminal(self) -> bool:
        platform = self.platform
        if platform == "windows":
            return (
                shutil.which("wt.exe") is not None
                or _find_windows_powershell() is not None
                or shutil.which("cmd.exe") is not None
            )
        if platform == "macos":
            return shutil.which("open") is not None
        resolved_env = os.environ if self._env is None else self._env
        if not (resolved_env.get("DISPLAY") or resolved_env.get("WAYLAND_DISPLAY")):
            return False
        return _find_linux_terminal() is not None

    def build_guide(self, runtime: AgentRuntime) -> AgentInstallGuide:
        return build_install_guide(runtime, self.platform)

    def probe(self, runtime: AgentRuntime, configured_path: str) -> ProbeSnapshot:
        platform = self.platform
        result = resolve_agent_executable(
            runtime,
            configured_path,
            platform=platform,
            home=self._home,
            env=self._env,
        )
        version = (
            probe_agent_version(runtime, result.resolved_path, timeout=self._version_timeout)
            if result.status == "installed" and result.resolved_path is not None
            else None
        )
        prerequisites = check_prerequisites(runtime, platform, env=self._env)
        return ProbeSnapshot(
            runtime=runtime,
            status=result.status,
            configured_path=result.configured_path,
            resolved_path=result.resolved_path,
            detected_default_path=result.detected_default_path,
            version=version,
            prerequisites=prerequisites,
        )


class LocalAgentInstaller:
    def __init__(
        self,
        *,
        platform: AgentSetupPlatform | None = None,
        env: Mapping[str, str] | None = None,
        temp_root: Path | None = None,
    ) -> None:
        self._platform_override = platform
        self._env = env
        self._temp_root = temp_root

    @property
    def platform(self) -> AgentSetupPlatform:
        return detect_platform() if self._platform_override is None else self._platform_override

    def ensure_install_available(self, runtime: AgentRuntime) -> None:
        platform = self.platform
        spec = get_platform_spec(runtime, platform)
        if platform == "windows":
            if _find_windows_powershell() is None:
                raise InstallerUnavailableError(
                    "PowerShell (pwsh or powershell.exe) was not found on this machine"
                )
            return
        if shutil.which("curl") is None:
            raise InstallerUnavailableError("curl was not found on this machine")
        if shutil.which(spec.shell) is None:
            raise InstallerUnavailableError(
                f"Required shell '{spec.shell}' was not found on this machine"
            )

    def run_install(
        self,
        runtime: AgentRuntime,
        *,
        https_proxy: str,
        timeout: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        platform = self.platform
        spec = get_platform_spec(runtime, platform)
        if not spec.script_url.startswith("https://"):
            raise InstallerUnavailableError("Invalid official installer script URL")

        self.ensure_install_available(runtime)
        install_env = build_install_env(runtime, https_proxy=https_proxy, base_env=self._env)
        deadline = monotonic() + max(0.1, timeout)

        if cancellation.is_cancelled:
            return InstallExecutionResult(
                exit_code=None,
                cancelled=True,
                error_code="install_cancelled",
                error_message="Installation was cancelled",
            )

        with TemporaryDirectory(
            prefix=f"conflua-agent-install-{runtime}-",
            dir=str(self._temp_root) if self._temp_root is not None else None,
            ignore_cleanup_errors=True,
        ) as temp_dir:
            temp_path = Path(temp_dir)
            on_log(f"[conflua] Downloading official installer from {spec.source_domain}...")
            if https_proxy.strip():
                on_log(f"[conflua] Using configured HTTPS_PROXY: {https_proxy.strip()}")

            if platform == "windows":
                downloaded = temp_path / "install.ps1"
                download_result = self._download_windows_script(
                    spec.script_url,
                    downloaded,
                    https_proxy=https_proxy.strip(),
                    env=install_env,
                    deadline=deadline,
                    on_log=on_log,
                    cancellation=cancellation,
                )
                if download_result is not None:
                    return download_result

                wrapper = temp_path / "run_install.ps1"
                wrapper.write_text(build_windows_wrapper_script(downloaded), encoding="utf-8-sig")
                shell_exe = _find_windows_powershell()
                if shell_exe is None:
                    raise InstallerUnavailableError(
                        "PowerShell (pwsh or powershell.exe) was not found on this machine"
                    )
                on_log(f"[conflua] Running official installer via {Path(shell_exe).name}...")
                return self._run_process(
                    [
                        shell_exe,
                        "-NoProfile",
                        "-NonInteractive",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                        str(wrapper),
                    ],
                    platform=platform,
                    env=install_env,
                    deadline=deadline,
                    on_log=on_log,
                    cancellation=cancellation,
                )

            curl_exe = shutil.which("curl")
            shell_exe = shutil.which(spec.shell)
            if curl_exe is None:
                raise InstallerUnavailableError("curl was not found on this machine")
            if shell_exe is None:
                raise InstallerUnavailableError(
                    f"Required shell '{spec.shell}' was not found on this machine"
                )
            downloaded = temp_path / "install.sh"
            download_result = self._run_process(
                [curl_exe, "-fsSL", "--output", str(downloaded), spec.script_url],
                platform=platform,
                env=install_env,
                deadline=deadline,
                on_log=on_log,
                cancellation=cancellation,
            )
            if download_result.cancelled or download_result.timed_out:
                return download_result
            if download_result.exit_code != 0:
                return InstallExecutionResult(
                    exit_code=download_result.exit_code,
                    error_code="install_download_failed",
                    error_message=(
                        download_result.error_message
                        or f"Failed to download installer script (exit code "
                        f"{download_result.exit_code})"
                    ),
                )

            on_log(f"[conflua] Running official installer via {spec.shell}...")
            return self._run_process(
                [shell_exe, str(downloaded)],
                platform=platform,
                env=install_env,
                deadline=deadline,
                on_log=on_log,
                cancellation=cancellation,
            )

    def open_login_terminal(
        self,
        runtime: AgentRuntime,
        resolved_path: str,
        *,
        https_proxy: str,
    ) -> str:
        platform = self.platform
        entry = get_catalog_entry(runtime)
        proxy = https_proxy.strip()
        env = build_proxy_env(proxy, base_env=self._env)
        script_dir = self._temp_root if self._temp_root is not None else Path(tempfile.gettempdir())
        script_dir.mkdir(parents=True, exist_ok=True)

        if platform == "windows":
            script_path = script_dir / f"conflua-login-{runtime}.ps1"
            script_path.write_text(
                build_windows_login_script(resolved_path, entry.login_args, https_proxy=proxy),
                encoding="utf-8-sig",
            )
            wt_exe = shutil.which("wt.exe")
            ps_exe = _find_windows_powershell()
            if wt_exe is not None and ps_exe is not None:
                subprocess.Popen(
                    [
                        wt_exe,
                        "new-tab",
                        "--",
                        ps_exe,
                        "-NoExit",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                        str(script_path),
                    ],
                    env=env,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                return entry.login_command
            if ps_exe is not None:
                subprocess.Popen(
                    [
                        ps_exe,
                        "-NoExit",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-File",
                        str(script_path),
                    ],
                    env=env,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    creationflags=getattr(subprocess, "CREATE_NEW_CONSOLE", 0),
                )
                return entry.login_command
            cmd_exe = shutil.which("cmd.exe")
            if cmd_exe is not None:
                subprocess.Popen(
                    [cmd_exe, "/k", resolved_path, *entry.login_args],
                    env=env,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    creationflags=getattr(subprocess, "CREATE_NEW_CONSOLE", 0),
                )
                return entry.login_command
            raise LoginTerminalUnavailableError("No supported Windows terminal was found")

        if platform == "macos":
            open_exe = shutil.which("open")
            if open_exe is None:
                raise LoginTerminalUnavailableError("macOS 'open' command was not found")
            script_path = script_dir / f"conflua-login-{runtime}.command"
            lines = ["#!/bin/sh"]
            if proxy:
                quoted_proxy = shlex.quote(proxy)
                lines.extend(
                    (
                        f"export HTTPS_PROXY={quoted_proxy}",
                        f"export https_proxy={quoted_proxy}",
                        f"export HTTP_PROXY={quoted_proxy}",
                        f"export http_proxy={quoted_proxy}",
                    )
                )
            lines.append(shlex.join([resolved_path, *entry.login_args]))
            lines.append('exec "${SHELL:-/bin/zsh}" -l')
            script_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
            with suppress(OSError):
                script_path.chmod(0o700)
            subprocess.Popen(
                [open_exe, "-a", "Terminal", str(script_path)],
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                start_new_session=True,
            )
            return entry.login_command

        if not (env.get("DISPLAY") or env.get("WAYLAND_DISPLAY")):
            raise LoginTerminalUnavailableError(
                "No graphical desktop session detected for opening a login terminal"
            )
        found = _find_linux_terminal()
        if found is None:
            raise LoginTerminalUnavailableError("No supported Linux terminal emulator was found")
        name, term_exe = found
        shell_cmd = shlex.join([resolved_path, *entry.login_args]) + '; exec "${SHELL:-/bin/sh}"'
        if name == "gnome-terminal":
            argv = [term_exe, "--", "sh", "-c", shell_cmd]
        elif name == "xfce4-terminal":
            argv = [term_exe, "-x", "sh", "-c", shell_cmd]
        else:
            argv = [term_exe, "-e", "sh", "-c", shell_cmd]
        subprocess.Popen(
            argv,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        return entry.login_command

    def _download_windows_script(
        self,
        url: str,
        destination: Path,
        *,
        https_proxy: str,
        env: Mapping[str, str],
        deadline: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult | None:
        curl_exe = shutil.which("curl.exe")
        if curl_exe is not None:
            result = self._run_process(
                [curl_exe, "-fsSL", "--output", str(destination), url],
                platform="windows",
                env=env,
                deadline=deadline,
                on_log=on_log,
                cancellation=cancellation,
            )
            if result.cancelled or result.timed_out:
                return result
            if result.exit_code != 0:
                return InstallExecutionResult(
                    exit_code=result.exit_code,
                    error_code="install_download_failed",
                    error_message=(
                        result.error_message
                        or f"Failed to download installer script (exit code {result.exit_code})"
                    ),
                )
            return None

        remaining = deadline - monotonic()
        if remaining <= 0:
            return InstallExecutionResult(
                exit_code=None,
                timed_out=True,
                error_code="install_timeout",
                error_message="Installation timed out while downloading installer script",
            )
        if cancellation.is_cancelled:
            return InstallExecutionResult(
                exit_code=None,
                cancelled=True,
                error_code="install_cancelled",
                error_message="Installation was cancelled",
            )
        try:
            handlers: list[urllib.request.BaseHandler] = []
            if https_proxy:
                handlers.append(
                    urllib.request.ProxyHandler({"https": https_proxy, "http": https_proxy})
                )
            opener = urllib.request.build_opener(*handlers)
            request = urllib.request.Request(url, headers={"User-Agent": f"conflua/{__version__}"})
            with opener.open(request, timeout=min(60.0, remaining)) as response:
                data = response.read()
            destination.write_bytes(data)
        except (OSError, urllib.error.URLError) as exc:
            on_log(f"[conflua] Failed to download installer script: {exc}")
            return InstallExecutionResult(
                exit_code=None,
                error_code="install_download_failed",
                error_message=f"Failed to download installer script: {exc}",
            )
        if cancellation.is_cancelled:
            return InstallExecutionResult(
                exit_code=None,
                cancelled=True,
                error_code="install_cancelled",
                error_message="Installation was cancelled",
            )
        return None

    def _run_process(
        self,
        argv: list[str],
        *,
        platform: AgentSetupPlatform,
        env: Mapping[str, str],
        deadline: float,
        on_log: Callable[[str], None],
        cancellation: InstallCancellation,
    ) -> InstallExecutionResult:
        if cancellation.is_cancelled:
            return InstallExecutionResult(
                exit_code=None,
                cancelled=True,
                error_code="install_cancelled",
                error_message="Installation was cancelled",
            )
        remaining = deadline - monotonic()
        if remaining <= 0:
            return InstallExecutionResult(
                exit_code=None,
                timed_out=True,
                error_code="install_timeout",
                error_message="Installation timed out",
            )

        popen_kwargs: dict[str, Any] = {
            "stdin": subprocess.DEVNULL,
            "stdout": subprocess.PIPE,
            "stderr": subprocess.STDOUT,
            "text": True,
            "encoding": "utf-8",
            "errors": "replace",
            "bufsize": 1,
            "env": dict(env),
        }
        if platform == "windows":
            popen_kwargs["creationflags"] = getattr(subprocess, "CREATE_NO_WINDOW", 0)
        else:
            popen_kwargs["start_new_session"] = True

        process = subprocess.Popen(argv, **popen_kwargs)
        timed_out = Event()

        def stop_tree() -> None:
            terminate_process_tree(process, platform=platform)

        def on_timeout() -> None:
            timed_out.set()
            stop_tree()

        timer = Timer(remaining, on_timeout)
        timer.daemon = True
        timer.start()
        unregister = cancellation.register(stop_tree)
        try:
            if process.stdout is not None:
                try:
                    for raw_line in process.stdout:
                        on_log(raw_line)
                except OSError:
                    pass
                finally:
                    with suppress(OSError):
                        process.stdout.close()
            exit_code = process.wait()
        finally:
            timer.cancel()
            unregister()

        if cancellation.is_cancelled:
            return InstallExecutionResult(
                exit_code=exit_code,
                cancelled=True,
                error_code="install_cancelled",
                error_message="Installation was cancelled",
            )
        if timed_out.is_set():
            return InstallExecutionResult(
                exit_code=exit_code,
                timed_out=True,
                error_code="install_timeout",
                error_message="Installation timed out",
            )
        return InstallExecutionResult(exit_code=exit_code)
