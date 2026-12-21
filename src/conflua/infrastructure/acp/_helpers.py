from __future__ import annotations

import base64
import hashlib
from collections.abc import Sequence
from pathlib import Path
from typing import Any

from conflua.application.dto.capabilities import SkillCatalog, SkillOption
from conflua.application.dto.delivery import QueueRequest
from conflua.application.dto.members import SessionInfo
from conflua.application.dto.session_models import SessionModelOption
from conflua.domain.rooms.models import AgentRuntime
from conflua.domain.rooms.rules import normalize_workspace_identity
from conflua.infrastructure.acp.errors import AcpDisconnectedError
from conflua.infrastructure.acp.models import (
    AcpCommandOption,
    AcpModelOption,
    AcpSessionSummary,
    parse_session_summary,
)


def parse_summaries(
    result: dict[str, Any],
    *,
    display_name: str,
    working_path: str | None = None,
) -> list[AcpSessionSummary]:
    raw_sessions = result.get("sessions")
    if not isinstance(raw_sessions, list):
        raise AcpDisconnectedError(f"Missing {display_name} session list")
    expected_cwd = normalize_workspace_identity(working_path) if working_path is not None else None
    summaries: list[AcpSessionSummary] = []
    for row in raw_sessions:
        summary = parse_session_summary(row)
        if summary is None:
            continue
        if expected_cwd is not None:
            if summary.cwd is None:
                continue
            try:
                if normalize_workspace_identity(summary.cwd) != expected_cwd:
                    continue
            except ValueError:
                continue
        summaries.append(summary)
    return summaries


def offline_session_info(
    runtime: AgentRuntime, session_id: str, summary: AcpSessionSummary
) -> SessionInfo:
    return SessionInfo(
        id=session_id,
        provider=runtime,
        name=summary.title,
        status="offline",
        archived=False,
        cwd=summary.cwd,
        runtime=runtime,
    )


def to_session_model_options(models: Sequence[AcpModelOption]) -> list[SessionModelOption]:
    return [
        SessionModelOption(
            id=model.model_id,
            model=model.model_id,
            display_name=model.name,
            description="",
            default_reasoning_effort=model.default_reasoning_effort,
            supported_reasoning_efforts=list(model.supported_reasoning_efforts),
        )
        for model in models
    ]


def build_prompt_blocks(request: QueueRequest, *, prompt_prefix: str = "") -> list[dict[str, Any]]:
    prefix_lines: list[str] = []
    skill_names = [
        cap.name
        for cap in request.capabilities
        if cap.type == "skill" and cap.id not in request.inline_skill_ids
    ]
    if skill_names:
        prefix_lines.append("技能参考：" + " ".join(f"/{name}" for name in skill_names))
    mcp_names = [cap.name for cap in request.capabilities if cap.type == "mcp_server"]
    if mcp_names:
        prefix_lines.append("MCP 参考：" + ", ".join(mcp_names))
    text = request.render_text(skill_prefix="/")
    body = "\n".join(prefix_lines) + "\n\n" + text if prefix_lines else text
    if prompt_prefix:
        body = f"{prompt_prefix}\n\n{body}"
    blocks: list[dict[str, Any]] = [{"type": "text", "text": body}]
    for image in request.images:
        image_path = Path(image.path)
        if not image_path.is_file():
            continue
        encoded = base64.b64encode(image_path.read_bytes()).decode("ascii")
        blocks.append(
            {
                "type": "image",
                "mimeType": image.media_type,
                "data": encoded,
            }
        )
    return blocks


def build_skill_catalog(
    runtime: AgentRuntime, commands: Sequence[AcpCommandOption]
) -> SkillCatalog:
    skills = [
        SkillOption(
            id="skill-" + hashlib.sha256(f"{runtime}:{cmd.name}".encode()).hexdigest(),
            name=cmd.name,
            display_name=cmd.name,
            description=cmd.description,
            scope="system",
            source="system",
            plugin_id=None,
            enabled=True,
        )
        for cmd in commands
    ]
    return SkillCatalog(skills=skills, errors=[])
