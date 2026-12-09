from __future__ import annotations

import hashlib
import json
from typing import Annotated, Any, Protocol
from urllib.parse import urlparse

from fastapi import APIRouter, Depends, HTTPException, Request, Response, status
from pydantic import BaseModel, ConfigDict, Field
from starlette.concurrency import run_in_threadpool

from conflua.application.errors.remote_access import (
    GatewayAlreadyExistsError,
    GatewayInUseError,
    GatewayNotFoundError,
    GrantNotFoundError,
    InvalidRemoteConfigError,
    PairingAlreadyDecidedError,
    PairingExpiredError,
    PairingNotFoundError,
    RemoteAccessError,
)

_LOOPBACK_HOSTS = frozenset({"127.0.0.1", "::1", "localhost", "testclient"})


class LocalRemoteAccessController(Protocol):
    def remote_access_get_state(self) -> dict[str, Any]: ...
    def remote_access_save_config(self, payload: dict[str, Any]) -> dict[str, Any]: ...
    def remote_access_set_enabled(self, enabled: bool) -> dict[str, Any]: ...
    def remote_access_save_lan_config(self, payload: dict[str, Any]) -> dict[str, Any]: ...
    def remote_access_set_lan_enabled(self, enabled: bool) -> dict[str, Any]: ...
    def remote_access_approve_pairing(self, request_id: str) -> dict[str, Any]: ...
    def remote_access_reject_pairing(self, request_id: str) -> dict[str, Any]: ...
    def remote_access_revoke_grant(self, grant_id: str) -> dict[str, Any]: ...
    def remote_access_add_gateway(self, payload: dict[str, Any]) -> dict[str, Any]: ...
    def remote_access_update_gateway(self, payload: dict[str, Any]) -> dict[str, Any]: ...
    def remote_access_select_gateway(self, gateway_id: str) -> dict[str, Any]: ...
    def remote_access_delete_gateway(self, gateway_id: str) -> dict[str, Any]: ...


class _AddGatewayBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    url: str
    label: str | None = None
    activate: bool = False


class _UpdateGatewayBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    label: str | None = None
    url: str | None = None


class _SaveRemoteConfigBody(BaseModel):
    model_config = ConfigDict(extra="forbid")
    gate_url: str = Field(alias="gateUrl")
    instance_id: str | None = Field(default=None, alias="instanceId")
    instance_secret: str | None = Field(default=None, alias="instanceSecret")
    enabled: bool | None = None


class _SetEnabledBody(BaseModel):
    model_config = ConfigDict(extra="forbid")
    enabled: bool


class _SetLanEnabledBody(_SetEnabledBody):
    model_config = ConfigDict(strict=True)


class _SaveLanConfigBody(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)

    enabled: bool = False
    port: int = Field(default=9082, ge=1024, le=65535)
    host: str = ""


def _is_loopback_origin(origin: str) -> bool:
    parsed = urlparse(origin.strip())
    if parsed.scheme not in {"http", "https"}:
        return False
    return (parsed.hostname or "").lower() in {"127.0.0.1", "::1", "localhost"}


def _require_local_controller(request: Request) -> LocalRemoteAccessController:
    if request.scope.get("conflua_remote"):
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Remote access administration is restricted to local sessions.",
        )
    client_host = (request.client.host if request.client else "").strip().lower()
    if client_host not in _LOOPBACK_HOSTS:
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Remote access administration requires a local loopback connection.",
        )
    if request.method not in {"GET", "HEAD", "OPTIONS"}:
        origin = request.headers.get("origin")
        if origin is not None and not _is_loopback_origin(origin):
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="Cross-origin remote access administration is forbidden.",
            )
    controller: LocalRemoteAccessController | None = getattr(
        request.app.state, "local_remote_access", None
    )
    if controller is None:
        raise HTTPException(
            status_code=status.HTTP_404_NOT_FOUND,
            detail="Local remote access administration is disabled.",
        )
    return controller


def _map_error(exc: Exception) -> HTTPException:
    if isinstance(exc, (PairingNotFoundError, GrantNotFoundError, GatewayNotFoundError)):
        return HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail=str(exc))
    if isinstance(
        exc,
        (
            PairingExpiredError,
            PairingAlreadyDecidedError,
            GatewayAlreadyExistsError,
            GatewayInUseError,
        ),
    ):
        return HTTPException(status_code=status.HTTP_409_CONFLICT, detail=str(exc))
    if isinstance(exc, (InvalidRemoteConfigError, RemoteAccessError, ValueError)):
        return HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail=str(exc))
    raise exc


LocalRemoteAccessDependency = Annotated[
    LocalRemoteAccessController, Depends(_require_local_controller)
]

router = APIRouter(prefix="/local/remote-access", tags=["local-remote-access"])


def _etag_matches(if_none_match: str | None, etag: str) -> bool:
    if not if_none_match:
        return False
    for candidate in if_none_match.split(","):
        tag = candidate.strip()
        if tag == "*":
            return True
        if tag.startswith("W/"):
            tag = tag[2:].strip()
        if tag == etag:
            return True
    return False


@router.get("/state")
async def get_local_remote_access_state(
    request: Request,
    controller: LocalRemoteAccessDependency,
    refresh: bool = False,
) -> Response:
    refresh_reader = getattr(controller, "remote_access_refresh_state", None) if refresh else None
    reader = refresh_reader if callable(refresh_reader) else controller.remote_access_get_state
    state = await run_in_threadpool(reader)
    body = json.dumps(state, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode(
        "utf-8"
    )
    etag = f'"{hashlib.blake2b(body, digest_size=16).hexdigest()}"'
    headers = {"ETag": etag, "Cache-Control": "private, no-cache"}
    if _etag_matches(request.headers.get("if-none-match"), etag):
        return Response(status_code=304, headers=headers)
    return Response(content=body, media_type="application/json", headers=headers)


@router.put("/config")
async def save_local_remote_access_config(
    body: _SaveRemoteConfigBody,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    payload: dict[str, Any] = {"gateUrl": body.gate_url}
    if body.instance_id is not None:
        payload["instanceId"] = body.instance_id
    if body.instance_secret is not None:
        payload["instanceSecret"] = body.instance_secret
    if body.enabled is not None:
        payload["enabled"] = body.enabled
    try:
        return await run_in_threadpool(controller.remote_access_save_config, payload)
    except Exception as exc:
        raise _map_error(exc) from None


@router.post("/enabled")
async def set_local_remote_access_enabled(
    body: _SetEnabledBody,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    try:
        return await run_in_threadpool(controller.remote_access_set_enabled, body.enabled)
    except Exception as exc:
        raise _map_error(exc) from None


@router.put("/lan/config")
async def save_lan_config(
    body: _SaveLanConfigBody, controller: LocalRemoteAccessDependency
) -> dict[str, Any]:
    try:
        return await run_in_threadpool(
            controller.remote_access_save_lan_config, body.model_dump(exclude_unset=True)
        )
    except Exception as exc:
        raise _map_error(exc) from None


@router.post("/lan/enabled")
async def set_lan_enabled(
    body: _SetLanEnabledBody, controller: LocalRemoteAccessDependency
) -> dict[str, Any]:
    try:
        return await run_in_threadpool(controller.remote_access_set_lan_enabled, body.enabled)
    except Exception as exc:
        raise _map_error(exc) from None


@router.post("/pairings/{request_id}/approve")
async def approve_local_remote_access_pairing(
    request_id: str,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    try:
        return await run_in_threadpool(controller.remote_access_approve_pairing, request_id)
    except Exception as exc:
        raise _map_error(exc) from None


@router.post("/pairings/{request_id}/reject")
async def reject_local_remote_access_pairing(
    request_id: str,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    try:
        return await run_in_threadpool(controller.remote_access_reject_pairing, request_id)
    except Exception as exc:
        raise _map_error(exc) from None


@router.post("/grants/{grant_id}/revoke")
async def revoke_local_remote_access_grant(
    grant_id: str,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    try:
        return await run_in_threadpool(controller.remote_access_revoke_grant, grant_id)
    except Exception as exc:
        raise _map_error(exc) from None


@router.post("/gateways")
async def add_local_remote_access_gateway(
    body: _AddGatewayBody,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    payload: dict[str, Any] = {"url": body.url, "activate": body.activate}
    if body.label is not None:
        payload["label"] = body.label
    try:
        return await run_in_threadpool(controller.remote_access_add_gateway, payload)
    except Exception as exc:
        raise _map_error(exc) from None


@router.patch("/gateways/{gateway_id}")
async def update_local_remote_access_gateway(
    gateway_id: str,
    body: _UpdateGatewayBody,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    payload: dict[str, Any] = {"gatewayId": gateway_id}
    if body.label is not None:
        payload["label"] = body.label
    if body.url is not None:
        payload["url"] = body.url
    try:
        return await run_in_threadpool(controller.remote_access_update_gateway, payload)
    except Exception as exc:
        raise _map_error(exc) from None


@router.post("/gateways/{gateway_id}/select")
async def select_local_remote_access_gateway(
    gateway_id: str,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    try:
        return await run_in_threadpool(controller.remote_access_select_gateway, gateway_id)
    except Exception as exc:
        raise _map_error(exc) from None


@router.delete("/gateways/{gateway_id}")
async def delete_local_remote_access_gateway(
    gateway_id: str,
    controller: LocalRemoteAccessDependency,
) -> dict[str, Any]:
    try:
        return await run_in_threadpool(controller.remote_access_delete_gateway, gateway_id)
    except Exception as exc:
        raise _map_error(exc) from None
