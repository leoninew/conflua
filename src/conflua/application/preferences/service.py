from collections.abc import Callable, Sequence

from conflua.application.dto.preferences import (
    ANTIGRAVITY_COMMAND_ARGS,
    CODEX_COMMAND_ARGS,
    DEFAULT_ANTIGRAVITY_PATH,
    DEFAULT_ANTIGRAVITY_PERMISSION,
    DEFAULT_CLAUDE_PATH,
    DEFAULT_CODEX_PATH,
    DEFAULT_CODEX_PERMISSION,
    DEFAULT_EXTERNAL_EDITOR,
    DEFAULT_EXTERNAL_EDITOR_COMMAND,
    DEFAULT_GROK_PATH,
    GROK_COMMAND_ARGS,
    AgentPreferences,
    AntigravityAgentPreferences,
    ClaudeAgentPreferences,
    CodexAgentPreferences,
    ExternalEditorPreference,
    GrokAgentPreferences,
    LanguagePreference,
    Preferences,
    ResolvedLanguage,
    StoredPreferences,
    ThemePreference,
    UpdateAgentPreferences,
)
from conflua.application.errors.members import CodexUnavailableError
from conflua.application.preferences.ports import PreferencesStore
from conflua.application.runtimes.ports import (
    AntigravityRuntimeConfig,
    ClaudeRuntimeConfig,
    CodexRuntimeConfig,
    GrokRuntimeConfig,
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
        codex_command: Sequence[str] = (DEFAULT_CODEX_PATH, *CODEX_COMMAND_ARGS),
        codex_timeout: float = 30.0,
        restart_codex: Callable[[CodexRuntimeConfig], None] | None = None,
        antigravity_command: Sequence[str] = (DEFAULT_ANTIGRAVITY_PATH, *ANTIGRAVITY_COMMAND_ARGS),
        antigravity_timeout: float = 30.0,
        grok_command: Sequence[str] = (DEFAULT_GROK_PATH, *GROK_COMMAND_ARGS),
        grok_timeout: float = 30.0,
        claude_command: Sequence[str] = (DEFAULT_CLAUDE_PATH,),
        claude_timeout: float = 30.0,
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
            grok=GrokAgentPreferences(path=grok_command[0] if grok_command else DEFAULT_GROK_PATH),
            claude=ClaudeAgentPreferences(
                path=claude_command[0] if claude_command else DEFAULT_CLAUDE_PATH
            ),
        )
        self._codex_tail = tuple(codex_command[1:]) if codex_command else CODEX_COMMAND_ARGS
        self._codex_timeout = codex_timeout
        self._restart_codex = restart_codex
        self._antigravity_tail = (
            tuple(antigravity_command[1:]) if antigravity_command else ANTIGRAVITY_COMMAND_ARGS
        )
        self._antigravity_timeout = antigravity_timeout
        self._grok_tail = tuple(grok_command[1:]) if grok_command else GROK_COMMAND_ARGS
        self._grok_timeout = grok_timeout
        self._claude_tail = tuple(claude_command[1:])
        self._claude_timeout = claude_timeout

    def get(self) -> Preferences:
        stored = self.store.load()
        return self._resolve(stored)

    def allowed_models(self, runtime: AgentRuntime) -> tuple[str, ...]:
        agents = self.get().agents
        models = {
            "codex": agents.codex.models,
            "antigravity": agents.antigravity.models,
            "grok": agents.grok.models,
            "claude": agents.claude.models,
        }
        return tuple(models[runtime])

    def update(
        self,
        *,
        language: LanguagePreference | None = None,
        theme: ThemePreference | None = None,
        user_name: str | None = None,
        agents: UpdateAgentPreferences | None = None,
        external_editor: ExternalEditorPreference | None = None,
        external_editor_command: str | None = None,
    ) -> Preferences:
        return self._resolve(
            self.store.update(
                language=language,
                theme=theme,
                user_name=user_name,
                agents=agents,
                external_editor=external_editor,
                external_editor_command=external_editor_command,
            )
        )

    def codex_config(self) -> CodexRuntimeConfig:
        codex = self.get().agents.codex
        return CodexRuntimeConfig(
            command=(codex.path, *self._codex_tail),
            timeout=self._codex_timeout,
            permission=codex.permission,
            https_proxy=codex.https_proxy,
        )

    def apply_codex_proxy(self) -> None:
        if self._restart_codex is None:
            raise CodexUnavailableError()
        self._restart_codex(self.codex_config())

    def antigravity_config(self) -> AntigravityRuntimeConfig:
        antigravity = self.get().agents.antigravity
        return AntigravityRuntimeConfig(
            command=(antigravity.path, *self._antigravity_tail),
            timeout=self._antigravity_timeout,
            permission=antigravity.permission,
            https_proxy=antigravity.https_proxy,
        )

    def grok_config(self) -> GrokRuntimeConfig:
        grok = self.get().agents.grok
        return GrokRuntimeConfig(
            command=(grok.path, *self._grok_tail),
            timeout=self._grok_timeout,
            permission=grok.permission,
            https_proxy=grok.https_proxy,
        )

    def claude_config(self) -> ClaudeRuntimeConfig:
        claude = self.get().agents.claude
        return ClaudeRuntimeConfig(
            command=(claude.path, *self._claude_tail),
            timeout=self._claude_timeout,
            permission=claude.permission,
            https_proxy=claude.https_proxy,
        )

    def _resolve(self, stored: StoredPreferences) -> Preferences:
        language = stored.language or self.default_language
        resolved = self.system_language if language == "system" else language
        stored_agents = stored.agents
        stored_codex = stored_agents.codex if stored_agents is not None else None
        stored_agy = stored_agents.antigravity if stored_agents is not None else None
        stored_grok = stored_agents.grok if stored_agents is not None else None
        stored_claude = stored_agents.claude if stored_agents else None
        agents = AgentPreferences(
            claude=ClaudeAgentPreferences.model_validate(
                self.default_agents.claude.model_dump(by_alias=True)
                | (
                    stored_claude.model_dump(by_alias=True, exclude_none=True)
                    if stored_claude
                    else {}
                )
            ),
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
                HTTPS_PROXY=(
                    stored_codex.https_proxy
                    if stored_codex is not None and stored_codex.https_proxy is not None
                    else self.default_agents.codex.https_proxy
                ),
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
                HTTPS_PROXY=(
                    stored_agy.https_proxy
                    if stored_agy is not None and stored_agy.https_proxy is not None
                    else self.default_agents.antigravity.https_proxy
                ),
            ),
            grok=GrokAgentPreferences.model_validate(
                self.default_agents.grok.model_dump(by_alias=True)
                | (stored_grok.model_dump(by_alias=True, exclude_none=True) if stored_grok else {})
            ),
        )
        return Preferences(
            language=language,
            resolvedLanguage=resolved,
            theme=stored.theme or self.default_theme,
            userName=stored.user_name or "",
            agents=agents,
            externalEditor=stored.external_editor or DEFAULT_EXTERNAL_EDITOR,
            externalEditorCommand=(
                stored.external_editor_command or DEFAULT_EXTERNAL_EDITOR_COMMAND
            ),
        )
