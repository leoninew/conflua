from typing import Annotated

from fastapi import APIRouter, Query

from conflua.application.dto.context import ContextQuery, ContextResult, MemberCatalog
from conflua.application.dto.groups import (
    CreateMemberGroup,
    MemberGroupNode,
    MemberTree,
    UpdateMemberGroup,
)
from conflua.application.dto.members import (
    AddMember,
    BindMember,
    ChangedMember,
    CreateMember,
    MemberInterruptResult,
    MemberRemovalResult,
    RemoveMemberRequest,
    SessionCandidate,
    UpdateMember,
)
from conflua.application.dto.messages import CreateMessage
from conflua.application.dto.session_models import SessionModelCatalog, UpdateSessionModel
from conflua.domain.rooms.models import AgentRuntime, Member, Message
from conflua.interfaces.http.members.dependencies import (
    MemberGroupServiceDependency,
    MemberServiceDependency,
)
from conflua.interfaces.http.message_output import MessageOutputDependency
from conflua.interfaces.http.persistence import (
    ContextQueriesDependency,
    ContextServiceDependency,
    IndependentManagementRoomIdDependency,
    RequestManagementRoomIdDependency,
    RequestRoomIdDependency,
)
from conflua.interfaces.http.rooms.dependencies import (
    ManagementRoomQueriesDependency,
    MessageServiceDependency,
    RoomQueriesDependency,
)

router = APIRouter(prefix="/channel/{channel_id}", tags=["member"])


@router.get("/session")
def list_sessions(
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
    runtime: Annotated[AgentRuntime, Query()] = "codex",
) -> list[SessionCandidate]:
    return service.candidates(room_id, runtime=runtime)


@router.get("/session/{session_id}/member")
def get_session_member(
    session_id: str,
    room_id: RequestRoomIdDependency,
    queries: RoomQueriesDependency,
) -> Member:
    return queries.member_for_session(room_id, session_id)


@router.get("/member/tree")
def get_member_tree(
    room_id: RequestManagementRoomIdDependency, queries: ManagementRoomQueriesDependency
) -> MemberTree:
    return queries.member_tree(room_id)


@router.post("/member/group", status_code=201)
def create_member_group(
    request: CreateMemberGroup,
    room_id: RequestManagementRoomIdDependency,
    service: MemberGroupServiceDependency,
) -> MemberGroupNode:
    return MemberGroupNode.model_validate(service.create(room_id, request))


@router.patch("/member/group/{group_id}")
def update_member_group(
    group_id: str,
    request: UpdateMemberGroup,
    room_id: RequestManagementRoomIdDependency,
    service: MemberGroupServiceDependency,
) -> MemberGroupNode:
    return MemberGroupNode.model_validate(service.update(room_id, group_id, request))


@router.delete("/member/group/{group_id}", status_code=204)
def delete_member_group(
    group_id: str,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
    confirm_contents: bool = False,
    close_session: bool = True,
) -> None:
    service.remove_group(
        room_id, group_id, confirm_contents=confirm_contents, close_session=close_session
    )


@router.post("/member/add", status_code=201)
def add_member(
    request: AddMember,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> ChangedMember:
    return service.add_member(room_id, request)


@router.post("/member", status_code=201)
def create_member(
    request: CreateMember,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> ChangedMember:
    return service.create_member(room_id, request)


@router.patch("/member/{member_id}")
def update_member(
    member_id: str,
    request: UpdateMember,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> ChangedMember:
    return service.update_member(room_id, member_id, request)


@router.post("/member/{member_id}/interrupt")
def interrupt_member(
    member_id: str,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> MemberInterruptResult:
    return service.interrupt(room_id, member_id)


@router.post("/member/{member_id}/resume")
def resume_member(
    member_id: str,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> ChangedMember:
    return service.resume(room_id, member_id)


@router.post("/member/{member_id}/close-session")
def close_member_session(
    member_id: str,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> ChangedMember:
    return service.close_member_session(room_id, member_id)


@router.get("/member/{member_id}/model")
def get_member_models(
    member_id: str,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> SessionModelCatalog:
    return service.model_catalog(room_id, member_id)


@router.patch("/member/{member_id}/model")
def update_member_model(
    member_id: str,
    request: UpdateSessionModel,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> SessionModelCatalog:
    return service.update_model(room_id, member_id, request)


@router.delete("/member/{member_id}")
def delete_member(
    member_id: str,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> ChangedMember:
    return service.delete_member(room_id, member_id)


@router.post("/member/{member_id}/remove")
def remove_member(
    member_id: str,
    request: RemoveMemberRequest,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> MemberRemovalResult:
    return service.remove_member(room_id, member_id, request)


@router.post("/member/{member_id}/bind", status_code=201)
def bind_member(
    member_id: str,
    request: BindMember,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> ChangedMember:
    return service.bind(room_id, member_id, request)


@router.post("/member/{member_id}/unbind")
def unbind_member(
    member_id: str,
    room_id: IndependentManagementRoomIdDependency,
    service: MemberServiceDependency,
) -> ChangedMember:
    return service.unbind(room_id, member_id)


@router.get("/member/{member_id}/catalog")
def get_catalog(
    member_id: str,
    room_id: RequestRoomIdDependency,
    context: ContextQueriesDependency,
) -> MemberCatalog:
    return context.catalog(room_id, member_id)


@router.post("/member/{member_id}/context")
def query_context(
    member_id: str,
    request: ContextQuery,
    room_id: RequestRoomIdDependency,
    context: ContextServiceDependency,
    output: MessageOutputDependency,
) -> ContextResult:
    return output.page(room_id, context.provide(room_id, member_id, request))


@router.post("/member/{member_id}/message", status_code=201)
def publish_message(
    member_id: str,
    request: CreateMessage,
    room_id: RequestRoomIdDependency,
    service: MessageServiceDependency,
    output: MessageOutputDependency,
) -> Message:
    return output.message(room_id, service.post_message(room_id, request, member_id=member_id))


@router.get("/member/{member_id}/publication/{publication_id}")
def get_publication(
    member_id: str,
    publication_id: str,
    room_id: RequestRoomIdDependency,
    service: MessageServiceDependency,
    output: MessageOutputDependency,
) -> Message:
    return output.message(
        room_id, service.publication(room_id, publication_id, member_id=member_id)
    )
