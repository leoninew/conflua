import json
import logging
import os
import tempfile
from pathlib import Path
from threading import Lock

from pydantic import ValidationError

from conflua.application.dto.preferences import (
    ExternalEditorPreference,
    LanguagePreference,
    StoredAgentPreferences,
    StoredAntigravityAgentPreferences,
    StoredClaudeAgentPreferences,
    StoredCodexAgentPreferences,
    StoredGrokAgentPreferences,
    StoredPreferences,
    StoredRemoteAccessPreferences,
    ThemePreference,
    UpdateAgentPreferences,
)
from conflua.application.errors.preferences import PreferenceReadError, PreferenceWriteError

logger = logging.getLogger(__name__)


class FilePreferencesStore:
    def __init__(self, path: Path) -> None:
        self.path = path
        self._lock = Lock()

    def load(self) -> StoredPreferences:
        return self._load()

    def update(
        self,
        *,
        language: LanguagePreference | None = None,
        theme: ThemePreference | None = None,
        user_name: str | None = None,
        agents: UpdateAgentPreferences | None = None,
        external_editor: ExternalEditorPreference | None = None,
        external_editor_command: str | None = None,
    ) -> StoredPreferences:
        with self._lock:
            stored = self._load()
            validated_name = (
                StoredPreferences(userName=user_name).user_name
                if user_name is not None
                else stored.user_name
            )
            validated_editor_command = (
                StoredPreferences(
                    externalEditorCommand=external_editor_command
                ).external_editor_command
                if external_editor_command is not None
                else stored.external_editor_command
            )
            merged = StoredPreferences(
                language=language if language is not None else stored.language,
                theme=theme if theme is not None else stored.theme,
                userName=validated_name or None,
                agents=_merge_agents(stored.agents, agents),
                externalEditor=(
                    external_editor if external_editor is not None else stored.external_editor
                ),
                externalEditorCommand=validated_editor_command or None,
                remoteAccess=stored.remote_access,
            )
            self._save(merged)
            return merged

    def get_remote_access(self) -> StoredRemoteAccessPreferences | None:
        with self._lock:
            return self._load().remote_access

    def update_remote_access(
        self, remote_access: StoredRemoteAccessPreferences
    ) -> StoredRemoteAccessPreferences:
        with self._lock:
            stored = self._load()
            merged = StoredPreferences(
                language=stored.language,
                theme=stored.theme,
                userName=stored.user_name,
                agents=stored.agents,
                externalEditor=stored.external_editor,
                externalEditorCommand=stored.external_editor_command,
                remoteAccess=remote_access,
            )
            self._save(merged)
            return remote_access

    def _load(self) -> StoredPreferences:
        try:
            raw = self.path.read_text(encoding="utf-8")
        except FileNotFoundError:
            return StoredPreferences()
        except (OSError, UnicodeError) as exc:
            if isinstance(exc, UnicodeError):
                logger.warning("Invalid preferences file encoding", exc_info=True)
                return StoredPreferences()
            raise PreferenceReadError("Unable to read preferences") from exc
        try:
            return StoredPreferences.model_validate(json.loads(raw))
        except (ValueError, ValidationError):
            logger.warning("Invalid preferences file", exc_info=True)
            return StoredPreferences()

    def _save(self, preferences: StoredPreferences) -> None:
        temporary: Path | None = None
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(
                mode="w", encoding="utf-8", dir=self.path.parent, delete=False
            ) as handle:
                temporary = Path(handle.name)
                json.dump(
                    preferences.model_dump(by_alias=True, exclude_none=True),
                    handle,
                    ensure_ascii=False,
                    indent=2,
                )
                handle.write("\n")
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(temporary, self.path)
        except OSError as exc:
            raise PreferenceWriteError("Unable to save preferences") from exc
        finally:
            if temporary is not None:
                try:
                    temporary.unlink(missing_ok=True)
                except OSError:
                    logger.warning("Unable to remove temporary preferences file", exc_info=True)


def _merge_agents(
    existing: StoredAgentPreferences | None,
    update: UpdateAgentPreferences | None,
) -> StoredAgentPreferences | None:
    if update is None:
        return existing
    existing_codex = existing.codex if existing is not None else None
    existing_agy = existing.antigravity if existing is not None else None

    codex = existing_codex
    if update.codex is not None:
        codex = StoredCodexAgentPreferences(
            path=(
                update.codex.path
                if update.codex.path is not None
                else (existing_codex.path if existing_codex is not None else None)
            ),
            permission=(
                update.codex.permission
                if update.codex.permission is not None
                else (existing_codex.permission if existing_codex is not None else None)
            ),
            models=(
                update.codex.models
                if update.codex.models is not None
                else (existing_codex.models if existing_codex is not None else None)
            ),
            HTTPS_PROXY=(
                update.codex.https_proxy
                if update.codex.https_proxy is not None
                else (existing_codex.https_proxy if existing_codex is not None else None)
            ),
        )

    antigravity = existing_agy
    if update.antigravity is not None:
        antigravity = StoredAntigravityAgentPreferences(
            path=(
                update.antigravity.path
                if update.antigravity.path is not None
                else (existing_agy.path if existing_agy is not None else None)
            ),
            permission=(
                update.antigravity.permission
                if update.antigravity.permission is not None
                else (existing_agy.permission if existing_agy is not None else None)
            ),
            models=(
                update.antigravity.models
                if update.antigravity.models is not None
                else (existing_agy.models if existing_agy is not None else None)
            ),
            HTTPS_PROXY=(
                update.antigravity.https_proxy
                if update.antigravity.https_proxy is not None
                else (existing_agy.https_proxy if existing_agy is not None else None)
            ),
        )

    grok = existing.grok if existing is not None else None
    if update.grok is not None:
        grok = StoredGrokAgentPreferences.model_validate(
            (grok.model_dump(by_alias=True, exclude_none=True) if grok else {})
            | update.grok.model_dump(by_alias=True, exclude_unset=True)
        )

    claude = existing.claude if existing else None
    if update.claude is not None:
        claude = StoredClaudeAgentPreferences.model_validate(
            (claude.model_dump(by_alias=True, exclude_none=True) if claude else {})
            | update.claude.model_dump(by_alias=True, exclude_unset=True)
        )
    if codex is None and antigravity is None and grok is None and claude is None:
        return None
    return StoredAgentPreferences(codex=codex, antigravity=antigravity, grok=grok, claude=claude)
