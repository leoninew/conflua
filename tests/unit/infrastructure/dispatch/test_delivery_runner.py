import logging
import re
from collections.abc import Callable, Iterator
from concurrent.futures import Future
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest
from sqlalchemy.exc import OperationalError

from conflua.application.delivery.service import DeliveryService
from conflua.application.dto.delivery import ActivationWork, ClaimedDelivery, DeliveryOutcome
from conflua.infrastructure.dispatch.delivery import DeliveryRunner
from conflua.infrastructure.dispatch.dependencies import create_delivery_runner
from conflua.infrastructure.dispatch.lock import PostgresDispatchLease, SubmitterLock


@pytest.mark.parametrize("concurrency", [1, 4])
@pytest.mark.parametrize("mode", ["both", "only-observe", "only-submit", "failure"])
def test_dispatch_fairness_remains_bounded_without_real_waits(
    monkeypatch: pytest.MonkeyPatch, concurrency: int, mode: str
) -> None:
    coordinator = Mock(spec=DeliveryService)
    coordinator.claim_activation_work.return_value = None
    lock = Mock(spec=SubmitterLock)
    lock.acquire.return_value = True
    lock.verify.return_value = True
    coordinator.claim_delivery.return_value = (
        None if mode == "only-observe" else Mock(spec=ClaimedDelivery)
    )
    if mode != "only-observe":
        coordinator.claim_delivery.return_value.delivery = Mock(target_session_id="target")
    coordinator.unconfirmed_inputs.return_value = (
        {} if mode == "only-submit" else {"first": {"one"}, "second": {"two"}, "third": {"three"}}
    )
    pool = MagicMock()
    pool.__enter__.return_value = pool
    runner = DeliveryRunner(coordinator, lock, logging.getLogger("tests.runner"), concurrency)
    stop = Mock()
    runner.stop = stop
    ticks = 0
    tasks: list[tuple[str, str | None, Future[None]]] = []

    def submit(operation: Callable[..., None], *args: object) -> Future[None]:
        in_flight = [task for task in tasks if not task[2].done()]
        assert len(in_flight) < concurrency
        session_id = None
        kind = "submit"
        if operation is coordinator.observe:
            kind = "observe"
            assert isinstance(args[0], str)
            session_id = args[0]
            assert not any(task[1] == session_id for task in in_flight)
        future: Future[None] = Future()
        tasks.append((kind, session_id, future))
        return future

    def advance(timeout: float) -> None:
        nonlocal ticks
        ticks += 1
        for kind, _, future in tasks:
            if not future.done():
                if mode == "failure" and kind == "observe":
                    future.set_exception(RuntimeError("Observation failed"))
                else:
                    future.set_result(None)

    stop.is_set.side_effect = lambda: ticks >= 12
    stop.wait.side_effect = advance
    pool.submit.side_effect = submit
    monkeypatch.setattr(
        "conflua.infrastructure.dispatch.delivery.ThreadPoolExecutor", lambda **_: pool
    )
    monkeypatch.setattr("conflua.infrastructure.dispatch.delivery.monotonic", lambda: ticks * 3.0)

    runner._run()

    kinds = [kind for kind, _, _ in tasks]
    if mode in {"both", "failure"}:
        assert "observe" in kinds and "submit" in kinds
        assert all(
            previous != following for previous, following in zip(kinds, kinds[1:], strict=False)
        )
        assert [session_id for kind, session_id, _ in tasks if kind == "observe"][:3] == [
            "first",
            "second",
            "third",
        ]
    elif mode == "only-observe":
        assert set(kinds) == {"observe"}
    else:
        assert set(kinds) == {"submit"}
    coordinator.recover.assert_called_once_with()
    lock.release.assert_called_once_with()
    assert all(future.done() for _, _, future in tasks)


@pytest.mark.parametrize("concurrency", [1, 4])
@pytest.mark.parametrize("include_save", [False, True])
def test_due_first_activation_checks_cannot_starve_submissions_or_observations(
    monkeypatch: pytest.MonkeyPatch, concurrency: int, include_save: bool
) -> None:
    coordinator = Mock(spec=DeliveryService)
    lock = Mock(spec=SubmitterLock)
    lock.acquire.return_value = True
    lock.verify.return_value = True
    work = Mock(spec=ClaimedDelivery)
    work.delivery = Mock(target_session_id="pending")
    unsaved = Mock(spec=ClaimedDelivery)
    unsaved.delivery = Mock(target_session_id="unsaved")
    pending_result = DeliveryOutcome(unsaved)
    unsaved_claimed = False
    activation = ActivationWork("activation", "client", "queued")

    def claim(excluded: frozenset[str]) -> ClaimedDelivery | None:
        nonlocal unsaved_claimed
        if include_save and not unsaved_claimed:
            unsaved_claimed = True
            return unsaved
        return None if "pending" in excluded else work

    coordinator.claim_delivery.side_effect = claim
    coordinator.claim_activation_work.side_effect = lambda excluded: (
        None if "activation" in excluded else activation
    )
    coordinator.unconfirmed_inputs.return_value = {"observer": {"client"}}
    pool = MagicMock()
    pool.__enter__.return_value = pool
    runner = DeliveryRunner(coordinator, lock, logging.getLogger("tests.runner"), concurrency)
    stop = Mock()
    runner.stop = stop
    ticks = 0
    tasks: list[tuple[str, Future[DeliveryOutcome | None], DeliveryOutcome | None]] = []
    scheduled_at: list[tuple[int, str]] = []

    def submit(operation: object, *args: object) -> Future[DeliveryOutcome | None]:
        kind = (
            "activation"
            if operation is coordinator.check_activation
            else "submit"
            if operation is coordinator.submit
            else "save"
            if operation is coordinator.complete
            else "observe"
        )
        future: Future[DeliveryOutcome | None] = Future()
        result = pending_result if operation is coordinator.complete or args[0] is unsaved else None
        tasks.append((kind, future, result))
        scheduled_at.append((ticks, "initial-save" if args[0] is unsaved else kind))
        return future

    def advance(timeout: float) -> None:
        nonlocal ticks
        ticks += 1
        for _, future, result in tasks:
            if not future.done():
                future.set_result(result)

    stop.is_set.side_effect = lambda: ticks >= 24
    stop.wait.side_effect = advance
    pool.submit.side_effect = submit
    monkeypatch.setattr(
        "conflua.infrastructure.dispatch.delivery.ThreadPoolExecutor", lambda **_: pool
    )
    monkeypatch.setattr("conflua.infrastructure.dispatch.delivery.monotonic", lambda: ticks * 3.0)

    runner._run()

    kinds = [kind for kind, _, _ in tasks]
    assert set(kinds) == (
        {"activation", "submit", "observe", "save"}
        if include_save
        else {"activation", "submit", "observe"}
    )
    writes = [kind for kind in kinds if kind in {"activation", "submit"}]
    assert kinds.count("observe") >= 3 and writes.count("submit") >= 3
    required = {"activation", "submit", "observe"} | ({"save"} if include_save else set())
    for start in range(13):
        assert required <= {kind for tick, kind in scheduled_at if start <= tick < start + 12}
    assert all(future.done() for _, future, _ in tasks)


def test_due_observations_survive_full_capacity_until_a_slot_is_released(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    coordinator = Mock(spec=DeliveryService)
    coordinator.claim_activation_work.return_value = None
    coordinator.claim_delivery.return_value = Mock(spec=ClaimedDelivery)
    coordinator.claim_delivery.return_value.delivery = Mock(target_session_id="target")
    coordinator.unconfirmed_inputs.side_effect = [
        {},
        {"session": {"client"}},
        {"session": {"client"}},
    ]
    lock = Mock(spec=SubmitterLock)
    lock.acquire.return_value = True
    lock.verify.return_value = True
    pool = MagicMock()
    pool.__enter__.return_value = pool
    runner = DeliveryRunner(coordinator, lock, logging.getLogger("tests.runner"), 1)
    stop = Mock()
    runner.stop = stop
    ticks = 0
    operations: list[Callable[..., None]] = []
    futures: list[Future[None]] = []

    def submit(operation: Callable[..., None], *args: object) -> Future[None]:
        operations.append(operation)
        future: Future[None] = Future()
        futures.append(future)
        return future

    def advance(timeout: float) -> None:
        nonlocal ticks
        ticks += 1
        if ticks >= 2:
            for future in futures:
                if not future.done():
                    future.set_result(None)

    stop.is_set.side_effect = lambda: ticks >= 3
    stop.wait.side_effect = advance
    pool.submit.side_effect = submit
    monkeypatch.setattr(
        "conflua.infrastructure.dispatch.delivery.ThreadPoolExecutor", lambda **_: pool
    )
    monkeypatch.setattr("conflua.infrastructure.dispatch.delivery.monotonic", lambda: ticks * 3.0)

    runner._run()

    assert operations == [coordinator.submit, coordinator.observe]
    lock.release.assert_called_once_with()


@pytest.mark.parametrize("stage", ["activation", "save-retry"])
def test_session_stays_owned_until_activation_or_original_result_save_finishes(
    monkeypatch: pytest.MonkeyPatch, stage: str
) -> None:
    coordinator = Mock(spec=DeliveryService)
    coordinator.claim_activation_work.return_value = None
    lock = Mock(spec=SubmitterLock)
    lock.acquire.return_value = True
    lock.verify.return_value = True
    coordinator.unconfirmed_inputs.return_value = {}
    first = Mock(spec=ClaimedDelivery)
    first.delivery = Mock(target_session_id="target")
    following = Mock(spec=ClaimedDelivery)
    following.delivery = Mock(target_session_id="target")
    other = Mock(spec=ClaimedDelivery)
    other.delivery = Mock(target_session_id="other")
    outcome = DeliveryOutcome(first)
    pool = MagicMock()
    pool.__enter__.return_value = pool
    runner = DeliveryRunner(coordinator, lock, logging.getLogger("tests.runner"), 2)
    stop = Mock()
    runner.stop = stop
    ticks = 0
    claimed: list[object] = []
    tasks: list[tuple[object, object, Future[DeliveryOutcome | None]]] = []
    exclusions: list[tuple[int, frozenset[str]]] = []

    def claim(excluded: frozenset[str]) -> ClaimedDelivery | None:
        exclusions.append((ticks, excluded))
        if first not in claimed:
            claimed.append(first)
            return first
        if other not in claimed:
            claimed.append(other)
            return other
        if ticks < 4:
            assert "target" in excluded
        elif following not in claimed and "target" not in excluded:
            claimed.append(following)
            return following
        return None

    def submit(operation: object, argument: object) -> Future[DeliveryOutcome | None]:
        future: Future[DeliveryOutcome | None] = Future()
        tasks.append((operation, argument, future))
        return future

    def advance(timeout: float) -> None:
        nonlocal ticks
        ticks += 1
        for operation, argument, future in tasks:
            if future.done():
                continue
            if argument is first:
                if stage == "save-retry":
                    future.set_result(outcome)
                elif ticks >= 4:
                    future.set_result(None)
            elif operation is coordinator.complete:
                if ticks >= 4:
                    future.set_result(None)
            else:
                future.set_result(None)

    coordinator.claim_delivery.side_effect = claim
    stop.is_set.side_effect = lambda: ticks >= 6
    stop.wait.side_effect = advance
    pool.submit.side_effect = submit
    monkeypatch.setattr(
        "conflua.infrastructure.dispatch.delivery.ThreadPoolExecutor", lambda **_: pool
    )
    monkeypatch.setattr("conflua.infrastructure.dispatch.delivery.monotonic", lambda: float(ticks))

    runner._run()

    assert claimed == [first, other, following]
    assert any(0 < tick < 4 and "target" in excluded for tick, excluded in exclusions)
    assert (
        sum(
            operation is coordinator.submit and argument is first
            for operation, argument, _ in tasks
        )
        == 1
    )
    assert sum(operation is coordinator.complete for operation, _, _ in tasks) == (
        stage == "save-retry"
    )
    assert all(future.done() for _, _, future in tasks)


class _FakeDriverError(Exception):
    sqlstate = "57P01"


class _FakeLeaseEngine:
    def __init__(self, outcomes: list[object]) -> None:
        self._outcomes = iter(outcomes)
        self.transactions: list[list[tuple[str, dict[str, object] | None]]] = []
        self.active_transactions = 0
        self.connect = Mock(side_effect=AssertionError("engine.connect must not be called"))

    @contextmanager
    def begin(self) -> Iterator[Mock]:
        tx_calls: list[tuple[str, dict[str, object] | None]] = []
        self.transactions.append(tx_calls)
        self.active_transactions += 1
        connection = Mock()

        def execute(statement: object, params: dict[str, object] | None = None) -> Mock:
            sql = str(statement)
            tx_calls.append((sql, params))
            if sql.startswith("SET LOCAL "):
                return Mock()
            outcome = next(self._outcomes)
            if isinstance(outcome, BaseException):
                raise outcome
            return Mock(scalar=Mock(return_value=outcome))

        connection.execute.side_effect = execute
        try:
            yield connection
        finally:
            self.active_transactions -= 1


def _assert_local_timeouts(tx_calls: list[tuple[str, dict[str, object] | None]]) -> None:
    assert tx_calls[0] == ("SET LOCAL lock_timeout = '5s'", None)
    assert tx_calls[1] == ("SET LOCAL statement_timeout = '10s'", None)


def test_postgres_dispatch_lease_validates_init_parameters() -> None:
    engine = MagicMock()

    with pytest.raises(ValueError):
        PostgresDispatchLease(engine, "bad-schema")
    with pytest.raises(ValueError):
        PostgresDispatchLease(engine, "public; DROP TABLE dispatch_leases")
    with pytest.raises(ValueError):
        PostgresDispatchLease(engine, "tenant_a", scope="")
    with pytest.raises(ValueError):
        PostgresDispatchLease(engine, "tenant_a", scope="   ")
    for invalid_ttl in (0, -1.0, float("nan"), float("inf")):
        with pytest.raises(ValueError):
            PostgresDispatchLease(engine, "tenant_a", lease_ttl_seconds=invalid_ttl)

    lease = PostgresDispatchLease(engine, "tenant_a", scope="  dispatch  ")
    assert lease.schema == "tenant_a"
    assert lease.scope == "dispatch"
    assert lease.lease_ttl_seconds == 30.0
    assert re.fullmatch(r"pid-\d+-[0-9a-f]{12}", lease.owner_id)


def test_postgres_dispatch_lease_acquires_reacquires_and_releases_idempotently() -> None:
    engine = _FakeLeaseEngine(["owner-a", "owner-a", None])
    lease = PostgresDispatchLease(
        engine,  # type: ignore[arg-type]
        "tenant_a",
        owner_id="owner-a",
        lease_ttl_seconds=45.0,
        logger=logging.getLogger("tests.pg_lease"),
    )

    assert lease.acquire() is True
    assert lease.acquire() is True
    assert engine.active_transactions == 0
    assert len(engine.transactions) == 2
    for tx_calls in engine.transactions:
        _assert_local_timeouts(tx_calls)
        sql, params = tx_calls[2]
        assert "INSERT INTO dispatch_leases" in sql
        assert "ON CONFLICT (scope) DO UPDATE" in sql
        assert "statement_timestamp()" in sql
        assert "make_interval(secs => :ttl_seconds)" in sql
        assert "RETURNING owner_id" in sql
        assert params == {"scope": "dispatch", "owner_id": "owner-a", "ttl_seconds": 45.0}

    lease.release()
    lease.release()
    assert engine.active_transactions == 0
    assert len(engine.transactions) == 3
    release_calls = engine.transactions[2]
    _assert_local_timeouts(release_calls)
    release_sql, release_params = release_calls[2]
    assert "DELETE FROM dispatch_leases" in release_sql
    assert release_params == {"scope": "dispatch", "owner_id": "owner-a"}
    engine.connect.assert_not_called()


def test_postgres_dispatch_lease_logs_sanitized_errors_on_acquire_and_release(
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.pg_lease_errors")
    busy_engine = _FakeLeaseEngine([None])
    busy_lease = PostgresDispatchLease(
        busy_engine,  # type: ignore[arg-type]
        "tenant_b",
        scope="custom",
        owner_id="owner-b",
        logger=logger,
    )
    assert busy_lease.acquire() is False
    assert busy_lease._held is False
    assert busy_engine.active_transactions == 0

    err_engine = _FakeLeaseEngine(
        [
            OperationalError(
                "INSERT INTO dispatch_leases",
                {},
                _FakeDriverError("secret_dsn=postgres://u:p@h/db"),
            ),
            OSError("secret_socket=/var/run/pg"),
        ]
    )
    err_lease = PostgresDispatchLease(
        err_engine,  # type: ignore[arg-type]
        "tenant_b",
        scope="custom",
        owner_id="owner-b",
        logger=logger,
    )
    with caplog.at_level(logging.WARNING, logger=logger.name):
        assert err_lease.acquire() is False
        assert err_lease.acquire() is False
    assert err_lease._held is False
    assert err_engine.active_transactions == 0
    assert "secret_dsn" not in caplog.text
    assert "secret_socket" not in caplog.text
    assert "schema=tenant_b scope=custom error=OperationalError sqlstate=57P01" in caplog.text
    assert "schema=tenant_b scope=custom error=OSError sqlstate=None" in caplog.text

    caplog.clear()
    release_engine = _FakeLeaseEngine(
        [
            "owner-b",
            OperationalError(
                "DELETE FROM dispatch_leases",
                {},
                _FakeDriverError("secret_pw"),
            ),
        ]
    )
    release_lease = PostgresDispatchLease(
        release_engine,  # type: ignore[arg-type]
        "tenant_b",
        scope="custom",
        owner_id="owner-b",
        logger=logger,
    )
    assert release_lease.acquire() is True
    with caplog.at_level(logging.WARNING, logger=logger.name):
        release_lease.release()
    assert release_lease._held is False
    assert release_engine.active_transactions == 0
    assert "secret_pw" not in caplog.text
    assert "schema=tenant_b scope=custom error=OperationalError sqlstate=57P01" in caplog.text


def test_postgres_dispatch_lease_throttles_busy_warning_and_resets_after_acquire(
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.pg_lease_busy_throttle")
    now = 100.0
    monkeypatch.setattr("conflua.infrastructure.dispatch.lock.monotonic", lambda: now)

    engine = _FakeLeaseEngine([None, None, None, "owner-busy", None, None])
    lease = PostgresDispatchLease(
        engine,  # type: ignore[arg-type]
        "tenant_busy",
        owner_id="owner-busy",
        logger=logger,
        busy_log_interval=30.0,
    )

    with caplog.at_level(logging.WARNING, logger=logger.name):
        assert lease.acquire() is False
        now = 110.0
        assert lease.acquire() is False
        now = 130.0
        assert lease.acquire() is False
        assert lease.acquire() is True
        lease.release()
        now = 131.0
        assert lease.acquire() is False

    warnings = [r.getMessage() for r in caplog.records if r.levelno == logging.WARNING]
    assert len(warnings) == 3
    assert all("schema=tenant_busy scope=dispatch" in msg for msg in warnings)


def test_create_delivery_runner_selects_lock_and_verify_interval_by_dialect(
    tmp_path: Path,
) -> None:
    pg_database = Mock()
    pg_database.engine.dialect.name = "postgresql"
    pg_database.postgresql_schema = "tenant_x"
    pg_runner = create_delivery_runner(
        pg_database,
        Mock(),
        logging.getLogger("tests.runner_pg"),
        1,
        lambda _: None,
        rooms_directory=tmp_path / "rooms",
        dispatch_target=tmp_path / "conflua",
    )
    assert isinstance(pg_runner.lock, PostgresDispatchLease)
    assert pg_runner.lock.schema == "tenant_x"
    assert pg_runner.lock.scope == "dispatch"
    assert pg_runner.lock_verify_interval == 10.0

    sqlite_database = Mock()
    sqlite_database.engine.dialect.name = "sqlite"
    sqlite_runner = create_delivery_runner(
        sqlite_database,
        Mock(),
        logging.getLogger("tests.runner_sqlite"),
        1,
        lambda _: None,
        rooms_directory=tmp_path / "rooms",
        dispatch_target=tmp_path / "conflua",
    )
    assert isinstance(sqlite_runner.lock, SubmitterLock)
    assert sqlite_runner.lock_verify_interval == 30.0


def test_submitter_lock_verify_reflects_open_handle(tmp_path: Path) -> None:
    lock = SubmitterLock(tmp_path / "conflua")
    assert lock.verify() is False
    assert lock.acquire() is True
    try:
        assert lock.verify() is True
    finally:
        lock.release()
    assert lock.verify() is False


def test_postgres_dispatch_lease_verify_renews_and_clears_state_on_loss_or_error(
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.pg_lease_verify")
    engine = _FakeLeaseEngine(
        [
            "owner-v",
            "owner-v",
            None,
            "owner-v",
            OperationalError(
                "UPDATE dispatch_leases",
                {},
                _FakeDriverError("secret_dsn=postgres://u:p@h/db"),
            ),
        ]
    )
    lease = PostgresDispatchLease(
        engine,  # type: ignore[arg-type]
        "tenant_v",
        owner_id="owner-v",
        lease_ttl_seconds=30.0,
        logger=logger,
    )

    assert lease.verify() is False
    assert engine.transactions == []

    assert lease.acquire() is True
    assert lease.verify() is True
    renew_calls = engine.transactions[1]
    _assert_local_timeouts(renew_calls)
    renew_sql, renew_params = renew_calls[2]
    assert "UPDATE dispatch_leases" in renew_sql
    assert "expires_at > statement_timestamp()" in renew_sql
    assert "RETURNING owner_id" in renew_sql
    assert renew_params == {"scope": "dispatch", "owner_id": "owner-v", "ttl_seconds": 30.0}

    with caplog.at_level(logging.WARNING, logger=logger.name):
        assert lease.verify() is False
    assert lease._held is False
    assert "schema=tenant_v scope=dispatch" in caplog.text
    assert lease.verify() is False
    lease.release()
    assert len(engine.transactions) == 3

    caplog.clear()
    assert lease.acquire() is True
    with caplog.at_level(logging.WARNING, logger=logger.name):
        assert lease.verify() is False
    assert lease._held is False
    assert "secret_dsn" not in caplog.text
    assert "schema=tenant_v scope=dispatch error=OperationalError sqlstate=57P01" in caplog.text
    lease.release()
    assert len(engine.transactions) == 5
    assert engine.active_transactions == 0
    engine.connect.assert_not_called()


def test_delivery_runner_verifies_lock_and_recovers_after_lock_loss(
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.runner_lock_loss")
    coordinator = Mock(spec=DeliveryService)
    coordinator.unconfirmed_inputs.return_value = {}
    coordinator.claim_activation_work.return_value = None
    coordinator.claim_delivery.return_value = None
    lock = Mock(spec=SubmitterLock)
    lock.acquire.return_value = True
    lock.verify.side_effect = [False, True]
    pool = MagicMock()
    pool.__enter__.return_value = pool
    runner = DeliveryRunner(coordinator, lock, logger, 1, lock_verify_interval=10.0)
    stop = Mock()
    runner.stop = stop
    now = 0.0
    ticks = 0

    def advance(timeout: float) -> None:
        nonlocal now, ticks
        ticks += 1
        now += 5.0

    stop.is_set.side_effect = lambda: ticks >= 6
    stop.wait.side_effect = advance
    monkeypatch.setattr(
        "conflua.infrastructure.dispatch.delivery.ThreadPoolExecutor", lambda **_: pool
    )
    monkeypatch.setattr("conflua.infrastructure.dispatch.delivery.monotonic", lambda: now)

    with caplog.at_level(logging.INFO, logger=logger.name):
        runner._run()

    assert lock.acquire.call_count == 2
    assert lock.verify.call_count == 2
    assert lock.release.call_count == 2
    assert coordinator.recover.call_count == 2
    assert "lost dispatch lock" in caplog.text
    assert "reacquired dispatch lock" in caplog.text


def test_delivery_runner_retries_after_transient_recover_error(
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.runner_recover_retry")
    coordinator = Mock(spec=DeliveryService)
    coordinator.recover.side_effect = [RuntimeError("transient db blip"), None]
    coordinator.unconfirmed_inputs.return_value = {}
    coordinator.claim_activation_work.return_value = None
    coordinator.claim_delivery.return_value = None
    lock = Mock(spec=SubmitterLock)
    lock.acquire.return_value = True
    lock.verify.return_value = True
    pool = MagicMock()
    pool.__enter__.return_value = pool
    runner = DeliveryRunner(coordinator, lock, logger, 1)
    stop = Mock()
    runner.stop = stop
    waits: list[float] = []
    recovered_once = False

    def advance(timeout: float) -> None:
        nonlocal recovered_once
        waits.append(timeout)
        if coordinator.recover.call_count >= 2:
            recovered_once = True

    stop.is_set.side_effect = lambda: recovered_once
    stop.wait.side_effect = advance
    monkeypatch.setattr(
        "conflua.infrastructure.dispatch.delivery.ThreadPoolExecutor", lambda **_: pool
    )
    monkeypatch.setattr("conflua.infrastructure.dispatch.delivery.monotonic", lambda: 0.0)

    with caplog.at_level(logging.ERROR, logger=logger.name):
        runner._run()

    assert coordinator.recover.call_count == 2
    assert lock.acquire.call_count == 2
    assert lock.release.call_count == 2
    assert 0.5 in waits
    assert "Unable to recover deliveries" in caplog.text


def test_delivery_runner_warns_on_slow_poll_stages(
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.runner_slow_poll")
    coordinator = Mock(spec=DeliveryService)
    now = 0.0

    def slow_unconfirmed() -> dict[str, set[str]]:
        nonlocal now
        now += 12.5
        return {}

    def slow_activation(_: frozenset[str]) -> ActivationWork | None:
        nonlocal now
        now += 12.5
        return None

    def slow_delivery(_: frozenset[str]) -> ClaimedDelivery | None:
        nonlocal now
        now += 12.5
        return None

    coordinator.unconfirmed_inputs.side_effect = slow_unconfirmed
    coordinator.claim_activation_work.side_effect = slow_activation
    coordinator.claim_delivery.side_effect = slow_delivery
    lock = Mock(spec=SubmitterLock)
    lock.acquire.return_value = True
    lock.verify.return_value = True
    pool = MagicMock()
    pool.__enter__.return_value = pool
    runner = DeliveryRunner(coordinator, lock, logger, 1, slow_poll_warning_seconds=10.0)
    stop = Mock()
    runner.stop = stop
    ticks = 0

    def advance(timeout: float) -> None:
        nonlocal ticks
        ticks += 1

    stop.is_set.side_effect = lambda: ticks >= 1
    stop.wait.side_effect = advance
    monkeypatch.setattr(
        "conflua.infrastructure.dispatch.delivery.ThreadPoolExecutor", lambda **_: pool
    )
    monkeypatch.setattr("conflua.infrastructure.dispatch.delivery.monotonic", lambda: now)

    with caplog.at_level(logging.WARNING, logger=logger.name):
        runner._run()

    assert "stage=unconfirmed_inputs duration_ms=12500.0" in caplog.text
    assert "stage=claim_activation_work duration_ms=12500.0" in caplog.text
    assert "stage=claim_delivery duration_ms=12500.0" in caplog.text


def test_delivery_runner_close_times_out_with_warning(
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.runner_close_timeout")
    runner = DeliveryRunner(
        Mock(spec=DeliveryService),
        Mock(spec=SubmitterLock),
        logger,
        1,
        close_timeout=1.5,
    )
    fake_thread = Mock()
    fake_thread.name = "conflua-dispatch"
    fake_thread.is_alive.return_value = True
    runner.thread = fake_thread

    with caplog.at_level(logging.WARNING, logger=logger.name):
        runner.close()

    assert runner.stop.is_set() is True
    fake_thread.join.assert_called_once_with(timeout=1.5)
    assert "conflua-dispatch" in caplog.text
    assert "1.5" in caplog.text
