from __future__ import annotations

import asyncio
import socket
from dataclasses import dataclass
from typing import Literal

from fastapi import APIRouter, Request, Response
from pydantic import BaseModel, ConfigDict, Field
from starlette.responses import JSONResponse

from conflua.application.dto.remote_access import AccessMode, read_hostname
from conflua.application.dto.remote_peers import (
    AccessState,
    CreatePeerRequest,
    PeerError,
    PeerPairingTicket,
    PeerProjectsResponse,
    RemotePeerTargetView,
)
from conflua.application.rooms.queries import RoomReader
from conflua.domain.rooms.models import Room
from conflua.interfaces.http.dependencies import (
    RemotePeerProjectsDependency,
    RemotePeersDependency,
)
from conflua.interfaces.http.errors import error_json_response

router = APIRouter(prefix="/local/remote-peers", tags=["local-remote-peers"])

Peers = RemotePeersDependency
PeerProjects = RemotePeerProjectsDependency


def peer_error(request: Request, exc: PeerError) -> JSONResponse:
    return error_json_response(request, exc.status, code=exc.code)


class _Body(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)


class _Create(_Body):
    mode: AccessMode
    baseUrl: str = Field(max_length=2048)
    label: str = Field(default="", max_length=128)
    serverDeviceId: str = Field(default="", max_length=32)


class _Rename(_Body):
    label: str = Field(min_length=1, max_length=128)


def _local_hostname() -> str:
    return read_hostname(socket.gethostname)


def _default_device_label() -> str:
    hostname = _local_hostname()
    prefix = "Conflua Desktop"
    if not hostname:
        return prefix
    return f"{prefix} from {hostname}"[:128]


class _Pair(_Body):
    deviceLabel: str = Field(default_factory=_default_device_label, max_length=128)


@dataclass(frozen=True)
class PeerDirectoryResponse:
    targets: list[RemotePeerTargetView]
    localLabel: str


@dataclass(frozen=True)
class PeerAccessResponse:
    state: AccessState
    target: RemotePeerTargetView


@dataclass(frozen=True)
class PeerClaimResponse:
    status: Literal["claimed"]
    target: RemotePeerTargetView


async def _load_local_rooms(request: Request) -> list[Room]:
    dependencies = getattr(request.app.state, "http_dependencies", None)
    if dependencies is None:
        return []
    reader = RoomReader(
        dependencies.scope,
        repository_resolver=getattr(dependencies, "repository_resolver", None),
    )
    return await asyncio.to_thread(reader.rooms)


@router.get("")
def list_targets(peers: Peers) -> PeerDirectoryResponse:
    return PeerDirectoryResponse(peers.list_targets(), _local_hostname())


@router.get("/projects")
async def list_projects(
    request: Request,
    peer_projects: PeerProjects,
    refresh: bool = False,
) -> PeerProjectsResponse:
    local_rooms = await _load_local_rooms(request)
    return await peer_projects.list_projects(
        local_label=_local_hostname(),
        local_rooms=local_rooms,
        refresh=refresh,
    )


@router.post("/prepare")
async def prepare_target(body: _Create, peers: Peers) -> PeerAccessResponse:
    state, target = await peers.prepare_target(
        CreatePeerRequest(body.mode, body.baseUrl, body.serverDeviceId, body.label)
    )
    return PeerAccessResponse(state, target)


@router.patch("/{target_id}")
def rename_target(target_id: str, body: _Rename, peers: Peers) -> RemotePeerTargetView:
    return peers.rename(target_id, body.label)


@router.delete("/{target_id}", status_code=204)
async def delete_target(
    target_id: str,
    peers: Peers,
    scope: Literal["endpoint", "device"] = "endpoint",
) -> Response:
    await peers.delete(target_id, scope=scope)
    return Response(status_code=204)


@router.get("/{target_id}/access")
async def check_access(target_id: str, peers: Peers) -> PeerAccessResponse:
    state, target = await peers.check_access(target_id)
    return PeerAccessResponse(state, target)


@router.post("/{target_id}/pairing", status_code=201)
async def create_pairing(
    target_id: str, peers: Peers, body: _Pair | None = None
) -> PeerPairingTicket:
    label = (body.deviceLabel.strip() if body else "") or _default_device_label()
    return await peers.create_pairing(target_id, label)


@router.get("/{target_id}/pairing/{request_id}")
async def pairing_status(target_id: str, request_id: str, peers: Peers) -> PeerPairingTicket:
    return await peers.get_pairing_status(target_id, request_id)


@router.post("/{target_id}/pairing/{request_id}/claim")
async def claim_pairing(target_id: str, request_id: str, peers: Peers) -> PeerClaimResponse:
    return PeerClaimResponse("claimed", await peers.claim_pairing(target_id, request_id))
