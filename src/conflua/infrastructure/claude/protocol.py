from __future__ import annotations

import json
import shutil
import subprocess
from collections.abc import Callable, Mapping, Sequence
from concurrent.futures import Future
from contextlib import suppress
from pathlib import Path
from queue import SimpleQueue
from threading import Lock, Thread, current_thread
from typing import Any
from uuid import uuid4

from conflua.infrastructure.agent_setup.locator import fallback_agent_executable
from conflua.infrastructure.claude.errors import (
    ClaudeConfigurationError,
    ClaudeDisconnectedError,
    ClaudeRejectedError,
)
from conflua.infrastructure.runtimes.network import child_environment

type Frame = dict[str, Any]


def resolve_claude_command(command: Sequence[str]) -> list[str]:
    if not command or not command[0].strip():
        raise ClaudeConfigurationError("Claude command cannot be blank")
    executable = shutil.which(command[0])
    if executable is None:
        executable = fallback_agent_executable("claude", command[0])
    path = Path(executable or command[0])
    if path.suffix.lower() in {".cmd", ".ps1"}:
        native = path.parent / "node_modules/@anthropic-ai/claude-code/bin/claude.exe"
        if native.is_file():
            path = native
    if path.suffix.lower() in {".cmd", ".bat", ".ps1"}:
        raise ClaudeConfigurationError("Expected a native Claude executable")
    return [str(path), *command[1:]]


class ClaudeStreamClient:
    def __init__(
        self,
        command: Sequence[str],
        timeout: float,
        *,
        cwd: str,
        env: Mapping[str, str],
        on_event: Callable[[Frame], None],
        on_close: Callable[[], None],
    ) -> None:
        self.timeout = timeout
        self._on_event = on_event
        self._on_close = on_close
        self._lock = Lock()
        self._pending: dict[str, Future[Frame]] = {}
        self._closed = False
        self._writes: SimpleQueue[tuple[Frame, Future[None]] | None] = SimpleQueue()
        self._events: SimpleQueue[Frame | None] = SimpleQueue()
        try:
            self._process = subprocess.Popen(
                resolve_claude_command(command),
                cwd=cwd,
                env=child_environment(env),
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
        except OSError as exc:
            raise ClaudeConfigurationError("Unable to start the Claude executable") from exc
        self._threads = [
            Thread(target=target, name=f"claude-{name}", daemon=True)
            for name, target in (
                ("events", self._dispatch),
                ("write", self._write),
                ("read", self._read),
            )
        ]
        for thread in self._threads:
            thread.start()

    @property
    def is_alive(self) -> bool:
        with self._lock:
            return not self._closed and self._process.poll() is None

    def send(self, frame: Frame) -> None:
        written: Future[None] = Future()
        with self._lock:
            if self._closed:
                raise ClaudeDisconnectedError("Claude stream closed")
            self._writes.put((frame, written))
        try:
            written.result(timeout=self.timeout)
        except TimeoutError:
            self.close()
            raise

    def call(self, subtype: str, **params: Any) -> Frame:
        request_id = str(uuid4())
        response: Future[Frame] = Future()
        with self._lock:
            if self._closed:
                raise ClaudeDisconnectedError("Claude stream closed")
            self._pending[request_id] = response
        try:
            self.send(
                {
                    "type": "control_request",
                    "request_id": request_id,
                    "request": {"subtype": subtype, **params},
                }
            )
            return response.result(timeout=self.timeout)
        finally:
            with self._lock:
                self._pending.pop(request_id, None)

    def _write(self) -> None:
        stdin = self._process.stdin
        assert stdin is not None
        with stdin:
            while (item := self._writes.get()) is not None:
                frame, written = item
                try:
                    if not self.is_alive:
                        raise ClaudeDisconnectedError("Claude stream closed")
                    stdin.write(json.dumps(frame, ensure_ascii=False).encode() + b"\n")
                    stdin.flush()
                except Exception as exc:
                    written.set_exception(exc)
                else:
                    written.set_result(None)

    def _read(self) -> None:
        stdout = self._process.stdout
        assert stdout is not None
        try:
            with stdout:
                for line in stdout:
                    try:
                        frame = json.loads(line)
                    except ValueError:
                        continue
                    if not isinstance(frame, dict):
                        continue
                    if frame.get("type") == "control_response":
                        self._response(frame.get("response"))
                    elif frame.get("type") == "control_request":
                        reply = {
                            "type": "control_response",
                            "response": {
                                "subtype": "error",
                                "request_id": frame.get("request_id"),
                                "error": "Unsupported client request",
                            },
                        }
                        with self._lock:
                            if not self._closed:
                                self._writes.put((reply, Future()))
                    else:
                        self._events.put(frame)
        finally:
            self._disconnect()
            self._events.put(None)

    def _response(self, raw: Any) -> None:
        if not isinstance(raw, dict) or not isinstance(raw.get("request_id"), str):
            return
        with self._lock:
            future = self._pending.pop(raw["request_id"], None)
        if future is None:
            return
        if raw.get("subtype") == "error":
            future.set_exception(ClaudeRejectedError(str(raw.get("error", "Request rejected"))))
        elif raw.get("subtype") == "success" and isinstance(raw.get("response", {}), dict):
            future.set_result(raw.get("response", {}))
        else:
            future.set_exception(ClaudeDisconnectedError("Invalid Claude response"))

    def _dispatch(self) -> None:
        while (frame := self._events.get()) is not None:
            with suppress(Exception):
                self._on_event(frame)
        self._on_close()

    def _disconnect(self) -> None:
        with self._lock:
            if self._closed:
                return
            self._closed = True
            pending = list(self._pending.values())
            self._pending.clear()
            self._writes.put(None)
        for future in pending:
            future.set_exception(ClaudeDisconnectedError("Claude stream closed"))

    def close(self) -> None:
        self._disconnect()
        try:
            self._process.wait(timeout=min(3, self.timeout))
        except subprocess.TimeoutExpired:
            self._process.kill()
            self._process.wait()
        for thread in self._threads:
            if thread is not current_thread():
                thread.join(timeout=3)
