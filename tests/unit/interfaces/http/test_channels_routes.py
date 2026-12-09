from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime, timedelta
from pathlib import Path
from unittest.mock import Mock

from fastapi import FastAPI
from fastapi.testclient import TestClient
from sqlalchemy.engine import URL
from sqlalchemy.orm import Session

from conflua.application.channels.ports import WorktreeDriver
from conflua.application.channels.service import ChannelService
from conflua.application.persistence import Repositories
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.schema.models import ChannelRecord, RoomRecord
from conflua.interfaces.http.channels.dependencies import get_channel_queries
from conflua.interfaces.http.channels.routes import router as channel_router

NOW = datetime(2026, 12, 9, 12, tzinfo=UTC)
ROOM_ID = "0SF45S15802YH"


class _EngineScope(RepositoryScope[Repositories]):
    def __init__(self, session: Session) -> None:
        self._session = session

    @contextmanager
    def read(self) -> Iterator[Repositories]:
        yield SQLAlchemyRepositories(self._session)

    @contextmanager
    def write(self) -> Iterator[Repositories]:
        yield SQLAlchemyRepositories(self._session)


def _create_channel_test_client(tmp_path: Path) -> Iterator[tuple[TestClient, list[str]]]:
    engine = create_sqlite_engine(URL.create("sqlite", database=":memory:"))
    Base.metadata.create_all(engine)
    expected_archived_order: list[str] = []
    with Session(engine) as session:
        session.add(
            RoomRecord(
                id=ROOM_ID,
                name="Room 1",
                description="",
                workspace_path=str(tmp_path),
                raw_workspace_path=str(tmp_path),
            )
        )
        session.flush()
        session.add(
            ChannelRecord(
                room_id=ROOM_ID,
                id="ch-default",
                name="默认",
                is_default=True,
                status="active",
                workspace_kind="existing",
            )
        )
        # 12 archived channels; 2 share the latest timestamp to verify (archived_at DESC, id DESC)
        archived_specs = [
            ("ch-arch-11", "归档 11", NOW + timedelta(minutes=11)),
            ("ch-arch-10", "归档 10", NOW + timedelta(minutes=11)),
            *(
                (f"ch-arch-{index:02d}", f"归档 {index:02d}", NOW + timedelta(minutes=index))
                for index in range(9, -1, -1)
            ),
        ]
        for channel_id, name, archived_at in archived_specs:
            expected_archived_order.append(channel_id)
            session.add(
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=channel_id,
                    name=name,
                    is_default=False,
                    status="archived",
                    workspace_kind="existing",
                    archived_at=archived_at,
                )
            )
        session.flush()

        service = ChannelService(
            _EngineScope(session),
            Mock(spec=OperationGuard),
            Mock(spec=WorktreeDriver),
            tmp_path,
        )
        app = FastAPI()
        app.include_router(channel_router)
        app.dependency_overrides[get_channel_queries] = lambda: service
        with TestClient(app) as client:
            yield client, expected_archived_order
    engine.dispose()


def test_list_archived_channels_supports_offset_pagination(tmp_path: Path) -> None:
    for client, expected_ids in _create_channel_test_client(tmp_path):
        page1 = client.get(f"/room/{ROOM_ID}/channel", params={"status": "archived", "limit": 5})
        assert page1.status_code == 200
        assert "x-conflua-total-count" not in page1.headers
        body1 = page1.json()
        assert body1["total"] == 12
        assert [item["id"] for item in body1["channels"]] == expected_ids[0:5]

        page2 = client.get(
            f"/room/{ROOM_ID}/channel",
            params={"status": "archived", "limit": 5, "offset": 5},
        )
        assert page2.status_code == 200
        body2 = page2.json()
        assert body2["total"] == 12
        assert [item["id"] for item in body2["channels"]] == expected_ids[5:10]

        page3 = client.get(
            f"/room/{ROOM_ID}/channel",
            params={"status": "archived", "limit": 5, "offset": 10},
        )
        assert page3.status_code == 200
        body3 = page3.json()
        assert body3["total"] == 12
        assert [item["id"] for item in body3["channels"]] == expected_ids[10:12]

        out_of_range = client.get(
            f"/room/{ROOM_ID}/channel",
            params={"status": "archived", "limit": 5, "offset": 20},
        )
        assert out_of_range.status_code == 200
        out_of_range_body = out_of_range.json()
        assert out_of_range_body["total"] == 12
        assert out_of_range_body["channels"] == []

        offset_only = client.get(
            f"/room/{ROOM_ID}/channel",
            params={"status": "archived", "offset": 10},
        )
        assert offset_only.status_code == 200
        offset_only_body = offset_only.json()
        assert offset_only_body["total"] == 12
        assert [item["id"] for item in offset_only_body["channels"]] == expected_ids[10:12]

        default_active = client.get(f"/room/{ROOM_ID}/channel")
        assert default_active.status_code == 200
        default_body = default_active.json()
        assert default_body["total"] == 1
        assert [item["id"] for item in default_body["channels"]] == ["ch-default"]


def test_list_channels_rejects_negative_offset(tmp_path: Path) -> None:
    for client, _expected_ids in _create_channel_test_client(tmp_path):
        response = client.get(
            f"/room/{ROOM_ID}/channel",
            params={"status": "archived", "limit": 5, "offset": -1},
        )
        assert response.status_code == 422
        assert response.json()["detail"][0]["loc"] == ["query", "offset"]
