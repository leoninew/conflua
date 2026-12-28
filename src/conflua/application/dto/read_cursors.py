from collections.abc import Mapping
from typing import Annotated

from pydantic import AfterValidator, BaseModel, ConfigDict, Field, StrictInt

READ_CURSORS_VERSION = 1
MAX_READ_CURSOR_UPDATES = 2000
MAX_READ_CURSOR_ROOMS = 2000
MAX_READ_CURSOR_CHANNELS_PER_ROOM = 2000
MAX_ID_LENGTH = 256


def _has_control_chars(value: str) -> bool:
    return any(ord(char) < 32 or ord(char) == 127 for char in value)


def _validate_cursor_id(value: str) -> str:
    if _has_control_chars(value):
        raise ValueError("Read cursor IDs cannot contain control characters")
    cleaned = value.strip()
    if not cleaned or len(cleaned) > MAX_ID_LENGTH:
        raise ValueError(f"Read cursor IDs must contain between 1 and {MAX_ID_LENGTH} characters")
    return cleaned


_CursorId = Annotated[str, AfterValidator(_validate_cursor_id)]


def _sanitize_channels(raw: object) -> dict[str, dict[str, int]]:
    if not isinstance(raw, Mapping):
        return {}
    cleaned: dict[str, dict[str, int]] = {}
    for raw_room_id, raw_room_channels in raw.items():
        if not isinstance(raw_room_id, str) or _has_control_chars(raw_room_id):
            continue
        room_id = raw_room_id.strip()
        if (
            not room_id
            or len(room_id) > MAX_ID_LENGTH
            or not isinstance(raw_room_channels, Mapping)
        ):
            continue
        room_channels = cleaned.get(room_id)
        if room_channels is None:
            if len(cleaned) >= MAX_READ_CURSOR_ROOMS:
                continue
            room_channels = {}
        for raw_channel_id, raw_seq in raw_room_channels.items():
            if not isinstance(raw_channel_id, str) or _has_control_chars(raw_channel_id):
                continue
            channel_id = raw_channel_id.strip()
            if not channel_id or len(channel_id) > MAX_ID_LENGTH:
                continue
            if type(raw_seq) is not int or raw_seq < 0:
                continue
            existing = room_channels.get(channel_id)
            if existing is None:
                if len(room_channels) >= MAX_READ_CURSOR_CHANNELS_PER_ROOM:
                    continue
                room_channels[channel_id] = raw_seq
            elif raw_seq > existing:
                room_channels[channel_id] = raw_seq
        if room_channels:
            cleaned[room_id] = room_channels
    return cleaned


class ReadCursors(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    version: int = READ_CURSORS_VERSION
    initialized: bool = False
    channels: dict[str, dict[str, int]] = Field(default_factory=dict)

    def seen_seq(self, room_id: str, channel_id: str) -> int:
        return self.channels.get(room_id, {}).get(channel_id, 0)


class ReadCursorUpdate(BaseModel):
    model_config = ConfigDict(extra="forbid", frozen=True, populate_by_name=True)

    room_id: _CursorId = Field(alias="roomId")
    channel_id: _CursorId = Field(alias="channelId")
    seen_seq: StrictInt = Field(ge=0, alias="seenSeq")


class UpdateReadCursors(BaseModel):
    model_config = ConfigDict(extra="forbid", populate_by_name=True)

    cursors: list[ReadCursorUpdate] = Field(min_length=1, max_length=MAX_READ_CURSOR_UPDATES)


class UpdatedReadCursors(BaseModel):
    model_config = ConfigDict(frozen=True, populate_by_name=True)

    updated: list[ReadCursorUpdate] = Field(default_factory=list)


def parse_stored_read_cursors(raw: object) -> ReadCursors:
    """Parse a persisted read-cursors.json payload leniently, ignoring malformed entries."""
    if not isinstance(raw, Mapping):
        return ReadCursors()
    return ReadCursors(
        version=READ_CURSORS_VERSION,
        initialized=raw.get("initialized") is True,
        channels=_sanitize_channels(raw.get("channels")),
    )
