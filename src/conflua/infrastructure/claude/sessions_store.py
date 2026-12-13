import json
import re
from functools import lru_cache
from pathlib import Path
from typing import Any
from uuid import UUID

from conflua.application.dto.members import SessionInfo
from conflua.domain.rooms.rules import normalize_workspace_identity

_INTERNAL_PROMPT_TAGS = (
    "command-name",
    "command-message",
    "command-args",
    "local-command-caveat",
    "local-command-stdout",
    "local-command-stderr",
    "system-reminder",
    "task-notification",
    "ide_opened_file",
    "ide_selection",
)
_INTERNAL_PROMPT_BLOCK_RE = re.compile(
    r"<(?P<tag>" + "|".join(_INTERNAL_PROMPT_TAGS) + r")(?:\s[^>]*)?>.*?</(?P=tag)>",
    re.DOTALL,
)


def _clean_prompt_text(text: str) -> str:
    return _INTERNAL_PROMPT_BLOCK_RE.sub("", text).strip()


def _first_text(content: Any) -> str:
    if isinstance(content, str):
        return _clean_prompt_text(content)
    if isinstance(content, list):
        for part in content:
            if isinstance(part, dict) and part.get("type") == "text":
                text = part.get("text")
                if isinstance(text, str):
                    cleaned = _clean_prompt_text(text)
                    if cleaned:
                        return cleaned
    return ""


@lru_cache(maxsize=1024)
def _summary(path: Path, mtime: int, size: int, workspace: str | None) -> SessionInfo | None:
    cwd = title = agent = prompt = ""
    model = None
    with path.open("rb") as transcript:
        for line in transcript:
            if (
                cwd
                and prompt
                and not any(key in line for key in (b'"customTitle"', b'"agentName"', b'"model"'))
            ):
                continue
            try:
                row = json.loads(line)
            except ValueError:
                continue
            if (
                not isinstance(row, dict)
                or row.get("isSidechain")
                or row.get("sessionId", path.stem) != path.stem
            ):
                continue
            kind = row.get("type")
            if kind == "custom-title" and isinstance(row.get("customTitle"), str):
                title = row["customTitle"].strip()
            elif kind == "agent-name" and isinstance(row.get("agentName"), str):
                agent = row["agentName"].strip()
            if kind not in ("user", "assistant"):
                continue
            if not cwd and isinstance(row.get("cwd"), str):
                try:
                    identity = normalize_workspace_identity(row["cwd"])
                except ValueError:
                    continue
                if workspace is not None and identity != workspace:
                    return None
                cwd = row["cwd"]
            message = row.get("message")
            if isinstance(message, dict):
                if kind == "user" and not prompt and not row.get("isMeta"):
                    prompt = _first_text(message.get("content"))[:160]
                elif kind == "assistant" and isinstance(message.get("model"), str):
                    model = message["model"]
    if not cwd:
        return None
    return SessionInfo(
        id=path.stem,
        provider="claude",
        runtime="claude",
        cwd=cwd,
        name=title or agent or " ".join(prompt.split()) or "未命名会话",
        model=model,
        status="offline",
    )


class ClaudeSessionStore:
    def __init__(self, projects: Path) -> None:
        self.projects = projects

    def path_for(self, session_id: str) -> Path | None:
        try:
            filename = f"{UUID(session_id)}.jsonl"
        except ValueError:
            return None
        return next(self.projects.glob(f"*/{filename}"), None)

    @staticmethod
    def _summary_with_mtime(
        path: Path, workspace: str | None = None
    ) -> tuple[int, SessionInfo] | None:
        try:
            if str(UUID(path.stem)) != path.stem:
                return None
            stat = path.stat()
            info = _summary(path, stat.st_mtime_ns, stat.st_size, workspace)
        except (OSError, ValueError):
            return None
        return None if info is None else (stat.st_mtime_ns, info)

    @classmethod
    def summary(cls, path: Path, workspace: str | None = None) -> SessionInfo | None:
        entry = cls._summary_with_mtime(path, workspace)
        return None if entry is None else entry[1]

    def list_sessions(self, cwd: str | None) -> list[SessionInfo]:
        identity = normalize_workspace_identity(cwd) if cwd is not None else None
        candidates = [
            entry
            for path in self.projects.glob("*/*.jsonl")
            if (entry := self._summary_with_mtime(path, identity)) is not None
        ]
        candidates.sort(key=lambda item: (item[0], item[1].id), reverse=True)
        return [info for _mtime, info in candidates]
