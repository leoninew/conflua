from datetime import UTC, datetime
from pathlib import Path

from conflua.application.channels.ports import (
    ChannelQueries,
    WorktreeDriver,
    WorktreeRemovalState,
)
from conflua.application.dto.channels import (
    CreateChannel,
    IssuedChannelId,
    RoomWorktreeContext,
    UpdateChannel,
    WorktreeRemovalPreview,
)
from conflua.application.errors.members import (
    ChannelArchivePartialError,
    ChannelDeletionPartialError,
    SessionCloseFailure,
    WorktreeCleanupFailure,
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
    normalize_workspace_identity,
    normalize_workspace_path,
    workspace_in_use,
)
from conflua.domain.rooms.worktrees import (
    candidate_worktree_slugs,
    derive_worktree_slug,
    normalize_worktree_base_branch,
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

    def worktree_context(self, room_id: str) -> RoomWorktreeContext:
        with self.scope.read() as repos:
            room = repos.rooms.room(room_id)
            source = room.workspace_path
        state = self.git.context(source)
        return RoomWorktreeContext(
            is_git_repo=state.is_git_repo,
            is_repository_root=state.is_repository_root,
            current_branch=state.current_branch,
            head_commit=state.head_commit,
            head_short_commit=state.head_short_commit,
            branches=list(state.branches),
            error_code=state.error_code,
        )

    def preview_worktree_removal(self, room_id: str, channel_id: str) -> WorktreeRemovalPreview:
        with self.scope.read() as repos:
            room = repos.rooms.room(room_id)
            channel = repos.channels.channel(
                room.id, channel_id, workspace_path=room.workspace_path
            )
            source = room.workspace_path
        if channel.workspace_kind != "worktree":
            raise RoomInputError("该频道不是 Git worktree 频道", code="channel_not_worktree")
        state = self.git.preview_removal(
            source,
            channel.working_path,
            branch=channel.branch,
            base_branch=channel.base_branch,
            base_commit=channel.base_commit,
        )
        return WorktreeRemovalPreview(
            channel_id=channel.id,
            working_path=channel.working_path,
            branch=channel.branch,
            base_branch=channel.base_branch,
            base_commit=channel.base_commit,
            directory_exists=state.directory_exists,
            is_valid_worktree=state.is_valid_worktree,
            is_dirty=state.is_dirty,
            uncommitted_changes_count=state.uncommitted_changes_count,
            current_branch=state.current_branch,
            branch_matches_channel=state.branch_matches_channel,
            branch_exists=state.branch_exists,
            branch_checked_out_elsewhere=state.branch_checked_out_elsewhere,
            unmerged_commit_count=state.unmerged_commit_count,
            is_branch_merged_or_unchanged=state.is_branch_merged_or_unchanged,
            can_remove_worktree=state.can_remove_worktree,
            worktree_block_reason=state.worktree_block_reason,
            can_delete_branch=state.can_delete_branch,
            requires_force_delete_branch=state.requires_force_delete_branch,
            branch_block_reason=state.branch_block_reason,
        )

    def create(self, room_id: str, request: CreateChannel) -> Channel:
        channel_id = request.channel_id
        raw_worktree_name = request.worktree_name.strip() if request.worktree_name else ""
        if raw_worktree_name and not request.use_worktree:
            raise RoomInputError(
                "仅在创建 worktree 时可指定短名",
                code="worktree_name_requires_worktree",
            )
        raw_base_branch = request.base_branch.strip() if request.base_branch else ""
        if raw_base_branch and not request.use_worktree:
            raise RoomInputError(
                "仅在创建 worktree 时可指定基准分支",
                code="worktree_base_branch_requires_worktree",
            )
        explicit_slug = normalize_worktree_name(raw_worktree_name) if raw_worktree_name else None
        explicit_base_branch = (
            normalize_worktree_base_branch(raw_base_branch) if raw_base_branch else None
        )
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
            base_branch: str | None = None
            commit: str | None = None
            if request.use_worktree:
                resolved_base = self.git.resolve_base(source, explicit_base_branch)
                commit = resolved_base.base_commit
                base_branch = resolved_base.base_branch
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
                base_branch=base_branch,
                base_commit=commit,
                created_at=created_at,
            )
            state = new_room_state(
                room,
                channel_id=channel.id,
                working_path=channel.working_path,
            )
            with self.scope.write() as repos:
                if request.use_worktree:
                    repos.rooms.lock_workspace(normalize_workspace_identity(path))
                repos.rooms.lock(room_id)
                current_room = repos.rooms.room(room_id)
                repos.channels.lock_room_channels(room_id)
                if repos.channels.channel_exists(room_id, channel_id):
                    raise RoomConflictError("频道编号已被使用", code="channel_id_conflict")
                ensure_channel_name_available(channel.name, repos.channels.active_names(room_id))
                if request.use_worktree:
                    existing_paths = [
                        *repos.rooms.workspace_paths(),
                        *repos.channels.worktree_paths(),
                    ]
                    ensure_workspace_available(
                        path,
                        existing_paths,
                        message="该目录已被使用",
                        code="worktree_path_exists",
                    )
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
            repos.rooms.lock(room_id)
            room = repos.rooms.room(room_id)
            repos.channels.lock_room_channels(room_id)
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

    @staticmethod
    def _validate_worktree_removal_preview(
        preview: WorktreeRemovalState,
        *,
        branch_name: str | None,
        delete_branch: bool,
        force_delete_branch: bool,
    ) -> None:
        if not preview.can_remove_worktree:
            reason = preview.worktree_block_reason
            if reason == "worktree_dirty":
                raise RoomConflictError(
                    "Worktree 存在未提交或未跟踪改动，已拦截删除",
                    code="worktree_dirty",
                )
            if reason == "worktree_identity_mismatch":
                raise RoomConflictError(
                    "Worktree 身份不匹配，已拦截删除",
                    code="worktree_identity_mismatch",
                )
            if reason == "worktree_git_unavailable":
                raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable")
            raise RoomInputError("Git 操作失败，请核对仓库状态", code="worktree_git_failed")

        if delete_branch and preview.branch_exists:
            if not preview.can_delete_branch:
                branch_reason = preview.branch_block_reason
                if branch_reason == "worktree_branch_switched":
                    raise RoomConflictError(
                        "Worktree 当前已切换到其他分支，已拦截删除频道分支",
                        code="worktree_branch_switched",
                    )
                if branch_reason == "worktree_branch_in_use":
                    raise RoomConflictError(
                        "频道分支正在其他 worktree 中使用，无法删除",
                        code="worktree_branch_in_use",
                    )
                if branch_reason == "worktree_git_unavailable":
                    raise RoomInputError("无法完成 Git 操作", code="worktree_git_unavailable")
                raise RoomInputError("Git 操作失败，请核对仓库状态", code="worktree_git_failed")
            if preview.requires_force_delete_branch and not force_delete_branch:
                raise RoomConflictError(
                    f"分支 {branch_name or ''} 仍有 {preview.unmerged_commit_count} "
                    "个未合并提交，请确认强制删除",
                    code="worktree_branch_unmerged",
                )

    def delete(
        self,
        room_id: str,
        channel_id: str,
        *,
        close_session: bool = True,
        remove_worktree: bool = False,
        delete_branch: bool = False,
        force_delete_branch: bool = False,
        driver: SessionDriver | None = None,
    ) -> None:
        if force_delete_branch and not delete_branch:
            raise RoomInputError(
                "强制删除分支需要先启用删除分支",
                code="worktree_force_delete_requires_delete_branch",
            )
        if delete_branch and not remove_worktree:
            raise RoomInputError(
                "删除分支需要先移除 Git worktree 目录",
                code="worktree_delete_branch_requires_remove_worktree",
            )

        session_ids: list[str] = []
        source: str | None = None
        worktree_path: str | None = None
        branch_name: str | None = None
        should_delete_branch = False
        safe_verified_tip: str | None = None

        with self.guard.room(room_id):
            if remove_worktree:
                with self.scope.read() as repos:
                    room = repos.rooms.room(room_id)
                    existing = repos.channels.channel(
                        room.id, channel_id, workspace_path=room.workspace_path
                    )
                    validate_channel_deletable(existing)
                    if existing.workspace_kind != "worktree":
                        raise RoomInputError(
                            "该频道不是 Git worktree 频道", code="channel_not_worktree"
                        )
                    if repos.deliveries.has_submitting(room_id, channel_id=channel_id):
                        raise RoomConflictError("频道操作正在进行", code="channel_operation_busy")
                    if existing.status != "archived":
                        active_sessions = self._active_channel_session_ids(
                            repos, room.id, channel_id
                        )
                        if active_sessions and not close_session:
                            raise RoomConflictError(
                                "移除 Git worktree 目录前必须先关闭频道内关联会话",
                                code="worktree_remove_requires_close_session",
                            )
                    source = room.workspace_path
                    worktree_path = existing.working_path
                    branch_name = existing.branch
                    base_branch = existing.base_branch
                    base_commit = existing.base_commit

                preview = self.git.preview_removal(
                    source,
                    worktree_path,
                    branch=branch_name,
                    base_branch=base_branch,
                    base_commit=base_commit,
                )
                self._validate_worktree_removal_preview(
                    preview,
                    branch_name=branch_name,
                    delete_branch=delete_branch,
                    force_delete_branch=force_delete_branch,
                )
                should_delete_branch = bool(delete_branch and preview.branch_exists and branch_name)
                safe_verified_tip = (
                    preview.branch_tip
                    if (should_delete_branch and preview.is_branch_merged_or_unchanged)
                    else None
                )

            with self.scope.write() as repos:
                repos.rooms.lock(room_id)
                room = repos.rooms.room(room_id)
                repos.channels.lock_room_channels(room_id)
                existing = repos.channels.channel(
                    room.id, channel_id, workspace_path=room.workspace_path
                )
                validate_channel_deletable(existing)
                if repos.deliveries.has_submitting(room_id, channel_id=channel_id):
                    raise RoomConflictError("频道操作正在进行", code="channel_operation_busy")
                if existing.status != "archived" and (
                    remove_worktree or (close_session and driver is not None)
                ):
                    active_sessions = self._active_channel_session_ids(repos, room.id, channel_id)
                    if remove_worktree and active_sessions and not close_session:
                        raise RoomConflictError(
                            "移除 Git worktree 目录前必须先关闭频道内关联会话",
                            code="worktree_remove_requires_close_session",
                        )
                    if close_session and driver is not None:
                        session_ids = active_sessions
                now = datetime.now(UTC)
                repos.channels.mark_deleted(room_id, channel_id, now)
                repos.members.mark_agents_deleted(room_id, channel_id=channel_id, deleted_at=now)
                repos.deliveries.soft_delete_pending(room_id, channel_id=channel_id, deleted_at=now)
                self._record_directory_event(repos, room_id, channel_id)

        failures = self._close_unreferenced_channel_sessions(
            room_id, channel_id, session_ids, close_session=close_session, driver=driver
        )
        if remove_worktree and source is not None and worktree_path is not None:
            if failures:
                raise ChannelDeletionPartialError(
                    channel_id,
                    failures,
                    worktree_cleanup_failure=WorktreeCleanupFailure(
                        stage="worktree",
                        code="worktree_cleanup_skipped_session_open",
                        message="由于部分关联会话未能关闭，已跳过移除 Worktree 目录和分支",
                        path=worktree_path,
                        branch=branch_name,
                    ),
                )
            try:
                self.git.remove_worktree(source, worktree_path)
            except (RoomConflictError, RoomInputError) as exc:
                raise ChannelDeletionPartialError(
                    channel_id,
                    failures,
                    worktree_cleanup_failure=WorktreeCleanupFailure(
                        stage="worktree",
                        code=exc.code,
                        message=str(exc),
                        path=worktree_path,
                        branch=branch_name,
                    ),
                ) from exc
            if should_delete_branch and branch_name is not None:
                try:
                    self.git.delete_branch(
                        source,
                        branch_name,
                        force=force_delete_branch,
                        safe_verified_tip=safe_verified_tip,
                    )
                except (RoomConflictError, RoomInputError) as exc:
                    raise ChannelDeletionPartialError(
                        channel_id,
                        failures,
                        worktree_cleanup_failure=WorktreeCleanupFailure(
                            stage="branch",
                            code=exc.code,
                            message=str(exc),
                            path=worktree_path,
                            branch=branch_name,
                        ),
                    ) from exc
            return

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
            repos.rooms.lock(room_id)
            room = repos.rooms.room(room_id)
            repos.channels.lock_room_channels(room_id)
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
            repos.rooms.lock(room_id)
            room = repos.rooms.room(room_id)
            repos.channels.lock_room_channels(room_id)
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
            room_id,
            channel_id,
            session_ids,
            close_session=close_session,
            driver=driver,
            record_offline=True,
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
        record_offline: bool = False,
    ) -> dict[str, SessionCloseFailure]:
        if not (close_session and session_ids and driver is not None):
            return {}
        members = MemberService(self.scope, self.guard, driver, channel_id=channel_id)
        return members.close_unreferenced_sessions(
            room_id, session_ids, record_offline=record_offline
        )
