from collections.abc import Sequence

from conflua.application.dto.read_cursors import (
    ReadCursors,
    UpdatedReadCursors,
    UpdateReadCursors,
)
from conflua.application.dto.rooms import ChannelMessageHead
from conflua.application.read_cursors.ports import ReadCursorsStore


class ReadCursorsService:
    def __init__(self, store: ReadCursorsStore) -> None:
        self.store = store

    def get(self) -> ReadCursors:
        return self.store.load()

    def attach_seen_seqs(self, heads: Sequence[ChannelMessageHead]) -> list[ChannelMessageHead]:
        snapshot = self.store.ensure_initialized(heads)
        if snapshot.degraded:
            return [
                head.model_copy(
                    update={
                        "seen_seq": max(
                            snapshot.cursors.seen_seq(head.room_id, head.channel_id),
                            head.latest_seq,
                        )
                    }
                )
                for head in heads
            ]
        return [
            head.model_copy(
                update={"seen_seq": snapshot.cursors.seen_seq(head.room_id, head.channel_id)}
            )
            for head in heads
        ]

    def update(self, patch: UpdateReadCursors) -> UpdatedReadCursors:
        return self.store.update(patch)
