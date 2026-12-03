from __future__ import annotations

from typing import cast

import click

from conflua.application.dto.preferences import (
    AntigravityPermission,
    ClaudePermission,
    CodexPermission,
    GrokPermission,
    LanguagePreference,
    ThemePreference,
)
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult


@click.group("preferences", no_args_is_help=False)
def preferences_commands() -> None:
    """查看与修改全局偏好及智能体运行时配置。"""


@preferences_commands.command("get", help="读取全局偏好与智能体路径、权限、可用模型和 HTTPS_PROXY")
@click.pass_obj
def preferences_get(client: ConfluaClient) -> ApiResult:
    return client.preferences_get()


def _parse_models(value: str | None) -> list[str] | None:
    if value is None:
        return None
    return value.split(",") if value else []


@preferences_commands.command(
    "update", help="更新语言、主题或智能体路径、权限、可用模型和 HTTPS_PROXY"
)
@click.option("--language", type=click.Choice(("system", "zh-CN", "en")), help="界面语言偏好")
@click.option("--theme", type=click.Choice(("system", "light", "dark")), help="界面主题偏好")
@click.option("--user-name", help="用户显示名称，空串恢复默认")
@click.option("--codex-path", help="Codex 可执行文件路径或命令名")
@click.option(
    "--codex-permission",
    type=click.Choice(("full-access", "workspace-write", "read-only")),
    help="Codex 权限模式",
)
@click.option("--codex-models", help="Codex 可用模型 ID，逗号分隔，空串表示恢复全部可用")
@click.option(
    "--codex-https-proxy",
    help="Codex 使用的 HTTPS_PROXY（http(s)://host[:port]，空串恢复继承环境）",
)
@click.option("--antigravity-path", help="Antigravity (agy) 可执行文件路径或命令名")
@click.option(
    "--antigravity-permission",
    type=click.Choice(("full-access", "sandbox-auto", "accept-edits", "plan")),
    help="Antigravity 权限模式",
)
@click.option(
    "--antigravity-models", help="Antigravity 可用模型 ID，逗号分隔，空串表示恢复全部可用"
)
@click.option(
    "--antigravity-https-proxy",
    help="Antigravity (agy) 使用的 HTTPS_PROXY（http(s)://host[:port]，空串恢复继承环境）",
)
@click.option("--grok-path", help="Grok Build (grok) 可执行文件路径或命令名")
@click.option("--grok-permission", type=click.Choice(("full-access", "default")))
@click.option("--grok-models", help="Grok Build 可用模型 ID，空串表示恢复全部可用")
@click.option("--grok-https-proxy", help="Grok Build 使用的 HTTPS_PROXY，空串恢复继承环境")
@click.option("--claude-path", help="Claude Code 可执行文件路径或命令名")
@click.option("--claude-permission", type=click.Choice(("full-access", "accept-edits", "default")))
@click.option("--claude-models", help="Claude Code 可用模型 ID，空串表示恢复全部可用")
@click.option("--claude-https-proxy", help="Claude Code 使用的 HTTPS_PROXY，空串恢复继承环境")
@click.pass_obj
def preferences_update(
    client: ConfluaClient,
    language: str | None,
    theme: str | None,
    codex_path: str | None,
    codex_permission: str | None,
    antigravity_path: str | None,
    antigravity_permission: str | None,
    codex_models: str | None,
    antigravity_models: str | None,
    codex_https_proxy: str | None,
    antigravity_https_proxy: str | None,
    grok_path: str | None,
    grok_permission: str | None,
    grok_models: str | None,
    grok_https_proxy: str | None,
    claude_path: str | None,
    claude_permission: str | None,
    claude_models: str | None,
    claude_https_proxy: str | None,
    user_name: str | None,
) -> ApiResult:
    return client.preferences_update(
        language=cast(LanguagePreference | None, language),
        theme=cast(ThemePreference | None, theme),
        user_name=user_name,
        codex_path=codex_path,
        codex_permission=cast(CodexPermission | None, codex_permission),
        antigravity_path=antigravity_path,
        antigravity_permission=cast(AntigravityPermission | None, antigravity_permission),
        codex_models=_parse_models(codex_models),
        antigravity_models=_parse_models(antigravity_models),
        codex_https_proxy=codex_https_proxy,
        antigravity_https_proxy=antigravity_https_proxy,
        grok_path=grok_path,
        grok_permission=cast(GrokPermission | None, grok_permission),
        grok_models=_parse_models(grok_models),
        grok_https_proxy=grok_https_proxy,
        claude_path=claude_path,
        claude_permission=cast(ClaudePermission | None, claude_permission),
        claude_models=_parse_models(claude_models),
        claude_https_proxy=claude_https_proxy,
    )


@preferences_commands.command(
    "apply-codex-proxy",
    help="确认后重启共享 Codex daemon，应用已保存的 HTTPS_PROXY",
)
@click.option(
    "--confirm",
    is_flag=True,
    help="确认重启共享 Codex daemon（可能中断运行中的会话）",
)
@click.pass_obj
def preferences_apply_codex_proxy(client: ConfluaClient, confirm: bool) -> ApiResult:
    return client.preferences_apply_codex_proxy(confirmed=confirm)
