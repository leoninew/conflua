from __future__ import annotations

import logging
from collections.abc import Callable, Sequence
from concurrent.futures import Future
from concurrent.futures import wait as wait_futures
from contextlib import suppress
from threading import Lock
from time import monotonic
from typing import Any

from conflua.application.dto.members import MemberInterruptResult, SessionInfo, SessionStatus
from conflua.infrastructure.antigravity.errors import AcpDisconnectedError, AcpRejectedError
from conflua.infrastructure.antigravity.models import (
    AcpCommandOption,
    AcpModelOption,
    merge_model_options,
    parse_available_commands,
    parse_config_options,
    parse_models,
    resolve_flat_model_variant,
)
from conflua.infrastructure.antigravity.rpc import AcpRpcClient

logger = logging.getLogger(__name__)

CONFLUA_SYSTEM_PROMPT_APPEND = (
    "你正在 Conflua 协作聊天室中作为成员工作。收到聊天室投递消息时，正文开头会包含 "
    "channelId、messageSeq、sender 与 recipient（引用消息时包含 referMessageSeq）。"
    "需要了解同伴或聊天室背景时请调用 conflua MCP 的 member_catalog 或 member_context；"
    "任何需要让同伴或人类成员（用户）看到的答复、认领、进度或交接，必须显式调用 conflua MCP "
    "的 message_publish（携带 channel_id、唯一 publication_id、content 与 mentioned_member_ids/"
    "mentioned_group_ids），普通的助手文本输出仅留在当前会话中，不会进入聊天室。"
)


def _reject_permission_response(params: dict[str, Any]) -> dict[str, Any]:
    options = params.get("options")
    if isinstance(options, list):
        for kind in ("reject_once", "reject_always"):
            for option in options:
                if (
                    isinstance(option, dict)
                    and option.get("kind") == kind
                    and isinstance(option.get("optionId"), str)
                ):
                    return {
                        "outcome": {
                            "outcome": "selected",
                            "optionId": option["optionId"],
                        }
                    }
    return {"outcome": {"outcome": "cancelled"}}


class ManagedAcpSession:
    """Hosted Antigravity ACP session with steering-aware active prompt tracking."""

    def __init__(
        self,
        session_id: str,
        cwd: str,
        command: Sequence[str],
        timeout: float,
        *,
        mcp_server: dict[str, Any],
        acp_mode: str | None = None,
        initial_name: str = "未命名会话",
        rpc_factory: Callable[..., AcpRpcClient] = AcpRpcClient,
        on_activity_change: Callable[[str], None] | None = None,
    ) -> None:
        self.session_id = session_id
        self.cwd = cwd
        self._command = list(command)
        self._timeout = timeout
        self._mcp_server = mcp_server
        self._acp_mode = acp_mode
        self._rpc_factory = rpc_factory
        self._on_activity_change = on_activity_change

        self._lock = Lock()
        self._rpc: AcpRpcClient | None = None
        self._name = initial_name
        self._current_model_id: str | None = None
        self._current_reasoning_effort: str | None = None
        self._available_models: tuple[AcpModelOption, ...] = ()
        self._config_model_ids: frozenset[str] = frozenset()
        self._current_thought_levels: tuple[str, ...] = ()
        self._available_commands: tuple[AcpCommandOption, ...] = ()
        self._pending_prompts: dict[int, Future[dict[str, Any]]] = {}

    @property
    def is_alive(self) -> bool:
        with self._lock:
            return self._rpc is not None and self._rpc.is_alive

    @property
    def current_model_id(self) -> str | None:
        with self._lock:
            return self._current_model_id

    @property
    def current_reasoning_effort(self) -> str | None:
        with self._lock:
            return self._current_reasoning_effort

    @property
    def available_models(self) -> tuple[AcpModelOption, ...]:
        with self._lock:
            return self._available_models

    @property
    def available_commands(self) -> tuple[AcpCommandOption, ...]:
        with self._lock:
            return self._available_commands

    @property
    def status(self) -> SessionStatus:
        with self._lock:
            if self._rpc is None or not self._rpc.is_alive:
                return "unavailable"
            return "active" if self._pending_prompts else "idle"

    def snapshot(self) -> SessionInfo:
        with self._lock:
            alive = self._rpc is not None and self._rpc.is_alive
            status: SessionStatus = (
                ("active" if self._pending_prompts else "idle") if alive else "unavailable"
            )
            return SessionInfo(
                id=self.session_id,
                provider="antigravity",
                name=self._name,
                status=status,
                archived=False,
                model=self._current_model_id,
                reasoning_effort=self._current_reasoning_effort,
                cwd=self.cwd,
                runtime="antigravity",
            )

    def open(self, *, model: str | None = None, reasoning_effort: str | None = None) -> SessionInfo:
        rpc = self._rpc_factory(
            self._command,
            self._timeout,
            on_notification=self._on_notification,
            on_request=self._on_request,
            on_close=self._on_rpc_closed,
        )
        try:
            rpc.start()
            rpc.call(
                "initialize",
                {
                    "protocolVersion": 1,
                    "clientCapabilities": {},
                    "clientInfo": {"name": "conflua", "version": "0.1.0"},
                },
            )
            resume_result = rpc.call(
                "session/resume",
                {
                    "sessionId": self.session_id,
                    "cwd": self.cwd,
                    "mcpServers": [self._mcp_server],
                    "_meta": {
                        "antigravity": {"systemPrompt": {"append": CONFLUA_SYSTEM_PROMPT_APPEND}}
                    },
                },
            )
            parsed_model, grouped_models = parse_models(resume_result.get("models"))
            raw_current_id = (
                resume_result.get("models", {}).get("currentModelId")
                if isinstance(resume_result.get("models"), dict)
                else None
            )
            _norm_model, parsed_effort = resolve_flat_model_variant(
                raw_current_id if isinstance(raw_current_id, str) else None,
                grouped_models,
            )
            config_snapshot = parse_config_options(resume_result.get("configOptions"))
            models = merge_model_options(grouped_models, config_snapshot)
            config_model_ids = (
                frozenset(option.model_id for option in config_snapshot.models)
                if config_snapshot is not None
                else frozenset()
            )
            current_model = (
                config_snapshot.current_model_id
                if config_snapshot is not None and config_snapshot.current_model_id is not None
                else parsed_model
            )
            current_effort = (
                config_snapshot.current_thought_level
                if config_snapshot is not None
                else parsed_effort
            )
            thought_levels = config_snapshot.thought_levels if config_snapshot is not None else ()
            if self._acp_mode is not None:
                rpc.call(
                    "session/set_config_option",
                    {
                        "sessionId": self.session_id,
                        "configId": "mode",
                        "value": self._acp_mode,
                    },
                )
            if model is not None:
                if config_model_ids and model in config_model_ids:
                    if model != current_model:
                        updated = rpc.call(
                            "session/set_config_option",
                            {
                                "sessionId": self.session_id,
                                "configId": "model",
                                "value": model,
                            },
                        )
                        updated_snapshot = parse_config_options(updated.get("configOptions"))
                        if updated_snapshot is not None:
                            current_model = updated_snapshot.current_model_id or model
                            current_effort = updated_snapshot.current_thought_level
                            thought_levels = updated_snapshot.thought_levels
                        else:
                            current_model = model
                elif model != current_model:
                    rpc.call(
                        "session/set_model",
                        {"sessionId": self.session_id, "modelId": model},
                    )
                    normalized, effort_from_slug = resolve_flat_model_variant(model, models)
                    current_model = normalized or model
                    if effort_from_slug is not None:
                        current_effort = effort_from_slug
            if reasoning_effort is not None:
                if config_model_ids and (
                    not thought_levels or reasoning_effort not in thought_levels
                ):
                    raise AcpRejectedError(
                        f"Unsupported Antigravity reasoning effort: {reasoning_effort}",
                        -32602,
                    )
                if current_effort != reasoning_effort:
                    updated = rpc.call(
                        "session/set_config_option",
                        {
                            "sessionId": self.session_id,
                            "configId": "thought_level",
                            "value": reasoning_effort,
                        },
                    )
                    updated_snapshot = parse_config_options(updated.get("configOptions"))
                    if updated_snapshot is not None:
                        current_effort = updated_snapshot.current_thought_level or reasoning_effort
                        thought_levels = updated_snapshot.thought_levels
                    else:
                        current_effort = reasoning_effort
        except BaseException:
            rpc.close()
            raise

        with self._lock:
            self._rpc = rpc
            self._current_model_id = current_model
            self._current_reasoning_effort = current_effort
            self._available_models = models
            self._config_model_ids = config_model_ids
            self._current_thought_levels = thought_levels
        return self.snapshot()

    def submit_prompt(self, blocks: list[dict[str, Any]]) -> str:
        with self._lock:
            rpc = self._rpc
            if rpc is None or not rpc.is_alive:
                raise AcpDisconnectedError("Managed Antigravity ACP session is not running")
        req_id, future = rpc.send_request(
            "session/prompt",
            {"sessionId": self.session_id, "prompt": blocks},
        )
        with self._lock:
            self._pending_prompts[req_id] = future

        def _finish(completed: Future[dict[str, Any]]) -> None:
            became_idle = False
            with self._lock:
                self._pending_prompts.pop(req_id, None)
                became_idle = not self._pending_prompts
            if not completed.cancelled():
                exc = completed.exception()
                if exc is not None:
                    logger.warning(
                        "Antigravity prompt finished with error session=%s req_id=%s error=%s",
                        self.session_id,
                        req_id,
                        exc,
                    )
            if became_idle and self._on_activity_change is not None:
                with suppress(Exception):
                    self._on_activity_change(self.session_id)

        future.add_done_callback(_finish)
        if future.done():
            exc = future.exception()
            if exc is not None:
                raise exc
        return f"acp-{req_id}"

    def set_model(self, model_id: str, *, reasoning_effort: str | None = None) -> None:
        with self._lock:
            rpc = self._rpc
            config_model_ids = self._config_model_ids
            models = self._available_models
            current_model = self._current_model_id
            current_effort = self._current_reasoning_effort
            thought_levels = self._current_thought_levels
            if rpc is None or not rpc.is_alive:
                raise AcpDisconnectedError("Managed Antigravity ACP session is not running")
        if model_id != current_model:
            if config_model_ids and model_id in config_model_ids:
                updated = rpc.call(
                    "session/set_config_option",
                    {"sessionId": self.session_id, "configId": "model", "value": model_id},
                )
                snapshot = parse_config_options(updated.get("configOptions"))
                current_model = (
                    snapshot.current_model_id
                    if snapshot is not None and snapshot.current_model_id is not None
                    else model_id
                )
                if snapshot is not None:
                    current_effort = snapshot.current_thought_level
                    thought_levels = snapshot.thought_levels
            else:
                rpc.call("session/set_model", {"sessionId": self.session_id, "modelId": model_id})
                normalized, effort_from_slug = resolve_flat_model_variant(model_id, models)
                current_model = normalized or model_id
                if effort_from_slug is not None:
                    current_effort = effort_from_slug
            with self._lock:
                self._current_model_id = current_model
                self._current_reasoning_effort = current_effort
                self._current_thought_levels = thought_levels
        if reasoning_effort is not None:
            if config_model_ids and (not thought_levels or reasoning_effort not in thought_levels):
                raise AcpRejectedError(
                    f"Unsupported Antigravity reasoning effort: {reasoning_effort}",
                    -32602,
                )
            if current_effort != reasoning_effort:
                updated = rpc.call(
                    "session/set_config_option",
                    {
                        "sessionId": self.session_id,
                        "configId": "thought_level",
                        "value": reasoning_effort,
                    },
                )
                snapshot = parse_config_options(updated.get("configOptions"))
                if snapshot is not None:
                    current_effort = snapshot.current_thought_level or reasoning_effort
                    thought_levels = snapshot.thought_levels
                else:
                    current_effort = reasoning_effort
                with self._lock:
                    self._current_reasoning_effort = current_effort
                    self._current_thought_levels = thought_levels

    def cancel(self, *, timeout: float | None = None) -> MemberInterruptResult:
        with self._lock:
            rpc = self._rpc
            if rpc is None or not rpc.is_alive:
                raise AcpDisconnectedError("Managed Antigravity ACP session is not running")
            active = list(self._pending_prompts.items())
        if not active:
            return MemberInterruptResult(status="not_running")
        last_req_id = active[-1][0]
        futures = [future for _req_id, future in active]
        rpc.notify("session/cancel", {"sessionId": self.session_id})
        deadline = min(self._timeout if timeout is None else timeout, 5.0)
        done, not_done = wait_futures(futures, timeout=max(0.1, deadline))
        if not_done:
            raise TimeoutError("Timed out waiting for Antigravity session/cancel confirmation")
        cancelled = False
        for future in done:
            try:
                result = future.result()
            except AcpRejectedError:
                continue
            if result.get("stopReason") == "cancelled":
                cancelled = True
        return MemberInterruptResult(
            status="interrupted" if cancelled else "not_running",
            turn_id=f"acp-{last_req_id}",
        )

    def close(self, *, close_remote: bool = False) -> None:
        with self._lock:
            rpc = self._rpc
            self._rpc = None
            self._pending_prompts.clear()
        if rpc is None:
            return
        try:
            if close_remote and rpc.is_alive:
                with suppress(Exception):
                    rpc.call("session/close", {"sessionId": self.session_id}, timeout=5.0)
        finally:
            rpc.close()

    def _on_notification(self, method: str, params: dict[str, Any]) -> None:
        if method != "session/update":
            return
        update = params.get("update")
        if not isinstance(update, dict):
            return
        kind = update.get("sessionUpdate")
        if kind == "available_commands_update":
            commands = parse_available_commands(update.get("availableCommands"))
            with self._lock:
                self._available_commands = commands
        elif kind == "session_info_update":
            title = update.get("title")
            if isinstance(title, str) and title.strip():
                with self._lock:
                    self._name = " ".join(title.split())

    def _on_request(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
        if method == "session/request_permission":
            logger.warning(
                "Non-interactive Antigravity session requested permission; rejecting session=%s",
                self.session_id,
            )
            return _reject_permission_response(params)
        raise AcpRejectedError(f"Unsupported client method: {method}", -32601)

    def _on_rpc_closed(self) -> None:
        became_idle = False
        with self._lock:
            if self._pending_prompts:
                self._pending_prompts.clear()
                became_idle = True
        if became_idle and self._on_activity_change is not None:
            with suppress(Exception):
                self._on_activity_change(self.session_id)


def monotonic_now() -> float:
    return monotonic()
