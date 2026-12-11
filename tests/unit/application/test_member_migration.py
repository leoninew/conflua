from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import MagicMock, Mock

import pytest
from pydantic import ValidationError
from sqlalchemy import select
from sqlalchemy.engine import URL
from sqlalchemy.orm import Session as SqlSession

from conflua.application.dto.members import SessionInfo, UpdateMember
from conflua.application.errors.members import (
    MemberUpdatePartialError,
    SessionRenameRejectedError,
)
from conflua.application.members.service import MemberService
from conflua.application.members.sessions import SessionDriver
from conflua.application.persistence import Repositories
from conflua.application.transactions import OperationGuard, RepositoryScope
from conflua.domain.rooms.errors import RoomConflictError, RoomInputError, RoomNotFoundError
from conflua.infrastructure.persistence.orm.base import Base
from conflua.infrastructure.persistence.orm.dialect import create_sqlite_engine
from conflua.infrastructure.persistence.repositories import SQLAlchemyRepositories
from conflua.infrastructure.persistence.schema.models import (
    ChannelRecord,
    MemberGroupRecord,
    MemberRecord,
    MessageRecord,
    RoomEventRecord,
    RoomRecord,
    SessionRecord,
)

NOW = datetime(2026, 12, 11, 6, 0, tzinfo=UTC)
ROOM_ID = "room-1"
OTHER_ROOM_ID = "room-2"
SOURCE_CHANNEL_ID = "ch-source"
TARGET_CHANNEL_ID = "ch-target"
ARCHIVED_CHANNEL_ID = "ch-archived"
DELETED_CHANNEL_ID = "ch-deleted"
WORKTREE_CHANNEL_ID = "ch-worktree"
OTHER_ROOM_CHANNEL_ID = "ch-other-room"
SESSION_ID = "00000000-0000-4000-8000-000000000011"
OTHER_SESSION_ID = "00000000-0000-4000-8000-000000000022"


class _SQLiteScope(RepositoryScope[Repositories]):
    def __init__(self, session: SqlSession) -> None:
        self._session = session

    @contextmanager
    def read(self) -> Iterator[Repositories]:
        yield SQLAlchemyRepositories(self._session)

    @contextmanager
    def write(self) -> Iterator[Repositories]:
        with self._session.begin_nested():
            yield SQLAlchemyRepositories(self._session)
        self._session.commit()


class _MigrationEnv:
    def __init__(self, tmp_path: Path) -> None:
        self.main_dir = tmp_path / "repo"
        self.worktree_dir = tmp_path / "repo-wt"
        self.main_dir.mkdir()
        self.worktree_dir.mkdir()
        self.engine = create_sqlite_engine(URL.create("sqlite", database=":memory:"))
        Base.metadata.create_all(self.engine)
        self.db = SqlSession(self.engine)
        self.scope = _SQLiteScope(self.db)
        self.guard = MagicMock(spec=OperationGuard)
        self.guard.session.return_value.__enter__.return_value = None
        self.guard.session.return_value.__exit__.return_value = None
        self.driver = Mock(spec=SessionDriver)
        self._seed()

    def _seed(self) -> None:
        main_path = self.main_dir.as_posix()
        worktree_path = self.worktree_dir.as_posix()
        self.db.add_all(
            [
                RoomRecord(
                    id=ROOM_ID,
                    name="Room 1",
                    description="",
                    workspace_path=main_path,
                    raw_workspace_path=main_path,
                ),
                RoomRecord(
                    id=OTHER_ROOM_ID,
                    name="Room 2",
                    description="",
                    workspace_path=worktree_path,
                    raw_workspace_path=worktree_path,
                ),
            ]
        )
        self.db.flush()
        self.db.add_all(
            [
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=SOURCE_CHANNEL_ID,
                    name="默认",
                    is_default=True,
                    status="active",
                    workspace_kind="existing",
                ),
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=TARGET_CHANNEL_ID,
                    name="目标频道",
                    is_default=False,
                    status="active",
                    workspace_kind="existing",
                ),
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=ARCHIVED_CHANNEL_ID,
                    name="归档频道",
                    is_default=False,
                    status="archived",
                    workspace_kind="existing",
                    archived_at=NOW,
                ),
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=DELETED_CHANNEL_ID,
                    name="已删频道",
                    is_default=False,
                    status="active",
                    workspace_kind="existing",
                    is_deleted=True,
                    deleted_at=NOW,
                ),
                ChannelRecord(
                    room_id=ROOM_ID,
                    id=WORKTREE_CHANNEL_ID,
                    name="Worktree 频道",
                    is_default=False,
                    status="active",
                    workspace_kind="worktree",
                    worktree_path=worktree_path,
                ),
                ChannelRecord(
                    room_id=OTHER_ROOM_ID,
                    id=OTHER_ROOM_CHANNEL_ID,
                    name="其他项目默认",
                    is_default=True,
                    status="active",
                    workspace_kind="existing",
                ),
            ]
        )
        self.db.flush()
        self.db.add_all(
            [
                SessionRecord(
                    room_id=ROOM_ID,
                    id=SESSION_ID,
                    name="原会话名",
                    provider="codex",
                    runtime="codex",
                    model="gpt-5.4",
                    presence="available",
                    observed_at=NOW,
                ),
                SessionRecord(
                    room_id=ROOM_ID,
                    id=OTHER_SESSION_ID,
                    name="其他会话",
                    provider="codex",
                    runtime="codex",
                    model="gpt-5.4",
                    presence="available",
                    observed_at=NOW,
                ),
            ]
        )
        self.db.flush()
        self.db.add_all(
            [
                MemberGroupRecord(
                    room_id=ROOM_ID,
                    channel_id=SOURCE_CHANNEL_ID,
                    id="grp-source",
                    name="后端组",
                ),
                MemberGroupRecord(
                    room_id=ROOM_ID,
                    channel_id=TARGET_CHANNEL_ID,
                    id="grp-target",
                    name="目标分组",
                ),
            ]
        )
        self.db.flush()
        self.db.add_all(
            [
                MemberRecord(
                    room_id=ROOM_ID,
                    channel_id=SOURCE_CHANNEL_ID,
                    id="human-source",
                    kind="human",
                    session_id=None,
                    group_id=None,
                    name="用户",
                    initials="用户",
                    presence="available",
                    activity="",
                    activity_source="human",
                    observed_at=NOW,
                ),
                MemberRecord(
                    room_id=ROOM_ID,
                    channel_id=TARGET_CHANNEL_ID,
                    id="human-target",
                    kind="human",
                    session_id=None,
                    group_id=None,
                    name="用户",
                    initials="用户",
                    presence="available",
                    activity="",
                    activity_source="human",
                    observed_at=NOW,
                ),
                MemberRecord(
                    room_id=ROOM_ID,
                    channel_id=SOURCE_CHANNEL_ID,
                    id="member-bound",
                    kind="agent",
                    session_id=SESSION_ID,
                    group_id="grp-source",
                    name="后端开发",
                    initials="后端",
                    presence="busy",
                    activity="共享 Codex 会话忙碌，消息可排队",
                    activity_source="codex",
                    observed_at=NOW,
                ),
                MemberRecord(
                    room_id=ROOM_ID,
                    channel_id=SOURCE_CHANNEL_ID,
                    id="member-unbound",
                    kind="agent",
                    session_id=None,
                    group_id="grp-source",
                    name="待绑定成员",
                    initials="待绑",
                    presence="unknown",
                    activity="未绑定 Codex 会话",
                    activity_source="member",
                    observed_at=NOW,
                ),
            ]
        )
        self.db.flush()
        # Historical message referencing source member verifies soft-delete preserves FK integrity.
        self.db.add(
            MessageRecord(
                room_id=ROOM_ID,
                channel_id=SOURCE_CHANNEL_ID,
                id="msg-1",
                publisher_id="member-bound",
                seq=1,
                content="历史消息",
            )
        )
        self.db.commit()

    def service(self, channel_id: str | None = SOURCE_CHANNEL_ID) -> MemberService:
        return MemberService(
            self.scope,
            self.guard,
            self.driver,
            channel_id=channel_id,
            session_name_max_length=20,
        )

    def events(self, channel_id: str) -> list[tuple[str, str]]:
        rows = self.db.execute(
            select(RoomEventRecord.kind, RoomEventRecord.entity_id)
            .where(RoomEventRecord.room_id == ROOM_ID, RoomEventRecord.channel_id == channel_id)
            .order_by(RoomEventRecord.event_id)
        ).all()
        return [(kind, entity_id) for kind, entity_id in rows]

    def close(self) -> None:
        self.db.close()
        self.engine.dispose()


@pytest.fixture
def env(tmp_path: Path) -> Iterator[_MigrationEnv]:
    fixture = _MigrationEnv(tmp_path)
    try:
        yield fixture
    finally:
        fixture.close()


def test_update_member_dto_strips_and_validates_target_channel_id() -> None:
    parsed = UpdateMember.model_validate({"targetChannelId": "  ch-2  "})
    assert parsed.target_channel_id == "ch-2"

    for invalid in ("", "   ", "\t\n"):
        with pytest.raises(ValidationError):
            UpdateMember.model_validate({"targetChannelId": invalid})


def test_migrate_bound_member_succeeds_atomically_without_closing_session(
    env: _MigrationEnv,
) -> None:
    changed = env.service().update_member(
        ROOM_ID,
        "member-bound",
        UpdateMember(target_channel_id=TARGET_CHANNEL_ID),
    )

    assert changed.id != "member-bound"
    assert changed.channel_id == TARGET_CHANNEL_ID
    assert changed.name == "后端开发"
    assert changed.initials == "后端"
    assert changed.group_id is None
    assert changed.session_id == SESSION_ID
    assert changed.presence == "busy"
    assert changed.activity == "共享 Codex 会话忙碌，消息可排队"
    assert changed.activity_source == "codex"
    assert changed.observed_at == NOW

    # Source metadata returned so caller staying on source channel can refresh immediately.
    source_meta_member = next(m for m in changed.metadata.members if m.id == "member-bound")
    assert source_meta_member.deleted_at is not None
    assert all(m.id != changed.id for m in changed.metadata.members)

    # Target channel has the newly created active member and resolves its session.
    repos = SQLAlchemyRepositories(env.db)
    target_active = repos.members.list_members(ROOM_ID, TARGET_CHANNEL_ID, include_deleted=False)
    migrated = next(m for m in target_active if m.id == changed.id)
    assert migrated.group_id is None
    assert migrated.session_id == SESSION_ID
    assert [s.id for s in repos.members.list_sessions(ROOM_ID, TARGET_CHANNEL_ID)] == [SESSION_ID]

    # Both source and target channels emitted member events.
    assert env.events(SOURCE_CHANNEL_ID) == [("member", "member-bound")]
    assert env.events(TARGET_CHANNEL_ID) == [("member", changed.id)]

    # Session driver was never asked to close the underlying session.
    env.driver.close_session.assert_not_called()


def test_migrate_unbound_member_and_explicit_null_group_id_succeeds(env: _MigrationEnv) -> None:
    changed = env.service().update_member(
        ROOM_ID,
        "member-unbound",
        UpdateMember(group_id=None, target_channel_id=TARGET_CHANNEL_ID),
    )

    assert changed.id != "member-unbound"
    assert changed.channel_id == TARGET_CHANNEL_ID
    assert changed.session_id is None
    assert changed.group_id is None
    assert changed.name == "待绑定成员"
    assert env.events(SOURCE_CHANNEL_ID) == [("member", "member-unbound")]
    assert env.events(TARGET_CHANNEL_ID) == [("member", changed.id)]


def test_rename_and_migrate_avoids_target_old_name_and_keeps_source_history_name(
    env: _MigrationEnv,
) -> None:
    # Target channel already has a member named "后端开发".
    env.db.add(
        MemberRecord(
            room_id=ROOM_ID,
            channel_id=TARGET_CHANNEL_ID,
            id="existing-backend",
            kind="agent",
            session_id=OTHER_SESSION_ID,
            group_id=None,
            name="后端开发",
            initials="后端",
            presence="available",
            activity="空闲",
            activity_source="codex",
            observed_at=NOW,
        )
    )
    env.db.commit()

    changed = env.service().update_member(
        ROOM_ID,
        "member-bound",
        UpdateMember(name="后端二号", target_channel_id=TARGET_CHANNEL_ID),
    )

    assert changed.channel_id == TARGET_CHANNEL_ID
    assert changed.name == "后端二号"
    assert changed.initials == "后端"
    # Source soft-deleted member retains its historical name.
    source_old = next(m for m in changed.metadata.members if m.id == "member-bound")
    assert source_old.name == "后端开发"
    assert source_old.deleted_at is not None


def test_migrate_with_session_rename_success_and_partial_failure(env: _MigrationEnv) -> None:
    env.driver.rename_session.return_value = SessionInfo(
        SESSION_ID, "codex", "新会话名", "idle", cwd=env.main_dir.as_posix()
    )

    changed = env.service().update_member(
        ROOM_ID,
        "member-bound",
        UpdateMember(target_channel_id=TARGET_CHANNEL_ID, session_name=" 新会话名 "),
    )

    assert changed.channel_id == TARGET_CHANNEL_ID
    env.driver.rename_session.assert_called_once_with(SESSION_ID, "新会话名")
    cached = next(s for s in changed.metadata.sessions if s.id == SESSION_ID)
    assert cached.name == "新会话名"
    assert ("session", SESSION_ID) in env.events(TARGET_CHANNEL_ID)

    # Migrate back to source channel while session rename fails -> partial error.
    error = SessionRenameRejectedError("会话已归档")
    env.driver.rename_session.side_effect = error
    with pytest.raises(MemberUpdatePartialError) as caught:
        env.service(TARGET_CHANNEL_ID).update_member(
            ROOM_ID,
            changed.id,
            UpdateMember(target_channel_id=SOURCE_CHANNEL_ID, session_name="失败会话名"),
        )

    assert caught.value.code == "member_update_partial"
    assert caught.value.outcome == "partial"
    assert caught.value.cause is error
    assert caught.value.member.channel_id == SOURCE_CHANNEL_ID
    assert caught.value.member.id != changed.id
    # Migration persisted despite rename failure.
    repos = SQLAlchemyRepositories(env.db)
    source_active = repos.members.list_members(ROOM_ID, SOURCE_CHANNEL_ID, include_deleted=False)
    assert any(m.id == caught.value.member.id and m.session_id == SESSION_ID for m in source_active)
    target_active = repos.members.list_members(ROOM_ID, TARGET_CHANNEL_ID, include_deleted=False)
    assert all(m.id != changed.id for m in target_active)


@pytest.mark.parametrize(
    ("target_member_kwargs", "request_name"),
    [
        # Same name in a group, unbound, offline/unknown.
        (
            {
                "id": "conflict-grouped-unbound",
                "session_id": None,
                "group_id": "grp-target",
                "name": "后端开发",
                "presence": "offline",
            },
            None,
        ),
        # Renaming to fixed human member name in target channel.
        (None, "用户"),
    ],
)
def test_migrate_rejects_target_name_conflict_regardless_of_group_or_binding(
    env: _MigrationEnv,
    target_member_kwargs: dict[str, str | None] | None,
    request_name: str | None,
) -> None:
    if target_member_kwargs is not None:
        env.db.add(
            MemberRecord(
                room_id=ROOM_ID,
                channel_id=TARGET_CHANNEL_ID,
                id=str(target_member_kwargs["id"]),
                kind="agent",
                session_id=target_member_kwargs["session_id"],
                group_id=target_member_kwargs["group_id"],
                name=str(target_member_kwargs["name"]),
                initials="后端",
                presence=str(target_member_kwargs["presence"]),
                activity="未绑定",
                activity_source="member",
                observed_at=NOW,
            )
        )
        env.db.commit()

    request = (
        UpdateMember(name=request_name, target_channel_id=TARGET_CHANNEL_ID)
        if request_name is not None
        else UpdateMember(target_channel_id=TARGET_CHANNEL_ID)
    )
    with pytest.raises(RoomConflictError) as caught:
        env.service().update_member(ROOM_ID, "member-bound", request)

    assert caught.value.code == "member_name_conflict"
    repos = SQLAlchemyRepositories(env.db)
    assert repos.members.get_member(ROOM_ID, SOURCE_CHANNEL_ID, "member-bound") is not None
    assert env.events(SOURCE_CHANNEL_ID) == []
    assert env.events(TARGET_CHANNEL_ID) == []


def test_migrate_ignores_soft_deleted_same_name_member_in_target_channel(
    env: _MigrationEnv,
) -> None:
    env.db.add(
        MemberRecord(
            room_id=ROOM_ID,
            channel_id=TARGET_CHANNEL_ID,
            id="old-deleted",
            kind="agent",
            session_id=None,
            group_id=None,
            name="后端开发",
            initials="后端",
            presence="unknown",
            activity="",
            activity_source="member",
            observed_at=NOW,
            is_deleted=True,
            deleted_at=NOW,
        )
    )
    env.db.commit()

    changed = env.service().update_member(
        ROOM_ID,
        "member-bound",
        UpdateMember(target_channel_id=TARGET_CHANNEL_ID),
    )
    assert changed.channel_id == TARGET_CHANNEL_ID
    assert changed.name == "后端开发"


def test_migrate_rejects_target_session_conflict_without_mutating_channels(
    env: _MigrationEnv,
) -> None:
    env.db.add(
        MemberRecord(
            room_id=ROOM_ID,
            channel_id=TARGET_CHANNEL_ID,
            id="same-session-member",
            kind="agent",
            session_id=SESSION_ID,
            group_id=None,
            name="不同名称",
            initials="不同",
            presence="available",
            activity="空闲",
            activity_source="codex",
            observed_at=NOW,
        )
    )
    env.db.commit()

    with pytest.raises(RoomConflictError) as caught:
        env.service().update_member(
            ROOM_ID,
            "member-bound",
            UpdateMember(target_channel_id=TARGET_CHANNEL_ID),
        )

    assert caught.value.code == "member_session_conflict"
    repos = SQLAlchemyRepositories(env.db)
    assert repos.members.get_member(ROOM_ID, SOURCE_CHANNEL_ID, "member-bound") is not None
    assert len(repos.members.list_members(ROOM_ID, TARGET_CHANNEL_ID, include_deleted=False)) == 2
    assert env.events(SOURCE_CHANNEL_ID) == []
    assert env.events(TARGET_CHANNEL_ID) == []


@pytest.mark.parametrize(
    ("target_channel_id", "error_type", "expected_code"),
    [
        (ARCHIVED_CHANNEL_ID, RoomConflictError, "channel_archived"),
        (DELETED_CHANNEL_ID, RoomConflictError, "channel_unavailable"),
        (WORKTREE_CHANNEL_ID, RoomConflictError, "channel_directory_mismatch"),
        (OTHER_ROOM_CHANNEL_ID, RoomNotFoundError, "channel_not_found"),
        ("ch-does-not-exist", RoomNotFoundError, "channel_not_found"),
    ],
)
def test_migrate_rejects_invalid_target_channels(
    env: _MigrationEnv,
    target_channel_id: str,
    error_type: type[Exception],
    expected_code: str,
) -> None:
    with pytest.raises(error_type) as caught:
        env.service().update_member(
            ROOM_ID,
            "member-bound",
            UpdateMember(target_channel_id=target_channel_id),
        )

    assert getattr(caught.value, "code", None) == expected_code
    repos = SQLAlchemyRepositories(env.db)
    assert repos.members.get_member(ROOM_ID, SOURCE_CHANNEL_ID, "member-bound") is not None
    assert env.events(SOURCE_CHANNEL_ID) == []


@pytest.mark.parametrize("service_channel_id", [SOURCE_CHANNEL_ID, None])
def test_migrate_rejects_non_null_group_id(
    env: _MigrationEnv, service_channel_id: str | None
) -> None:
    with pytest.raises(RoomInputError) as caught:
        env.service(service_channel_id).update_member(
            ROOM_ID,
            "member-bound",
            UpdateMember(group_id="grp-source", target_channel_id=TARGET_CHANNEL_ID),
        )

    assert caught.value.code == "member_migrate_group_forbidden"
    repos = SQLAlchemyRepositories(env.db)
    assert repos.members.get_member(ROOM_ID, SOURCE_CHANNEL_ID, "member-bound") is not None


def test_migrate_rejects_human_member(env: _MigrationEnv) -> None:
    with pytest.raises(RoomInputError) as caught:
        env.service().update_member(
            ROOM_ID,
            "human-source",
            UpdateMember(target_channel_id=TARGET_CHANNEL_ID),
        )

    assert caught.value.code == "human_member_edit_forbidden"
    repos = SQLAlchemyRepositories(env.db)
    assert repos.members.get_member(ROOM_ID, SOURCE_CHANNEL_ID, "human-source") is not None


def test_same_target_channel_id_is_treated_as_in_channel_update(env: _MigrationEnv) -> None:
    changed = env.service().update_member(
        ROOM_ID,
        "member-bound",
        UpdateMember(name="同频道改名", group_id="grp-source", target_channel_id=SOURCE_CHANNEL_ID),
    )

    assert changed.id == "member-bound"
    assert changed.channel_id == SOURCE_CHANNEL_ID
    assert changed.name == "同频道改名"
    assert changed.group_id == "grp-source"
    assert env.events(SOURCE_CHANNEL_ID) == [("member", "member-bound")]
    assert env.events(TARGET_CHANNEL_ID) == []
