from typing import Protocol

from conflua.application.dto.preferences import (
    LanguagePreference,
    StoredPreferences,
    ThemePreference,
)


class PreferencesStore(Protocol):
    def load(self) -> StoredPreferences: ...
    def update(
        self,
        *,
        language: LanguagePreference | None = None,
        theme: ThemePreference | None = None,
    ) -> StoredPreferences: ...
