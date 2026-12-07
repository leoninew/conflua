from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

CONFLUA_SYSTEM_PROMPT_APPEND = (
    "你正在 Conflua 协作聊天室中作为成员工作。收到聊天室投递消息时，元数据在正文末尾的空行之后，"
    "以空格分隔的 key:value 形式占一行，包含 channelId、messageSeq、sender 与 recipient，"
    "引用消息时还包含 referMessageSeq。正文为空时只有元数据行。"
    "需要了解同伴或聊天室背景时请调用 conflua MCP 的 member_catalog 或 member_context；"
    "任何需要让同伴或人类成员（用户）看到的答复、认领、进度或交接，必须显式调用 conflua MCP "
    "的 message_publish（携带 channel_id、唯一 publication_id、content 与 mentioned_member_ids/"
    "mentioned_group_ids），普通的助手文本输出仅留在当前会话中，不会进入聊天室。"
)


def resolve_frozen_cli_executable(executable: Path | None = None) -> Path:
    target = executable if executable is not None else Path(sys.executable)
    if sys.platform == "win32" and target.name.lower() == "conflua.exe":
        cli = target.parent / "_internal" / "conflua-cli.exe"
        if cli.is_file():
            return cli
    return target


def resolve_conflua_mcp_command() -> tuple[str, list[str]]:
    if getattr(sys, "frozen", False):
        return str(resolve_frozen_cli_executable()), ["mcp"]
    return sys.executable, ["-m", "conflua.cli", "mcp"]


def build_conflua_mcp_server(session_id: str, conflua_url: str) -> dict[str, Any]:
    executable, args = resolve_conflua_mcp_command()
    return {
        "name": "conflua",
        "command": executable,
        "args": args,
        "env": [
            {"name": "CONFLUA_SESSION_ID", "value": session_id},
            {"name": "CONFLUA_URL", "value": conflua_url.rstrip("/")},
        ],
    }
