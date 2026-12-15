import asyncio
import json
import logging
from collections.abc import Sequence
from contextlib import suppress
from queue import Empty

from anyio import CancelScope
from fastapi import APIRouter, WebSocket, WebSocketDisconnect
from starlette.concurrency import run_in_threadpool
from starlette.websockets import WebSocketState

from conflua.application.dto.terminal import (
    OpenedMemberActivityStream,
    OpenedMemberTerminal,
    TerminalActivityEvent,
    TerminalStreamFormat,
)
from conflua.application.errors.terminal import (
    MemberTerminalUnsupportedError,
    TerminalCapacityExceededError,
    TerminalUnavailableError,
)
from conflua.application.terminal.ports import TerminalEventSubscription, TerminalSubscription
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.interfaces.http.terminal.dependencies import (
    TerminalServiceDependency,
    resolve_terminal_room_id,
)

MAX_SNAPSHOT_FRAME_BYTES = 256 * 1024
_SNAPSHOT_PREFIX = '{"type":"snapshot","events":['
_SNAPSHOT_SUFFIX = "]}"
_SNAPSHOT_ENVELOPE_BYTES = len((_SNAPSHOT_PREFIX + _SNAPSHOT_SUFFIX).encode("utf-8"))

router = APIRouter()


def resolve_stream_format(raw_format: str | None) -> TerminalStreamFormat:
    return "events" if raw_format == "events" else "ansi"


def build_snapshot_frames(
    events: Sequence[TerminalActivityEvent],
    *,
    max_frame_bytes: int = MAX_SNAPSHOT_FRAME_BYTES,
) -> list[str]:
    if not events:
        return []
    frames: list[str] = []
    batch: list[str] = []
    batch_bytes = _SNAPSHOT_ENVELOPE_BYTES
    for event in events:
        encoded_event = json.dumps(event.to_wire(), ensure_ascii=False, separators=(",", ":"))
        event_bytes = len(encoded_event.encode("utf-8"))
        separator_bytes = 1 if batch else 0
        if batch and batch_bytes + separator_bytes + event_bytes > max_frame_bytes:
            frames.append(_SNAPSHOT_PREFIX + ",".join(batch) + _SNAPSHOT_SUFFIX)
            batch = [encoded_event]
            batch_bytes = _SNAPSHOT_ENVELOPE_BYTES + event_bytes
        else:
            batch.append(encoded_event)
            batch_bytes += separator_bytes + event_bytes
    if batch:
        frames.append(_SNAPSHOT_PREFIX + ",".join(batch) + _SNAPSHOT_SUFFIX)
    return frames


@router.websocket("/channel/{channel_id}/member/{member_id}/terminal/stream")
async def stream_member_terminal(
    websocket: WebSocket,
    channel_id: str,
    member_id: str,
    service: TerminalServiceDependency,
    format: str = "ansi",
) -> None:
    await websocket.accept()
    stream_format = resolve_stream_format(format)
    try:
        try:
            room_id = await run_in_threadpool(resolve_terminal_room_id, websocket)
            if service is None:
                raise TerminalUnavailableError()
            if stream_format == "events":
                opened_events = await run_in_threadpool(
                    service.open_events, room_id, channel_id, member_id
                )
            else:
                opened_ansi = await run_in_threadpool(service.open, room_id, channel_id, member_id)
        except RoomNotFoundError as exc:
            await _send_error(websocket, exc.code, str(exc), 4404)
        except RoomConflictError as exc:
            await _send_error(websocket, exc.code, str(exc), 4409)
        except MemberTerminalUnsupportedError as exc:
            await _send_error(websocket, exc.code, str(exc), 4400)
        except TerminalCapacityExceededError as exc:
            await _send_error(websocket, exc.code, str(exc), 4429)
        except TerminalUnavailableError as exc:
            await _send_error(websocket, exc.code, str(exc), 4503)
        else:
            if stream_format == "events":
                await _stream_events(websocket, opened_events)
            else:
                await _stream_terminal(websocket, opened_ansi)
    except WebSocketDisconnect:
        return
    except Exception:
        logging.getLogger("conflua.http").exception(
            "Member terminal stream failed channel=%s member=%s", channel_id, member_id
        )
        with suppress(WebSocketDisconnect):
            await websocket.close(code=1011)


async def _send_error(websocket: WebSocket, code: str, message: str, close_code: int) -> None:
    await websocket.send_json({"type": "error", "code": code, "message": message})
    await websocket.close(code=close_code)


async def _stream_terminal(websocket: WebSocket, opened: OpenedMemberTerminal) -> None:
    subscription = opened.subscription
    tasks: list[asyncio.Task[None]] = []
    try:
        initial_bytes = subscription.initial_bytes
        await websocket.send_json(
            {
                "type": "ready",
                "protocol": "ansi",
                "runtime": opened.runtime,
                "sessionId": opened.session_id,
                "hasHistory": bool(initial_bytes),
            }
        )
        if initial_bytes:
            await websocket.send_bytes(initial_bytes)

        tasks = [
            asyncio.create_task(_send_output(websocket, subscription)),
            asyncio.create_task(_receive_control_frames(websocket)),
        ]
        done, _ = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        for task in done:
            task.result()
    finally:
        subscription.close()
        for task in tasks:
            task.cancel()
        if tasks:
            with CancelScope(shield=True):
                await asyncio.gather(*tasks, return_exceptions=True)

    if websocket.client_state is WebSocketState.CONNECTED:
        await websocket.close()


async def _stream_events(websocket: WebSocket, opened: OpenedMemberActivityStream) -> None:
    subscription = opened.subscription
    tasks: list[asyncio.Task[None]] = []
    try:
        initial_events = subscription.initial_events
        await websocket.send_json(
            {
                "type": "ready",
                "protocol": "events",
                "runtime": opened.runtime,
                "sessionId": opened.session_id,
                "hasHistory": bool(initial_events),
            }
        )
        for frame in build_snapshot_frames(initial_events):
            await websocket.send_text(frame)

        tasks = [
            asyncio.create_task(_send_events(websocket, subscription)),
            asyncio.create_task(_receive_control_frames(websocket)),
        ]
        done, _ = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        for task in done:
            task.result()
    finally:
        subscription.close()
        for task in tasks:
            task.cancel()
        if tasks:
            with CancelScope(shield=True):
                await asyncio.gather(*tasks, return_exceptions=True)

    if websocket.client_state is WebSocketState.CONNECTED:
        await websocket.close()


async def _send_output(websocket: WebSocket, subscription: TerminalSubscription) -> None:
    while True:
        try:
            data = await run_in_threadpool(subscription.get, timeout=0.5)
        except Empty:
            continue
        if data is None:
            return
        await websocket.send_bytes(data)


async def _send_events(websocket: WebSocket, subscription: TerminalEventSubscription) -> None:
    while True:
        try:
            event = await run_in_threadpool(subscription.get, timeout=0.5)
        except Empty:
            continue
        if event is None:
            return
        await websocket.send_text(
            json.dumps(
                {"type": "event", "event": event.to_wire()},
                ensure_ascii=False,
                separators=(",", ":"),
            )
        )


async def _receive_control_frames(websocket: WebSocket) -> None:
    while True:
        message = await websocket.receive()
        if message["type"] == "websocket.disconnect":
            return
        text = message.get("text")
        if text is None:
            continue
        try:
            control = json.loads(text)
        except (ValueError, RecursionError):
            continue
        if isinstance(control, dict) and control.get("type") == "ping":
            nonce = control.get("nonce")
            if isinstance(nonce, str):
                await websocket.send_text(json.dumps({"type": "pong", "nonce": nonce}))
