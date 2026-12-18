from __future__ import annotations

import asyncio
import concurrent.futures
import contextlib
import logging
import threading
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any, overload

from conflua.application.dto.remote_access import (
    PairingApprovalResult,
    RemoteGateway,
    RemoteInstanceConfig,
    TunnelStatus,
    aggregate_tunnel_statuses,
    default_gateway_label,
    stable_gateway_id,
    validate_gate_url,
)
from conflua.application.errors.remote_access import InvalidRemoteConfigError
from conflua.infrastructure.remote_access.asgi_dispatch import ASGIApp
from conflua.infrastructure.remote_access.protocol import (
    HEARTBEAT_INTERVAL_SECONDS,
    HEARTBEAT_TIMEOUT_SECONDS,
    MAX_CHUNK_BYTES,
    MAX_CONCURRENT_STREAMS,
    STREAM_WINDOW_BYTES,
)
from conflua.infrastructure.remote_access.tunnel import (
    ConnectFn,
    RemoteAccessTunnelClient,
    _default_connect,
)

if TYPE_CHECKING:
    from conflua.application.remote_access.service import RemoteAccessService

logger = logging.getLogger("conflua.remote_access.tunnel_pool")


@dataclass
class _GatewayTunnelEntry:
    gateway_id: str
    url: str
    server_device_id: str
    device_secret: str
    client: RemoteAccessTunnelClient


class RemoteAccessTunnelPool:
    """Manages one independent outbound RemoteAccessTunnelClient per enabled gateway."""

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
        self._connect_fn = connect_fn
        self._heartbeat_interval_seconds = heartbeat_interval_seconds
        self._heartbeat_timeout_seconds = heartbeat_timeout_seconds
        self._reconnect_base_seconds = reconnect_base_seconds
        self._reconnect_max_seconds = reconnect_max_seconds
        self._max_concurrent_streams = max_concurrent_streams
        self._stream_window_bytes = stream_window_bytes
        self._max_chunk_bytes = max_chunk_bytes

        self._lock = threading.Lock()
        self._loop = loop
        self._closed = False
        self._desired_config = RemoteInstanceConfig()
        self._entries: dict[str, _GatewayTunnelEntry] = {}
        self._retiring_tasks: set[asyncio.Task[None]] = set()
        self._retiring_futures: set[concurrent.futures.Future[None]] = set()

    def _create_client(
        self,
        gateway_id: str,
        *,
        loop: asyncio.AbstractEventLoop | None,
    ) -> RemoteAccessTunnelClient:
        return RemoteAccessTunnelClient(
            self._app,
            self._service,
            gateway_id=gateway_id,
            loop=loop,
            connect_fn=self._connect_fn,
            heartbeat_interval_seconds=self._heartbeat_interval_seconds,
            heartbeat_timeout_seconds=self._heartbeat_timeout_seconds,
            reconnect_base_seconds=self._reconnect_base_seconds,
            reconnect_max_seconds=self._reconnect_max_seconds,
            max_concurrent_streams=self._max_concurrent_streams,
            stream_window_bytes=self._stream_window_bytes,
            max_chunk_bytes=self._max_chunk_bytes,
        )

    @staticmethod
    def _single_gateway_config(
        config: RemoteInstanceConfig,
        gateway: RemoteGateway,
    ) -> RemoteInstanceConfig:
        return RemoteInstanceConfig(
            enabled=True,
            gate_url=gateway.url,
            server_device_id=config.server_device_id,
            device_secret=config.device_secret,
            updated_at=config.updated_at,
            gateways=(gateway,),
        )

    @staticmethod
    def _resolve_desired_gateways(config: RemoteInstanceConfig) -> list[RemoteGateway]:
        desired = [gw for gw in config.gateways if gw.enabled]
        if desired:
            return desired
        if config.enabled and config.gate_url:
            try:
                normalized = validate_gate_url(config.gate_url)
            except InvalidRemoteConfigError:
                normalized = config.gate_url
            return [
                RemoteGateway(
                    id=stable_gateway_id(normalized),
                    label=default_gateway_label(normalized),
                    url=normalized,
                    enabled=True,
                )
            ]
        return []

    def attach_loop(self, loop: asyncio.AbstractEventLoop) -> None:
        with self._lock:
            self._loop = loop
            closed = self._closed
            clients = [entry.client for entry in self._entries.values()]
            desired = self._desired_config
        if closed:
            return
        if clients:
            for client in clients:
                client.attach_loop(loop)
        elif desired.mode_enabled("gate"):
            self.apply_config(desired)

    def status_by_gateway(self) -> dict[str, TunnelStatus]:
        with self._lock:
            entries = list(self._entries.items())
        return {gateway_id: entry.client.status() for gateway_id, entry in entries}

    def status(self) -> TunnelStatus:
        return aggregate_tunnel_statuses(list(self.status_by_gateway().values()))

    def apply_config(self, config: RemoteInstanceConfig) -> None:
        desired_gateways = self._resolve_desired_gateways(config)
        desired_by_id = {gw.id: gw for gw in desired_gateways}

        to_retire: list[RemoteAccessTunnelClient] = []
        to_apply: list[tuple[RemoteAccessTunnelClient, RemoteInstanceConfig]] = []

        with self._lock:
            if self._closed:
                return
            self._desired_config = config
            loop = self._loop

            stale_ids = [gw_id for gw_id in self._entries if gw_id not in desired_by_id]
            for gw_id in stale_ids:
                to_retire.append(self._entries.pop(gw_id).client)

            reordered: dict[str, _GatewayTunnelEntry] = {}
            for gw in desired_gateways:
                single_cfg = self._single_gateway_config(config, gw)
                existing = self._entries.get(gw.id)
                if existing is None:
                    client = self._create_client(gw.id, loop=loop)
                    entry = _GatewayTunnelEntry(
                        gateway_id=gw.id,
                        url=gw.url,
                        server_device_id=config.server_device_id,
                        device_secret=config.device_secret,
                        client=client,
                    )
                    reordered[gw.id] = entry
                    to_apply.append((client, single_cfg))
                elif (
                    existing.url != gw.url
                    or existing.server_device_id != config.server_device_id
                    or existing.device_secret != config.device_secret
                ):
                    existing.url = gw.url
                    existing.server_device_id = config.server_device_id
                    existing.device_secret = config.device_secret
                    reordered[gw.id] = existing
                    to_apply.append((existing.client, single_cfg))
                else:
                    reordered[gw.id] = existing
            self._entries = reordered

        for client in to_retire:
            self._retire_client(client, loop=loop)
        for client, single_cfg in to_apply:
            client.apply_config(single_cfg)

    def _retire_client(
        self,
        client: RemoteAccessTunnelClient,
        *,
        loop: asyncio.AbstractEventLoop | None,
    ) -> None:
        client.mark_closing()
        if loop is None or loop.is_closed():
            return
        try:
            running = asyncio.get_running_loop()
        except RuntimeError:
            running = None
        if running is loop:
            task = loop.create_task(client.close_async())
            with self._lock:
                self._retiring_tasks.add(task)
            task.add_done_callback(self._on_retire_task_done)
        else:
            future = asyncio.run_coroutine_threadsafe(client.close_async(), loop)
            with self._lock:
                self._retiring_futures.add(future)
            future.add_done_callback(self._on_retire_future_done)

    def _on_retire_task_done(self, task: asyncio.Task[None]) -> None:
        with self._lock:
            self._retiring_tasks.discard(task)
        if not task.cancelled():
            exc = task.exception()
            if exc is not None:
                logger.warning("Retiring gateway tunnel close failed", exc_info=exc)

    def _on_retire_future_done(self, future: concurrent.futures.Future[None]) -> None:
        with self._lock:
            self._retiring_futures.discard(future)
        if not future.cancelled():
            exc = future.exception()
            if exc is not None:
                logger.warning("Retiring gateway tunnel close failed", exc_info=exc)

    def reconnect_gateway(self, gateway_id: str) -> None:
        with self._lock:
            if self._closed:
                return
            entry = self._entries.get(gateway_id)
            desired = self._desired_config
        if entry is not None:
            entry.client.reconnect()
        elif desired.gateway_enabled(gateway_id):
            self.apply_config(desired)

    @overload
    def send_pair_decision(
        self,
        result_or_gateway_id: PairingApprovalResult,
        result: None = None,
        /,
        *,
        gateway_id: str | None = None,
    ) -> None: ...

    @overload
    def send_pair_decision(
        self,
        result_or_gateway_id: str,
        result: PairingApprovalResult,
        /,
        *,
        gateway_id: None = None,
    ) -> None: ...

    def send_pair_decision(
        self,
        result_or_gateway_id: PairingApprovalResult | str,
        result: PairingApprovalResult | None = None,
        /,
        *,
        gateway_id: str | None = None,
    ) -> None:
        if isinstance(result_or_gateway_id, str):
            if result is None:
                raise TypeError("result is required when gateway_id is provided positionally")
            target_gateway_id: str | None = result_or_gateway_id
            decision = result
        else:
            target_gateway_id = gateway_id
            decision = result_or_gateway_id

        target_client: RemoteAccessTunnelClient | None = None
        with self._lock:
            if self._closed:
                return
            if target_gateway_id is not None:
                entry = self._entries.get(target_gateway_id)
                target_client = entry.client if entry is not None else None
            elif len(self._entries) == 1:
                target_client = next(iter(self._entries.values())).client
            elif self._desired_config.gate_url:
                for entry in self._entries.values():
                    if entry.url == self._desired_config.gate_url:
                        target_client = entry.client
                        break
        if target_client is not None:
            target_client.send_pair_decision(decision)

    def revoke_grant_streams(self, grant_id: str) -> None:
        with self._lock:
            clients = [entry.client for entry in self._entries.values()]
        for client in clients:
            client.revoke_grant_streams(grant_id)

    async def close_async(self) -> None:
        with self._lock:
            self._closed = True
            clients = [entry.client for entry in self._entries.values()]
            self._entries.clear()
            retiring_tasks = list(self._retiring_tasks)
            retiring_futures = list(self._retiring_futures)
        for client in clients:
            client.mark_closing()
        if clients:
            await asyncio.gather(
                *(client.close_async() for client in clients),
                return_exceptions=True,
            )
        if retiring_tasks:
            await asyncio.gather(*retiring_tasks, return_exceptions=True)
        for fut in retiring_futures:
            if not fut.done():
                with contextlib.suppress(Exception):
                    await asyncio.wrap_future(fut)

    def close(self) -> None:
        with self._lock:
            if self._closed:
                return
            self._closed = True
            loop = self._loop
            clients = [entry.client for entry in self._entries.values()]
            self._entries.clear()
            retiring_tasks = list(self._retiring_tasks)
            retiring_futures = list(self._retiring_futures)
        for client in clients:
            client.mark_closing()
        if loop is None or loop.is_closed():
            return
        try:
            running = asyncio.get_running_loop()
        except RuntimeError:
            running = None
        if running is loop:
            for client in clients:
                loop.create_task(client.close_async())
            return

        async def _close_all() -> None:
            if clients:
                await asyncio.gather(
                    *(client.close_async() for client in clients),
                    return_exceptions=True,
                )
            if retiring_tasks:
                await asyncio.gather(*retiring_tasks, return_exceptions=True)

        future = asyncio.run_coroutine_threadsafe(_close_all(), loop)
        with contextlib.suppress(Exception):
            future.result(timeout=3.0)
        for fut in retiring_futures:
            if not fut.done():
                with contextlib.suppress(Exception):
                    fut.result(timeout=1.0)

    def get_client(self, gateway_id: str) -> RemoteAccessTunnelClient | None:
        with self._lock:
            entry = self._entries.get(gateway_id)
            return entry.client if entry is not None else None

    @property
    def active_gateway_ids(self) -> tuple[str, ...]:
        with self._lock:
            return tuple(self._entries.keys())

    def _debug_snapshot(self) -> dict[str, Any]:
        with self._lock:
            return {
                gw_id: {
                    "url": entry.url,
                    "status": entry.client.status().connection_status,
                }
                for gw_id, entry in self._entries.items()
            }
