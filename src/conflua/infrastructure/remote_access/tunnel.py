from __future__ import annotations

import asyncio
import contextlib
import logging
import random
import threading
from collections.abc import Callable, Coroutine
from datetime import UTC, datetime
from typing import TYPE_CHECKING, Any, Literal

from websockets.exceptions import ConnectionClosed

from conflua.application.dto.remote_access import (
    ConnectionStatus,
    PairingApprovalResult,
    PendingPairing,
    RemoteInstanceConfig,
    TunnelStatus,
    ws_tunnel_url,
)
from conflua.application.errors.remote_access import DeviceAuthError
from conflua.application.remote_access.device_crypto import format_rfc3339_utc, parse_iso_utc
from conflua.infrastructure.remote_access.asgi_dispatch import ASGIApp
from conflua.infrastructure.remote_access.protocol import (
    HEARTBEAT_INTERVAL_SECONDS,
    HEARTBEAT_TIMEOUT_SECONDS,
    MAX_CHUNK_BYTES,
    MAX_CONCURRENT_STREAMS,
    STREAM_WINDOW_BYTES,
    Frame,
    FrameType,
    ProtocolError,
    build_access_result,
    build_auth_hello,
    build_device_auth_challenge_result,
    build_device_auth_exchange_result,
    build_pair_decision,
    build_ping,
    build_pong,
    build_stream_reset,
    decode_frame,
    decode_json_payload,
    extract_stream_id,
)
from conflua.infrastructure.remote_access.stream_mux import (
    TunnelStreamMux,
)
from conflua.infrastructure.remote_access.stream_mux import (
    _ActiveStream as _ActiveStream,
)
from conflua.infrastructure.remote_access.stream_mux import (
    _PendingStream as _PendingStream,
)
from conflua.infrastructure.remote_access.ws_transport import (
    ConnectFn as ConnectFn,
)
from conflua.infrastructure.remote_access.ws_transport import (
    SocketOpener as SocketOpener,
)
from conflua.infrastructure.remote_access.ws_transport import (
    _default_connect as _default_connect,
)
from conflua.infrastructure.remote_access.ws_transport import (
    _open_ws_connection as _open_ws_connection,
)
from conflua.infrastructure.remote_access.ws_transport import (
    _TunnelClientConnection as _TunnelClientConnection,
)
from conflua.infrastructure.remote_access.ws_transport import (
    connect_with_fallback as connect_with_fallback,
)
from conflua.infrastructure.remote_access.ws_transport import (
    websocket_ssl_kwargs as websocket_ssl_kwargs,
)

if TYPE_CHECKING:
    from conflua.application.remote_access.service import RemoteAccessService

logger = logging.getLogger("conflua.remote_access.tunnel")

_CONTROL_QUEUE_MAXSIZE = 256
_DATA_QUEUE_MAXSIZE = 1024
_MAX_PENDING_FRAME_TASKS = 256


def _parse_iso_dt(raw: object) -> datetime:
    if isinstance(raw, str) and raw:
        return parse_iso_utc(raw)
    return datetime.now(UTC)


def _opt_str(payload: dict[str, Any], key: str) -> str | None:
    value = payload.get(key)
    if value is None or value == "":
        return None
    return value if isinstance(value, str) else str(value)


def _build_pending_pairing(
    payload: dict[str, Any],
    default_server_device_id: str,
    *,
    gateway_id: str | None = None,
) -> PendingPairing:
    return PendingPairing(
        request_id=str(payload.get("requestId") or ""),
        server_device_id=str(payload.get("serverDeviceId") or default_server_device_id),
        device_label=str(payload.get("deviceLabel") or "Remote Browser"),
        fingerprint=str(payload.get("fingerprint") or ""),
        confirm_code=str(payload.get("confirmCode") or ""),
        received_at=datetime.now(UTC),
        expires_at=_parse_iso_dt(payload.get("expiresAt")),
        client_device_id=_opt_str(payload, "clientDeviceId"),
        client_key_algorithm=_opt_str(payload, "clientKeyAlgorithm"),
        client_public_key=_opt_str(payload, "clientPublicKey"),
        client_proof=_opt_str(payload, "clientProof"),
        client_proof_issued_at=_opt_str(payload, "clientProofIssuedAt"),
        gateway_id=gateway_id,
    )


class RemoteAccessTunnelClient:
    def __init__(
        self,
        app: ASGIApp,
        service: RemoteAccessService,
        *,
        gateway_id: str | None = None,
        loop: asyncio.AbstractEventLoop | None = None,
        connect_fn: ConnectFn = _default_connect,
        heartbeat_interval_seconds: float = HEARTBEAT_INTERVAL_SECONDS,
        heartbeat_timeout_seconds: float = HEARTBEAT_TIMEOUT_SECONDS,
        reconnect_base_seconds: float = 1.0,
        reconnect_max_seconds: float = 30.0,
        max_concurrent_streams: int = MAX_CONCURRENT_STREAMS,
        stream_window_bytes: int = STREAM_WINDOW_BYTES,
        max_chunk_bytes: int = MAX_CHUNK_BYTES,
    ) -> None:
        self._app = app
        self._service = service
        self._gateway_id = gateway_id
        self._loop = loop
        self._connect_fn = connect_fn
        self._heartbeat_interval_seconds = heartbeat_interval_seconds
        self._heartbeat_timeout_seconds = heartbeat_timeout_seconds
        self._reconnect_base_seconds = reconnect_base_seconds
        self._reconnect_max_seconds = reconnect_max_seconds
        self._max_concurrent_streams = max_concurrent_streams

        self._state_lock = threading.Lock()
        self._status = TunnelStatus(connection_status="disabled")
        self._desired_config = RemoteInstanceConfig()
        self._desired_generation = 0
        self._closed = False

        # Loop-affine state (accessed only on self._loop)
        self._apply_lock: asyncio.Lock | None = None
        self._runner_task: asyncio.Task[None] | None = None
        self._active_ws: Any = None
        self._config_generation = 0
        self._control_queue: asyncio.Queue[bytes] | None = None
        self._data_queue: asyncio.Queue[bytes] | None = None
        self._wake_writer: asyncio.Event | None = None
        self._pong_event: asyncio.Event | None = None
        self._handler_tasks: set[asyncio.Task[None]] = set()
        self._handler_semaphore: asyncio.Semaphore | None = None
        self._stream_mux = TunnelStreamMux(
            app,
            service,
            enqueue_frame=self._enqueue_frame,
            enqueue_priority_frame=self._enqueue_priority_frame,
            spawn_handler=self._spawn_frame_handler,
            max_concurrent_streams=max_concurrent_streams,
            stream_window_bytes=stream_window_bytes,
            max_chunk_bytes=max_chunk_bytes,
        )

    @property
    def gateway_id(self) -> str | None:
        return self._gateway_id

    @property
    def _streams(self) -> dict[int, _ActiveStream]:
        return self._stream_mux.streams

    @property
    def _pending_streams(self) -> dict[int, _PendingStream]:
        return self._stream_mux.pending_streams

    @property
    def _grant_streams(self) -> dict[str, set[int]]:
        return self._stream_mux.grant_streams

    def _register_stream(self, stream: _ActiveStream) -> None:
        self._stream_mux.register_stream(stream)

    def _get_apply_lock(self) -> asyncio.Lock:
        if self._apply_lock is None:
            self._apply_lock = asyncio.Lock()
        return self._apply_lock

    def attach_loop(self, loop: asyncio.AbstractEventLoop) -> None:
        with self._state_lock:
            self._loop = loop
            desired = self._desired_config
            closed = self._closed
        if not closed and desired.enabled:
            self.apply_config(desired)

    def status(self) -> TunnelStatus:
        with self._state_lock:
            return self._status

    def status_by_gateway(self) -> dict[str, TunnelStatus]:
        if self._gateway_id is None:
            return {}
        return {self._gateway_id: self.status()}

    def reconnect(self) -> None:
        with self._state_lock:
            if self._closed or not self._desired_config.enabled:
                return
            self._desired_generation += 1
            loop = self._loop
        if loop is not None and not loop.is_closed():
            self._schedule(self._reconcile_config_async())

    def reconnect_gateway(self, gateway_id: str) -> None:
        if self._gateway_id is None or self._gateway_id == gateway_id:
            self.reconnect()

    def mark_closing(self) -> None:
        with self._state_lock:
            self._closed = True
            self._desired_generation += 1

    def _set_status(
        self,
        connection_status: ConnectionStatus,
        *,
        last_error: str | None = None,
        connected_at: datetime | None = None,
        expected_generation: int | None = None,
    ) -> None:
        changed = False
        with self._state_lock:
            if expected_generation is not None and (
                self._closed or expected_generation != self._desired_generation
            ):
                return
            next_status = TunnelStatus(
                connection_status=connection_status,
                last_error=last_error,
                connected_at=connected_at,
            )
            if next_status != self._status:
                self._status = next_status
                changed = True
        if changed:
            self._service.notify_state_changed()

    def apply_config(self, config: RemoteInstanceConfig) -> None:
        with self._state_lock:
            self._desired_config = config
            self._desired_generation += 1
            target_generation = self._desired_generation
            loop = self._loop
            closed = self._closed
        if not config.enabled:
            self._set_status(
                "disabled",
                last_error=None,
                connected_at=None,
                expected_generation=target_generation,
            )
        elif loop is None or closed:
            self._set_status(
                "disconnected",
                last_error=None,
                connected_at=None,
                expected_generation=target_generation,
            )

        if loop is not None and not closed and not loop.is_closed():
            self._schedule(self._reconcile_config_async())

    def _schedule_if_open(self, coro_factory: Callable[[], Coroutine[Any, Any, None]]) -> None:
        with self._state_lock:
            loop = self._loop
            closed = self._closed
        if loop is not None and not closed and not loop.is_closed():
            self._schedule(coro_factory())

    def send_pair_decision(
        self,
        result: PairingApprovalResult,
        /,
        *,
        gateway_id: str | None = None,
    ) -> None:
        if (
            gateway_id is not None
            and self._gateway_id is not None
            and gateway_id != self._gateway_id
        ):
            return
        payload = build_pair_decision(
            request_id=result.request_id,
            approved=result.approved,
            grant_id=result.grant.grant_id if result.grant is not None else None,
            device_token=result.device_token,
        )
        self._schedule_if_open(lambda: self._enqueue_frame("control", payload))

    def revoke_grant_streams(self, grant_id: str) -> None:
        self._schedule_if_open(lambda: self._stream_mux.revoke_grant_streams(grant_id))

    def close(self) -> None:
        with self._state_lock:
            if self._closed:
                return
            self._closed = True
            loop = self._loop
        if loop is None or loop.is_closed():
            return
        try:
            running = asyncio.get_running_loop()
        except RuntimeError:
            running = None
        if running is loop:
            loop.create_task(self.close_async())
            return
        future = asyncio.run_coroutine_threadsafe(self.close_async(), loop)
        with contextlib.suppress(Exception):
            future.result(timeout=3.0)

    async def _teardown_session_async(self, *, reason: str) -> None:
        runner = self._runner_task
        self._runner_task = None
        if runner is not None and not runner.done():
            runner.cancel()
            with contextlib.suppress(asyncio.CancelledError, Exception):
                await runner
        await self._cancel_handler_tasks_async()
        await self._stream_mux.cancel_all_streams(code="device_offline", reason=reason)
        ws = self._active_ws
        self._active_ws = None
        if ws is not None:
            with contextlib.suppress(Exception):
                await ws.close()

    async def close_async(self) -> None:
        with self._state_lock:
            self._closed = True
            self._desired_generation += 1
            self._config_generation = self._desired_generation
        runner = self._runner_task
        if runner is not None and not runner.done():
            runner.cancel()
        async with self._get_apply_lock():
            await self._teardown_session_async(reason="Tunnel closing")

    @staticmethod
    def _log_scheduled_failure(fut: Any) -> None:
        if fut.cancelled():
            return
        exc = fut.exception()
        if exc is not None:
            logger.warning("Scheduled remote tunnel task failed", exc_info=exc)

    def _schedule(self, coro: Any) -> None:
        loop = self._loop
        if loop is None or loop.is_closed():
            close_coro = getattr(coro, "close", None)
            if callable(close_coro):
                close_coro()
            return
        try:
            running = asyncio.get_running_loop()
        except RuntimeError:
            running = None
        if running is loop:
            task = loop.create_task(coro)
            task.add_done_callback(self._log_scheduled_failure)
        else:
            future = asyncio.run_coroutine_threadsafe(coro, loop)
            future.add_done_callback(self._log_scheduled_failure)

    async def _reconcile_config_async(self) -> None:
        async with self._get_apply_lock():
            while True:
                with self._state_lock:
                    if self._closed:
                        return
                    target_generation = self._desired_generation
                    config = self._desired_config
                if target_generation == self._config_generation and (
                    not config.enabled
                    or (self._runner_task is not None and not self._runner_task.done())
                ):
                    return

                self._config_generation = target_generation
                await self._teardown_session_async(reason="Configuration updated")

                with self._state_lock:
                    if self._closed:
                        return
                    if self._desired_generation != target_generation:
                        continue

                if not config.enabled:
                    self._set_status(
                        "disabled",
                        last_error=None,
                        connected_at=None,
                        expected_generation=target_generation,
                    )
                    return

                if not config.gate_url or not config.server_device_id or not config.device_secret:
                    self._set_status(
                        "error",
                        last_error="Incomplete remote access configuration",
                        connected_at=None,
                        expected_generation=target_generation,
                    )
                    return

                self._runner_task = asyncio.create_task(
                    self._run_tunnel_loop(config, target_generation)
                )
                return

    async def _enqueue_frame(
        self,
        queue_name: Literal["control", "data"],
        frame_bytes: bytes,
    ) -> None:
        ws = self._active_ws
        queue = self._control_queue if queue_name == "control" else self._data_queue
        wake = self._wake_writer
        if ws is None or queue is None or wake is None:
            return
        try:
            queue.put_nowait(frame_bytes)
        except asyncio.QueueFull:
            wake.set()
            try:
                await asyncio.wait_for(
                    queue.put(frame_bytes),
                    timeout=self._heartbeat_timeout_seconds,
                )
            except TimeoutError:
                logger.warning(
                    "Remote tunnel %s queue full for %.1fs; closing stalled session",
                    queue_name,
                    self._heartbeat_timeout_seconds,
                )
                if self._active_ws is ws:
                    with contextlib.suppress(Exception):
                        await ws.close()
                return
        wake.set()

    async def _enqueue_priority_frame(self, frame_bytes: bytes) -> None:
        queue_name: Literal["control", "data"] = (
            "control" if extract_stream_id(frame_bytes) == 0 else "data"
        )
        await self._enqueue_frame(queue_name, frame_bytes)

    async def _run_tunnel_loop(self, config: RemoteInstanceConfig, generation: int) -> None:
        backoff = self._reconnect_base_seconds
        while generation == self._config_generation:
            with self._state_lock:
                if self._closed or generation != self._desired_generation:
                    return
            try:
                ws_url = ws_tunnel_url(config.gate_url)
            except Exception as exc:
                self._set_status(
                    "error",
                    last_error=str(exc),
                    connected_at=None,
                    expected_generation=generation,
                )
                return

            self._set_status(
                "connecting",
                last_error=None,
                connected_at=None,
                expected_generation=generation,
            )
            try:
                async with self._connect_fn(ws_url) as ws:
                    if generation != self._config_generation:
                        return
                    auth_ok = await self._run_session(ws, config, generation)
                    if auth_ok:
                        backoff = self._reconnect_base_seconds
                    elif self.status().connection_status == "auth_error":
                        return
            except asyncio.CancelledError:
                raise
            except Exception as exc:
                if generation != self._config_generation:
                    return
                logger.warning("Remote tunnel connection interrupted: %s", type(exc).__name__)
                self._set_status(
                    "disconnected",
                    last_error=str(exc) or type(exc).__name__,
                    connected_at=None,
                    expected_generation=generation,
                )

            if generation != self._config_generation:
                return
            jittered = backoff * random.uniform(0.8, 1.2)
            await asyncio.sleep(jittered)
            backoff = min(self._reconnect_max_seconds, backoff * 2)

    async def _run_session(self, ws: Any, config: RemoteInstanceConfig, generation: int) -> bool:
        self._control_queue = asyncio.Queue(maxsize=_CONTROL_QUEUE_MAXSIZE)
        self._data_queue = asyncio.Queue(maxsize=_DATA_QUEUE_MAXSIZE)
        self._wake_writer = asyncio.Event()
        self._pong_event = asyncio.Event()
        self._handler_semaphore = asyncio.Semaphore(max(32, self._max_concurrent_streams))
        self._active_ws = ws

        try:
            await ws.send(
                build_auth_hello(
                    server_device_id=config.server_device_id,
                    device_secret=config.device_secret,
                )
            )
            raw_auth = await asyncio.wait_for(ws.recv(), timeout=self._heartbeat_timeout_seconds)
            if not isinstance(raw_auth, (bytes, bytearray, memoryview)):
                raise ProtocolError("Expected binary auth response frame")
            auth_frame = decode_frame(raw_auth)
            if auth_frame.frame_type == FrameType.AUTH_ERROR:
                payload = decode_json_payload(auth_frame)
                detail = str(
                    payload.get("error") or payload.get("code") or "Tunnel authentication failed"
                )
                self._set_status(
                    "auth_error",
                    last_error=detail,
                    connected_at=None,
                    expected_generation=generation,
                )
                return False
            if auth_frame.frame_type != FrameType.AUTH_OK:
                raise ProtocolError(f"Expected AUTH_OK, got {auth_frame.frame_type.name}")

            self._set_status(
                "connected",
                last_error=None,
                connected_at=datetime.now(UTC),
                expected_generation=generation,
            )
            writer_task = asyncio.create_task(self._writer_loop(ws))
            heartbeat_task = asyncio.create_task(self._heartbeat_loop())
            reader_task = asyncio.create_task(self._reader_loop(ws, config, generation))
            tasks = {writer_task, heartbeat_task, reader_task}
            try:
                done, pending = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
                for finished in done:
                    exc = finished.exception()
                    if exc is not None and not isinstance(exc, asyncio.CancelledError):
                        raise exc
                for task in pending:
                    task.cancel()
                await asyncio.gather(*pending, return_exceptions=True)
            except asyncio.CancelledError:
                for task in tasks:
                    task.cancel()
                await asyncio.gather(*tasks, return_exceptions=True)
                raise
            finally:
                for task in tasks:
                    if not task.done():
                        task.cancel()
                await asyncio.gather(*tasks, return_exceptions=True)
            return True
        finally:
            if self._active_ws is ws:
                self._active_ws = None
                self._control_queue = None
                self._data_queue = None
                self._wake_writer = None
                self._pong_event = None
                self._handler_semaphore = None
                await self._cancel_handler_tasks_async()
                await self._stream_mux.cancel_all_streams(
                    code="device_offline",
                    reason="Tunnel session closed",
                )
            if (
                generation == self._config_generation
                and self.status().connection_status == "connected"
            ):
                self._set_status(
                    "disconnected",
                    last_error=None,
                    connected_at=None,
                    expected_generation=generation,
                )

    async def _writer_loop(self, ws: Any) -> None:
        assert self._control_queue is not None
        assert self._data_queue is not None
        assert self._wake_writer is not None
        while True:
            while not self._control_queue.empty():
                frame = self._control_queue.get_nowait()
                await ws.send(frame)
            if not self._data_queue.empty():
                frame = self._data_queue.get_nowait()
                await ws.send(frame)
                continue
            self._wake_writer.clear()
            if not self._control_queue.empty() or not self._data_queue.empty():
                continue
            await self._wake_writer.wait()

    async def _heartbeat_loop(self) -> None:
        assert self._pong_event is not None
        while True:
            await asyncio.sleep(self._heartbeat_interval_seconds)
            self._pong_event.clear()
            await self._enqueue_frame("control", build_ping())
            try:
                await asyncio.wait_for(
                    self._pong_event.wait(),
                    timeout=self._heartbeat_timeout_seconds,
                )
            except TimeoutError as exc:
                raise TimeoutError("Tunnel heartbeat pong timed out") from exc

    async def _reader_loop(self, ws: Any, config: RemoteInstanceConfig, generation: int) -> None:
        while generation == self._config_generation:
            try:
                raw = await ws.recv()
            except ConnectionClosed:
                return
            if isinstance(raw, str):
                continue
            if not isinstance(raw, (bytes, bytearray, memoryview)):
                continue
            try:
                frame = decode_frame(raw)
            except ProtocolError:
                logger.warning("Ignoring malformed remote tunnel frame")
                continue
            await self._handle_frame(frame, config)

    async def _send_stream_reset(self, stream_id: int, *, code: str, reason: str) -> None:
        if stream_id <= 0:
            return
        await self._enqueue_frame(
            "data",
            build_stream_reset(stream_id, code=code, reason=reason),
        )

    def _spawn_frame_handler(self, coro: Any, *, frame: Frame) -> asyncio.Task[None] | None:
        if len(self._handler_tasks) >= _MAX_PENDING_FRAME_TASKS:
            close_coro = getattr(coro, "close", None)
            if callable(close_coro):
                close_coro()
            logger.warning(
                "Dropping remote tunnel frame %s (stream_id=%s): too many pending handlers",
                frame.frame_type.name,
                frame.stream_id,
            )
            return None

        semaphore = self._handler_semaphore

        async def runner() -> None:
            try:
                if semaphore is not None:
                    async with semaphore:
                        await coro
                else:
                    await coro
            except asyncio.CancelledError:
                raise
            except (ProtocolError, ValueError, TypeError) as exc:
                logger.warning(
                    "Ignoring malformed %s frame (stream_id=%s): %s",
                    frame.frame_type.name,
                    frame.stream_id,
                    exc,
                )
                await self._send_stream_reset(
                    frame.stream_id,
                    code="protocol_error",
                    reason="Malformed frame payload",
                )
            except Exception:
                logger.exception(
                    "Unhandled error while processing %s frame (stream_id=%s)",
                    frame.frame_type.name,
                    frame.stream_id,
                )
                await self._send_stream_reset(
                    frame.stream_id,
                    code="upstream_error",
                    reason="Internal error while opening stream",
                )

        task = asyncio.create_task(runner())
        self._handler_tasks.add(task)
        task.add_done_callback(self._handler_tasks.discard)
        return task

    async def _cancel_handler_tasks_async(self) -> None:
        tasks = list(self._handler_tasks)
        self._handler_tasks.clear()
        for task in tasks:
            if not task.done():
                task.cancel()
        if tasks:
            await asyncio.gather(*tasks, return_exceptions=True)

    async def _handle_frame(self, frame: Frame, config: RemoteInstanceConfig) -> None:
        try:
            await self._dispatch_frame(frame, config)
        except (ProtocolError, ValueError, TypeError) as exc:
            logger.warning(
                "Ignoring malformed %s frame (stream_id=%s): %s",
                frame.frame_type.name,
                frame.stream_id,
                exc,
            )
            if frame.frame_type in (FrameType.HTTP_REQ_HEAD, FrameType.WS_OPEN):
                await self._send_stream_reset(
                    frame.stream_id,
                    code="protocol_error",
                    reason="Malformed frame payload",
                )

    async def _dispatch_frame(self, frame: Frame, config: RemoteInstanceConfig) -> None:
        if frame.frame_type == FrameType.PING:
            await self._enqueue_frame("control", build_pong(frame.payload))
            return
        if frame.frame_type == FrameType.PONG:
            if self._pong_event is not None:
                self._pong_event.set()
            return
        if frame.frame_type == FrameType.GRANT_REVOKED_ACK:
            return
        if frame.frame_type == FrameType.ACCESS_CHECK:
            payload = decode_json_payload(frame)
            self._spawn_frame_handler(
                self._handle_access_check(payload, config),
                frame=frame,
            )
            return
        if frame.frame_type == FrameType.PAIR_REQUEST:
            payload = decode_json_payload(frame)
            pending = _build_pending_pairing(
                payload,
                config.server_device_id,
                gateway_id=self._gateway_id,
            )
            if pending.request_id:
                self._service.register_pair_request(pending)
            return
        if frame.frame_type == FrameType.DEVICE_AUTH_CHALLENGE:
            payload = decode_json_payload(frame)
            self._spawn_frame_handler(
                self._handle_device_auth_challenge(payload),
                frame=frame,
            )
            return
        if frame.frame_type == FrameType.DEVICE_AUTH_EXCHANGE:
            payload = decode_json_payload(frame)
            self._spawn_frame_handler(
                self._handle_device_auth_exchange(payload),
                frame=frame,
            )
            return
        if frame.frame_type == FrameType.HTTP_REQ_HEAD:
            await self._stream_mux.open_http_stream(frame, config)
            return
        if frame.frame_type == FrameType.HTTP_REQ_BODY:
            await self._stream_mux.feed_http_body(frame)
            return
        if frame.frame_type == FrameType.WS_OPEN:
            await self._stream_mux.open_ws_stream(frame, config)
            return
        if frame.frame_type == FrameType.WS_MSG:
            await self._stream_mux.feed_ws_msg(frame)
            return
        if frame.frame_type == FrameType.WS_CLOSE:
            await self._stream_mux.feed_ws_close(frame)
            return
        if frame.frame_type == FrameType.STREAM_WINDOW:
            payload = decode_json_payload(frame)
            delta = int(payload.get("deltaBytes") or 0)
            self._stream_mux.replenish_window(frame.stream_id, delta)
            return
        if frame.frame_type == FrameType.STREAM_RESET:
            await self._stream_mux.cancel_pending_stream(frame.stream_id)
            await self._stream_mux.cancel_stream(frame.stream_id, send_reset=False)

    async def _handle_access_check(
        self, payload: dict[str, Any], config: RemoteInstanceConfig
    ) -> None:
        request_id = str(payload.get("requestId") or "")
        grant_token = str(payload.get("grantToken") or "")
        grant = await asyncio.to_thread(
            self._service.verify_grant_token, config.server_device_id, grant_token
        )
        await self._enqueue_frame(
            "control",
            build_access_result(
                request_id=request_id,
                authorized=grant is not None,
                grant_id=grant.grant_id if grant is not None else None,
            ),
        )

    async def _run_device_auth_frame(
        self,
        payload: dict[str, Any],
        *,
        required_fields: tuple[str, ...],
        execute: Callable[[str, dict[str, str]], bytes],
        build_error: Callable[[str, str], bytes],
    ) -> None:
        request_id = str(payload.get("requestId") or "")
        raw_mode = payload.get("accessMode")
        fields: dict[str, str] = {}
        for key in required_fields:
            raw_value = payload.get(key)
            if not isinstance(raw_value, str):
                fields.clear()
                break
            fields[key] = raw_value
        if not request_id or raw_mode != "gate" or len(fields) != len(required_fields):
            await self._enqueue_frame("control", build_error(request_id, "invalid_device_auth"))
            return
        try:
            result_frame = await asyncio.to_thread(execute, request_id, fields)
        except DeviceAuthError as exc:
            await self._enqueue_frame("control", build_error(request_id, exc.code))
            return
        await self._enqueue_frame("control", result_frame)

    async def _handle_device_auth_challenge(self, payload: dict[str, Any]) -> None:
        def execute(request_id: str, fields: dict[str, str]) -> bytes:
            challenge = self._service.issue_device_auth_challenge(
                client_device_id=fields["clientDeviceId"],
                access_mode="gate",
            )
            return build_device_auth_challenge_result(
                request_id=request_id,
                ok=True,
                challenge_id=challenge.challenge_id,
                nonce=challenge.nonce,
                server_device_id=challenge.server_device_id,
                expires_at=format_rfc3339_utc(challenge.expires_at),
            )

        await self._run_device_auth_frame(
            payload,
            required_fields=("clientDeviceId",),
            execute=execute,
            build_error=lambda req_id, code: build_device_auth_challenge_result(
                request_id=req_id, ok=False, error_code=code
            ),
        )

    async def _handle_device_auth_exchange(self, payload: dict[str, Any]) -> None:
        def execute(request_id: str, fields: dict[str, str]) -> bytes:
            grant, raw_token = self._service.exchange_device_auth(
                challenge_id=fields["challengeId"],
                client_device_id=fields["clientDeviceId"],
                signature=fields["signature"],
                access_mode="gate",
            )
            return build_device_auth_exchange_result(
                request_id=request_id,
                ok=True,
                grant_id=grant.grant_id,
                device_token=raw_token,
                server_device_id=grant.server_device_id,
            )

        await self._run_device_auth_frame(
            payload,
            required_fields=("challengeId", "clientDeviceId", "signature"),
            execute=execute,
            build_error=lambda req_id, code: build_device_auth_exchange_result(
                request_id=req_id, ok=False, error_code=code
            ),
        )
