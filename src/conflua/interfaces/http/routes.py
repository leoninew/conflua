"""HTTP route modules."""

from itertools import chain

from fastapi import APIRouter, Depends, WebSocketException, status
from starlette.requests import HTTPConnection

from conflua.domain.rooms.errors import RoomInputError
from conflua.interfaces.http.app_info import router as app_info_router
from conflua.interfaces.http.capabilities.routes import router as capability_router
from conflua.interfaces.http.channels.routes import router as channel_router
from conflua.interfaces.http.diagnostics import router as diagnostics_router
from conflua.interfaces.http.events import router as room_events_router
from conflua.interfaces.http.filesystem import router as filesystem_router
from conflua.interfaces.http.images.routes import router as image_router
from conflua.interfaces.http.members.routes import router as member_router
from conflua.interfaces.http.messages.routes import router as message_router
from conflua.interfaces.http.preferences.agent_setup_routes import router as agent_setup_router
from conflua.interfaces.http.preferences.routes import router as preferences_router
from conflua.interfaces.http.queues.routes import router as queue_router
from conflua.interfaces.http.read_cursors.routes import router as read_cursors_router
from conflua.interfaces.http.rooms.routes import router as room_router
from conflua.interfaces.http.sessions.routes import router as session_router
from conflua.interfaces.http.tasks.routes import router as task_router
from conflua.interfaces.http.terminal.routes import router as terminal_router
from conflua.interfaces.http.ui_order.routes import router as ui_order_router
from conflua.interfaces.http.workspace_files.routes import router as workspace_files_router


async def reject_nul_in_connection_parameters(connection: HTTPConnection) -> None:
    parameters = chain(
        connection.path_params.values(),
        chain.from_iterable(connection.query_params.multi_items()),
        (connection.headers.get("X-Conflua-Session-Id"),),
    )
    if any(isinstance(value, str) and "\x00" in value for value in parameters):
        if connection.scope["type"] == "websocket":
            raise WebSocketException(
                code=status.WS_1008_POLICY_VIOLATION, reason="Validation error"
            )
        raise RoomInputError("Validation error", code="validation_error")


api_router = APIRouter(prefix="/api", dependencies=[Depends(reject_nul_in_connection_parameters)])
api_router.include_router(app_info_router)
api_router.include_router(diagnostics_router)
api_router.include_router(preferences_router)
api_router.include_router(ui_order_router)
api_router.include_router(read_cursors_router)
api_router.include_router(agent_setup_router)
api_router.include_router(room_router)
api_router.include_router(channel_router)
api_router.include_router(member_router)
api_router.include_router(message_router)
api_router.include_router(task_router)
api_router.include_router(queue_router)
api_router.include_router(image_router)
api_router.include_router(capability_router)
api_router.include_router(session_router)
api_router.include_router(room_events_router)
api_router.include_router(terminal_router)
api_router.include_router(filesystem_router)
api_router.include_router(workspace_files_router)
