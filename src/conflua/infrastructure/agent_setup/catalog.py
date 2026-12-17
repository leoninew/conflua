from __future__ import annotations

import os
import shutil
import sys
from collections.abc import Mapping
from dataclasses import dataclass, field
from pathlib import Path

from conflua.application.dto.agent_setup import (
    AgentAlternativeInstall,
    AgentInstallGuide,
    AgentInstallShell,
    AgentPrerequisite,
    AgentRecommendedInstall,
    AgentSetupPlatform,
)
from conflua.domain.rooms.models import AgentRuntime

AGENT_RUNTIMES: tuple[AgentRuntime, ...] = ("codex", "antigravity", "grok", "claude")

GIT_BASH_DOCS_URL = "https://git-scm.com/downloads/win"


@dataclass(frozen=True)
class PlatformInstallSpec:
    shell: AgentInstallShell
    script_url: str
    display_command: str
    source_domain: str
    target_dir: str
    requires_node: bool = False
    alternatives: tuple[AgentAlternativeInstall, ...] = ()


@dataclass(frozen=True)
class AgentCatalogEntry:
    runtime: AgentRuntime
    default_command: str
    docs_url: str
    login_args: tuple[str, ...]
    login_command: str
    verify_command: str
    platforms: Mapping[AgentSetupPlatform, PlatformInstallSpec]
    extra_install_env: Mapping[str, str] = field(default_factory=dict)


AGENT_CATALOG: Mapping[AgentRuntime, AgentCatalogEntry] = {
    "codex": AgentCatalogEntry(
        runtime="codex",
        default_command="codex",
        docs_url="https://developers.openai.com/codex/cli/",
        login_args=("login",),
        login_command="codex login",
        verify_command="codex login status",
        extra_install_env={"CODEX_NON_INTERACTIVE": "1"},
        platforms={
            "windows": PlatformInstallSpec(
                shell="powershell",
                script_url="https://chatgpt.com/codex/install.ps1",
                display_command=(
                    "powershell -ExecutionPolicy ByPass -c "
                    '"irm https://chatgpt.com/codex/install.ps1 | iex"'
                ),
                source_domain="chatgpt.com",
                target_dir=r"%LOCALAPPDATA%\Programs\OpenAI\Codex\bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @openai/codex",
                        requiresNode=True,
                    ),
                ),
            ),
            "macos": PlatformInstallSpec(
                shell="sh",
                script_url="https://chatgpt.com/codex/install.sh",
                display_command="curl -fsSL https://chatgpt.com/codex/install.sh | sh",
                source_domain="chatgpt.com",
                target_dir="~/.local/bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="brew",
                        command="brew install --cask codex",
                        requiresNode=False,
                    ),
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @openai/codex",
                        requiresNode=True,
                    ),
                ),
            ),
            "linux": PlatformInstallSpec(
                shell="sh",
                script_url="https://chatgpt.com/codex/install.sh",
                display_command="curl -fsSL https://chatgpt.com/codex/install.sh | sh",
                source_domain="chatgpt.com",
                target_dir="~/.local/bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @openai/codex",
                        requiresNode=True,
                    ),
                ),
            ),
        },
    ),
    "antigravity": AgentCatalogEntry(
        runtime="antigravity",
        default_command="agy",
        docs_url="https://antigravity.google/docs/getting-started?tab=cli",
        login_args=(),
        login_command="agy",
        verify_command="agy --version",
        platforms={
            "windows": PlatformInstallSpec(
                shell="powershell",
                script_url="https://antigravity.google/cli/install.ps1",
                display_command="irm https://antigravity.google/cli/install.ps1 | iex",
                source_domain="antigravity.google",
                target_dir=r"%LOCALAPPDATA%\agy\bin",
                requires_node=False,
                alternatives=(),
            ),
            "macos": PlatformInstallSpec(
                shell="bash",
                script_url="https://antigravity.google/cli/install.sh",
                display_command="curl -fsSL https://antigravity.google/cli/install.sh | bash",
                source_domain="antigravity.google",
                target_dir="~/.local/bin",
                requires_node=False,
                alternatives=(),
            ),
            "linux": PlatformInstallSpec(
                shell="bash",
                script_url="https://antigravity.google/cli/install.sh",
                display_command="curl -fsSL https://antigravity.google/cli/install.sh | bash",
                source_domain="antigravity.google",
                target_dir="~/.local/bin",
                requires_node=False,
                alternatives=(),
            ),
        },
    ),
    "grok": AgentCatalogEntry(
        runtime="grok",
        default_command="grok",
        docs_url="https://docs.x.ai/build/overview",
        login_args=("login",),
        login_command="grok login",
        verify_command="grok --version",
        platforms={
            "windows": PlatformInstallSpec(
                shell="powershell",
                script_url="https://x.ai/cli/unified/install.ps1",
                display_command="irm https://x.ai/cli/unified/install.ps1 | iex",
                source_domain="x.ai",
                target_dir=r"%USERPROFILE%\.grok\bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @xai-official/grok",
                        requiresNode=True,
                    ),
                ),
            ),
            "macos": PlatformInstallSpec(
                shell="bash",
                script_url="https://x.ai/cli/unified/install.sh",
                display_command="curl -fsSL https://x.ai/cli/unified/install.sh | bash",
                source_domain="x.ai",
                target_dir="~/.grok/bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @xai-official/grok",
                        requiresNode=True,
                    ),
                ),
            ),
            "linux": PlatformInstallSpec(
                shell="bash",
                script_url="https://x.ai/cli/unified/install.sh",
                display_command="curl -fsSL https://x.ai/cli/unified/install.sh | bash",
                source_domain="x.ai",
                target_dir="~/.grok/bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @xai-official/grok",
                        requiresNode=True,
                    ),
                ),
            ),
        },
    ),
    "claude": AgentCatalogEntry(
        runtime="claude",
        default_command="claude",
        docs_url="https://docs.anthropic.com/en/docs/claude-code/overview",
        login_args=(),
        login_command="claude",
        verify_command="claude auth status",
        platforms={
            "windows": PlatformInstallSpec(
                shell="powershell",
                script_url="https://claude.ai/install.ps1",
                display_command="irm https://claude.ai/install.ps1 | iex",
                source_domain="claude.ai",
                target_dir=r"%USERPROFILE%\.local\bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="winget",
                        command="winget install Anthropic.ClaudeCode",
                        requiresNode=False,
                    ),
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @anthropic-ai/claude-code",
                        requiresNode=True,
                    ),
                ),
            ),
            "macos": PlatformInstallSpec(
                shell="bash",
                script_url="https://claude.ai/install.sh",
                display_command="curl -fsSL https://claude.ai/install.sh | bash",
                source_domain="claude.ai",
                target_dir="~/.local/bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="brew",
                        command="brew install --cask claude-code",
                        requiresNode=False,
                    ),
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @anthropic-ai/claude-code",
                        requiresNode=True,
                    ),
                ),
            ),
            "linux": PlatformInstallSpec(
                shell="bash",
                script_url="https://claude.ai/install.sh",
                display_command="curl -fsSL https://claude.ai/install.sh | bash",
                source_domain="claude.ai",
                target_dir="~/.local/bin",
                requires_node=False,
                alternatives=(
                    AgentAlternativeInstall(
                        id="npm",
                        command="npm install -g @anthropic-ai/claude-code",
                        requiresNode=True,
                    ),
                ),
            ),
        },
    ),
}

COMMAND_NAME_TO_RUNTIME: Mapping[str, AgentRuntime] = {
    entry.default_command: runtime for runtime, entry in AGENT_CATALOG.items()
}


def detect_platform(sys_platform: str | None = None) -> AgentSetupPlatform:
    raw = (sys.platform if sys_platform is None else sys_platform).lower()
    if raw == "win32":
        return "windows"
    if raw == "darwin":
        return "macos"
    return "linux"


def get_catalog_entry(runtime: AgentRuntime) -> AgentCatalogEntry:
    return AGENT_CATALOG[runtime]


def get_platform_spec(runtime: AgentRuntime, platform: AgentSetupPlatform) -> PlatformInstallSpec:
    return AGENT_CATALOG[runtime].platforms[platform]


def runtime_for_command_name(command_name: str) -> AgentRuntime | None:
    normalized = command_name.strip().lower()
    if normalized.endswith(".exe"):
        normalized = normalized[:-4]
    return COMMAND_NAME_TO_RUNTIME.get(normalized)


def build_install_guide(runtime: AgentRuntime, platform: AgentSetupPlatform) -> AgentInstallGuide:
    entry = AGENT_CATALOG[runtime]
    spec = entry.platforms[platform]
    return AgentInstallGuide(
        docsUrl=entry.docs_url,
        recommended=AgentRecommendedInstall(
            id="native",
            shell=spec.shell,
            command=spec.display_command,
            sourceDomain=spec.source_domain,
            targetDir=spec.target_dir,
            requiresNode=spec.requires_node,
        ),
        alternatives=list(spec.alternatives),
        loginCommand=entry.login_command,
        verifyCommand=entry.verify_command,
    )


def _has_windows_git_bash(env: Mapping[str, str] | None = None) -> bool:
    resolved_env = os.environ if env is None else env
    configured_bash = resolved_env.get("CLAUDE_CODE_GIT_BASH_PATH", "").strip()
    if configured_bash and Path(configured_bash).is_file():
        return True
    if shutil.which("git") is not None:
        return True
    roots: list[Path] = []
    for var in ("ProgramFiles", "ProgramFiles(x86)"):
        raw = resolved_env.get(var, "").strip()
        if raw:
            roots.append(Path(raw) / "Git")
    local_app_data = resolved_env.get("LOCALAPPDATA", "").strip()
    if local_app_data:
        roots.append(Path(local_app_data) / "Programs" / "Git")
    if not roots:
        roots.extend((Path(r"C:\Program Files\Git"), Path(r"C:\Program Files (x86)\Git")))
    for root in roots:
        for rel in (Path("bin") / "bash.exe", Path("usr") / "bin" / "bash.exe"):
            if (root / rel).is_file():
                return True
    return False


def check_prerequisites(
    runtime: AgentRuntime,
    platform: AgentSetupPlatform,
    *,
    env: Mapping[str, str] | None = None,
) -> tuple[AgentPrerequisite, ...]:
    if runtime == "claude" and platform == "windows":
        return (
            AgentPrerequisite(
                id="git-bash",
                satisfied=_has_windows_git_bash(env=env),
                required=True,
                docsUrl=GIT_BASH_DOCS_URL,
            ),
        )
    return ()
