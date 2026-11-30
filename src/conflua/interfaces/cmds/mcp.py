import errno
import sys

import click

from conflua.interfaces.client import ConfluaClient

_CLOSED_PIPE_ERRNOS = {errno.EPIPE, errno.EBADF, errno.EINVAL}
_CLOSED_PIPE_WINERRORS = {109, 232}


def _is_closed_stdio_error(exc: BaseException) -> bool:
    if isinstance(exc, BaseExceptionGroup):
        return bool(exc.exceptions) and all(
            _is_closed_stdio_error(child) for child in exc.exceptions
        )
    if isinstance(exc, (BrokenPipeError, EOFError, ConnectionResetError)):
        return True
    if isinstance(exc, OSError):
        return exc.errno in _CLOSED_PIPE_ERRNOS or (
            sys.platform == "win32" and getattr(exc, "winerror", None) in _CLOSED_PIPE_WINERRORS
        )
    return False


@click.command("mcp", help="启动 stdio MCP 服务，连接同一 Conflua HTTP 服务")
@click.pass_obj
def mcp_server(client: ConfluaClient) -> None:
    from conflua.interfaces.mcp import create_mcp_server

    try:
        create_mcp_server(client).run(transport="stdio")
    except BaseException as exc:
        if _is_closed_stdio_error(exc):
            return
        raise
