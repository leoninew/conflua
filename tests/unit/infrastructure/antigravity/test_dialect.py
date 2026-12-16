from __future__ import annotations

import subprocess
from unittest.mock import Mock

import pytest

from conflua.infrastructure.acp.errors import (
    AcpConfigurationError,
    AcpDisconnectedError,
    AcpRejectedError,
)
from conflua.infrastructure.acp.models import AcpModelOption
from conflua.infrastructure.antigravity.dialect import AntigravityDialect
from conflua.infrastructure.antigravity.models import (
    group_flat_models,
    parse_models,
    resolve_flat_model_variant,
)


def test_group_flat_models_and_resolve_variant() -> None:
    grouped = group_flat_models(
        [
            ("gemini-4-neon-high", "Gemini 4 Neon (High)"),
            ("gemini-4-neon-low", "Gemini 4 Neon (Low)"),
            ("gpt-oss-120b-medium", "GPT-OSS 120B (Medium)"),
        ]
    )
    assert grouped == (
        AcpModelOption(
            model_id="gemini-4-neon",
            name="Gemini 4 Neon",
            default_reasoning_effort="high",
            supported_reasoning_efforts=("low", "high"),
        ),
        AcpModelOption(
            model_id="gpt-oss-120b-medium",
            name="GPT-OSS 120B (Medium)",
        ),
    )
    assert resolve_flat_model_variant("gemini-4-neon-low", grouped) == ("gemini-4-neon", "low")
    assert resolve_flat_model_variant("gpt-oss-120b-medium", grouped) == (
        "gpt-oss-120b-medium",
        None,
    )


def test_parse_models_normalizes_current_variant() -> None:
    current, models = parse_models(
        {
            "currentModelId": "gemini-4-neon-low",
            "availableModels": [
                {"modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)"},
                {"modelId": "gemini-4-neon-low", "name": "Gemini 4 Neon (Low)"},
            ],
        }
    )
    assert current == "gemini-4-neon"
    assert len(models) == 1
    assert models[0].supported_reasoning_efforts == ("low", "high")


def test_antigravity_dialect_resume_params_and_open_state() -> None:
    dialect = AntigravityDialect()
    mcp_server = {"name": "conflua", "command": "conflua", "args": ["mcp"], "env": []}
    params = dialect.build_resume_params(
        "sid-1",
        "d:/repo",
        mcp_server,
        system_prompt_append="append-text",
    )
    assert params == {
        "sessionId": "sid-1",
        "cwd": "d:/repo",
        "mcpServers": [mcp_server],
        "_meta": {"antigravity": {"systemPrompt": {"append": "append-text"}}},
    }

    state = dialect.parse_open_state(
        {},
        {
            "models": {
                "currentModelId": "gemini-4-neon-high",
                "availableModels": [
                    {"modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)"},
                    {"modelId": "gemini-4-neon-low", "name": "Gemini 4 Neon (Low)"},
                ],
            },
            "configOptions": [
                {
                    "id": "model",
                    "currentValue": "gemini-4-neon",
                    "options": [{"value": "gemini-4-neon", "name": "Gemini 4 Neon"}],
                },
                {
                    "id": "thought_level",
                    "currentValue": "high",
                    "options": [
                        {"value": "low", "name": "Low"},
                        {"value": "high", "name": "High"},
                    ],
                },
            ],
        },
    )
    assert state.current_model_id == "gemini-4-neon"
    assert state.current_reasoning_effort == "high"
    assert state.config_model_ids == frozenset({"gemini-4-neon"})
    assert state.thought_levels == ("low", "high")


def test_antigravity_dialect_rejects_unsupported_thought_level() -> None:
    dialect = AntigravityDialect()
    state = dialect.parse_open_state(
        {},
        {
            "configOptions": [
                {
                    "id": "model",
                    "currentValue": "m1",
                    "options": [{"value": "m1", "name": "Model 1"}],
                }
            ]
        },
    )
    rpc = Mock()
    with pytest.raises(AcpRejectedError, match="Unsupported Antigravity reasoning effort"):
        dialect.apply_model_and_effort(
            rpc,
            "sid-1",
            state,
            model=None,
            reasoning_effort="high",
        )


def test_antigravity_dialect_load_cli_models_errors(monkeypatch: pytest.MonkeyPatch) -> None:
    dialect = AntigravityDialect()
    with pytest.raises(AcpConfigurationError):
        dialect.load_cli_models([], 5.0)

    completed = subprocess.CompletedProcess(
        args=["agy", "models"],
        returncode=1,
        stdout="",
        stderr="cli boom",
    )
    monkeypatch.setattr(
        "conflua.infrastructure.antigravity.dialect.resolve_acp_command",
        lambda command, **_kwargs: list(command),
    )
    monkeypatch.setattr(
        "conflua.infrastructure.antigravity.dialect.subprocess.run",
        Mock(return_value=completed),
    )
    with pytest.raises(AcpDisconnectedError, match="cli boom"):
        dialect.load_cli_models(["agy", "acp", "--stdio"], 5.0)


def test_antigravity_dialect_load_cli_models_forwards_proxy_env(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    proxy = "http://127.0.0.1:7890"
    monkeypatch.setenv("NO_PROXY", "localhost")
    monkeypatch.setattr(
        "conflua.infrastructure.antigravity.dialect.resolve_acp_command",
        lambda command, **_kwargs: list(command),
    )
    run = Mock(
        return_value=subprocess.CompletedProcess(
            args=["agy", "models"],
            returncode=0,
            stdout=(
                "gemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-neon-low\tGemini 4 Neon (Low)\n"
            ),
            stderr="",
        )
    )
    monkeypatch.setattr("conflua.infrastructure.antigravity.dialect.subprocess.run", run)

    models = AntigravityDialect().load_cli_models(
        ["agy", "acp", "--stdio"],
        5.0,
        env={"HTTPS_PROXY": proxy, "https_proxy": proxy},
    )

    assert len(models) == 1
    assert models[0].model_id == "gemini-4-neon"
    env = run.call_args.kwargs["env"]
    assert env["AGY_CLI_DISABLE_AUTO_UPDATE"] == "true"
    assert env["HTTPS_PROXY"] == env["https_proxy"] == proxy
    assert env["NO_PROXY"] == "localhost"
    assert run.call_args.kwargs["stdin"] == subprocess.DEVNULL
    assert run.call_args.kwargs["creationflags"] == getattr(subprocess, "CREATE_NO_WINDOW", 0)

    run.reset_mock()
    AntigravityDialect().load_cli_models(["agy", "acp", "--stdio"], 5.0)
    default_env = run.call_args.kwargs["env"]
    assert default_env["AGY_CLI_DISABLE_AUTO_UPDATE"] == "true"
    assert default_env["NO_PROXY"] == "localhost"
