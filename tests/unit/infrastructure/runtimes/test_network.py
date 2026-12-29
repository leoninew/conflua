from __future__ import annotations

import pytest

from conflua.infrastructure.runtimes.network import (
    child_environment,
    https_proxy_overrides,
    sanitize_host_terminal_env,
)


def test_sanitize_host_terminal_env_strips_orca_vars_and_orca_term_program() -> None:
    base = {
        "PATH": "/usr/local/bin:/usr/bin",
        "HOME": "/home/demo",
        "CONFLUA_PROFILE": "app",
        "HTTPS_PROXY": "http://127.0.0.1:7890",
        "ORCA": "keep-exact-no-underscore",
        "MY_ORCA_VAR": "keep-non-prefix",
        "ORCA_PANE_KEY": "pane-1",
        "ORCA_AGENT_PANE": "agent-pane-1",
        "ORCA_TAB_ID": "tab-1",
        "ORCA_AGENT_HOOK_ENDPOINT": "http://127.0.0.1:12345",
        "orca_agent_hook_port": "12345",
        "Orca_Worktree_Id": "wt-1",
        "TERM_PROGRAM": " Orca ",
        "TERM_PROGRAM_VERSION": "0.9.1",
    }

    sanitized = sanitize_host_terminal_env(base)

    assert sanitized == {
        "PATH": "/usr/local/bin:/usr/bin",
        "HOME": "/home/demo",
        "CONFLUA_PROFILE": "app",
        "HTTPS_PROXY": "http://127.0.0.1:7890",
        "ORCA": "keep-exact-no-underscore",
        "MY_ORCA_VAR": "keep-non-prefix",
    }
    # Does not mutate input mapping
    assert "ORCA_PANE_KEY" in base
    assert "TERM_PROGRAM" in base


def test_sanitize_host_terminal_env_handles_case_insensitive_term_program_keys() -> None:
    base = {
        "PATH": "/usr/bin",
        "term_program": "ORCA",
        "term_program_version": "1.2.3",
        "orca_session": "s-1",
    }

    sanitized = sanitize_host_terminal_env(base)

    assert sanitized == {"PATH": "/usr/bin"}


@pytest.mark.parametrize("term_program", ["WezTerm", "vscode", "Apple_Terminal", ""])
def test_sanitize_host_terminal_env_preserves_non_orca_term_program(term_program: str) -> None:
    base = {
        "PATH": "/usr/bin",
        "ORCA_PANE_KEY": "pane-1",
        "TERM_PROGRAM": term_program,
        "TERM_PROGRAM_VERSION": "2026.1",
    }

    sanitized = sanitize_host_terminal_env(base)

    assert sanitized == {
        "PATH": "/usr/bin",
        "TERM_PROGRAM": term_program,
        "TERM_PROGRAM_VERSION": "2026.1",
    }


def test_child_environment_always_returns_sanitized_dict_and_applies_overrides(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("ORCA_PANE_KEY", "pane-leak")
    monkeypatch.setenv("ORCA_AGENT_HOOK_ENDPOINT", "http://127.0.0.1:4321")
    monkeypatch.setenv("TERM_PROGRAM", "Orca")
    monkeypatch.setenv("TERM_PROGRAM_VERSION", "0.5.0")
    monkeypatch.setenv("CONFLUA_KEEP_TEST", "keep-me")

    empty_cases: tuple[dict[str, str] | None, ...] = (None, {})
    for overrides in empty_cases:
        env = child_environment(overrides)
        assert isinstance(env, dict)
        assert not any(key.upper().startswith("ORCA_") for key in env)
        assert not any(key.upper() in {"TERM_PROGRAM", "TERM_PROGRAM_VERSION"} for key in env)
        assert env["CONFLUA_KEEP_TEST"] == "keep-me"
        assert any(key.upper() == "PATH" for key in env)

    default_env = child_environment()
    assert isinstance(default_env, dict)
    assert "ORCA_PANE_KEY" not in default_env

    merged = child_environment(
        {
            **https_proxy_overrides("http://127.0.0.1:7897"),
            "AGY_CLI_DISABLE_AUTO_UPDATE": "1",
            "CONFLUA_SESSION_ID": "sess-42",
            "CONFLUA_KEEP_TEST": "overridden",
        }
    )
    assert not any(key.upper().startswith("ORCA_") for key in merged)
    assert merged["HTTPS_PROXY"] == "http://127.0.0.1:7897"
    assert merged["https_proxy"] == "http://127.0.0.1:7897"
    assert merged["AGY_CLI_DISABLE_AUTO_UPDATE"] == "1"
    assert merged["CONFLUA_SESSION_ID"] == "sess-42"
    assert merged["CONFLUA_KEEP_TEST"] == "overridden"
