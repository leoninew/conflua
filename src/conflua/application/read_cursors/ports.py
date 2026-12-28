from collections.abc import Sequence
from dataclasses import dataclass
from typing import Literal, Protocol

from conflua.application.dto.read_cursors import (
    ReadCursors,
    UpdatedReadCursors,
    UpdateReadCursors,
)
from conflua.application.dto.rooms import ChannelMessageHead

ReadCursorsLoadState = Literal["missing", "corrupt", "valid"]


@dataclass(frozen=True)
class ReadCursorsSnapshot:
    cursors: ReadCursors
    state: ReadCursorsLoadState
    degraded: bool = False


class ReadCursorsStore(Protocol):
    def load(self) -> ReadCursors: ...
    def ensure_initialized(self, heads: Sequence[ChannelMessageHead]) -> ReadCursorsSnapshot: ...
    def update(self, patch: UpdateReadCursors) -> UpdatedReadCursors: ...
