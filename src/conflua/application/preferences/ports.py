from typing import Protocol

from conflua.application.dto.preferences import (
    ExternalEditorPreference,
    LanguagePreference,
    StoredPreferences,
    ThemePreference,
    UpdateAgentPreferences,
)


class PreferencesStore(Protocol):
    def load(self) -> StoredPreferences: ...
    def update(
        self,
        *,
        language: LanguagePreference | None = None,
        theme: ThemePreference | None = None,
        user_name: str | None = None,
        agents: UpdateAgentPreferences | None = None,
        external_editor: ExternalEditorPreference | None = None,
        external_editor_command: str | None = None,
    ) -> StoredPreferences: ...
