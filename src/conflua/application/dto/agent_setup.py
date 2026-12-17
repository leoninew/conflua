from __future__ import annotations

from datetime import datetime
from typing import Literal

from pydantic import BaseModel, ConfigDict, Field, field_validator

from conflua.domain.rooms.models import AgentRuntime

type AgentSetupPlatform = Literal["windows", "macos", "linux"]
type AgentInstallStatus = Literal["installed", "missing", "invalid_path"]
type AgentInstallJobStatus = Literal["running", "succeeded", "failed", "cancelled"]
type AgentInstallShell = Literal["powershell", "sh", "bash"]


class AgentPrerequisite(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    id: str
    satisfied: bool
    required: bool
    docs_url: str = Field(alias="docsUrl")


class AgentRecommendedInstall(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    id: str
    shell: AgentInstallShell
    command: str
    source_domain: str = Field(alias="sourceDomain")
    target_dir: str = Field(alias="targetDir")
    requires_node: bool = Field(alias="requiresNode")


class AgentAlternativeInstall(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    id: str
    command: str
    requires_node: bool = Field(alias="requiresNode")


class AgentInstallGuide(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    docs_url: str = Field(alias="docsUrl")
    recommended: AgentRecommendedInstall
    alternatives: list[AgentAlternativeInstall] = Field(default_factory=list)
    login_command: str = Field(alias="loginCommand")
    verify_command: str = Field(alias="verifyCommand")


class AgentInstallJob(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    job_id: str = Field(alias="jobId")
    runtime: AgentRuntime
    status: AgentInstallJobStatus
    using_proxy: bool = Field(alias="usingProxy")
    started_at: datetime = Field(alias="startedAt")
    finished_at: datetime | None = Field(default=None, alias="finishedAt")
    exit_code: int | None = Field(default=None, alias="exitCode")
    error_code: str | None = Field(default=None, alias="errorCode")
    error_message: str | None = Field(default=None, alias="errorMessage")
    log_cursor: int = Field(alias="logCursor")
    logs: list[str] = Field(default_factory=list)
    logs_truncated: bool = Field(default=False, alias="logsTruncated")
    plugin_sync_triggered: bool = Field(default=False, alias="pluginSyncTriggered")


class AgentSetupItem(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    runtime: AgentRuntime
    status: AgentInstallStatus
    configured_path: str = Field(alias="configuredPath")
    resolved_path: str | None = Field(default=None, alias="resolvedPath")
    detected_default_path: str | None = Field(default=None, alias="detectedDefaultPath")
    version: str | None = None
    https_proxy: str = Field(default="", alias="httpsProxy")
    prerequisites: list[AgentPrerequisite] = Field(default_factory=list)
    guide: AgentInstallGuide
    install_job: AgentInstallJob | None = Field(default=None, alias="installJob")


class AgentsSetupSnapshot(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    platform: AgentSetupPlatform
    can_install: bool = Field(alias="canInstall")
    can_open_login_terminal: bool = Field(alias="canOpenLoginTerminal")
    agents: dict[AgentRuntime, AgentSetupItem]


class AgentSetupDetailResponse(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    platform: AgentSetupPlatform
    can_install: bool = Field(alias="canInstall")
    can_open_login_terminal: bool = Field(alias="canOpenLoginTerminal")
    agent: AgentSetupItem


class StartAgentInstallRequest(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", strict=True)

    confirmed: Literal[True]

    @field_validator("confirmed", mode="before")
    @classmethod
    def require_strict_true(cls, value: object) -> object:
        if type(value) is not bool or value is not True:
            raise ValueError("confirmed must be boolean true")
        return value


class AgentInstallJobResponse(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    job: AgentInstallJob | None = None


class AgentInstallStatusResponse(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    job: AgentInstallJob | None = None
    agent: AgentSetupItem | None = None


class OpenLoginTerminalResponse(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    launched: bool
    command: str
