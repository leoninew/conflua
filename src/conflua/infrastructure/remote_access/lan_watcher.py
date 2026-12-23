from __future__ import annotations

import logging
import threading
from collections.abc import Callable, Sequence

from conflua.application.dto.remote_access import LanInterface, LanListenerStatus
from conflua.infrastructure.remote_access.lan_network import active_lan_interfaces

logger = logging.getLogger("conflua.remote_access.lan_watcher")

DEFAULT_LAN_WATCH_INTERVAL_SECONDS = 15.0
_STOP_TIMEOUT_SECONDS = 2.0


class LanInterfaceWatcher:
    """Periodically detect active LAN/virtual interface IP drift and reconcile listener bindings."""

    def __init__(
        self,
        *,
        is_enabled_fn: Callable[[], bool],
        reconcile_fn: Callable[[Sequence[LanInterface]], LanListenerStatus],
        get_status_fn: Callable[[], LanListenerStatus] | None = None,
        interfaces_fn: Callable[[], list[LanInterface]] = active_lan_interfaces,
        interval_seconds: float = DEFAULT_LAN_WATCH_INTERVAL_SECONDS,
    ) -> None:
        self._is_enabled_fn = is_enabled_fn
        self._reconcile_fn = reconcile_fn
        self._get_status_fn = get_status_fn
        self._interfaces_fn = interfaces_fn
        self._interval_seconds = max(0.05, interval_seconds)
        self._stop_event = threading.Event()
        self._lock = threading.Lock()
        self._thread: threading.Thread | None = None
        self._closed = False
        self._last_status: LanListenerStatus | None = None

    def start(self) -> None:
        with self._lock:
            if self._closed:
                return
            if self._thread is not None and self._thread.is_alive():
                return
            self._stop_event.clear()
            thread = threading.Thread(
                target=self._run,
                name="conflua-lan-watcher",
                daemon=True,
            )
            self._thread = thread
            thread.start()

    def poll_once(self) -> LanListenerStatus | None:
        if self._stop_event.is_set():
            return None
        try:
            if not self._is_enabled_fn():
                return None
            before = self._get_status_fn() if self._get_status_fn is not None else self._last_status
            interfaces = list(self._interfaces_fn())
            after = self._reconcile_fn(interfaces)
        except Exception:
            logger.warning("LAN interface drift check failed", exc_info=True)
            return None
        self._last_status = after
        if before is not None and (
            before.status != after.status or before.listening_hosts != after.listening_hosts
        ):
            logger.info(
                "LAN listener reconciled status=%s->%s hosts=%s->%s",
                before.status,
                after.status,
                ",".join(before.listening_hosts) or "-",
                ",".join(after.listening_hosts) or "-",
            )
        return after

    def _run(self) -> None:
        while not self._stop_event.wait(self._interval_seconds):
            self.poll_once()

    def close(self) -> None:
        with self._lock:
            self._closed = True
            thread = self._thread
            self._stop_event.set()
        if thread is not None and thread is not threading.current_thread():
            thread.join(timeout=_STOP_TIMEOUT_SECONDS)
        with self._lock:
            if self._thread is thread and (thread is None or not thread.is_alive()):
                self._thread = None
