"""HTTP route modules."""

from fastapi import APIRouter

from conflua.interfaces.http.app_info import router as app_info_router
from conflua.interfaces.http.capabilities.routes import router as capability_router
from conflua.interfaces.http.channels.routes import router as channel_router
from conflua.interfaces.http.diagnostics import router as diagnostics_router
from conflua.interfaces.http.events import router as room_events_router
from conflua.interfaces.http.images.routes import router as image_router
from conflua.interfaces.http.members.routes import router as member_router
from conflua.interfaces.http.messages.routes import router as message_router
from conflua.interfaces.http.preferences.routes import router as preferences_router
from conflua.interfaces.http.queues.routes import router as queue_router
from conflua.interfaces.http.rooms.routes import router as room_router
from conflua.interfaces.http.sessions.routes import router as session_router
from conflua.interfaces.http.terminal.routes import router as terminal_router

api_router = APIRouter(prefix="/api")
api_router.include_router(app_info_router)
api_router.include_router(diagnostics_router)
api_router.include_router(preferences_router)
api_router.include_router(room_router)
api_router.include_router(channel_router)
api_router.include_router(member_router)
api_router.include_router(message_router)
api_router.include_router(queue_router)
api_router.include_router(image_router)
api_router.include_router(capability_router)
api_router.include_router(session_router)
api_router.include_router(room_events_router)
api_router.include_router(terminal_router)
