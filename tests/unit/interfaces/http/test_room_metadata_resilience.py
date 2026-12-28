from __future__ import annotations

import logging
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from dataclasses import replace
from pathlib import Path
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient
from sqlalchemy import create_engine
from sqlalchemy.engine import URL
from sqlalchemy.orm import Session
from sqlalchemy.pool import QueuePool

from conflua.application.capabilities.ports import CapabilityDriver
from conflua.application.delivery.ports import DeliveryDriver
from conflua.application.members.sessions import SessionDriver
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.dependencies import create_http_dependencies
from conflua.bootstrap.paths import LocalStoragePaths
from conflua.bootstrap.read_cursors import create_read_cursors_service
from conflua.infrastructure.git import repository as git_repository
from conflua.infrastructure.git.repository import GitRepositoryResolver
from conflua.infrastructure.persistence.dependencies import Database, create_operation_guard
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberRecord,
    RoomRecord,
)
from conflua.interfaces.http.exception_handlers import (
    register_exception_handlers,
    unexpected_exception_handler,
)
from conflua.interfaces.http.middleware import (
    RequestLoggingMiddleware,
    RequestTransactionMiddleware,
)
from conflua.interfaces.http.routes import api_router

ROOM_ID = "0SF45S15802YH"
CHANNEL_ID = "0SF45S15802YK"


def test_blocked_git_probe_never_exhausts_db_queue_pool_and_recovers_on_unblock(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    workspace = tmp_path / "workspace"
    (workspace / ".git").mkdir(parents=True)
    (workspace / ".git" / "config").write_text(
        '[remote "origin"]\n\turl = https://github.com/example/resilient.git\n',
        encoding="utf-8",
    )

    db_path = tmp_path / "resilience.db"
    engine = create_engine(
        URL.create("sqlite", database=str(db_path)),
        poolclass=QueuePool,
        pool_size=1,
        max_overflow=1,
        pool_timeout=1.0,
        connect_args={"timeout": 30.0, "check_same_thread": False},
    )
    Base.metadata.create_all(engine)
    with Session(engine) as session:
        session.add(
            RoomRecord(
                id=ROOM_ID,
                name="Resilience Room",
                description="",
                workspace_path=str(workspace),
                raw_workspace_path=str(workspace),
            )
        )
        session.flush()
        session.add(
            ChannelRecord(
                room_id=ROOM_ID,
                id=CHANNEL_ID,
                name="默认",
                is_default=True,
                status="active",
                workspace_kind="existing",
            )
        )
        session.add(
            MemberRecord(
                room_id=ROOM_ID,
                channel_id=CHANNEL_ID,
                id="0SF45S15802YM",
                kind="human",
                name="用户",
                initials="用户",
                presence="available",
                activity="",
                activity_source="",
            )
        )
        session.commit()

    database = Database(engine=engine)
    paths = LocalStoragePaths.resolve(tmp_path / "data")
    paths.prepare()
    resolver = GitRepositoryResolver(
        fs_timeout_seconds=0.05,
        blocked_cooldown_seconds=30.0,
        max_workers=2,
    )

    release = threading.Event()
    probe_calls = 0
    probe_lock = threading.Lock()
    original_find = git_repository._find_dot_git

    def blocking_find(start: Path) -> Path | None:
        nonlocal probe_calls
        with probe_lock:
            probe_calls += 1
        release.wait(timeout=5.0)
        return original_find(start)

    monkeypatch.setattr(git_repository, "_find_dot_git", blocking_find)

    settings = load_settings()
    app = FastAPI()
    app.state.logger = logging.getLogger("conflua.test.resilience")
    app.state.config = settings.to_app_config()
    deps = create_http_dependencies(
        database,
        Mock(spec=SessionDriver),
        Mock(spec=DeliveryDriver),
        Mock(spec=CapabilityDriver),
        settings.logging,
        paths=paths,
        guard=create_operation_guard(paths.locks),
        allowed_models_provider=lambda _: (),
        read_cursors=create_read_cursors_service(settings, user_root=tmp_path),
        config=app.state.config,
    )
    app.state.http_dependencies = replace(deps, repository_resolver=resolver)
    app.add_middleware(
        RequestTransactionMiddleware, transaction_factory=database.request_transaction
    )
    app.add_middleware(RequestLoggingMiddleware, exception_handler=unexpected_exception_handler)
    register_exception_handlers(app)
    app.include_router(api_router)

    urls = [
        "/api/room",
        f"/api/channel/{CHANNEL_ID}/metadata",
        f"/api/channel/{CHANNEL_ID}/snapshot",
        "/api/channel/message-heads",
    ] * 3

    try:
        with TestClient(app) as client:
            started = time.monotonic()
            with ThreadPoolExecutor(max_workers=12) as pool:
                responses = list(pool.map(client.get, urls))
            elapsed = time.monotonic() - started

            assert elapsed < 2.0
            assert [resp.status_code for resp in responses] == [200] * len(urls)
            assert probe_calls == 1

            room_payload = responses[0].json()
            assert room_payload[0]["id"] == ROOM_ID
            assert room_payload[0]["repositoryKey"] is None

            meta_payload = responses[1].json()
            assert meta_payload["room"]["id"] == ROOM_ID
            assert meta_payload["room"]["repositoryKey"] is None

            snap_payload = responses[2].json()
            assert snap_payload["room"]["id"] == ROOM_ID
            assert snap_payload["room"]["repositoryKey"] is None

            # Unblock disk probe and verify self-healing without app restart
            release.set()
            deadline = time.monotonic() + 2.0
            while time.monotonic() < deadline:
                with resolver._lock:
                    if resolver._active_probes == 0:
                        break
                time.sleep(0.01)

            healed_rooms = client.get("/api/room")
            healed_meta = client.get(f"/api/channel/{CHANNEL_ID}/metadata")
            healed_snap = client.get(f"/api/channel/{CHANNEL_ID}/snapshot")
            assert healed_rooms.status_code == 200
            assert healed_meta.status_code == 200
            assert healed_snap.status_code == 200
            assert healed_rooms.json()[0]["repositoryKey"] == "github.com/example/resilient"
            assert healed_meta.json()["room"]["repositoryKey"] == "github.com/example/resilient"
            assert healed_snap.json()["room"]["repositoryKey"] == "github.com/example/resilient"
    finally:
        release.set()
        database.close()
