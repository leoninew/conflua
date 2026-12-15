from dataclasses import dataclass
from typing import Literal

from conflua.application.dto.members import ChangedMember, SessionBinding
from conflua.domain.rooms.errors import RoomConflictError, RoomNotFoundError
from conflua.domain.rooms.models import AgentRuntime, Channel


class ExpectedRuntimeUnavailableError(Exception):
    """Marker base for expected external runtime config/transport/availability failures."""


class SessionUnavailableError(RuntimeError):
    def __init__(
        self,
        message: str,
        *,
        code: str = "service_unavailable",
        recovery: str | None = None,
        outcome: str | None = None,
        phase: str | None = None,
        session_id: str | None = None,
        unarchived: bool = False,
        runtime: str | None = None,
    ) -> None:
        super().__init__(message)
        self.code = code
        self.recovery = recovery
        self.outcome = outcome
        self.phase = phase
        self.session_id = session_id
        self.unarchived = unarchived
        self.runtime = runtime


class SessionModelCliUnavailableError(SessionUnavailableError):
    def __init__(self, runtime: AgentRuntime) -> None:
        super().__init__(
            "无法启动智能体 CLI，请检查配置的可执行文件路径和执行权限",
            code="session_model_unavailable",
            recovery=f"check_{runtime}_cli",
            runtime=runtime,
        )


class CodexUnavailableError(SessionUnavailableError):
    def __init__(self, message: str = "无法连接 Codex 共享 daemon，请稍后重试") -> None:
        super().__init__(message, code="codex_daemon_unavailable")


class SessionNotFoundError(RoomNotFoundError):
    def __init__(self, message: str = "会话不存在或无法查询") -> None:
        super().__init__(message, code="session_not_found")


class SessionRenameUnsupportedError(RuntimeError):
    def __init__(self, message: str = "当前智能体运行时不支持修改会话名称") -> None:
        super().__init__(message)
        self.code = "session_rename_unsupported"


class SessionRenameRejectedError(RuntimeError):
    def __init__(self, message: str) -> None:
        super().__init__(message)
        self.code = "session_rename_rejected"


class MemberUpdatePartialError(RuntimeError):
    def __init__(self, member: ChangedMember, cause: Exception) -> None:
        super().__init__("成员信息已保存，但会话名称未能更新")
        self.member = member
        self.cause = cause
        self.code = "member_update_partial"
        self.outcome = "partial"


class SessionCreationRejectedError(RuntimeError):
    def __init__(self, message: str, *, code: str = "session_create_rejected") -> None:
        super().__init__(message)
        self.code = code


class MemberAdditionFailedError(RuntimeError):
    def __init__(self, session_id: str) -> None:
        super().__init__("会话已创建，添加成员失败")
        self.session_id = session_id
        self.code = "member_add_failed"


class SessionCreationUnknownError(RuntimeError):
    def __init__(
        self, message: str, *, session_id: str | None = None, code: str = "session_create_unknown"
    ) -> None:
        super().__init__(message)
        self.code = code
        self.session_id = session_id


class SessionCloseRejectedError(RuntimeError):
    def __init__(
        self,
        message: str,
        *,
        session_id: str | None = None,
        code: str = "session_close_rejected",
    ) -> None:
        super().__init__(message)
        self.session_id = session_id
        self.code = code


class SessionCloseUnknownError(RuntimeError):
    def __init__(
        self,
        message: str,
        *,
        session_id: str | None = None,
        code: str = "session_close_unknown",
    ) -> None:
        super().__init__(message)
        self.session_id = session_id
        self.code = code


class SessionBoundElsewhereError(RuntimeError):
    """The session is still actively bound to members in other channels."""

    def __init__(
        self,
        message: str,
        *,
        session_id: str,
        bindings: list[SessionBinding],
        code: str = "session_bound_elsewhere",
    ) -> None:
        super().__init__(message)
        self.session_id = session_id
        self.bindings = bindings
        self.code = code


class MemberRemovalPartialError(RuntimeError):
    def __init__(
        self,
        member: ChangedMember,
        cause: SessionCloseRejectedError | SessionCloseUnknownError | SessionBoundElsewhereError,
    ) -> None:
        super().__init__(str(cause))
        self.member = member
        self.cause = cause
        self.session_id = member.session_id
        self.code = cause.code


type SessionCloseFailure = (
    SessionCloseRejectedError | SessionCloseUnknownError | SessionBoundElsewhereError
)


class MemberGroupRemovalPartialError(RuntimeError):
    def __init__(self, group_id: str, failures: dict[str, SessionCloseFailure]) -> None:
        super().__init__("分组及成员已删除，但部分关联会话未能确认关闭")
        self.group_id = group_id
        self.failures = failures
        self.code = "member_group_removal_partial"


class ChannelArchivePartialError(RuntimeError):
    def __init__(self, channel: Channel, failures: dict[str, SessionCloseFailure]) -> None:
        super().__init__("频道已归档，但部分关联会话未能确认关闭")
        self.channel = channel
        self.failures = failures
        self.code = "channel_archive_partial"


type WorktreeCleanupStage = Literal["worktree", "branch"]


@dataclass(frozen=True)
class WorktreeCleanupFailure:
    stage: WorktreeCleanupStage
    code: str
    message: str
    path: str | None = None
    branch: str | None = None


class ChannelDeletionPartialError(RuntimeError):
    def __init__(
        self,
        channel_id: str,
        failures: dict[str, SessionCloseFailure],
        *,
        worktree_cleanup_failure: WorktreeCleanupFailure | None = None,
    ) -> None:
        if worktree_cleanup_failure is not None:
            message = "频道已删除，但部分关联会话或 Worktree 资源未能完成清理"
        else:
            message = "频道已删除，但部分关联会话未能确认关闭"
        super().__init__(message)
        self.channel_id = channel_id
        self.failures = failures
        self.worktree_cleanup_failure = worktree_cleanup_failure
        self.code = "channel_delete_partial"


class RoomDeletionPartialError(RuntimeError):
    def __init__(self, room_id: str, failures: dict[str, SessionCloseFailure]) -> None:
        super().__init__("聊天室已删除，但部分关联会话未能确认关闭")
        self.room_id = room_id
        self.failures = failures
        self.code = "room_delete_partial"


class SessionBindingUnavailableError(RuntimeError):
    """The target session is not usable for a new binding."""

    def __init__(
        self,
        message: str,
        *,
        session_id: str,
        code: str = "member_session_unavailable",
    ) -> None:
        super().__init__(message)
        self.session_id = session_id
        self.code = code


class SessionInterruptRejectedError(RuntimeError):
    def __init__(self, message: str, *, code: str) -> None:
        super().__init__(message)
        self.code = code


class SessionResumeRejectedError(RuntimeError):
    def __init__(
        self,
        message: str,
        *,
        code: str = "session_resume_rejected",
        outcome: str = "rejected",
        phase: str | None = None,
        session_id: str | None = None,
        recovery: str | None = None,
        unarchived: bool = False,
        runtime: str | None = None,
    ) -> None:
        super().__init__(message)
        self.code = code
        self.outcome = outcome
        self.phase = phase
        self.session_id = session_id
        self.recovery = recovery
        self.unarchived = unarchived
        self.runtime = runtime


class MemberResumeNotFoundError(RoomNotFoundError):
    def __init__(
        self,
        message: str,
        *,
        code: str = "not_found",
        channel_id: str | None = None,
        member_id: str | None = None,
        phase: str | None = None,
    ) -> None:
        super().__init__(message, code=code)
        self.channel_id = channel_id
        self.member_id = member_id
        self.phase = phase


class MemberResumeConflictError(RoomConflictError):
    def __init__(
        self,
        message: str,
        *,
        code: str = "session_resume_rejected",
        outcome: str = "rejected",
        phase: str | None = None,
        session_id: str | None = None,
        recovery: str | None = None,
        unarchived: bool = False,
        channel_id: str | None = None,
        member_id: str | None = None,
        runtime: str | None = None,
    ) -> None:
        super().__init__(message, code=code)
        self.outcome = outcome
        self.phase = phase
        self.session_id = session_id
        self.recovery = recovery
        self.unarchived = unarchived
        self.channel_id = channel_id
        self.member_id = member_id
        self.runtime = runtime


class MemberResumeUnavailableError(SessionUnavailableError):
    def __init__(
        self,
        message: str,
        *,
        code: str = "session_resume_unavailable",
        recovery: str | None = None,
        outcome: str | None = None,
        phase: str | None = None,
        session_id: str | None = None,
        unarchived: bool = False,
        channel_id: str | None = None,
        member_id: str | None = None,
        runtime: str | None = None,
    ) -> None:
        super().__init__(
            message,
            code=code,
            recovery=recovery,
            outcome=outcome,
            phase=phase,
            session_id=session_id,
            unarchived=unarchived,
            runtime=runtime,
        )
        self.channel_id = channel_id
        self.member_id = member_id


class SessionModelRejectedError(RuntimeError):
    def __init__(self, message: str, *, code: str) -> None:
        super().__init__(message)
        self.code = code
