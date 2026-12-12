from __future__ import annotations

import asyncio
import contextlib
import logging
import random
import threading
from collections.abc import AsyncIterator, Callable
from contextlib import AbstractAsyncContextManager, AsyncExitStack, asynccontextmanager
from dataclasses import dataclass
from datetime import UTC, datetime
from functools import partial
from typing import TYPE_CHECKING, Any, Literal, Protocol

import websockets.asyncio.client as ws_client
from websockets.asyncio.messages import Assembler
from websockets.exceptions import ConnectionClosed, InvalidHandshake, InvalidProxy
from websockets.proxy import get_proxy, parse_proxy
from websockets.uri import parse_uri

from conflua.application.dto.remote_access import (
    ConnectionStatus,
    PairingApprovalResult,
    PendingPairing,
    RemoteInstanceConfig,
    TunnelStatus,
    ws_tunnel_url,
)
from conflua.application.errors.remote_access import DeviceAuthError
from conflua.application.remote_access.device_crypto import format_rfc3339_utc
from conflua.infrastructure.remote_access.asgi_dispatch import (
    ASGIApp,
    Message,
    StreamFlowWindow,
    build_http_scope,
    build_websocket_scope,
    dispatch_http_stream,
    dispatch_websocket_stream,
)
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
    build_grant_revoked,
    build_pair_decision,
    build_ping,
    build_pong,
    build_stream_reset,
    build_stream_window,
    decode_frame,
    decode_json_payload,
)
from conflua.infrastructure.tls import create_client_ssl_context

if TYPE_CHECKING:
    from conflua.application.remote_access.service import RemoteAccessService

logger = logging.getLogger("conflua.remote_access.tunnel")

ConnectFn = Callable[[str], AbstractAsyncContextManager[Any]]


class _TunnelClientConnection(ws_client.ClientConnection):
    """Guard against websockets calling connection_lost before connection_made."""

    def connection_lost(self, exc: Exception | None) -> None:
        if not hasattr(self, "recv_messages"):
            self.recv_messages = Assembler(self.max_queue_high, self.max_queue_low)
        super().connection_lost(exc)


def websocket_ssl_kwargs(url: str, *, proxy: Literal[True] | None) -> dict[str, Any]:
    uri = parse_uri(url)
    kwargs: dict[str, Any] = {}
    if uri.secure:
        kwargs["ssl"] = create_client_ssl_context()
    if proxy is True:
        resolved_proxy = get_proxy(uri)
        if resolved_proxy is not None and parse_proxy(resolved_proxy).scheme == "https":
            kwargs["proxy_ssl"] = create_client_ssl_context()
    return kwargs


def _open_ws_connection(url: str, *, proxy: Literal[True] | None) -> ws_client.connect:
    return ws_client.connect(
        url,
        ping_interval=None,
        ping_timeout=None,
        max_size=16 * 1024 * 1024,
        proxy=proxy,
        create_connection=_TunnelClientConnection,
        **websocket_ssl_kwargs(url, proxy=proxy),
    )


class SocketOpener(Protocol):
    def __call__(
        self, url: str, *, proxy: Literal[True] | None
    ) -> AbstractAsyncContextManager[ws_client.ClientConnection]: ...


@asynccontextmanager
async def connect_with_fallback(
    url: str, opener: SocketOpener, *, allow_proxy: bool = True
) -> AsyncIterator[ws_client.ClientConnection]:
    async with AsyncExitStack() as stack:
        if allow_proxy and get_proxy(parse_uri(url)) is not None:
            try:
                socket = await stack.enter_async_context(opener(url, proxy=True))
            except (OSError, TimeoutError, InvalidHandshake, InvalidProxy, ImportError) as exc:
                logger.warning(
                    "Remote tunnel proxy connection failed (%s); retrying direct connection",
                    type(exc).__name__,
                )
            else:
                yield socket
                return
        yield await stack.enter_async_context(opener(url, proxy=None))


def _default_connect(url: str) -> AbstractAsyncContextManager[Any]:
    return connect_with_fallback(url, _open_ws_connection)


def _parse_iso_dt(raw: object) -> datetime:
    if isinstance(raw, str) and raw:
        parsed = datetime.fromisoformat(raw.replace("Z", "+00:00"))
        if parsed.tzinfo is None:
            return parsed.replace(tzinfo=UTC)
        return parsed.astimezone(UTC)
    return datetime.now(UTC)


def _opt_str(payload: dict[str, Any], key: str) -> str | None:
    value = payload.get(key)
    if value is None or value == "":
        return None
    return value if isinstance(value, str) else str(value)


@dataclass
class _ActiveStream:
    stream_id: int
    grant_id: str
    kind: str
    receive_queue: asyncio.Queue[Message]
    flow_window: StreamFlowWindow | None
    task: asyncio.Task[None]
    received_bytes: int = 0


class RemoteAccessTunnelClient:
    def __init__(
        self,
        app: ASGIApp,
        service: RemoteAccessService,
        *,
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
        self._loop = loop
        self._connect_fn = connect_fn
        self._heartbeat_interval_seconds = heartbeat_interval_seconds
        self._heartbeat_timeout_seconds = heartbeat_timeout_seconds
        self._reconnect_base_seconds = reconnect_base_seconds
        self._reconnect_max_seconds = reconnect_max_seconds
        self._max_concurrent_streams = max_concurrent_streams
        self._stream_window_bytes = stream_window_bytes
        self._max_chunk_bytes = max_chunk_bytes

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
        self._streams: dict[int, _ActiveStream] = {}
        self._grant_streams: dict[str, set[int]] = {}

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

    def send_pair_decision(self, result: PairingApprovalResult) -> None:
        payload = build_pair_decision(
            request_id=result.request_id,
            approved=result.approved,
            grant_id=result.grant.grant_id if result.grant is not None else None,
            device_token=result.device_token,
        )
        with self._state_lock:
            loop = self._loop
            closed = self._closed
        if loop is not None and not closed and not loop.is_closed():
            self._schedule(self._enqueue_control_async(payload))

    def revoke_grant_streams(self, grant_id: str) -> None:
        with self._state_lock:
            loop = self._loop
            closed = self._closed
        if loop is not None and not closed and not loop.is_closed():
            self._schedule(self._revoke_grant_streams_async(grant_id))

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

    async def close_async(self) -> None:
        with self._state_lock:
            self._closed = True
            self._desired_generation += 1
            self._config_generation = self._desired_generation
        runner = self._runner_task
        if runner is not None and not runner.done():
            runner.cancel()
        async with self._get_apply_lock():
            runner = self._runner_task
            self._runner_task = None
            if runner is not None and not runner.done():
                runner.cancel()
                with contextlib.suppress(asyncio.CancelledError, Exception):
                    await runner
            await self._cancel_all_streams_async(code="device_offline", reason="Tunnel closing")
            ws = self._active_ws
            self._active_ws = None
            if ws is not None:
                with contextlib.suppress(Exception):
                    await ws.close()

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
            loop.create_task(coro)
        else:
            asyncio.run_coroutine_threadsafe(coro, loop)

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
                previous = self._runner_task
                self._runner_task = None
                if previous is not None and not previous.done():
                    previous.cancel()
                    with contextlib.suppress(asyncio.CancelledError, Exception):
                        await previous
                await self._cancel_all_streams_async(
                    code="device_offline", reason="Configuration updated"
                )
                ws = self._active_ws
                self._active_ws = None
                if ws is not None:
                    with contextlib.suppress(Exception):
                        await ws.close()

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

    async def _enqueue_control_async(self, frame_bytes: bytes) -> None:
        if self._active_ws is None or self._control_queue is None or self._wake_writer is None:
            return
        await self._control_queue.put(frame_bytes)
        self._wake_writer.set()

    async def _enqueue_data_async(self, frame_bytes: bytes) -> None:
        if self._active_ws is None or self._data_queue is None or self._wake_writer is None:
            return
        await self._data_queue.put(frame_bytes)
        self._wake_writer.set()

    async def _enqueue_priority_frame(self, frame_bytes: bytes) -> None:
        stream_id = int.from_bytes(frame_bytes[2:6], "big")
        if stream_id == 0:
            await self._enqueue_control_async(frame_bytes)
        else:
            await self._enqueue_data_async(frame_bytes)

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
        self._control_queue = asyncio.Queue()
        self._data_queue = asyncio.Queue()
        self._wake_writer = asyncio.Event()
        self._pong_event = asyncio.Event()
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
            heartbeat_task = asyncio.create_task(self._heartbeat_loop(ws))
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
                await self._cancel_all_streams_async(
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

    async def _heartbeat_loop(self, ws: Any) -> None:
        assert self._pong_event is not None
        while True:
            await asyncio.sleep(self._heartbeat_interval_seconds)
            self._pong_event.clear()
            await self._enqueue_control_async(build_ping())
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

    async def _handle_frame(self, frame: Frame, config: RemoteInstanceConfig) -> None:
        if frame.frame_type == FrameType.PING:
            await self._enqueue_control_async(build_pong(frame.payload))
            return
        if frame.frame_type == FrameType.PONG:
            if self._pong_event is not None:
                self._pong_event.set()
            return
        if frame.frame_type == FrameType.GRANT_REVOKED_ACK:
            return
        if frame.frame_type == FrameType.ACCESS_CHECK:
            payload = decode_json_payload(frame)
            request_id = str(payload.get("requestId") or "")
            grant_token = str(payload.get("grantToken") or "")
            grant = await asyncio.to_thread(
                self._service.verify_grant_token, config.server_device_id, grant_token
            )
            await self._enqueue_control_async(
                build_access_result(
                    request_id=request_id,
                    authorized=grant is not None,
                    grant_id=grant.grant_id if grant is not None else None,
                )
            )
            return
        if frame.frame_type == FrameType.PAIR_REQUEST:
            payload = decode_json_payload(frame)
            pending = PendingPairing(
                request_id=str(payload.get("requestId") or ""),
                server_device_id=str(payload.get("serverDeviceId") or config.server_device_id),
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
            )
            if pending.request_id:
                self._service.register_pair_request(pending)
            return
        if frame.frame_type == FrameType.DEVICE_AUTH_CHALLENGE:
            await self._handle_device_auth_challenge(frame)
            return
        if frame.frame_type == FrameType.DEVICE_AUTH_EXCHANGE:
            await self._handle_device_auth_exchange(frame)
            return
        if frame.frame_type == FrameType.HTTP_REQ_HEAD:
            await self._open_http_stream(frame, config)
            return
        if frame.frame_type == FrameType.HTTP_REQ_BODY:
            await self._feed_http_body(frame)
            return
        if frame.frame_type == FrameType.WS_OPEN:
            await self._open_ws_stream(frame, config)
            return
        if frame.frame_type == FrameType.WS_MSG:
            await self._feed_ws_msg(frame)
            return
        if frame.frame_type == FrameType.WS_CLOSE:
            await self._feed_ws_close(frame)
            return
        if frame.frame_type == FrameType.STREAM_WINDOW:
            payload = decode_json_payload(frame)
            delta = int(payload.get("deltaBytes") or 0)
            active = self._streams.get(frame.stream_id)
            if active is not None and active.flow_window is not None:
                active.flow_window.replenish(delta)
            return
        if frame.frame_type == FrameType.STREAM_RESET:
            await self._cancel_stream_async(frame.stream_id, send_reset=False)

    async def _handle_device_auth_challenge(self, frame: Frame) -> None:
        payload = decode_json_payload(frame)
        request_id = str(payload.get("requestId") or "")
        raw_device_id = payload.get("clientDeviceId")
        raw_mode = payload.get("accessMode")
        if not request_id or not isinstance(raw_device_id, str) or raw_mode != "gate":
            await self._enqueue_control_async(
                build_device_auth_challenge_result(
                    request_id=request_id,
                    ok=False,
                    error_code="invalid_device_auth",
                )
            )
            return
        try:
            challenge = await asyncio.to_thread(
                self._service.issue_device_auth_challenge,
                client_device_id=raw_device_id,
                access_mode="gate",
            )
        except DeviceAuthError as exc:
            await self._enqueue_control_async(
                build_device_auth_challenge_result(
                    request_id=request_id,
                    ok=False,
                    error_code=exc.code,
                )
            )
            return
        await self._enqueue_control_async(
            build_device_auth_challenge_result(
                request_id=request_id,
                ok=True,
                challenge_id=challenge.challenge_id,
                nonce=challenge.nonce,
                server_device_id=challenge.server_device_id,
                expires_at=format_rfc3339_utc(challenge.expires_at),
            )
        )

    async def _handle_device_auth_exchange(self, frame: Frame) -> None:
        payload = decode_json_payload(frame)
        request_id = str(payload.get("requestId") or "")
        raw_challenge_id = payload.get("challengeId")
        raw_device_id = payload.get("clientDeviceId")
        raw_signature = payload.get("signature")
        raw_mode = payload.get("accessMode")
        if (
            not request_id
            or not isinstance(raw_challenge_id, str)
            or not isinstance(raw_device_id, str)
            or not isinstance(raw_signature, str)
            or raw_mode != "gate"
        ):
            await self._enqueue_control_async(
                build_device_auth_exchange_result(
                    request_id=request_id,
                    ok=False,
                    error_code="invalid_device_auth",
                )
            )
            return
        try:
            grant, raw_token = await asyncio.to_thread(
                self._service.exchange_device_auth,
                challenge_id=raw_challenge_id,
                client_device_id=raw_device_id,
                signature=raw_signature,
                access_mode="gate",
            )
        except DeviceAuthError as exc:
            await self._enqueue_control_async(
                build_device_auth_exchange_result(
                    request_id=request_id,
                    ok=False,
                    error_code=exc.code,
                )
            )
            return
        await self._enqueue_control_async(
            build_device_auth_exchange_result(
                request_id=request_id,
                ok=True,
                grant_id=grant.grant_id,
                device_token=raw_token,
                server_device_id=grant.server_device_id,
            )
        )

    async def _open_http_stream(self, frame: Frame, config: RemoteInstanceConfig) -> None:
        stream_id = frame.stream_id
        if stream_id <= 0:
            return
        if len(self._streams) >= self._max_concurrent_streams:
            await self._enqueue_data_async(
                build_stream_reset(
                    stream_id,
                    code="upstream_timeout",
                    reason="Maximum concurrent streams reached",
                )
            )
            return

        payload = decode_json_payload(frame)
        grant_token = str(payload.get("grantToken") or "")
        grant = await asyncio.to_thread(
            self._service.verify_grant_token, config.server_device_id, grant_token
        )
        if grant is None:
            await self._enqueue_data_async(
                build_stream_reset(
                    stream_id,
                    code="grant_revoked",
                    reason="Device authorization revoked or missing",
                )
            )
            return

        method = str(payload.get("method") or "GET")
        path = str(payload.get("path") or "/")
        query = str(payload.get("query") or "")
        headers = payload.get("headers")
        scope = build_http_scope(
            method=method,
            path=path,
            query=query,
            headers=headers if isinstance(headers, list) else None,
        )
        receive_queue: asyncio.Queue[Message] = asyncio.Queue()
        if frame.is_fin:
            receive_queue.put_nowait({"type": "http.request", "body": b"", "more_body": False})
        flow_window = StreamFlowWindow(self._stream_window_bytes)
        task = asyncio.create_task(
            dispatch_http_stream(
                self._app,
                stream_id=stream_id,
                grant_id=grant.grant_id,
                scope=scope,
                receive_queue=receive_queue,
                send_frame=self._enqueue_priority_frame,
                flow_window=flow_window,
                max_chunk_bytes=self._max_chunk_bytes,
            )
        )
        self._register_stream(
            _ActiveStream(
                stream_id=stream_id,
                grant_id=grant.grant_id,
                kind="http",
                receive_queue=receive_queue,
                flow_window=flow_window,
                task=task,
            )
        )

    async def _feed_http_body(self, frame: Frame) -> None:
        active = self._streams.get(frame.stream_id)
        if active is None or active.kind != "http":
            return
        await active.receive_queue.put(
            {
                "type": "http.request",
                "body": frame.payload,
                "more_body": not frame.is_fin,
            }
        )
        active.received_bytes += len(frame.payload)
        if not frame.is_fin and active.received_bytes >= self._max_chunk_bytes:
            delta = active.received_bytes
            active.received_bytes = 0
            await self._enqueue_data_async(build_stream_window(frame.stream_id, delta))

    async def _open_ws_stream(self, frame: Frame, config: RemoteInstanceConfig) -> None:
        stream_id = frame.stream_id
        if stream_id <= 0:
            return
        if len(self._streams) >= self._max_concurrent_streams:
            await self._enqueue_data_async(
                build_stream_reset(
                    stream_id,
                    code="upstream_timeout",
                    reason="Maximum concurrent streams reached",
                )
            )
            return

        payload = decode_json_payload(frame)
        grant_token = str(payload.get("grantToken") or "")
        grant = await asyncio.to_thread(
            self._service.verify_grant_token, config.server_device_id, grant_token
        )
        if grant is None:
            await self._enqueue_data_async(
                build_stream_reset(
                    stream_id,
                    code="grant_revoked",
                    reason="Device authorization revoked or missing",
                )
            )
            return

        path = str(payload.get("path") or "/")
        query = str(payload.get("query") or "")
        headers = payload.get("headers")
        scope = build_websocket_scope(
            path=path,
            query=query,
            headers=headers if isinstance(headers, list) else None,
        )
        receive_queue: asyncio.Queue[Message] = asyncio.Queue()
        receive_queue.put_nowait({"type": "websocket.connect"})
        task = asyncio.create_task(
            dispatch_websocket_stream(
                self._app,
                stream_id=stream_id,
                grant_id=grant.grant_id,
                scope=scope,
                receive_queue=receive_queue,
                send_frame=self._enqueue_priority_frame,
            )
        )
        self._register_stream(
            _ActiveStream(
                stream_id=stream_id,
                grant_id=grant.grant_id,
                kind="ws",
                receive_queue=receive_queue,
                flow_window=None,
                task=task,
            )
        )

    async def _feed_ws_msg(self, frame: Frame) -> None:
        active = self._streams.get(frame.stream_id)
        if active is None or active.kind != "ws":
            return
        if frame.is_binary:
            await active.receive_queue.put({"type": "websocket.receive", "bytes": frame.payload})
        else:
            await active.receive_queue.put(
                {
                    "type": "websocket.receive",
                    "text": frame.payload.decode("utf-8", errors="replace"),
                }
            )

    async def _feed_ws_close(self, frame: Frame) -> None:
        active = self._streams.get(frame.stream_id)
        if active is None or active.kind != "ws":
            return
        code = 1000
        if frame.payload:
            with contextlib.suppress(ProtocolError, ValueError, TypeError):
                payload = decode_json_payload(frame)
                code = int(payload.get("code") or 1000)
        await active.receive_queue.put({"type": "websocket.disconnect", "code": code})

    def _register_stream(self, stream: _ActiveStream) -> None:
        self._streams[stream.stream_id] = stream
        self._grant_streams.setdefault(stream.grant_id, set()).add(stream.stream_id)
        stream.task.add_done_callback(partial(self._on_stream_done, stream.stream_id))

    def _on_stream_done(self, stream_id: int, _task: asyncio.Task[None]) -> None:
        self._cleanup_stream(stream_id)

    def _cleanup_stream(self, stream_id: int) -> None:
        stream = self._streams.pop(stream_id, None)
        if stream is None:
            return
        if stream.flow_window is not None:
            stream.flow_window.close()
        bucket = self._grant_streams.get(stream.grant_id)
        if bucket is not None:
            bucket.discard(stream_id)
            if not bucket:
                self._grant_streams.pop(stream.grant_id, None)

    async def _cancel_stream_async(
        self,
        stream_id: int,
        *,
        send_reset: bool,
        code: str = "grant_revoked",
        reason: str = "",
    ) -> None:
        stream = self._streams.get(stream_id)
        if stream is None:
            return
        if stream.kind == "http":
            with contextlib.suppress(Exception):
                stream.receive_queue.put_nowait({"type": "http.disconnect"})
        else:
            with contextlib.suppress(Exception):
                stream.receive_queue.put_nowait({"type": "websocket.disconnect", "code": 1008})
        if stream.flow_window is not None:
            stream.flow_window.close()
        if not stream.task.done():
            stream.task.cancel()
            with contextlib.suppress(asyncio.CancelledError, Exception):
                await stream.task
        self._cleanup_stream(stream_id)
        if send_reset:
            await self._enqueue_data_async(build_stream_reset(stream_id, code=code, reason=reason))

    async def _revoke_grant_streams_async(self, grant_id: str) -> None:
        stream_ids = list(self._grant_streams.get(grant_id, ()))
        for stream_id in stream_ids:
            await self._cancel_stream_async(
                stream_id,
                send_reset=True,
                code="grant_revoked",
                reason="Device authorization revoked",
            )
        await self._enqueue_control_async(build_grant_revoked(grant_id))

    async def _cancel_all_streams_async(self, *, code: str, reason: str) -> None:
        stream_ids = list(self._streams.keys())
        for stream_id in stream_ids:
            await self._cancel_stream_async(
                stream_id,
                send_reset=False,
                code=code,
                reason=reason,
            )
