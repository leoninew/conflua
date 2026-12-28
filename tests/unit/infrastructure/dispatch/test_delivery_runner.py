import logging
from collections.abc import Callable
from concurrent.futures import Future
from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest
from sqlalchemy.exc import OperationalError

from conflua.application.delivery.service import DeliveryService
from conflua.application.dto.delivery import ActivationWork, ClaimedDelivery, DeliveryOutcome
from conflua.infrastructure.dispatch.delivery import DeliveryRunner
from conflua.infrastructure.dispatch.dependencies import create_delivery_runner
from conflua.infrastructure.dispatch.lock import PostgresDispatchLock, SubmitterLock
from conflua.infrastructure.persistence.orm.transaction import postgresql_dispatch_lock_key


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


def test_postgres_dispatch_lock_acquires_autocommit_and_releases_idempotently() -> None:
    raw_connection = MagicMock()
    autocommit_connection = raw_connection.execution_options.return_value
    autocommit_connection.execute.return_value.scalar.return_value = True
    engine = MagicMock()
    engine.connect.return_value = raw_connection
    expected_key = postgresql_dispatch_lock_key("tenant_a")

    lock = PostgresDispatchLock(engine, "tenant_a", logger=logging.getLogger("tests.pg_lock"))
    assert lock.acquire() is True
    assert lock.acquire() is True

    engine.connect.assert_called_once_with()
    raw_connection.execution_options.assert_called_once_with(isolation_level="AUTOCOMMIT")
    acquire_call = autocommit_connection.execute.call_args
    assert "pg_try_advisory_lock" in str(acquire_call.args[0])
    assert acquire_call.args[1] == {"lock_key": expected_key}
    autocommit_connection.close.assert_not_called()

    lock.release()
    lock.release()
    release_call = autocommit_connection.execute.call_args_list[1]
    assert "pg_advisory_unlock" in str(release_call.args[0])
    assert release_call.args[1] == {"lock_key": expected_key}
    autocommit_connection.close.assert_called_once_with()


def test_postgres_dispatch_lock_closes_connection_when_busy_or_errored(
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.pg_lock_errors")
    busy_raw = MagicMock()
    busy_conn = busy_raw.execution_options.return_value
    busy_conn.execute.return_value.scalar.return_value = False
    busy_engine = MagicMock()
    busy_engine.connect.return_value = busy_raw
    busy_lock = PostgresDispatchLock(busy_engine, "tenant_b", logger=logger)

    assert busy_lock.acquire() is False
    busy_conn.close.assert_called_once_with()

    err_raw = MagicMock()
    err_conn = err_raw.execution_options.return_value
    err_conn.execute.side_effect = OperationalError(
        "SELECT pg_try_advisory_lock", {}, _FakeDriverError("secret_dsn=postgres://u:p@h/db")
    )
    err_engine = MagicMock()
    err_engine.connect.return_value = err_raw
    err_lock = PostgresDispatchLock(err_engine, "tenant_b", logger=logger)

    with caplog.at_level(logging.WARNING, logger=logger.name):
        assert err_lock.acquire() is False
    err_conn.close.assert_called_once_with()
    assert "secret_dsn" not in caplog.text
    assert "error=OperationalError sqlstate=57P01" in caplog.text

    release_raw = MagicMock()
    release_conn = release_raw.execution_options.return_value
    release_conn.execute.side_effect = [
        Mock(scalar=Mock(return_value=True)),
        OperationalError("SELECT pg_advisory_unlock", {}, _FakeDriverError("secret_pw")),
    ]
    release_engine = MagicMock()
    release_engine.connect.return_value = release_raw
    release_lock = PostgresDispatchLock(release_engine, "tenant_b", logger=logger)
    assert release_lock.acquire() is True
    with caplog.at_level(logging.WARNING, logger=logger.name):
        release_lock.release()
    release_conn.close.assert_called_once_with()
    assert "secret_pw" not in caplog.text


def test_postgres_dispatch_lock_throttles_busy_warning_and_resets_after_acquire(
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.pg_lock_busy_throttle")
    now = 100.0
    monkeypatch.setattr("conflua.infrastructure.dispatch.lock.monotonic", lambda: now)

    results = iter([False, False, False, True, False])

    def make_raw_connection() -> MagicMock:
        raw = MagicMock()
        conn = raw.execution_options.return_value
        conn.execute.return_value.scalar.return_value = next(results)
        return raw

    engine = MagicMock()
    engine.connect.side_effect = make_raw_connection
    lock = PostgresDispatchLock(engine, "tenant_busy", logger=logger, busy_log_interval=30.0)

    with caplog.at_level(logging.WARNING, logger=logger.name):
        assert lock.acquire() is False
        now = 110.0
        assert lock.acquire() is False
        now = 130.0
        assert lock.acquire() is False
        assert lock.acquire() is True
        lock.release()
        now = 131.0
        assert lock.acquire() is False

    warnings = [r.getMessage() for r in caplog.records if r.levelno == logging.WARNING]
    assert len(warnings) == 3
    assert all("schema=tenant_busy" in msg for msg in warnings)


def test_create_delivery_runner_selects_lock_by_database_dialect(tmp_path: Path) -> None:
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
    assert isinstance(pg_runner.lock, PostgresDispatchLock)
    assert pg_runner.lock.schema == "tenant_x"
    assert pg_runner.lock.lock_key == postgresql_dispatch_lock_key("tenant_x")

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


def test_submitter_lock_verify_reflects_open_handle(tmp_path: Path) -> None:
    lock = SubmitterLock(tmp_path / "conflua")
    assert lock.verify() is False
    assert lock.acquire() is True
    try:
        assert lock.verify() is True
    finally:
        lock.release()
    assert lock.verify() is False


def test_postgres_dispatch_lock_verify_checks_connection_and_cleans_up_on_error(
    caplog: pytest.LogCaptureFixture,
) -> None:
    logger = logging.getLogger("tests.pg_lock_verify")
    raw_connection = MagicMock()
    autocommit_connection = raw_connection.execution_options.return_value
    autocommit_connection.execute.side_effect = [
        Mock(scalar=Mock(return_value=True)),
        Mock(),
        OperationalError("SELECT 1", {}, _FakeDriverError("secret_dsn=postgres://u:p@h/db")),
    ]
    engine = MagicMock()
    engine.connect.return_value = raw_connection
    lock = PostgresDispatchLock(engine, "tenant_v", logger=logger)

    assert lock.verify() is False
    assert lock.acquire() is True
    assert lock.verify() is True
    verify_call = autocommit_connection.execute.call_args_list[1]
    assert str(verify_call.args[0]) == "SELECT 1"

    with caplog.at_level(logging.WARNING, logger=logger.name):
        assert lock.verify() is False
    assert lock._connection is None
    autocommit_connection.close.assert_called_once_with()
    assert "secret_dsn" not in caplog.text
    assert "schema=tenant_v error=OperationalError sqlstate=57P01" in caplog.text

    lock.release()
    autocommit_connection.close.assert_called_once_with()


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
