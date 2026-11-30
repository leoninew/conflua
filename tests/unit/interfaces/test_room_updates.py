import asyncio
import logging
from unittest.mock import Mock

import httpx2
import pytest
from fastapi import FastAPI

from conflua.application.dto.messages import MessageUpdatesQuery
from conflua.application.dto.rooms import RoomActivity, RoomSummary
from conflua.application.images.message_text import ImageMessageText
from conflua.application.rooms.ports import RoomQueries
from conflua.interfaces.http.channels.routes import router as channel_router
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.members.dependencies import get_session_driver
from conflua.interfaces.http.message_output import get_message_output
from conflua.interfaces.http.messages.routes import router as message_router
from conflua.interfaces.http.persistence import get_request_room_id
from conflua.interfaces.http.rooms.dependencies import get_room_delete_service, get_room_queries
from conflua.interfaces.http.rooms.routes import router as room_router


@pytest.fixture
def updates_api() -> tuple[FastAPI, Mock]:
    queries = Mock(spec=RoomQueries)
    queries.message_updates.return_value = []
    queries.activity.return_value = RoomActivity(
        summary=RoomSummary(total_messages=5, queued_count=2),
        event_id=11,
    )
    app = FastAPI()
    app.include_router(channel_router, prefix="/api")
    app.include_router(message_router, prefix="/api")
    app.dependency_overrides[get_request_room_id] = lambda: "room"
    app.dependency_overrides[get_room_queries] = lambda: queries
    app.dependency_overrides[get_message_output] = lambda: ImageMessageText(None, "channel")
    app.state.logger = logging.getLogger(__name__)
    register_exception_handlers(app)
    return app, queries


def request(app: FastAPI, path: str, body: object = None) -> httpx2.Response:
    async def send() -> httpx2.Response:
        async with httpx2.AsyncClient(
            transport=httpx2.ASGITransport(app=app),
            base_url="http://test",
        ) as client:
            return await client.request(
                "POST" if body is not None else "GET",
                "/api/channel/channel/" + path,
                json=body,
            )

    return asyncio.run(send())


def test_batch_updates_passes_filters_and_retention_with_camel_case(
    updates_api: tuple[FastAPI, Mock],
) -> None:
    app, queries = updates_api
    payload = {
        "messageIds": ["new", "detail"],
        "retainedIds": ["detail"],
        "memberId": "member",
        "keyword": "needle",
    }
    response = request(app, "message/updates", payload)
    assert response.status_code == 200 and response.json() == []
    queries.message_updates.assert_called_once_with(
        "room", MessageUpdatesQuery.model_validate(payload)
    )
    queries.metadata.assert_not_called()


def test_oversized_batch_is_rejected_before_query(updates_api: tuple[FastAPI, Mock]) -> None:
    app, queries = updates_api
    response = request(app, "message/updates", {"messageIds": ["message"] * 201})
    assert response.status_code == 422
    assert response.json()["code"] == "validation_error"
    queries.message_updates.assert_not_called()


def test_activity_response_excludes_full_resources(updates_api: tuple[FastAPI, Mock]) -> None:
    app, queries = updates_api
    response = request(app, "activity")
    assert response.status_code == 200
    assert set(response.json()) == {"summary", "eventId"}
    queries.activity.assert_called_once_with("room")
    queries.metadata.assert_not_called()


@pytest.mark.parametrize(
    ("query", "status", "close_session"),
    [
        ("", 204, True),
        ("?close_session=true", 204, True),
        ("?close_session=false", 204, False),
        ("?close_session=invalid", 422, None),
    ],
)
def test_room_delete_validates_and_forwards_close_session(
    query: str, status: int, close_session: bool | None
) -> None:
    service = Mock()
    driver = Mock()
    app = FastAPI()
    app.include_router(room_router, prefix="/api")
    app.dependency_overrides[get_room_delete_service] = lambda: service
    app.dependency_overrides[get_session_driver] = lambda: driver
    register_exception_handlers(app)

    async def delete() -> httpx2.Response:
        async with httpx2.AsyncClient(
            transport=httpx2.ASGITransport(app=app), base_url="http://test"
        ) as client:
            return await client.delete(f"/api/room/room{query}")

    response = asyncio.run(delete())

    assert response.status_code == status
    if close_session is None:
        assert response.json()["code"] == "validation_error"
        service.delete_room.assert_not_called()
    else:
        assert response.content == b""
        service.delete_room.assert_called_once_with(
            "room", close_session=close_session, driver=driver
        )
