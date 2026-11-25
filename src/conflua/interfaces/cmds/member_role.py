import click

from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult


@click.group("member-role", no_args_is_help=False)
def member_role_commands() -> None:
    """管理成员角色提示。"""


@member_role_commands.command("list")
@click.pass_obj
def member_role_list(client: ConfluaClient) -> ApiResult:
    return client.member_role_list()


@member_role_commands.command("create")
@click.option("--name", required=True)
@click.option("--prompt", required=True)
@click.option("--active/--inactive", default=True)
@click.pass_obj
def member_role_create(client: ConfluaClient, name: str, prompt: str, active: bool) -> ApiResult:
    return client.member_role_create(name, prompt, active)


@member_role_commands.command("update")
@click.argument("role_id")
@click.option("--name", required=True)
@click.option("--prompt", required=True)
@click.option("--active/--inactive", default=True)
@click.pass_obj
def member_role_update(
    client: ConfluaClient, role_id: str, name: str, prompt: str, active: bool
) -> ApiResult:
    return client.member_role_update(role_id, name, prompt, active)


@member_role_commands.command("activation")
@click.argument("role_id")
@click.option("--active/--inactive", default=True)
@click.pass_obj
def member_role_activation(client: ConfluaClient, role_id: str, active: bool) -> ApiResult:
    return client.member_role_set_activation(role_id, active)


@member_role_commands.command("delete")
@click.argument("role_id")
@click.pass_obj
def member_role_delete(client: ConfluaClient, role_id: str) -> ApiResult:
    return client.member_role_delete(role_id)
