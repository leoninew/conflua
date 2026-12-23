from __future__ import annotations

import hmac
import secrets
from collections.abc import Callable

from fastapi import HTTPException, Request, status

from conflua.interfaces.http.dependencies import _LOOPBACK_HOSTS, _is_loopback_origin

DESKTOP_TOKEN_HEADER = "X-Conflua-Desktop-Token"


def generate_desktop_token() -> str:
    """Generate a per-run opaque token for ``/local/desktop/*`` requests."""
    return secrets.token_urlsafe(32)


def verify_desktop_api_request(request: Request, *, expected_token: str) -> None:
    """Enforce loopback client, loopback Origin, non-remote scope, and header token."""
    if not expected_token:
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Desktop token is missing or invalid.",
        )
    if request.scope.get("conflua_remote"):
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Desktop administration is restricted to local sessions.",
        )
    client_host = (request.client.host if request.client else "").strip().lower()
    if client_host not in _LOOPBACK_HOSTS:
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Desktop administration requires a local loopback connection.",
        )
    for origin in request.headers.getlist("origin"):
        if not _is_loopback_origin(origin):
            raise HTTPException(
                status_code=status.HTTP_403_FORBIDDEN,
                detail="Cross-origin desktop administration is forbidden.",
            )
    provided_token = request.headers.get(DESKTOP_TOKEN_HEADER, "")
    if not provided_token or not hmac.compare_digest(provided_token, expected_token):
        raise HTTPException(
            status_code=status.HTTP_403_FORBIDDEN,
            detail="Desktop token is missing or invalid.",
        )


def build_desktop_api_guard(expected_token: str) -> Callable[[Request], None]:
    """Build a FastAPI dependency that protects ``/local/desktop/*`` routes."""
    if not expected_token:
        raise ValueError("expected_token must not be empty")

    def _guard(request: Request) -> None:
        verify_desktop_api_request(request, expected_token=expected_token)

    return _guard
