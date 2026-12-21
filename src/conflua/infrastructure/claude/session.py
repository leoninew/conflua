from __future__ import annotations

import base64
import hashlib
import json
from collections.abc import Callable
from concurrent.futures import Future
from pathlib import Path
from threading import Condition, Lock
from uuid import uuid4

from conflua.application.dto.capabilities import (
    McpCatalog,
    McpServerOption,
    McpToolOption,
    SkillCatalog,
    SkillOption,
)
from conflua.application.dto.delivery import QueueRequest
from conflua.application.dto.members import MemberInterruptResult, SessionInfo
from conflua.application.dto.session_models import SessionModelCatalog, SessionModelOption
from conflua.application.errors.delivery import SubmissionDeferredError, SubmissionUnknownError
from conflua.application.errors.members import SessionUnavailableError
from conflua.application.runtimes.ports import ClaudeRuntimeConfig, TerminalEventCallback
from conflua.infrastructure.claude.errors import ClaudeDisconnectedError, ClaudeRejectedError
from conflua.infrastructure.claude.protocol import ClaudeStreamClient, Frame
from conflua.infrastructure.runtimes.hosted import (
    CONFLUA_SYSTEM_PROMPT_APPEND,
    resolve_conflua_mcp_command,
)
from conflua.infrastructure.runtimes.network import https_proxy_overrides

PLUGIN_MCP = "plugin:conflua:conflua"


def login_error() -> SessionUnavailableError:
    return SessionUnavailableError(
        "Claude Code 认证失败，请检查 CLI 登录状态",
        code="session_model_unavailable",
        recovery="check_claude_login",
    )


def _models(initialized: Frame) -> list[SessionModelOption]:
    options = []
    for row in initialized.get("models", []):
        if not isinstance(row, dict):
            continue
        model = row.get("value") or row.get("resolvedModel")
        if isinstance(model, str) and model:
            options.append(
                SessionModelOption(
                    id=model,
                    model=model,
                    display_name=row.get("displayName") or model,
                    description=row.get("description") or "",
                    default_reasoning_effort=row.get("defaultEffortLevel"),
                    supported_reasoning_efforts=row.get("supportedEffortLevels") or [],
                )
            )
    return options


def prompt_blocks(request: QueueRequest) -> list[Frame]:
    references = [
        f"/{cap.name}"
        for cap in request.capabilities
        if cap.type == "skill" and cap.id not in request.inline_skill_ids
    ]
    references.extend(
        f"MCP: {cap.name}" for cap in request.capabilities if cap.type == "mcp_server"
    )
    text = request.render_text(skill_prefix="/")
    blocks: list[Frame] = [
        {"type": "text", "text": "\n\n".join(filter(None, (" ".join(references), text)))}
    ]
    for image in request.images:
        blocks.append(
            {
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": image.media_type,
                    "data": base64.b64encode(Path(image.path).read_bytes()).decode("ascii"),
                },
            }
        )
    return blocks


class ManagedClaudeSession:
    def __init__(
        self,
        session_id: str,
        cwd: str,
        *,
        config: ClaudeRuntimeConfig,
        url: str,
        resume: bool,
        name: str,
        model: str | None,
        initial_model: str | None = None,
        reasoning_effort: str | None = None,
        on_activity: Callable[[str], None],
        on_terminal: TerminalEventCallback,
    ) -> None:
        self.session_id = session_id
        self.cwd = cwd
        self._name = name
        self._model = model or initial_model
        self._effort = reasoning_effort
        self._activity = on_activity
        self._terminal = on_terminal
        self._state = Condition()
        self._model_lock = Lock()
        self._sending = self._interrupting = False
        self._turn: tuple[str, Future[bool]] | None = None
        self._servers: list[Frame] = []
        identity = {"CONFLUA_SESSION_ID": session_id, "CONFLUA_URL": url.rstrip("/")}
        executable, args = resolve_conflua_mcp_command()
        server = {"type": "stdio", "command": executable, "args": args, "env": identity}
        mode = {
            "full-access": "bypassPermissions",
            "accept-edits": "acceptEdits",
            "default": "dontAsk",
        }[config.permission]
        command = [
            *config.command,
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-prompts",
            "none",
            "--permission-mode",
            mode,
            "--system-prompt-snapshot",
            "off",
            "--append-system-prompt",
            CONFLUA_SYSTEM_PROMPT_APPEND,
            "--mcp-config",
            json.dumps({"mcpServers": {"conflua": server}}),
            "--resume" if resume else "--session-id",
            session_id,
        ]
        if config.permission != "full-access":
            command.extend(["--allowedTools", "mcp__conflua__*"])
        if model:
            command.extend(["--model", model])
        if reasoning_effort:
            command.extend(["--effort", reasoning_effort])
        self.client = ClaudeStreamClient(
            command,
            config.timeout,
            cwd=cwd,
            env=https_proxy_overrides(config.https_proxy) | identity,
            on_event=self._event,
            on_close=self._closed,
        )
        try:
            self.initialized = self.client.call("initialize")
            if (self.initialized.get("account") or {}).get("tokenSource") == "none":
                raise login_error()
            self.models = _models(self.initialized)
            servers = self._mcp_status()
            if any(
                row.get("name") == PLUGIN_MCP and row.get("status") != "disabled" for row in servers
            ):
                try:
                    self.client.call("mcp_toggle", serverName=PLUGIN_MCP, enabled=False)
                except ClaudeRejectedError as exc:
                    if not any(
                        word in str(exc).lower()
                        for word in (
                            "not found",
                            "unknown server",
                            "does not exist",
                            "no mcp server",
                        )
                    ):
                        raise
        except BaseException:
            self.client.close()
            raise

    def _mcp_status(self) -> list[Frame]:
        try:
            servers = self.client.call("mcp_status").get("mcpServers")
        except ClaudeRejectedError:
            servers = None
        with self._state:
            if isinstance(servers, list):
                self._servers = [row for row in servers if isinstance(row, dict)]
            return list(self._servers)

    def _event(self, frame: Frame) -> None:
        event = frame.get("type")
        if event == "system" and frame.get("subtype") == "init":
            with self._state:
                if not self._model:
                    self._model = frame.get("model")
                servers = frame.get("mcp_servers")
                if isinstance(servers, list):
                    self._servers = [row for row in servers if isinstance(row, dict)]
        elif event == "result":
            with self._state:
                turn, self._turn = self._turn, None
                if turn:
                    turn[1].set_result(frame.get("terminal_reason") == "aborted_streaming")
                self._state.notify_all()
            self._activity(self.session_id)
        if isinstance(event, str):
            self._terminal(self.session_id, event, frame)

    def _closed(self) -> None:
        with self._state:
            turn, self._turn = self._turn, None
            if turn:
                turn[1].set_exception(ClaudeDisconnectedError("Claude stream closed"))
            self._state.notify_all()
        self._activity(self.session_id)

    def snapshot(self) -> SessionInfo:
        with self._state:
            return SessionInfo(
                id=self.session_id,
                provider="claude",
                runtime="claude",
                cwd=self.cwd,
                name=self._name,
                model=self._model,
                reasoning_effort=self._effort,
                status="offline"
                if not self.client.is_alive
                else "active"
                if self._sending or self._turn
                else "idle",
            )

    def submit(self, blocks: list[Frame]) -> str:
        with self._state:
            if self._turn or self._sending or self._interrupting or not self.client.is_alive:
                raise SubmissionDeferredError("等待 Claude Code 会话空闲后投递")
            turn_id = str(uuid4())
            finished: Future[bool] = Future()
            self._turn = turn_id, finished
            self._sending = True
        try:
            self._activity(self.session_id)
            self._terminal(self.session_id, "prompt_submitted", {"prompt": blocks})
            self.client.send(
                {
                    "type": "user",
                    "uuid": turn_id,
                    "session_id": self.session_id,
                    "parent_tool_use_id": None,
                    "message": {"role": "user", "content": blocks},
                }
            )
            if not self.client.is_alive and not (finished.done() and finished.exception() is None):
                raise ClaudeDisconnectedError("Claude stream closed during submission")
            with self._state:
                if self._name == "未命名会话" and blocks:
                    self._name = (
                        " ".join(str(blocks[0].get("text", "")).split())[:160] or self._name
                    )
            return turn_id
        except (OSError, ValueError) as exc:
            self.client.close()
            raise SubmissionUnknownError("无法确认 Claude Code 是否已接收消息", "prompt") from exc
        finally:
            with self._state:
                self._sending = False
                self._state.notify_all()
            self._activity(self.session_id)

    def interrupt(self) -> MemberInterruptResult:
        with self._state:
            if not self._state.wait_for(
                lambda: not self._sending and not self._interrupting, timeout=self.client.timeout
            ):
                raise TimeoutError("Claude interrupt")
            if not self._turn:
                return MemberInterruptResult(status="not_running")
            turn_id, finished = self._turn
            self._interrupting = True
        try:
            self.client.call("interrupt")
            aborted = finished.result(timeout=self.client.timeout)
            return MemberInterruptResult(
                status="interrupted" if aborted else "not_running", turn_id=turn_id
            )
        finally:
            with self._state:
                self._interrupting = False
                self._state.notify_all()

    def catalog(self) -> SessionModelCatalog:
        with self._state:
            return SessionModelCatalog(
                session_id=self.session_id,
                provider="claude",
                current_model=self._model,
                current_reasoning_effort=self._effort,
                models=self.models,
            )

    def set_model(self, model: str, effort: str | None) -> SessionModelCatalog:
        with self._model_lock:
            option = next((option for option in self.models if option.model == model), None)
            if (self.models and option is None and model != self._model) or (
                effort
                and option is not None
                and option.supported_reasoning_efforts
                and effort not in option.supported_reasoning_efforts
            ):
                raise ClaudeRejectedError("Unsupported Claude model or effort")
            if model != self._model:
                self.client.call("set_model", model=model)
                with self._state:
                    self._model = model
            if effort and effort != self._effort:
                self.client.call("apply_flag_settings", settings={"effortLevel": effort})
                with self._state:
                    self._effort = effort
            return self.catalog()

    def skills(self) -> SkillCatalog:
        skills = []
        for command in self.initialized.get("commands", []):
            if not isinstance(command, dict) or not isinstance(name := command.get("name"), str):
                continue
            skills.append(
                SkillOption(
                    id="skill-" + hashlib.sha256(f"claude:{name}".encode()).hexdigest(),
                    name=name,
                    display_name=name,
                    description=command.get("description") or "",
                    scope="user",
                    source="user",
                    plugin_id=None,
                    enabled=True,
                )
            )
        return SkillCatalog(skills=skills)

    def mcp_catalog(self) -> McpCatalog:
        servers = []
        for row in self._mcp_status():
            name = row.get("name")
            if not isinstance(name, str) or name == PLUGIN_MCP or row.get("status") == "disabled":
                continue
            status = row.get("status")
            servers.append(
                McpServerOption(
                    id="mcp-" + hashlib.sha256(f"claude:{name}".encode()).hexdigest(),
                    name=name,
                    available=status == "connected",
                    status="ready"
                    if status == "connected"
                    else "authentication_required"
                    if status == "needs-auth"
                    else "starting"
                    if status == "pending"
                    else "unavailable",
                    tools=[
                        McpToolOption(name=tool["name"], description=tool.get("description") or "")
                        for tool in row.get("tools") or []
                        if isinstance(tool, dict) and isinstance(tool.get("name"), str)
                    ],
                )
            )
        return McpCatalog(servers=servers)
