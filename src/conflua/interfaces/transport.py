from collections.abc import Mapping
from typing import Any, Protocol
from urllib.request import HTTPRedirectHandler, Request


class HttpResponse(Protocol):
    status: int
    headers: Mapping[str, str]

    def read(self) -> bytes: ...
    def close(self) -> None: ...


class RequestOpener(Protocol):
    def __call__(self, request: Request, *, timeout: float) -> HttpResponse: ...


class NoRedirectHandler(HTTPRedirectHandler):
    def redirect_request(
        self,
        req: Request,
        fp: Any,
        code: int,
        msg: str,
        headers: Any,
        newurl: str,
    ) -> None:
        return None
