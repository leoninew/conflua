from __future__ import annotations

from dataclasses import dataclass
from typing import Any


@dataclass(frozen=True)
class AcpModelOption:
    model_id: str
    name: str


@dataclass(frozen=True)
class AcpSessionSummary:
    session_id: str
    cwd: str | None
    title: str
    updated_at: str | None = None


@dataclass(frozen=True)
class AcpCommandOption:
    name: str
    description: str


@dataclass(frozen=True)
class AcpSessionOpenResult:
    session_id: str
    current_model_id: str | None
    available_models: tuple[AcpModelOption, ...]


def parse_models(payload: Any) -> tuple[str | None, tuple[AcpModelOption, ...]]:
    if not isinstance(payload, dict):
        return None, ()
    current = payload.get("currentModelId")
    current_model = current.strip() if isinstance(current, str) and current.strip() else None
    raw_models = payload.get("availableModels")
    if not isinstance(raw_models, list):
        return current_model, ()
    models: list[AcpModelOption] = []
    seen: set[str] = set()
    for item in raw_models:
        if not isinstance(item, dict):
            continue
        model_id = item.get("modelId")
        name = item.get("name")
        if not isinstance(model_id, str) or not model_id.strip():
            continue
        slug = model_id.strip()
        if slug in seen:
            continue
        seen.add(slug)
        display = name.strip() if isinstance(name, str) and name.strip() else slug
        models.append(AcpModelOption(model_id=slug, name=display))
    return current_model, tuple(models)


def parse_session_summary(row: Any) -> AcpSessionSummary | None:
    if not isinstance(row, dict):
        return None
    session_id = row.get("sessionId")
    if not isinstance(session_id, str) or not session_id.strip():
        return None
    raw_cwd = row.get("cwd")
    cwd = raw_cwd.strip() if isinstance(raw_cwd, str) and raw_cwd.strip() else None
    raw_title = row.get("title")
    title = " ".join(raw_title.split()) if isinstance(raw_title, str) and raw_title.strip() else ""
    raw_updated = row.get("updatedAt")
    updated_at = (
        raw_updated.strip() if isinstance(raw_updated, str) and raw_updated.strip() else None
    )
    return AcpSessionSummary(
        session_id=session_id.strip(),
        cwd=cwd,
        title=title or "未命名会话",
        updated_at=updated_at,
    )


def parse_available_commands(payload: Any) -> tuple[AcpCommandOption, ...]:
    if not isinstance(payload, list):
        return ()
    commands: list[AcpCommandOption] = []
    seen: set[str] = set()
    for item in payload:
        if not isinstance(item, dict):
            continue
        name = item.get("name")
        if not isinstance(name, str) or not name.strip():
            continue
        key = name.strip()
        if key in seen:
            continue
        seen.add(key)
        desc = item.get("description")
        commands.append(
            AcpCommandOption(
                name=key,
                description=desc.strip() if isinstance(desc, str) else "",
            )
        )
    return tuple(commands)


def parse_cli_models_output(output: str) -> list[AcpModelOption]:
    models: list[AcpModelOption] = []
    seen: set[str] = set()
    for raw_line in output.splitlines():
        line = raw_line.strip()
        if not line or line.lower().startswith("fetching "):
            continue
        parts = line.split("\t", 1)
        if len(parts) != 2:
            continue
        slug = parts[0].strip()
        display = parts[1].strip() or slug
        if not slug or " " in slug or slug in seen:
            continue
        seen.add(slug)
        models.append(AcpModelOption(model_id=slug, name=display))
    return models
