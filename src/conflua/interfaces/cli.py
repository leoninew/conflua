from __future__ import annotations

import json
import os
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import cast

import click

from conflua import __version__
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.cmds.agy import agy_commands
from conflua.interfaces.cmds.channel import channel_commands
from conflua.interfaces.cmds.codex import codex_commands
from conflua.interfaces.cmds.delivery import delivery_commands
from conflua.interfaces.cmds.image import image_commands
from conflua.interfaces.cmds.mcp import mcp_server
from conflua.interfaces.cmds.member import member_commands
from conflua.interfaces.cmds.message import message_commands
from conflua.interfaces.cmds.migrate import migrate_command
from conflua.interfaces.cmds.preferences import preferences_commands
from conflua.interfaces.cmds.queue import queue_commands
from conflua.interfaces.cmds.room import room_commands
from conflua.interfaces.cmds.session import session_commands
from conflua.interfaces.cmds.task import task_commands
from conflua.interfaces.cmds.worktree import worktree_commands
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.transport import RequestOpener


class OutputGroup(click.Group):
    """Accept the global output option before or after the command path."""

    def parse_args(self, context: click.Context, args: list[str]) -> list[str]:
        output_args: list[str] = []
        remaining: list[str] = []
        index = 0
        while index < len(args):
            argument = args[index]
            if (
                argument in ("-o", "--output")
                and index + 1 < len(args)
                and args[index + 1] in ("text", "json")
            ):
                output_args.append(argument)
                output_args.append(args[index + 1])
                index += 1
            elif argument.startswith("--output=") and argument.partition("=")[2] in (
                "text",
                "json",
            ):
                output_args.append(argument)
            else:
                remaining.append(argument)
            index += 1
        return super().parse_args(context, output_args + remaining)


DEFAULT_BASE_URL = "http://127.0.0.1:9081"


def _default_session_id(environ: Mapping[str, str] | None = None) -> str | None:
    env = os.environ if environ is None else environ
    for key in ("CODEX_THREAD_ID", "ANTIGRAVITY_CONVERSATION_ID"):
        value = env.get(key)
        if value and value.strip():
            return value.strip()
    return None


def _resolve_base_url(base_url: str | None) -> str:
    if base_url is not None:
        return base_url
    if getattr(sys, "frozen", False):
        from conflua.bootstrap.desktop.host.runtime import read_runtime_endpoint

        discovered = read_runtime_endpoint((Path.home() / ".conflua").resolve())
        if discovered is not None:
            return discovered
    return DEFAULT_BASE_URL


@click.command(name="desktop-host", hidden=True)
@click.option("--shell", type=click.Choice(["tauri"]), required=True)
@click.option("--parent-pid", type=click.IntRange(min=1), required=True)
@click.option(
    "--updater-mode",
    type=click.Choice(["bridge", "tauri"]),
    default="bridge",
    show_default=True,
)
def desktop_host_command(shell: str, parent_pid: int, updater_mode: str) -> None:
    """Run the windowless desktop host sidecar for an external native shell."""
    from conflua.bootstrap.desktop.host.sidecar import run_desktop_host

    exit_code = run_desktop_host(shell=shell, parent_pid=parent_pid, updater_mode=updater_mode)
    if exit_code != 0:
        raise SystemExit(exit_code)


@click.group(
    context_settings={"help_option_names": ["-h", "--help"]},
    cls=OutputGroup,
    commands=[
        mcp_server,
        desktop_host_command,
        session_commands,
        preferences_commands,
        codex_commands,
        agy_commands,
        worktree_commands,
        migrate_command,
        room_commands,
        channel_commands,
        member_commands,
        message_commands,
        task_commands,
        queue_commands,
        delivery_commands,
        image_commands,
    ],
)
@click.version_option(version=__version__, prog_name="conflua")
@click.option(
    "--channel-id",
    envvar="CONFLUA_CHANNEL_ID",
    show_envvar=True,
    help="频道 ID；频道资源操作必须指定",
)
@click.option(
    "--session-id",
    envvar="CONFLUA_SESSION_ID",
    show_envvar=True,
    help="绑定会话 ID；CLI 默认依次读取 CODEX_THREAD_ID 和 ANTIGRAVITY_CONVERSATION_ID",
)
@click.option(
    "--base-url",
    default=None,
    envvar="CONFLUA_URL",
    show_default=DEFAULT_BASE_URL,
    show_envvar=True,
    help="Conflua 服务地址",
)
@click.option(
    "--timeout",
    type=click.FloatRange(min=0, min_open=True),
    default=None,
    envvar="CONFLUA_HTTP_TIMEOUT",
    show_default=False,
    show_envvar=True,
    help="单次 HTTP 请求超时秒数。默认按操作类型自动分档（15s/60s/120s），显式设置覆盖所有请求。",
)
@click.option(
    "-o",
    "--output",
    type=click.Choice(("text", "json")),
    default="text",
    show_default=True,
    help="输出格式；仅显式选择 json 时输出 JSON",
)
@click.pass_context
def cli(
    context: click.Context,
    base_url: str | None,
    timeout: float | None,
    session_id: str | None,
    channel_id: str | None,
    output: str,
) -> None:
    """管理 Conflua 聊天室与智能体会话。"""
    context.meta["output"] = output
    if session_id is None and context.invoked_subcommand != "mcp":
        session_id = _default_session_id()
    context.obj = ConfluaClient(
        _resolve_base_url(base_url),
        timeout,
        opener=cast(RequestOpener | None, context.obj),
        session_id=session_id,
        channel_id=channel_id,
        validate_url=context.invoked_subcommand not in {"codex", "agy", "worktree", "migrate"},
    )


@cli.result_callback()
@click.pass_context
def emit_result(context: click.Context, /, result: ApiResult | None, **_options: object) -> None:
    if result is not None:
        _emit_success(result, context.meta["output"])


def _emit_success(result: ApiResult, output: str) -> None:
    if output == "json":
        print(
            json.dumps(
                {"requestId": result.request_id, "data": result.data},
                ensure_ascii=False,
                indent=2,
            )
        )
        return
    _emit_text(result.data)


def _emit_failure(failure: ConfluaClientError, output: str = "text") -> None:
    if output == "json":
        print(
            json.dumps(
                {"requestId": failure.request_id, "error": failure.error},
                ensure_ascii=False,
                indent=2,
            ),
            file=sys.stderr,
        )
        return
    click.echo(failure.error.get("message", "请求失败"), err=True)
    details = {
        key: failure.error[key]
        for key in ("outcome", "sessionId", "memberId", "bindings", "recovery")
        if key in failure.error
    }
    if details:
        click.echo("\n".join(_text_lines(details)), err=True)


def _emit_text(value: object) -> None:
    lines = _text_lines(value)
    if lines:
        click.echo("\n".join(lines))


def _text_lines(value: object, *, indent: int = 0) -> list[str]:
    prefix = " " * indent
    if isinstance(value, Mapping):
        if not value:
            return [f"{prefix}（无数据）"]
        lines: list[str] = []
        for key, item in value.items():
            label = str(key)
            if isinstance(item, (Mapping, list, tuple)):
                lines.append(f"{prefix}{label}:")
                lines.extend(_text_lines(item, indent=indent + 2))
            else:
                lines.append(f"{prefix}{label}: {_text_value(item)}")
        return lines
    if isinstance(value, (list, tuple)):
        if not value:
            return [f"{prefix}（无数据）"]
        lines = []
        for item in value:
            if isinstance(item, (Mapping, list, tuple)):
                lines.append(f"{prefix}-")
                lines.extend(_text_lines(item, indent=indent + 2))
            else:
                lines.append(f"{prefix}- {_text_value(item)}")
        return lines
    return [f"{prefix}{_text_value(value)}"]


def _text_value(value: object) -> str:
    if value is None:
        return "-"
    if isinstance(value, bool):
        return "是" if value else "否"
    return str(value)


def _output_from_arguments(arguments: Sequence[str] | None) -> str:
    values = list(arguments) if arguments is not None else sys.argv[1:]
    for index, argument in enumerate(values):
        if (
            argument in ("-o", "--output")
            and index + 1 < len(values)
            and values[index + 1] in ("text", "json")
        ):
            return values[index + 1]
        if argument.startswith("--output=") and argument.partition("=")[2] in (
            "text",
            "json",
        ):
            return argument.partition("=")[2]
    return "text"


def main(
    argv: Sequence[str] | None = None,
    *,
    opener: RequestOpener | None = None,
) -> int:
    arguments = list(argv) if argv is not None else None
    try:
        result = cli.main(
            args=arguments,
            prog_name="conflua",
            standalone_mode=False,
            obj=opener,
        )
        return result if isinstance(result, int) else 0
    except click.UsageError as failure:
        if not (sys.argv[1:] if arguments is None else arguments):
            failure.show()
            return failure.exit_code
        _emit_failure(
            ConfluaClientError(2, "invalid_arguments", failure.format_message()),
            _output_from_arguments(arguments),
        )
        return 2
    except click.Abort:
        _emit_failure(
            ConfluaClientError(130, "interrupted", "请求已中断"),
            _output_from_arguments(arguments),
        )
        return 130
    except ConfluaClientError as failure:
        _emit_failure(failure, _output_from_arguments(arguments))
        return failure.exit_code


if __name__ == "__main__":
    raise SystemExit(main())
