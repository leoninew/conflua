from __future__ import annotations

import logging
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future
from concurrent.futures import wait as wait_futures
from contextlib import suppress
from threading import Condition
from time import monotonic
from typing import Any

from conflua.application.dto.members import MemberInterruptResult, SessionInfo, SessionStatus
from conflua.application.errors.delivery import SubmissionDeferredError
from conflua.infrastructure.acp.dialect import AcpDialect, AcpOpenState
from conflua.infrastructure.acp.errors import AcpDisconnectedError, AcpRejectedError
from conflua.infrastructure.acp.models import (
    AcpCommandOption,
    AcpModelOption,
    parse_available_commands,
)
from conflua.infrastructure.acp.rpc import AcpRpcClient
from conflua.infrastructure.runtimes.hosted import CONFLUA_SYSTEM_PROMPT_APPEND
from conflua.infrastructure.timeouts import (
    ACP_CANCEL_MAX_TIMEOUT_SECONDS,
    ACP_CLOSE_TIMEOUT_SECONDS,
)

logger = logging.getLogger(__name__)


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
    """Hosted ACP session with steering-aware active prompt tracking."""

    def __init__(
        self,
        session_id: str,
        cwd: str,
        command: Sequence[str],
        timeout: float,
        *,
        dialect: AcpDialect,
        mcp_server: dict[str, Any],
        acp_mode: str | None = None,
        env: Mapping[str, str] | None = None,
        initial_name: str = "未命名会话",
        system_prompt_append: str = CONFLUA_SYSTEM_PROMPT_APPEND,
        rpc_factory: Callable[..., AcpRpcClient] = AcpRpcClient,
        on_activity_change: Callable[[str], None] | None = None,
        on_terminal_event: Callable[[str, str, dict[str, Any]], None] | None = None,
    ) -> None:
        self.session_id = session_id
        self.cwd = cwd
        self._command = list(command)
        self._timeout = timeout
        self._dialect = dialect
        self._mcp_server = mcp_server
        self._acp_mode = acp_mode
        self._env = env
        self._system_prompt_append = system_prompt_append
        self._rpc_factory = rpc_factory
        self._on_activity_change = on_activity_change
        self._on_terminal_event = on_terminal_event

        self._lock = Condition()
        self._rpc: AcpRpcClient | None = None
        self._name = initial_name
        self._state = AcpOpenState()
        self._available_commands: tuple[AcpCommandOption, ...] = ()
        self._sending_prompts: set[object] = set()
        self._pending_prompts: dict[int, Future[dict[str, Any]]] = {}

    @property
    def is_alive(self) -> bool:
        with self._lock:
            return self._rpc is not None and self._rpc.is_alive

    @property
    def current_model_id(self) -> str | None:
        with self._lock:
            return self._state.current_model_id

    @property
    def current_reasoning_effort(self) -> str | None:
        with self._lock:
            return self._state.current_reasoning_effort

    @property
    def available_models(self) -> tuple[AcpModelOption, ...]:
        with self._lock:
            return self._state.available_models

    @property
    def available_commands(self) -> tuple[AcpCommandOption, ...]:
        with self._lock:
            return self._available_commands

    @property
    def status(self) -> SessionStatus:
        with self._lock:
            return self._status_locked()

    def _has_prompts_locked(self) -> bool:
        return bool(self._sending_prompts or self._pending_prompts)

    def _status_locked(self) -> SessionStatus:
        if self._rpc is None or not self._rpc.is_alive:
            return "unavailable"
        return "active" if self._has_prompts_locked() else "idle"

    def snapshot(self) -> SessionInfo:
        with self._lock:
            return SessionInfo(
                id=self.session_id,
                provider=self._dialect.runtime,
                name=self._name,
                status=self._status_locked(),
                archived=False,
                model=self._state.current_model_id,
                reasoning_effort=self._state.current_reasoning_effort,
                cwd=self.cwd,
                runtime=self._dialect.runtime,
            )

    def _create_rpc(self) -> AcpRpcClient:
        kwargs: dict[str, Any] = {
            "on_notification": self._on_notification,
            "on_request": self._on_request,
            "on_close": self._on_rpc_closed,
        }
        if self._env:
            kwargs["env"] = self._env
        if self._rpc_factory is AcpRpcClient:
            kwargs["runtime_label"] = self._dialect.display_name
        return self._rpc_factory(self._command, self._timeout, **kwargs)

    def open(self, *, model: str | None = None, reasoning_effort: str | None = None) -> SessionInfo:
        rpc = self._create_rpc()
        try:
            rpc.start()
            init_result = rpc.call(
                "initialize",
                {
                    "protocolVersion": 1,
                    "clientCapabilities": {},
                    "clientInfo": {"name": "conflua", "version": "0.1.0"},
                },
            )
            resume_params = self._dialect.build_resume_params(
                self.session_id,
                self.cwd,
                self._mcp_server,
                system_prompt_append=self._system_prompt_append,
            )
            resume_result = rpc.call("session/resume", resume_params)
            state = self._dialect.parse_open_state(init_result, resume_result)
            if self._acp_mode is not None:
                self._dialect.apply_mode(rpc, self.session_id, self._acp_mode)
            if model is not None or reasoning_effort is not None:
                state = self._dialect.apply_model_and_effort(
                    rpc,
                    self.session_id,
                    state,
                    model=model,
                    reasoning_effort=reasoning_effort,
                )
        except BaseException:
            rpc.close()
            raise

        with self._lock:
            self._rpc = rpc
            self._state = state
        return self.snapshot()

    def _emit_terminal_event(self, event: str, data: dict[str, Any]) -> None:
        callback = self._on_terminal_event
        if callback is not None:
            with suppress(Exception):
                callback(self.session_id, event, data)

    def _notify_activity_change(self) -> None:
        if self._on_activity_change is not None:
            with suppress(Exception):
                self._on_activity_change(self.session_id)

    def submit_prompt(self, blocks: list[dict[str, Any]], *, allow_busy: bool = True) -> str:
        sending = object()
        with self._lock:
            rpc = self._rpc
            if rpc is None or not rpc.is_alive:
                raise AcpDisconnectedError(
                    f"Managed {self._dialect.display_name} ACP session is not running"
                )
            became_active = not self._has_prompts_locked()
            if not allow_busy and not became_active:
                raise SubmissionDeferredError("等待当前会话轮次结束后投递")
            self._sending_prompts.add(sending)
        try:
            if became_active:
                self._notify_activity_change()
            self._emit_terminal_event("prompt_submitted", {"prompt": blocks})
            req_id, future = rpc.send_request(
                "session/prompt", {"sessionId": self.session_id, "prompt": blocks}
            )
        except BaseException as send_error:
            with self._lock:
                reserved = sending in self._sending_prompts
                self._sending_prompts.discard(sending)
                self._lock.notify_all()
                became_idle = reserved and not self._has_prompts_locked()
            self._emit_terminal_event(
                "prompt_finished", {"status": "error", "error": str(send_error)}
            )
            if became_idle:
                self._notify_activity_change()
            raise
        with self._lock:
            reserved = sending in self._sending_prompts
            if reserved:
                self._pending_prompts[req_id] = future
                self._sending_prompts.remove(sending)
                self._lock.notify_all()

        def _finish(completed: Future[dict[str, Any]]) -> None:
            with self._lock:
                tracked = self._pending_prompts.get(req_id) is completed
                if tracked:
                    del self._pending_prompts[req_id]
                became_idle = tracked and not self._has_prompts_locked()
            if completed.cancelled():
                self._emit_terminal_event("prompt_finished", {"status": "cancelled"})
            else:
                exc = completed.exception()
                if exc is not None:
                    self._emit_terminal_event(
                        "prompt_finished", {"status": "error", "error": str(exc)}
                    )
                    logger.warning(
                        "%s prompt finished with error session=%s req_id=%s error=%s",
                        self._dialect.display_name,
                        self.session_id,
                        req_id,
                        exc,
                    )
                else:
                    reason = completed.result().get("stopReason")
                    status = "cancelled" if reason == "cancelled" else "completed"
                    self._emit_terminal_event(
                        "prompt_finished", {"status": status, "stopReason": reason}
                    )
            if became_idle:
                self._notify_activity_change()

        future.add_done_callback(_finish)
        if future.done():
            future.result()
        elif not reserved:
            raise AcpDisconnectedError(
                f"Managed {self._dialect.display_name} ACP session closed during prompt submission"
            )
        return f"acp-{req_id}"

    def set_model(self, model_id: str, *, reasoning_effort: str | None = None) -> None:
        with self._lock:
            rpc = self._rpc
            state = self._state
            if rpc is None or not rpc.is_alive:
                raise AcpDisconnectedError(
                    f"Managed {self._dialect.display_name} ACP session is not running"
                )
        if model_id != state.current_model_id:
            state = self._dialect.apply_model_and_effort(
                rpc,
                self.session_id,
                state,
                model=model_id,
                reasoning_effort=None,
            )
            with self._lock:
                self._state = state
        if reasoning_effort is not None:
            state = self._dialect.apply_model_and_effort(
                rpc,
                self.session_id,
                state,
                model=None,
                reasoning_effort=reasoning_effort,
            )
            with self._lock:
                self._state = state

    def cancel(self, *, timeout: float | None = None) -> MemberInterruptResult:
        deadline = monotonic() + max(
            0.1, min(self._timeout if timeout is None else timeout, ACP_CANCEL_MAX_TIMEOUT_SECONDS)
        )
        timeout_message = (
            f"Timed out waiting for {self._dialect.display_name} session/cancel confirmation"
        )
        with self._lock:
            rpc = self._rpc
            if not self._lock.wait_for(
                lambda: not self._sending_prompts or self._rpc is not rpc,
                timeout=max(0, deadline - monotonic()),
            ):
                raise TimeoutError(timeout_message)
            if rpc is None or self._rpc is not rpc or not rpc.is_alive:
                raise AcpDisconnectedError(
                    f"Managed {self._dialect.display_name} ACP session is not running"
                )
            active = list(self._pending_prompts.items())
        if not active:
            return MemberInterruptResult(status="not_running")
        last_req_id = active[-1][0]
        futures = [future for _req_id, future in active]
        rpc.notify("session/cancel", {"sessionId": self.session_id})
        done, not_done = wait_futures(futures, timeout=max(0, deadline - monotonic()))
        if not_done:
            raise TimeoutError(timeout_message)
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
            self._sending_prompts.clear()
            self._pending_prompts.clear()
            self._lock.notify_all()
        if rpc is None:
            return
        try:
            if close_remote and rpc.is_alive:
                with suppress(Exception):
                    rpc.call(
                        "session/close",
                        {"sessionId": self.session_id},
                        timeout=ACP_CLOSE_TIMEOUT_SECONDS,
                    )
        finally:
            rpc.close()

    def _on_notification(self, method: str, params: dict[str, Any]) -> None:
        if method != "session/update":
            return
        update = params.get("update")
        if not isinstance(update, dict):
            return
        if params.get("sessionId", self.session_id) == self.session_id:
            self._emit_terminal_event("session_update", update)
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
                "Non-interactive %s session requested permission; rejecting session=%s",
                self._dialect.display_name,
                self.session_id,
            )
            return _reject_permission_response(params)
        raise AcpRejectedError(f"Unsupported client method: {method}", -32601)

    def _on_rpc_closed(self) -> None:
        with self._lock:
            had_prompts = self._has_prompts_locked()
            self._sending_prompts.clear()
            self._pending_prompts.clear()
            self._lock.notify_all()
        if had_prompts:
            self._notify_activity_change()


def monotonic_now() -> float:
    return monotonic()
