from __future__ import annotations

from typing import cast

import click

from conflua.application.dto.preferences import (
    AntigravityPermission,
    CodexPermission,
    LanguagePreference,
    ThemePreference,
)
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult


@click.group("preferences", no_args_is_help=False)
def preferences_commands() -> None:
    """查看与修改全局偏好及智能体运行时配置。"""


@preferences_commands.command("get", help="读取全局偏好与 Codex/Antigravity 路径和权限配置")
@click.pass_obj
def preferences_get(client: ConfluaClient) -> ApiResult:
    return client.preferences_get()


@preferences_commands.command("update", help="更新语言、主题或 Codex/Antigravity 路径与权限模式")
@click.option("--language", type=click.Choice(("system", "zh-CN", "en")), help="界面语言偏好")
@click.option("--theme", type=click.Choice(("system", "light", "dark")), help="界面主题偏好")
@click.option("--codex-path", help="Codex 可执行文件路径或命令名")
@click.option(
    "--codex-permission",
    type=click.Choice(("full-access", "workspace-write", "read-only")),
    help="Codex 权限模式",
)
@click.option("--antigravity-path", help="Antigravity (agy) 可执行文件路径或命令名")
@click.option(
    "--antigravity-permission",
    type=click.Choice(("full-access", "sandbox-auto", "accept-edits", "plan")),
    help="Antigravity 权限模式",
)
@click.pass_obj
def preferences_update(
    client: ConfluaClient,
    language: str | None,
    theme: str | None,
    codex_path: str | None,
    codex_permission: str | None,
    antigravity_path: str | None,
    antigravity_permission: str | None,
) -> ApiResult:
    return client.preferences_update(
        language=cast(LanguagePreference | None, language),
        theme=cast(ThemePreference | None, theme),
        codex_path=codex_path,
        codex_permission=cast(CodexPermission | None, codex_permission),
        antigravity_path=antigravity_path,
        antigravity_permission=cast(AntigravityPermission | None, antigravity_permission),
    )
