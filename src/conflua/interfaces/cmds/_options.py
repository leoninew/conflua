from collections.abc import Callable

import click

from conflua.interfaces.client import ConfluaClient


def validate_keyword(
    _context: click.Context, _parameter: click.Parameter, value: str | None
) -> str | None:
    if value is not None and len(value) > 200:
        raise click.BadParameter("最多 200 字符")
    return value


def _apply_channel_id(
    context: click.Context, _parameter: click.Parameter, value: str | None
) -> None:
    if value is not None and isinstance(context.obj, ConfluaClient):
        context.obj = context.obj.for_channel(value)


def channel_id_option[F: Callable[..., object]](command: F) -> F:
    """Expose `--channel-id` on subcommands and update the client channel scope."""
    return click.option(
        "--channel-id",
        expose_value=False,
        callback=_apply_channel_id,
        help="频道 ID；也可通过全局 --channel-id 或 CONFLUA_CHANNEL_ID 指定",
    )(command)
