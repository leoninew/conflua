from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from conflua.bootstrap import shell_env


def _marked_output(lines: list[str], *, prefix: str = "", suffix: str = "") -> str:
    body = "\n".join(lines)
    return f"{prefix}\n{shell_env._START_MARKER}\n{body}\n{shell_env._END_MARKER}\n{suffix}"


def test_hydrate_macos_shell_environment_replaces_minimal_path_and_filters_vars(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(sys, "platform", "darwin")
    local_bin = tmp_path / ".local" / "bin"
    local_bin.mkdir(parents=True)
    monkeypatch.setattr(shell_env, "_resolve_user_shell", lambda _env: "/bin/zsh")

    captured_calls: list[tuple[list[str], dict[str, str], str | None]] = []

    shell_path = os.pathsep.join(
        [
            "/Users/test/.vfox/sdks/nodejs/bin",
            "/opt/homebrew/bin",
            "/usr/bin",
            "/bin",
        ]
    )

    def fake_run(
        cmd: list[str],
        *,
        env: dict[str, str],
        cwd: str | None,
        **_kwargs: object,
    ) -> SimpleNamespace:
        captured_calls.append((cmd, env, cwd))
        return SimpleNamespace(
            returncode=0,
            stdout=_marked_output(
                [
                    f"PATH={shell_path}",
                    "LANG=en_US.UTF-8",
                    "CODEX_HOME=/Users/test/.codex",
                    "HTTP_PROXY=http://from-shell:7890",
                    "HTTPS_PROXY=http://from-shell:7890",
                    "CONFLUA_PROFILE=debug",
                    "DYLD_LIBRARY_PATH=/bad/lib",
                    "ORCA_PANE_KEY=pane-1",
                    "orca_tab_id=tab-1",
                    "TERM_PROGRAM=Orca",
                    "TERM_PROGRAM_VERSION=1.0.0",
                    "__VFOX_PID=999",
                    "PWD=/tmp/elsewhere",
                    "SHLVL=2",
                    "_=/usr/bin/env",
                    "BASH_FUNC_foo%%=() { echo hi; }",
                ],
                prefix="Welcome to zsh!\n",
                suffix="trailing noise\n",
            ),
        )

    monkeypatch.setattr(subprocess, "run", fake_run)

    env: dict[str, str] = {
        "PATH": os.pathsep.join(["/usr/bin", "/bin", "/usr/sbin", "/sbin"]),
        "HTTP_PROXY": "http://existing:8080",
        "PYTHONHOME": "/bundled/python",
        "DYLD_FALLBACK_LIBRARY_PATH": "/bundled/lib",
        "ORCA_PANE_KEY": "pane-from-host",
        "orca_agent_hook_port": "9999",
        "TERM_PROGRAM": "Orca",
        "TERM_PROGRAM_VERSION": "1.0.0",
    }

    assert shell_env.hydrate_macos_shell_environment(env, home=tmp_path) is True
    assert len(captured_calls) == 1
    cmd, probe_env, cwd = captured_calls[0]
    assert cmd[:2] == ["/bin/zsh", "-lic"]
    assert cwd == str(tmp_path)
    assert "PYTHONHOME" not in probe_env
    assert "DYLD_FALLBACK_LIBRARY_PATH" not in probe_env
    assert "ORCA_PANE_KEY" not in probe_env
    assert "orca_agent_hook_port" not in probe_env
    assert "TERM_PROGRAM" not in probe_env
    assert "TERM_PROGRAM_VERSION" not in probe_env

    entries = env["PATH"].split(os.pathsep)
    assert entries[:4] == [
        "/Users/test/.vfox/sdks/nodejs/bin",
        "/opt/homebrew/bin",
        "/usr/bin",
        "/bin",
    ]
    assert "/usr/sbin" in entries
    assert str(local_bin) in entries
    assert env["LANG"] == "en_US.UTF-8"
    assert env["CODEX_HOME"] == "/Users/test/.codex"
    assert env["HTTP_PROXY"] == "http://existing:8080"
    assert env["HTTPS_PROXY"] == "http://from-shell:7890"
    assert "CONFLUA_PROFILE" not in env
    assert "DYLD_LIBRARY_PATH" not in env
    assert "orca_tab_id" not in env
    assert "__VFOX_PID" not in env
    assert "PWD" not in env
    assert "SHLVL" not in env
    assert "_" not in env
    assert shell_env._should_import_env_key("ORCA_PANE_KEY") is False
    assert shell_env._should_import_env_key("orca_tab_id") is False
    assert shell_env._should_import_env_key("Orca_Agent_Pane") is False


def test_hydrate_macos_shell_environment_preserves_custom_path_precedence(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(sys, "platform", "darwin")
    monkeypatch.setattr(shell_env, "_resolve_user_shell", lambda _env: "/bin/zsh")
    monkeypatch.setattr(
        shell_env,
        "_probe_login_shell_env",
        lambda *_args, **_kwargs: {"PATH": os.pathsep.join(["/opt/homebrew/bin", "/usr/bin"])},
    )
    monkeypatch.setattr(shell_env, "_fallback_path_entries", lambda _home: ())

    env = {"PATH": os.pathsep.join(["/custom/bin", "/usr/bin"])}
    assert shell_env.hydrate_macos_shell_environment(env, home=tmp_path) is True
    assert env["PATH"] == os.pathsep.join(["/custom/bin", "/usr/bin", "/opt/homebrew/bin"])


def test_hydrate_macos_shell_environment_falls_back_from_interactive_to_login_shell(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(sys, "platform", "darwin")
    monkeypatch.setattr(shell_env, "_resolve_user_shell", lambda _env: "/bin/zsh")
    monkeypatch.setattr(shell_env, "_fallback_path_entries", lambda _home: ())

    flags: list[str] = []

    def fake_run(cmd: list[str], **_kwargs: object) -> SimpleNamespace:
        flags.append(cmd[1])
        if cmd[1] == "-lic":
            raise subprocess.TimeoutExpired(cmd=cmd, timeout=5.0)
        return SimpleNamespace(
            returncode=0,
            stdout=_marked_output(
                [f"PATH={os.pathsep.join(['/Users/test/.vfox/sdks/nodejs/bin', '/usr/bin'])}"]
            ),
        )

    monkeypatch.setattr(subprocess, "run", fake_run)

    env = {"PATH": os.pathsep.join(["/usr/bin", "/bin"])}
    assert shell_env.hydrate_macos_shell_environment(env, home=tmp_path) is True
    assert flags == ["-lic", "-lc"]
    assert env["PATH"].startswith("/Users/test/.vfox/sdks/nodejs/bin")


def test_hydrate_macos_shell_environment_applies_fallbacks_when_shell_probe_fails(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(sys, "platform", "darwin")
    monkeypatch.setattr(shell_env, "_resolve_user_shell", lambda _env: "/bin/sh")
    local_bin = tmp_path / ".local" / "bin"
    local_bin.mkdir(parents=True)
    grok_bin = tmp_path / ".grok" / "bin"
    grok_bin.mkdir(parents=True)

    def failing_run(cmd: list[str], **_kwargs: object) -> SimpleNamespace:
        raise OSError("shell missing")

    monkeypatch.setattr(subprocess, "run", failing_run)

    env = {"PATH": os.pathsep.join(["/usr/bin", "/bin"])}
    assert shell_env.hydrate_macos_shell_environment(env, home=tmp_path) is True
    entries = env["PATH"].split(os.pathsep)
    assert str(local_bin) in entries
    assert str(grok_bin) in entries


def test_hydrate_macos_shell_environment_is_noop_outside_darwin(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(sys, "platform", "linux")
    env = {"PATH": os.pathsep.join(["/usr/bin", "/bin"])}
    assert shell_env.hydrate_macos_shell_environment(env) is False
    assert env == {"PATH": os.pathsep.join(["/usr/bin", "/bin"])}
