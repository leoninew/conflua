import logging
from concurrent.futures import Future, ThreadPoolExecutor
from threading import Event, Thread
from time import monotonic

from conflua.application.delivery.ports import DeliveryCoordinator
from conflua.application.dto.delivery import ActivationWork, ClaimedDelivery, DeliveryOutcome
from conflua.infrastructure.dispatch.lock import DispatchLock


class DeliveryRunner:
    def __init__(
        self,
        coordinator: DeliveryCoordinator,
        lock: DispatchLock,
        logger: logging.Logger,
        concurrency: int,
        lock_verify_interval: float = 30.0,
        close_timeout: float = 5.0,
        slow_poll_warning_seconds: float = 10.0,
    ) -> None:
        self.coordinator = coordinator
        self.lock = lock
        self.logger = logger
        self.concurrency = concurrency
        self.lock_verify_interval = lock_verify_interval
        self.close_timeout = close_timeout
        self.slow_poll_warning_seconds = slow_poll_warning_seconds
        self.stop = Event()
        self.thread = Thread(target=self._run, name="conflua-dispatch", daemon=True)

    def start(self) -> None:
        self.thread.start()

    def close(self) -> None:
        self.stop.set()
        self.thread.join(timeout=self.close_timeout)
        if self.thread.is_alive():
            self.logger.warning(
                "Queue dispatcher thread did not exit within timeout thread=%s timeout_seconds=%s",
                self.thread.name,
                self.close_timeout,
            )

    def collect(self, future: Future[DeliveryOutcome | None]) -> DeliveryOutcome | None:
        try:
            return future.result()
        except Exception:
            self.logger.exception("Unable to finish a delivery task")
            return None

    def _warn_if_slow(self, stage: str, started_at: float) -> None:
        elapsed = monotonic() - started_at
        if elapsed > self.slow_poll_warning_seconds:
            self.logger.warning(
                "Slow dispatch poll stage=%s duration_ms=%.1f",
                stage,
                elapsed * 1000,
            )

    def _claim_activation(self, excluded: frozenset[str]) -> ActivationWork | None:
        started_at = monotonic()
        try:
            return self.coordinator.claim_activation_work(excluded)
        finally:
            self._warn_if_slow("claim_activation_work", started_at)

    def _claim_delivery(self, excluded: frozenset[str]) -> ClaimedDelivery | None:
        started_at = monotonic()
        try:
            return self.coordinator.claim_delivery(excluded)
        finally:
            self._warn_if_slow("claim_delivery", started_at)

    def _run(self) -> None:
        lost_lock = False
        lock_held = False
        try:
            while not self.stop.is_set():
                while not self.stop.is_set():
                    if self.lock.acquire():
                        lock_held = True
                        break
                    self.stop.wait(0.5)
                if not lock_held:
                    return
                if self.stop.is_set():
                    lock_held = False
                    self.lock.release()
                    return
                if lost_lock:
                    self.logger.info("Queue dispatcher reacquired dispatch lock")
                    lost_lock = False
                try:
                    self.coordinator.recover()
                except Exception:
                    self.logger.exception("Unable to recover deliveries; releasing dispatch lock")
                    lock_held = False
                    self.lock.release()
                    if not self.stop.is_set():
                        self.stop.wait(0.5)
                    continue
                try:
                    with ThreadPoolExecutor(max_workers=self.concurrency) as pool:
                        active: set[Future[DeliveryOutcome | None]] = set()
                        observations: dict[Future[DeliveryOutcome | None], str] = {}
                        submissions: dict[Future[DeliveryOutcome | None], str] = {}
                        pending_results: dict[str, tuple[DeliveryOutcome, float]] = {}
                        due_observations: dict[str, set[str]] = {}
                        next_observation = monotonic()
                        next_lock_verify = monotonic() + self.lock_verify_interval
                        prefer_observation = True
                        prefer_activation = True
                        prefer_result = True
                        while not self.stop.is_set():
                            if monotonic() >= next_lock_verify:
                                if not self.lock.verify():
                                    self.logger.warning(
                                        "Queue dispatcher lost dispatch lock; draining active tasks"
                                    )
                                    lost_lock = True
                                    break
                                next_lock_verify = monotonic() + self.lock_verify_interval
                            done = {future for future in active if future.done()}
                            for future in done:
                                outcome = self.collect(future)
                                observations.pop(future, None)
                                submissions.pop(future, None)
                                if outcome is not None:
                                    pending_results[outcome.work.delivery.target_session_id] = (
                                        outcome,
                                        monotonic() + 1,
                                    )
                            active -= done
                            if monotonic() >= next_observation:
                                started_at = monotonic()
                                try:
                                    pending = self.coordinator.unconfirmed_inputs()
                                except Exception:
                                    self.logger.exception("Unable to read unconfirmed inputs")
                                else:
                                    due_observations = {
                                        session_id: pending[session_id]
                                        for session_id in due_observations
                                        if session_id in pending
                                    }
                                    for session_id, client_ids in pending.items():
                                        if session_id not in observations.values():
                                            due_observations[session_id] = client_ids
                                finally:
                                    self._warn_if_slow("unconfirmed_inputs", started_at)
                                next_observation = monotonic() + 2
                            while len(active) < self.concurrency and not self.stop.is_set():
                                ready_result = next(
                                    (
                                        session_id
                                        for session_id, (_, due) in pending_results.items()
                                        if due <= monotonic()
                                    ),
                                    None,
                                )
                                if (
                                    ready_result is not None
                                    and prefer_result
                                    and (not due_observations or not prefer_observation)
                                ):
                                    outcome, _ = pending_results.pop(ready_result)
                                    future = pool.submit(self.coordinator.complete, outcome)
                                    active.add(future)
                                    submissions[future] = ready_result
                                    prefer_result = False
                                    prefer_observation = True
                                    continue
                                work = None
                                if not due_observations or not prefer_observation:
                                    try:
                                        excluded = frozenset(submissions.values()) | frozenset(
                                            pending_results
                                        )
                                        activation = None
                                        if prefer_activation:
                                            activation = self._claim_activation(excluded)
                                            if activation is None:
                                                work = self._claim_delivery(excluded)
                                        else:
                                            work = self._claim_delivery(excluded)
                                            if work is None:
                                                activation = self._claim_activation(excluded)
                                        if activation is not None:
                                            future = pool.submit(
                                                self.coordinator.check_activation, activation
                                            )
                                            active.add(future)
                                            submissions[future] = activation.session_id
                                            prefer_observation = True
                                            prefer_activation = False
                                            prefer_result = True
                                            continue
                                    except Exception:
                                        self.logger.exception("Unable to claim a delivery")
                                if work is not None:
                                    future = pool.submit(self.coordinator.submit, work)
                                    active.add(future)
                                    submissions[future] = work.delivery.target_session_id
                                    prefer_observation = True
                                    prefer_activation = True
                                    prefer_result = True
                                elif ready_result is not None and (
                                    not due_observations or not prefer_observation
                                ):
                                    outcome, _ = pending_results.pop(ready_result)
                                    future = pool.submit(self.coordinator.complete, outcome)
                                    active.add(future)
                                    submissions[future] = ready_result
                                    prefer_result = False
                                    prefer_observation = True
                                elif due_observations:
                                    session_id = next(iter(due_observations))
                                    future = pool.submit(
                                        self.coordinator.observe,
                                        session_id,
                                        due_observations.pop(session_id),
                                    )
                                    active.add(future)
                                    observations[future] = session_id
                                    prefer_observation = False
                                else:
                                    break
                            self.stop.wait(0.2)
                        for future in active:
                            self.collect(future)
                finally:
                    if lock_held:
                        lock_held = False
                        self.lock.release()
        except Exception:
            self.logger.exception("Queue dispatcher stopped")
        finally:
            if lock_held:
                self.lock.release()
