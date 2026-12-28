import json
import logging
import os
import tempfile
from collections.abc import Mapping, Sequence
from pathlib import Path
from threading import Lock

from conflua.application.dto.read_cursors import (
    MAX_READ_CURSOR_CHANNELS_PER_ROOM,
    MAX_READ_CURSOR_ROOMS,
    READ_CURSORS_VERSION,
    ReadCursors,
    ReadCursorUpdate,
    UpdatedReadCursors,
    UpdateReadCursors,
    parse_stored_read_cursors,
)
from conflua.application.dto.rooms import ChannelMessageHead
from conflua.application.errors.read_cursors import ReadCursorsReadError, ReadCursorsWriteError
from conflua.application.read_cursors.ports import ReadCursorsLoadState, ReadCursorsSnapshot

logger = logging.getLogger(__name__)


def _copy_channels(channels: Mapping[str, Mapping[str, int]]) -> dict[str, dict[str, int]]:
    return {room_id: dict(room_channels) for room_id, room_channels in channels.items()}


def _set_cursor_if_greater(
    channels: dict[str, dict[str, int]],
    room_id: str,
    channel_id: str,
    seen_seq: int,
) -> bool:
    existing_room = channels.get(room_id)
    existing_seq = existing_room.get(channel_id, 0) if existing_room is not None else 0
    if seen_seq <= existing_seq:
        return False
    room_channels = channels.pop(room_id, {})
    room_channels.pop(channel_id, None)
    room_channels[channel_id] = seen_seq
    while len(room_channels) > MAX_READ_CURSOR_CHANNELS_PER_ROOM:
        oldest_channel = next(iter(room_channels))
        room_channels.pop(oldest_channel, None)
    channels[room_id] = room_channels
    while len(channels) > MAX_READ_CURSOR_ROOMS:
        oldest_room = next(iter(channels))
        channels.pop(oldest_room, None)
    return True


class FileReadCursorsStore:
    def __init__(self, path: Path) -> None:
        self.path = path
        self._lock = Lock()

    def load(self) -> ReadCursors:
        with self._lock:
            _state, cursors = self._load_state()
            return cursors

    def ensure_initialized(self, heads: Sequence[ChannelMessageHead]) -> ReadCursorsSnapshot:
        with self._lock:
            state, stored = self._load_state()
            if state == "corrupt":
                return ReadCursorsSnapshot(cursors=stored, state=state, degraded=True)
            if stored.initialized:
                return ReadCursorsSnapshot(cursors=stored, state=state, degraded=False)

            merged_channels = _copy_channels(stored.channels)
            for head in heads:
                if head.latest_seq <= 0:
                    continue
                _set_cursor_if_greater(
                    merged_channels,
                    head.room_id,
                    head.channel_id,
                    head.latest_seq,
                )
            initialized = ReadCursors(
                version=READ_CURSORS_VERSION,
                initialized=True,
                channels=merged_channels,
            )
            try:
                self._save(initialized)
            except ReadCursorsWriteError:
                logger.warning(
                    "Unable to save initial read cursors; degrading to latestSeq",
                    exc_info=True,
                )
                return ReadCursorsSnapshot(cursors=initialized, state=state, degraded=True)
            return ReadCursorsSnapshot(cursors=initialized, state="valid", degraded=False)

    def update(self, patch: UpdateReadCursors) -> UpdatedReadCursors:
        aggregated: dict[tuple[str, str], int] = {}
        for item in patch.cursors:
            key = (item.room_id, item.channel_id)
            previous = aggregated.get(key)
            if previous is None or item.seen_seq > previous:
                aggregated[key] = item.seen_seq

        with self._lock:
            _state, stored = self._load_state()
            merged_channels = _copy_channels(stored.channels)
            changed = not stored.initialized
            updated: list[ReadCursorUpdate] = []
            for (room_id, channel_id), incoming_seq in aggregated.items():
                existing_seq = merged_channels.get(room_id, {}).get(channel_id, 0)
                effective_seq = max(existing_seq, incoming_seq)
                if effective_seq > existing_seq:
                    _set_cursor_if_greater(merged_channels, room_id, channel_id, effective_seq)
                    changed = True
                updated.append(
                    ReadCursorUpdate(
                        roomId=room_id,
                        channelId=channel_id,
                        seenSeq=effective_seq,
                    )
                )
            if changed:
                self._save(
                    ReadCursors(
                        version=READ_CURSORS_VERSION,
                        initialized=True,
                        channels=merged_channels,
                    )
                )
            return UpdatedReadCursors(updated=updated)

    def _load_state(self) -> tuple[ReadCursorsLoadState, ReadCursors]:
        try:
            raw = self.path.read_text(encoding="utf-8")
        except FileNotFoundError:
            return "missing", ReadCursors()
        except UnicodeError:
            logger.warning("Invalid read cursors file encoding", exc_info=True)
            return "corrupt", ReadCursors()
        except OSError as exc:
            raise ReadCursorsReadError("Unable to read read cursors") from exc
        try:
            payload = json.loads(raw)
        except ValueError:
            logger.warning("Invalid read cursors file JSON", exc_info=True)
            return "corrupt", ReadCursors()
        if not isinstance(payload, Mapping):
            logger.warning("Invalid read cursors file root payload")
            return "corrupt", ReadCursors()
        return "valid", parse_stored_read_cursors(payload)

    def _save(self, cursors: ReadCursors) -> None:
        temporary: Path | None = None
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(
                mode="w", encoding="utf-8", dir=self.path.parent, delete=False
            ) as handle:
                temporary = Path(handle.name)
                json.dump(
                    cursors.model_dump(by_alias=True),
                    handle,
                    ensure_ascii=False,
                    indent=2,
                )
                handle.write("\n")
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(temporary, self.path)
        except OSError as exc:
            raise ReadCursorsWriteError("Unable to save read cursors") from exc
        finally:
            if temporary is not None:
                try:
                    temporary.unlink(missing_ok=True)
                except OSError:
                    logger.warning("Unable to remove temporary read cursors file", exc_info=True)
