from __future__ import annotations

import re
from collections.abc import Sequence
from typing import Any

from conflua.infrastructure.acp.models import AcpModelOption, sort_efforts

_SLUG_EFFORT_PATTERN = re.compile(
    r"^(?P<base>.+)-(?P<effort>none|minimal|low|medium|high|xhigh|max|ultra)$"
)
_DISPLAY_EFFORT_LABELS: dict[str, frozenset[str]] = {
    "none": frozenset({"none"}),
    "minimal": frozenset({"minimal"}),
    "low": frozenset({"low"}),
    "medium": frozenset({"medium"}),
    "high": frozenset({"high"}),
    "xhigh": frozenset({"xhigh", "extra", "extra high"}),
    "max": frozenset({"max"}),
    "ultra": frozenset({"ultra"}),
}
_DISPLAY_SUFFIX_PATTERN = re.compile(r"^(?P<base>.+?)\s*\((?P<label>[^()]+)\)\s*$")


def _split_effort_variant(slug: str, display: str) -> tuple[str, str, str] | None:
    slug_match = _SLUG_EFFORT_PATTERN.match(slug)
    if slug_match is None:
        return None
    effort = slug_match.group("effort")
    base_slug = slug_match.group("base")
    display_match = _DISPLAY_SUFFIX_PATTERN.match(display)
    if display_match is not None:
        label = display_match.group("label").strip().lower()
        if label in _DISPLAY_EFFORT_LABELS.get(effort, frozenset()):
            return base_slug, display_match.group("base").strip(), effort
    return base_slug, display, effort


def group_flat_models(entries: Sequence[tuple[str, str]]) -> tuple[AcpModelOption, ...]:
    """Collapse flat `(modelId, name)` thinking-level variants into base models.

    Only base models with 2+ distinct reasoning effort variants are grouped, matching
    Antigravity ACP `configOptions` (e.g. `gpt-oss-120b-medium` remains ungrouped).
    """
    grouped: dict[str, list[tuple[str, str, str, str]]] = {}
    order: list[tuple[str, str | None]] = []
    seen_bases: set[str] = set()

    for slug, display in entries:
        split = _split_effort_variant(slug, display)
        if split is None:
            order.append((slug, None))
            grouped[f"raw:{slug}"] = [(slug, display, display, "")]
            continue
        base_slug, base_display, effort = split
        if base_slug not in seen_bases:
            seen_bases.add(base_slug)
            order.append((base_slug, "group"))
            grouped[base_slug] = []
        grouped[base_slug].append((slug, display, base_display, effort))

    result: list[AcpModelOption] = []
    for key, kind in order:
        if kind is None:
            slug, display, _base_display, _effort = grouped[f"raw:{key}"][0]
            result.append(AcpModelOption(model_id=slug, name=display))
            continue
        variants = grouped[key]
        efforts = list(dict.fromkeys(variant[3] for variant in variants if variant[3]))
        if len(efforts) >= 2:
            base_display = variants[0][2] or key
            result.append(
                AcpModelOption(
                    model_id=key,
                    name=base_display,
                    default_reasoning_effort=efforts[0],
                    supported_reasoning_efforts=sort_efforts(efforts),
                )
            )
        else:
            for slug, display, _base_display, _effort in variants:
                result.append(AcpModelOption(model_id=slug, name=display))
    return tuple(result)


def resolve_flat_model_variant(
    model_id: str | None, models: Sequence[AcpModelOption]
) -> tuple[str | None, str | None]:
    if not model_id:
        return None, None
    by_id = {option.model_id: option for option in models}
    if model_id in by_id:
        return model_id, None
    split = _split_effort_variant(model_id, model_id)
    if split is not None:
        base_slug, _base_display, effort = split
        matched = by_id.get(base_slug)
        if matched is not None and effort in matched.supported_reasoning_efforts:
            return base_slug, effort
    return model_id, None


def parse_models(payload: Any) -> tuple[str | None, tuple[AcpModelOption, ...]]:
    if not isinstance(payload, dict):
        return None, ()
    current = payload.get("currentModelId")
    current_model = current.strip() if isinstance(current, str) and current.strip() else None
    raw_models = payload.get("availableModels")
    if not isinstance(raw_models, list):
        return current_model, ()
    entries: list[tuple[str, str]] = []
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
        entries.append((slug, display))
    grouped = group_flat_models(entries)
    normalized_current, _effort = resolve_flat_model_variant(current_model, grouped)
    return normalized_current, grouped


def parse_cli_models_output(output: str) -> list[AcpModelOption]:
    entries: list[tuple[str, str]] = []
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
        entries.append((slug, display))
    return list(group_flat_models(entries))
