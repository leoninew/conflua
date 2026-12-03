from pathlib import Path

from conflua.application.dto.preferences import (
    AgentPreferences,
    AntigravityAgentPreferences,
    ClaudeAgentPreferences,
    CodexAgentPreferences,
    GrokAgentPreferences,
)
from conflua.application.preferences.service import PreferencesService
from conflua.bootstrap.paths import user_data_root
from conflua.bootstrap.settings import Settings
from conflua.infrastructure.codex.rpc import restart_codex_daemon
from conflua.infrastructure.preferences.store import FilePreferencesStore
from conflua.infrastructure.preferences.system_language import detect_system_language


def resolve_preferences_path(settings: Settings, *, user_root: Path | None = None) -> Path:
    if user_root is not None:
        return user_root / "preferences.json"
    if settings.profile == "dev":
        return settings.data.directory / "preferences.json"
    return user_data_root() / "preferences.json"


def create_preferences_service(
    settings: Settings, *, user_root: Path | None = None
) -> PreferencesService:
    default_agents = AgentPreferences(
        codex=CodexAgentPreferences(permission=settings.preferences.codex_permission),
        antigravity=AntigravityAgentPreferences(
            permission=settings.preferences.antigravity_permission
        ),
        grok=GrokAgentPreferences(permission=settings.preferences.grok_permission),
        claude=ClaudeAgentPreferences(permission=settings.preferences.claude_permission),
    )
    return PreferencesService(
        settings.preferences.language,
        settings.preferences.theme,
        FilePreferencesStore(resolve_preferences_path(settings, user_root=user_root)),
        detect_system_language(),
        default_agents=default_agents,
        codex_timeout=settings.codex.rpc_timeout,
        restart_codex=restart_codex_daemon,
        antigravity_timeout=settings.antigravity.rpc_timeout,
        grok_timeout=settings.grok.rpc_timeout,
        claude_timeout=settings.claude.rpc_timeout,
    )
