from __future__ import annotations

import re
from collections.abc import Sequence
from dataclasses import dataclass
from typing import Any

_LEADING_SLASH_WINDOWS_DRIVE = re.compile(r"^/([A-Za-z]:(?:[/\\]|$))")

EFFORT_ORDER: tuple[str, ...] = (
    "none",
    "minimal",
    "low",
    "medium",
    "high",
    "xhigh",
    "max",
    "ultra",
)
_EFFORT_RANK = {level: index for index, level in enumerate(EFFORT_ORDER)}


@dataclass(frozen=True)
class AcpModelOption:
    model_id: str
    name: str
    default_reasoning_effort: str | None = None
    supported_reasoning_efforts: tuple[str, ...] = ()


@dataclass(frozen=True)
class AcpConfigOptionsSnapshot:
    current_model_id: str | None
    current_thought_level: str | None
    models: tuple[AcpModelOption, ...]
    thought_levels: tuple[str, ...]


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


def sort_efforts(efforts: Sequence[str]) -> tuple[str, ...]:
    unique = list(dict.fromkeys(efforts))
    return tuple(
        sorted(unique, key=lambda level: (_EFFORT_RANK.get(level, len(EFFORT_ORDER)), level))
    )


def parse_config_options(
    payload: Any, *, thought_config_id: str = "thought_level"
) -> AcpConfigOptionsSnapshot | None:
    if not isinstance(payload, list):
        return None
    current_model: str | None = None
    current_thought: str | None = None
    models: list[AcpModelOption] = []
    thought_levels: list[str] = []
    found_any = False

    for entry in payload:
        if not isinstance(entry, dict):
            continue
        config_id = entry.get("id")
        if config_id == "model":
            found_any = True
            raw_current = entry.get("currentValue")
            if isinstance(raw_current, str) and raw_current.strip():
                current_model = raw_current.strip()
            raw_options = entry.get("options")
            if isinstance(raw_options, list):
                seen_models: set[str] = set()
                for item in raw_options:
                    if not isinstance(item, dict):
                        continue
                    value = item.get("value")
                    name = item.get("name")
                    if not isinstance(value, str) or not value.strip():
                        continue
                    slug = value.strip()
                    if slug in seen_models:
                        continue
                    seen_models.add(slug)
                    display = name.strip() if isinstance(name, str) and name.strip() else slug
                    models.append(AcpModelOption(model_id=slug, name=display))
        elif config_id == thought_config_id:
            found_any = True
            raw_current = entry.get("currentValue")
            if isinstance(raw_current, str) and raw_current.strip():
                current_thought = raw_current.strip()
            raw_options = entry.get("options")
            if isinstance(raw_options, list):
                for item in raw_options:
                    if not isinstance(item, dict):
                        continue
                    value = item.get("value")
                    if (
                        isinstance(value, str)
                        and value.strip()
                        and value.strip() not in thought_levels
                    ):
                        thought_levels.append(value.strip())

    if not found_any:
        return None
    return AcpConfigOptionsSnapshot(
        current_model_id=current_model,
        current_thought_level=current_thought,
        models=tuple(models),
        thought_levels=sort_efforts(thought_levels),
    )


def merge_model_options(
    grouped_models: Sequence[AcpModelOption],
    config_options: AcpConfigOptionsSnapshot | None,
) -> tuple[AcpModelOption, ...]:
    if config_options is None or not config_options.models:
        return tuple(grouped_models)
    by_id = {option.model_id: option for option in grouped_models}
    merged: list[AcpModelOption] = []
    for option in config_options.models:
        matched = by_id.get(option.model_id)
        if matched is not None:
            merged.append(
                AcpModelOption(
                    model_id=option.model_id,
                    name=option.name,
                    default_reasoning_effort=matched.default_reasoning_effort,
                    supported_reasoning_efforts=matched.supported_reasoning_efforts,
                )
            )
        else:
            merged.append(option)
    return tuple(merged)


def _normalize_acp_cwd(raw_cwd: Any) -> str | None:
    if not isinstance(raw_cwd, str):
        return None
    cwd = raw_cwd.strip()
    if not cwd:
        return None
    match = _LEADING_SLASH_WINDOWS_DRIVE.match(cwd)
    if match is not None:
        return cwd[1:]
    return cwd


def parse_session_summary(row: Any) -> AcpSessionSummary | None:
    if not isinstance(row, dict):
        return None
    session_id = row.get("sessionId")
    if not isinstance(session_id, str) or not session_id.strip():
        return None
    cwd = _normalize_acp_cwd(row.get("cwd"))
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
