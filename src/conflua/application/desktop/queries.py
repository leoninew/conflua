from datetime import datetime

from conflua.application.desktop.ports import DesktopExitNotificationQueries
from conflua.application.dto.desktop import ShutdownNotificationTarget
from conflua.application.persistence import Repositories
from conflua.application.transactions import RepositoryScope


class DesktopExitNotificationReader(DesktopExitNotificationQueries):
    def __init__(self, scope: RepositoryScope[Repositories]) -> None:
        self.scope = scope

    def notification_targets(self, started_at: datetime) -> list[ShutdownNotificationTarget]:
        with self.scope.read() as repos:
            human_ids = repos.members.human_member_ids()
            if not human_ids:
                return []
            candidate_pairs = repos.messages.channels_with_messages_by_publishers_since(
                started_at, list(set(human_ids.values()))
            )
            if not candidate_pairs:
                return []
            active_rooms = {room.id for room in repos.rooms.rooms()}
            active_channels = repos.channels.active_channel_ids(list(active_rooms))
            valid_pairs = [
                (room_id, channel_id)
                for room_id, channel_id in candidate_pairs
                if room_id in active_rooms and (room_id, channel_id) in active_channels
            ]
            if not valid_pairs:
                return []
            agents = repos.members.active_agent_members(valid_pairs)
            return [
                ShutdownNotificationTarget(room_id, tuple(member_ids), channel_id)
                for (room_id, channel_id), member_ids in sorted(agents.items())
                if member_ids
            ]
