from typing import Annotated

from fastapi import Depends, WebSocket

from conflua.application.terminal.service import SessionTerminalService
from conflua.interfaces.http.dependencies import get_http_dependencies
from conflua.interfaces.http.persistence import get_independent_room_id, get_independent_scope


def resolve_terminal_room_id(websocket: WebSocket) -> str:
    return get_independent_room_id(websocket, get_independent_scope(websocket))


def get_terminal_service(websocket: WebSocket) -> SessionTerminalService | None:
    return get_http_dependencies(websocket).terminal_service


TerminalServiceDependency = Annotated[SessionTerminalService | None, Depends(get_terminal_service)]
