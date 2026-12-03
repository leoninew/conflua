from typing import Protocol

from conflua.application.dto.preferences import (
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
    ) -> StoredPreferences: ...
