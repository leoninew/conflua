import click

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult


@click.group("room", no_args_is_help=False)
def room_commands() -> None:
    """聊天室。"""


@room_commands.command("list", help="列出聊天室")
@click.pass_obj
def room_list(client: ConfluaClient) -> ApiResult:
    return client.room_list()


@room_commands.command("create", help="创建聊天室")
@click.option("--name", required=True)
@click.option("--workspace-path", required=True)
@click.pass_obj
def room_create(client: ConfluaClient, name: str, workspace_path: str) -> ApiResult:
    return client.room_create(name, workspace_path)


@room_commands.command("update", help="更新聊天室名称和工作目录")
@click.argument("room_id")
@click.option("--name", required=True)
@click.option("--workspace-path")
@click.pass_obj
def room_update(
    client: ConfluaClient, room_id: str, name: str, workspace_path: str | None
) -> ApiResult:
    return client.room_update(room_id, name, workspace_path)


@room_commands.command("delete", help="删除聊天室及其持久资源")
@click.argument("room_id")
@click.option(
    "--close-session/--no-close-session",
    default=True,
    show_default=True,
    help="删除聊天室时是否关闭不再有其他活跃聊天室绑定的会话",
)
@click.pass_obj
def room_delete(client: ConfluaClient, room_id: str, close_session: bool) -> ApiResult:
    return client.room_delete(room_id, close_session=close_session)


@room_commands.command("worktree-context", help="查询聊天室主目录的 Git 仓库状态与可用基准分支")
@click.argument("room_id")
@click.pass_obj
def room_worktree_context(client: ConfluaClient, room_id: str) -> ApiResult:
    return client.room_worktree_context(room_id)
