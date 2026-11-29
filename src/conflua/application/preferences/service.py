from collections.abc import Sequence

from conflua.application.dto.preferences import (
    DEFAULT_ANTIGRAVITY_PATH,
    DEFAULT_ANTIGRAVITY_PERMISSION,
    DEFAULT_CODEX_PATH,
    DEFAULT_CODEX_PERMISSION,
    AgentPreferences,
    AntigravityAgentPreferences,
    CodexAgentPreferences,
    LanguagePreference,
    Preferences,
    ResolvedLanguage,
    StoredPreferences,
    ThemePreference,
    UpdateAgentPreferences,
)
from conflua.application.preferences.ports import PreferencesStore
from conflua.application.runtimes.ports import (
    AntigravityRuntimeConfig,
    CodexRuntimeConfig,
)
from conflua.domain.rooms.models import AgentRuntime


class PreferencesService:
    def __init__(
        self,
        default_language: LanguagePreference,
        default_theme: ThemePreference,
        store: PreferencesStore,
        system_language: ResolvedLanguage,
        *,
        default_agents: AgentPreferences | None = None,
        codex_command: Sequence[str] = (DEFAULT_CODEX_PATH, "app-server", "proxy"),
        codex_timeout: float = 30.0,
        antigravity_command: Sequence[str] = (DEFAULT_ANTIGRAVITY_PATH, "acp", "--stdio"),
        antigravity_timeout: float = 30.0,
    ) -> None:
        self.default_language = default_language
        self.default_theme = default_theme
        self.store = store
        self.system_language = system_language
        self.default_agents = default_agents or AgentPreferences(
            codex=CodexAgentPreferences(
                path=codex_command[0] if codex_command else DEFAULT_CODEX_PATH,
                permission=DEFAULT_CODEX_PERMISSION,
            ),
            antigravity=AntigravityAgentPreferences(
                path=antigravity_command[0] if antigravity_command else DEFAULT_ANTIGRAVITY_PATH,
                permission=DEFAULT_ANTIGRAVITY_PERMISSION,
            ),
        )
        self._codex_tail = tuple(codex_command[1:]) if codex_command else ("app-server", "proxy")
        self._codex_timeout = codex_timeout
        self._antigravity_tail = (
            tuple(antigravity_command[1:]) if antigravity_command else ("acp", "--stdio")
        )
        self._antigravity_timeout = antigravity_timeout

    def get(self) -> Preferences:
        stored = self.store.load()
        return self._resolve(stored)

    def allowed_models(self, runtime: AgentRuntime) -> tuple[str, ...]:
        agents = self.get().agents
        agent = agents.codex if runtime == "codex" else agents.antigravity
        return tuple(agent.models)

    def update(
        self,
        *,
        language: LanguagePreference | None = None,
        theme: ThemePreference | None = None,
        agents: UpdateAgentPreferences | None = None,
    ) -> Preferences:
        return self._resolve(self.store.update(language=language, theme=theme, agents=agents))

    def codex_config(self) -> CodexRuntimeConfig:
        codex = self.get().agents.codex
        return CodexRuntimeConfig(
            command=(codex.path, *self._codex_tail),
            timeout=self._codex_timeout,
            permission=codex.permission,
        )

    def antigravity_config(self) -> AntigravityRuntimeConfig:
        antigravity = self.get().agents.antigravity
        return AntigravityRuntimeConfig(
            command=(antigravity.path, *self._antigravity_tail),
            timeout=self._antigravity_timeout,
            permission=antigravity.permission,
        )

    def _resolve(self, stored: StoredPreferences) -> Preferences:
        language = stored.language or self.default_language
        resolved = self.system_language if language == "system" else language
        stored_agents = stored.agents
        stored_codex = stored_agents.codex if stored_agents is not None else None
        stored_agy = stored_agents.antigravity if stored_agents is not None else None
        agents = AgentPreferences(
            codex=CodexAgentPreferences(
                path=(
                    stored_codex.path
                    if stored_codex is not None and stored_codex.path is not None
                    else self.default_agents.codex.path
                ),
                permission=(
                    stored_codex.permission
                    if stored_codex is not None and stored_codex.permission is not None
                    else self.default_agents.codex.permission
                ),
                models=(stored_codex.models or []) if stored_codex is not None else [],
            ),
            antigravity=AntigravityAgentPreferences(
                path=(
                    stored_agy.path
                    if stored_agy is not None and stored_agy.path is not None
                    else self.default_agents.antigravity.path
                ),
                permission=(
                    stored_agy.permission
                    if stored_agy is not None and stored_agy.permission is not None
                    else self.default_agents.antigravity.permission
                ),
                models=(stored_agy.models or []) if stored_agy is not None else [],
            ),
        )
        return Preferences(
            language=language,
            resolvedLanguage=resolved,
            theme=stored.theme or self.default_theme,
            agents=agents,
        )
