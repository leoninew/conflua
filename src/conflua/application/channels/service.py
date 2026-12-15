from datetime import UTC, datetime
from pathlib import Path

from conflua.application.channels.ports import ChannelQueries, WorktreeDriver
from conflua.application.dto.channels import CreateChannel, IssuedChannelId, UpdateChannel
from conflua.application.errors.members import (
    ChannelArchivePartialError,
    ChannelDeletionPartialError,
    SessionCloseFailure,
)
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import Repositories, save_room_state
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.identifiers import new_tsid
from conflua.domain.rooms.channels import (
    archive_channel,
    ensure_channel_name_available,
    new_channel,
    rename_channel,
    unarchive_channel,
    validate_channel_deletable,
)
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError
from conflua.domain.rooms.models import Channel, ChannelListStatus, RoomState
from conflua.domain.rooms.resources import new_room_state
from conflua.domain.rooms.rules import (
    ensure_workspace_available,
    normalize_workspace_path,
    workspace_in_use,
)
from conflua.domain.rooms.worktrees import (
    candidate_worktree_slugs,
    derive_worktree_slug,
    normalize_worktree_name,
    sibling_worktree_path,
    worktree_branch_name,
)


class ChannelService(ChannelQueries):
    def __init__(
        self,
        scope: RepositoryScope[Repositories],
        guard: OperationGuard,
        git: WorktreeDriver,
        root: Path,
    ) -> None:
        self.scope = scope
        self.guard = guard
        self.git = git
        self.root = root.resolve()

    def channels(
        self,
        room_id: str,
        status: ChannelListStatus = "active",
        *,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> list[Channel]:
        items, _total = self.channels_summary(
            room_id, status=status, keyword=keyword, limit=limit, offset=offset
        )
        return items

    def channels_summary(
        self,
        room_id: str,
        status: ChannelListStatus = "active",
        *,
        keyword: str | None = None,
        limit: int | None = None,
        offset: int = 0,
    ) -> tuple[list[Channel], int]:
        with self.scope.read() as repos:
            room = repos.rooms.room(room_id)
            if status == "active" and keyword is None and limit is None and offset == 0:
                items = repos.channels.list_active(room.id, workspace_path=room.workspace_path)
                return items, len(items)
            items = repos.channels.list_by_status(
                room.id,
                workspace_path=room.workspace_path,
                status=status,
                keyword=keyword,
                limit=limit,
                offset=offset,
            )
            if limit is None and offset == 0:
                total = len(items)
            else:
                total = repos.channels.count_by_status(room.id, status=status, keyword=keyword)
            return items, total

    @staticmethod
    def _record_directory_event(repos: Repositories, room_id: str, channel_id: str) -> None:
        target_ids = {channel_id}
        target_ids.update(
            active_id for _, active_id in repos.channels.active_channel_ids([room_id])
        )
        for target_id in sorted(target_ids):
            repos.events.append(room_id, target_id, "room", channel_id)

    def channel(self, room_id: str, channel_id: str) -> Channel:
        with self.scope.read() as repos:
            room = repos.rooms.room(room_id)
            return repos.channels.channel(room.id, channel_id, workspace_path=room.workspace_path)

    def resolve_room_id(self, channel_id: str) -> str:
        with self.scope.read() as repos:
            room_id = repos.channels.room_id_for_channel(channel_id)
            repos.rooms.room(room_id)
            return room_id

    def issue_id(self, room_id: str) -> IssuedChannelId:
        with self.scope.read() as repos:
            repos.rooms.room(room_id)
        return IssuedChannelId(channel_id=new_tsid())

    def create(self, room_id: str, request: CreateChannel) -> Channel:
        channel_id = request.channel_id
        raw_worktree_name = request.worktree_name.strip() if request.worktree_name else ""
        if raw_worktree_name and not request.use_worktree:
            raise RoomInputError(
                "仅在创建 worktree 时可指定短名",
                code="worktree_name_requires_worktree",
            )
        explicit_slug = normalize_worktree_name(raw_worktree_name) if raw_worktree_name else None
        with self.guard.room(room_id):
            with self.scope.read() as repos:
                room = repos.rooms.room(room_id)
                if repos.channels.channel_exists(room_id, channel_id):
                    raise RoomConflictError("频道编号已被使用", code="channel_id_conflict")
                ensure_channel_name_available(request.name, repos.channels.active_names(room_id))
                source = room.workspace_path
                existing_paths: list[str] = []
                candidate_targets: list[tuple[str, str]] = []
                if request.use_worktree:
                    existing_paths = [
                        *repos.rooms.workspace_paths(),
                        *repos.channels.worktree_paths(),
                    ]
                    if explicit_slug is not None:
                        explicit_path = sibling_worktree_path(source, explicit_slug)
                        ensure_workspace_available(
                            explicit_path,
                            existing_paths,
                            message="该目录已被使用",
                            code="worktree_path_exists",
                        )
                        candidate_targets = [(explicit_path, worktree_branch_name(explicit_slug))]
                    else:
                        base_slug = derive_worktree_slug(request.name)
                        for slug in candidate_worktree_slugs(base_slug):
                            candidate_path = sibling_worktree_path(source, slug)
                            if not workspace_in_use(candidate_path, existing_paths):
                                candidate_targets.append(
                                    (candidate_path, worktree_branch_name(slug))
                                )
                        if not candidate_targets:
                            raise RoomConflictError("该目录已被使用", code="worktree_path_exists")
            path = normalize_workspace_path(source)
            branch: str | None = None
            commit: str | None = None
            if request.use_worktree:
                commit = self.git.inspect(source)
                selected_path: str | None = None
                selected_branch: str | None = None
                last_conflict: RoomConflictError | None = None
                for candidate_path, candidate_branch in candidate_targets:
                    try:
                        self.git.available(source, candidate_path, candidate_branch)
                    except RoomConflictError as exc:
                        if explicit_slug is not None or exc.code not in {
                            "worktree_path_exists",
                            "worktree_branch_exists",
                        }:
                            raise
                        last_conflict = exc
                        continue
                    try:
                        self.git.create(source, candidate_path, candidate_branch, commit)
                    except RoomConflictError as exc:
                        if exc.code == "worktree_operation_uncertain":
                            raise RoomConflictError(
                                f"Git 操作超时，目标目录 {candidate_path} 或分支 "
                                f"{candidate_branch} 状态不确定，请先核对 Git 与频道状态",
                                code=exc.code,
                            ) from exc
                        raise
                    except RoomInputError as exc:
                        if explicit_slug is not None or exc.code != "worktree_git_failed":
                            raise
                        try:
                            self.git.available(source, candidate_path, candidate_branch)
                        except RoomConflictError as conflict:
                            if conflict.code not in {
                                "worktree_path_exists",
                                "worktree_branch_exists",
                            }:
                                raise
                            last_conflict = conflict
                            continue
                        raise
                    selected_path = candidate_path
                    selected_branch = candidate_branch
                    break
                if selected_path is None or selected_branch is None:
                    if last_conflict is not None:
                        raise last_conflict
                    raise RoomConflictError("该目录已被使用", code="worktree_path_exists")
                try:
                    self.git.verify(source, selected_path, selected_branch, commit)
                except RoomConflictError as exc:
                    if exc.code in {
                        "worktree_operation_uncertain",
                        "worktree_identity_mismatch",
                    }:
                        raise RoomConflictError(
                            f"Worktree 校验未确认（目录 {selected_path}，分支 "
                            f"{selected_branch}），请先核对 Git 与频道状态",
                            code=exc.code,
                        ) from exc
                    raise
                path = selected_path
                branch = selected_branch
            created_at = datetime.now(UTC)
            channel = new_channel(
                room,
                channel_id=channel_id,
                name=request.name,
                description=request.description,
                working_path=path,
                use_worktree=request.use_worktree,
                branch=branch,
                base_commit=commit,
                created_at=created_at,
            )
            state = new_room_state(
                room,
                channel_id=channel.id,
                working_path=channel.working_path,
            )
            with self.scope.write() as repos:
                current_room = repos.rooms.room(room_id)
                ensure_channel_name_available(channel.name, repos.channels.active_names(room_id))
                repos.channels.insert(channel)
                empty_state = RoomState(
                    room=current_room,
                    channel_id=channel.id,
                    working_path=channel.working_path,
                    members=[],
                )
                save_room_state(repos, state, empty_state)
                self._record_directory_event(repos, current_room.id, channel.id)
            return channel

    def update(self, room_id: str, channel_id: str, request: UpdateChannel) -> Channel:
        with self.guard.room(room_id), self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            existing = repos.channels.channel(
                room.id, channel_id, workspace_path=room.workspace_path
            )
            updated = rename_channel(existing, request.name, request.description)
            if updated.status == "active":
                ensure_channel_name_available(
                    updated.name,
                    repos.channels.active_names(room_id, exclude_channel_id=channel_id),
                )
            repos.channels.save(updated)
            self._record_directory_event(repos, room_id, channel_id)
            return updated

    def delete(
        self,
        room_id: str,
        channel_id: str,
        *,
        close_session: bool = True,
        driver: SessionDriver | None = None,
    ) -> None:
        session_ids: list[str] = []
        with self.guard.room(room_id), self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            existing = repos.channels.channel(
                room.id, channel_id, workspace_path=room.workspace_path
            )
            validate_channel_deletable(existing)
            if repos.deliveries.has_submitting(room_id, channel_id=channel_id):
                raise RoomConflictError("频道操作正在进行", code="channel_operation_busy")
            if close_session and driver is not None and existing.status != "archived":
                session_ids = self._active_channel_session_ids(repos, room.id, channel_id)
            now = datetime.now(UTC)
            repos.channels.mark_deleted(room_id, channel_id, now)
            repos.members.mark_agents_deleted(room_id, channel_id=channel_id, deleted_at=now)
            repos.deliveries.soft_delete_pending(room_id, channel_id=channel_id, deleted_at=now)
            self._record_directory_event(repos, room_id, channel_id)
        failures = self._close_unreferenced_channel_sessions(
            room_id, channel_id, session_ids, close_session=close_session, driver=driver
        )
        if failures:
            raise ChannelDeletionPartialError(channel_id, failures)

    def unarchive(
        self,
        room_id: str,
        channel_id: str,
        *,
        name: str | None = None,
    ) -> Channel:
        with self.guard.room(room_id), self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            existing = repos.channels.channel(
                room.id, channel_id, workspace_path=room.workspace_path
            )
            if existing.status == "archived" and existing.workspace_kind == "worktree":
                repos.channels.working_path(room.id, channel_id, workspace_path=room.workspace_path)
            existing_names = repos.channels.active_names(room_id, exclude_channel_id=channel_id)
            unarchived = unarchive_channel(existing, name=name, existing_names=existing_names)
            if unarchived != existing:
                repos.channels.save(unarchived)
                self._record_directory_event(repos, room_id, channel_id)
            return unarchived

    def archive(
        self,
        room_id: str,
        channel_id: str,
        *,
        name: str | None = None,
        close_session: bool = True,
        driver: SessionDriver | None = None,
    ) -> Channel:
        session_ids: list[str] = []
        with self.guard.room(room_id), self.scope.write() as repos:
            room = repos.rooms.room(room_id)
            existing = repos.channels.channel(
                room.id, channel_id, workspace_path=room.workspace_path
            )
            existing_names = repos.channels.active_names(room_id, exclude_channel_id=channel_id)
            archived = archive_channel(
                existing, name=name, at=datetime.now(UTC), existing_names=existing_names
            )
            if archived != existing:
                if existing.status != "archived":
                    session_ids = self._active_channel_session_ids(repos, room.id, channel_id)
                repos.channels.save(archived)
                self._record_directory_event(repos, room_id, channel_id)
        failures = self._close_unreferenced_channel_sessions(
            room_id, channel_id, session_ids, close_session=close_session, driver=driver
        )
        if failures:
            raise ChannelArchivePartialError(archived, failures)
        return archived

    @staticmethod
    def _active_channel_session_ids(
        repos: Repositories, room_id: str, channel_id: str
    ) -> list[str]:
        return list(
            dict.fromkeys(
                member.session_id
                for member in repos.members.list_members(room_id, channel_id)
                if member.kind == "agent" and member.session_id
            )
        )

    def _close_unreferenced_channel_sessions(
        self,
        room_id: str,
        channel_id: str,
        session_ids: list[str],
        *,
        close_session: bool,
        driver: SessionDriver | None,
    ) -> dict[str, SessionCloseFailure]:
        if not (close_session and session_ids and driver is not None):
            return {}
        members = MemberService(self.scope, self.guard, driver, channel_id=channel_id)
        return members.close_unreferenced_sessions(room_id, session_ids)
