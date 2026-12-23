from __future__ import annotations

import errno
import json
import math
import mimetypes
import sys
from collections.abc import Callable, Mapping
from http.client import HTTPException
from pathlib import Path
from typing import Any, NoReturn, cast
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, urlsplit
from urllib.request import HTTPSHandler, Request, build_opener

from conflua.interfaces._client_members import _MembersSessionsMixin
from conflua.interfaces._client_messages import (
    _DESKTOP_EXITED_PUBLISH_MESSAGE,
    _MessagesTasksMixin,
)
from conflua.interfaces._client_rooms import _RoomsChannelsPreferencesMixin, _segment, _string
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.errors import ConfluaClientError
from conflua.interfaces.timeouts import HttpTimeoutProfile, resolve_http_timeout
from conflua.interfaces.transport import HttpResponse, NoRedirectHandler, RequestOpener


def _validate_base_url(base_url: str) -> str:
    try:
        parsed = urlsplit(base_url)
        host = parsed.hostname
        _ = parsed.port
        has_credentials = parsed.username is not None or parsed.password is not None
    except ValueError as exc:
        raise ConfluaClientError(2, "invalid_base_url", "服务地址格式无效") from exc
    if (
        parsed.scheme not in {"http", "https"}
        or not host
        or has_credentials
        or parsed.query
        or parsed.fragment
    ):
        raise ConfluaClientError(
            2, "invalid_base_url", "服务地址只能包含 HTTP(S) scheme、主机和路径"
        )
    return base_url.rstrip("/")


_CLI_MISSING_TEMPLATE = (
    "无法启动 {name} CLI。请检查 Conflua 服务进程的 PATH，"
    "或在智能体设置中指定可执行文件的完整路径，并确认有执行权限。"
)
_MODEL_RECOVERY_MESSAGES = {
    "check_codex_cli": _CLI_MISSING_TEMPLATE.format(name="Codex"),
    "check_antigravity_cli": _CLI_MISSING_TEMPLATE.format(name="Antigravity"),
    "check_grok_cli": _CLI_MISSING_TEMPLATE.format(name="Grok Build"),
    "check_grok_login": "Grok Build 认证失败，请检查 CLI 登录状态",
    "check_claude_cli": _CLI_MISSING_TEMPLATE.format(name="Claude Code"),
    "check_claude_login": "Claude Code 认证失败，请检查 CLI 登录状态",
}
_DESKTOP_EXITED_MESSAGE = "Conflua 已退出。请等应用重新打开后再试，无需排查或反复重试。"


def _is_loopback_url(base_url: str) -> bool:
    try:
        hostname = urlsplit(base_url).hostname
    except ValueError:
        return False
    return hostname in {"127.0.0.1", "localhost", "::1"}


def _is_connection_refused(exc: BaseException) -> bool:
    current: BaseException | None = exc
    seen: set[int] = set()
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        if isinstance(current, ConnectionRefusedError):
            return True
        if isinstance(current, OSError) and (
            current.errno == errno.ECONNREFUSED
            or (sys.platform == "win32" and getattr(current, "winerror", None) == 10061)
        ):
            return True
        if isinstance(current, URLError) and isinstance(current.reason, BaseException):
            current = current.reason
            continue
        current = current.__cause__ or current.__context__
    return False


def _desktop_exited_message(method: str, path: str) -> str:
    if method.upper() == "POST" and path.rstrip("/").endswith("/message"):
        return _DESKTOP_EXITED_PUBLISH_MESSAGE
    return _DESKTOP_EXITED_MESSAGE


def _default_desktop_exited() -> bool:
    from conflua.bootstrap.desktop.host.runtime import is_desktop_exited
    from conflua.bootstrap.paths import user_data_root

    return is_desktop_exited(user_data_root())


def _build_default_opener(base_url: str) -> RequestOpener:
    if urlsplit(base_url).scheme == "https":
        from conflua.infrastructure.tls import create_client_ssl_context

        return cast(
            RequestOpener,
            build_opener(
                HTTPSHandler(context=create_client_ssl_context()),
                NoRedirectHandler(),
            ).open,
        )
    return cast(RequestOpener, build_opener(NoRedirectHandler()).open)


class ConfluaClient(
    _RoomsChannelsPreferencesMixin,
    _MembersSessionsMixin,
    _MessagesTasksMixin,
):
    def __init__(
        self,
        base_url: str,
        timeout: float | None = None,
        *,
        opener: RequestOpener | None = None,
        session_id: str | None = None,
        channel_id: str | None = None,
        validate_url: bool = True,
        desktop_exited: Callable[[], bool] | None = None,
    ) -> None:
        if timeout is not None and (not math.isfinite(timeout) or timeout <= 0):
            raise ConfluaClientError(2, "invalid_timeout", "HTTP 超时必须为大于 0 的有限数值")
        self.base_url = _validate_base_url(base_url) if validate_url else base_url.rstrip("/")
        self.timeout = timeout
        self.session_id = session_id
        self.channel_id = channel_id
        self.opener = opener or _build_default_opener(self.base_url)
        if desktop_exited is not None:
            self._desktop_exited = desktop_exited
        elif opener is None:
            self._desktop_exited = _default_desktop_exited
        else:
            self._desktop_exited = lambda: False

    def for_session(self, session_id: str) -> ConfluaClient:
        return ConfluaClient(
            self.base_url,
            self.timeout,
            opener=self.opener,
            session_id=session_id,
            channel_id=self.channel_id,
            validate_url=False,
            desktop_exited=self._desktop_exited,
        )

    def for_channel(self, channel_id: str) -> ConfluaClient:
        return ConfluaClient(
            self.base_url,
            self.timeout,
            opener=self.opener,
            session_id=self.session_id,
            channel_id=channel_id,
            validate_url=False,
            desktop_exited=self._desktop_exited,
        )

    def request(
        self,
        method: str,
        path: str,
        *,
        params: Mapping[str, str | int | None] | None = None,
        body: Mapping[str, object] | None = None,
        timeout_profile: HttpTimeoutProfile = HttpTimeoutProfile.FAST,
        timeout: float | None = None,
    ) -> ApiResult:
        encoded_body = (
            json.dumps(body, ensure_ascii=False).encode("utf-8") if body is not None else None
        )
        return self._request_encoded(
            method,
            path,
            params,
            encoded_body,
            "application/json",
            timeout_profile=timeout_profile,
            timeout=timeout,
        )

    def _request_encoded(
        self,
        method: str,
        path: str,
        params: Mapping[str, str | int | None] | None,
        body: bytes | None,
        content_type: str | None,
        *,
        timeout_profile: HttpTimeoutProfile,
        timeout: float | None = None,
    ) -> ApiResult:
        query = urlencode(
            [(key, value) for key, value in (params or {}).items() if value is not None]
        )
        base_url = _validate_base_url(self.base_url)
        url = f"{base_url}/{path.lstrip('/')}"
        if query:
            url = f"{url}?{query}"
        headers = {"Accept": "application/json", "X-Conflua-Image-Paths": "local"}
        if self.session_id:
            headers["X-Conflua-Session-Id"] = self.session_id
        if body is not None and content_type is not None:
            headers["Content-Type"] = content_type
        request = Request(url, data=body, headers=headers, method=method)
        is_write = method.upper() not in {"GET", "HEAD", "OPTIONS"}
        request_id = None
        effective_timeout = resolve_http_timeout(
            timeout_profile, self.timeout if timeout is None else timeout
        )

        try:
            try:
                response = self.opener(request, timeout=effective_timeout)
            except HTTPError as exc:
                response = cast(HttpResponse, exc)
            try:
                status = response.status
                request_id = _header(response.headers, "X-Request-Id")
                response_body = response.read()
            finally:
                response.close()
        except KeyboardInterrupt as exc:
            raise ConfluaClientError(
                130,
                "interrupted",
                "请求已中断；写入结果请先查询服务记录" if is_write else "请求已中断",
                request_id=request_id,
                outcome="unknown" if is_write else None,
            ) from exc
        except (URLError, OSError, HTTPException) as exc:
            if (
                _is_connection_refused(exc)
                and _is_loopback_url(base_url)
                and self._desktop_exited()
            ):
                raise ConfluaClientError(
                    5,
                    "conflua_exited",
                    _desktop_exited_message(method, path),
                    request_id=request_id,
                    outcome="rejected" if is_write else None,
                ) from exc
            raise ConfluaClientError(
                5,
                "transport_error",
                "无法取得 Conflua HTTP 响应；写入结果请先查询服务记录"
                if is_write
                else "无法取得 Conflua HTTP 响应，请检查服务地址和运行状态",
                request_id=request_id,
                outcome="unknown" if is_write else None,
            ) from exc

        if not 200 <= status < 300:
            self._raise_http_error(status, response_body, request_id, is_write)
        try:
            data = _decode_json(response_body)
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise ConfluaClientError(
                4,
                "invalid_response",
                "Conflua 返回的响应不是有效 JSON",
                request_id=request_id,
                http_status=status,
                outcome="unknown" if is_write else None,
            ) from exc
        return ApiResult(data, request_id)

    def request_multipart(
        self,
        method: str,
        path: str,
        *,
        field_name: str,
        filename: str,
        content: bytes,
        media_type: str | None = None,
        timeout_profile: HttpTimeoutProfile = HttpTimeoutProfile.RUNTIME,
    ) -> ApiResult:
        """Send one local file as multipart/form-data and decode its JSON response."""
        boundary = "----conflua-" + format(id(content), "x")
        part_type = media_type or mimetypes.guess_type(filename)[0] or "application/octet-stream"
        body = b"".join(
            (
                f"--{boundary}\r\n".encode(),
                (
                    f'Content-Disposition: form-data; name="{field_name}"; '
                    f'filename="{Path(filename).name}"\r\n'
                ).encode(),
                f"Content-Type: {part_type}\r\n\r\n".encode(),
                content,
                f"\r\n--{boundary}--\r\n".encode(),
            )
        )
        return self._request_encoded(
            method,
            path,
            None,
            body,
            f"multipart/form-data; boundary={boundary}",
            timeout_profile=timeout_profile,
        )

    @staticmethod
    def _raise_http_error(
        status: int,
        response_body: bytes,
        header_request_id: str | None,
        is_write: bool,
    ) -> NoReturn:
        try:
            payload = _decode_json(response_body)
        except (UnicodeDecodeError, json.JSONDecodeError):
            payload = None
        error = payload if isinstance(payload, dict) else {}
        request_id = header_request_id
        api_code = _string(error.get("code"))
        message = _string(error.get("error"))
        body_request_id = _string(error.get("requestId"))
        if not (api_code and message and body_request_id):
            api_code = "invalid_response"
            message = f"Conflua 返回 HTTP {status}，错误响应不符合约定"
        else:
            request_id = body_request_id
        recovery = _string(error.get("recovery"))
        if api_code == "session_model_unavailable" and recovery in _MODEL_RECOVERY_MESSAGES:
            message = _MODEL_RECOVERY_MESSAGES[recovery]
        server_outcome = _string(error.get("outcome"))
        rejected = 400 <= status < 500
        failure = ConfluaClientError(
            3 if rejected else 4,
            api_code,
            message,
            request_id=request_id,
            http_status=status,
            outcome=(server_outcome or ("rejected" if rejected else "unknown"))
            if is_write
            else None,
        )
        for key in ("sessionId", "recovery", "roomId", "channelId", "groupId"):
            value = _string(error.get(key))
            if value is not None:
                failure.error[key] = value
        for key in ("bindings", "sessionCloseFailures"):
            value = error.get(key)
            if isinstance(value, list):
                failure.error[key] = value
        for key in ("member", "sessionClose", "channel"):
            value = error.get(key)
            if isinstance(value, dict):
                failure.error[key] = value
        details = error.get("details")
        if api_code == "member_update_partial" and isinstance(details, dict):
            failure.error["details"] = details
        raise failure

    def _channel_path(self) -> str:
        if not self.channel_id:
            raise ConfluaClientError(2, "channel_required", "请显式指定频道 ID")
        return f"/api/channel/{_segment(self.channel_id)}"

    def _member_path(self, member_id: str) -> str:
        return f"{self._channel_path()}/member/{_segment(member_id)}"

    @staticmethod
    def _rows(result: ApiResult, field: str) -> list[dict[str, Any]]:
        if not isinstance(result.data, dict):
            raise ConfluaClientError(
                4, "invalid_response", "Conflua 返回的 JSON 结构无效", request_id=result.request_id
            )
        value = result.data.get(field)
        if not isinstance(value, list) or any(not isinstance(row, dict) for row in value):
            raise ConfluaClientError(
                4, "invalid_response", "Conflua 返回的 JSON 列表无效", request_id=result.request_id
            )
        return value


def _header(headers: Mapping[str, str], name: str) -> str | None:
    lowered = name.casefold()
    return next((value for key, value in headers.items() if key.casefold() == lowered), None)


def _decode_json(response_body: bytes) -> object:
    if not response_body:
        return None
    return json.loads(response_body.decode("utf-8"))
