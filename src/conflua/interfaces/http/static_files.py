import os
from pathlib import Path

from fastapi import FastAPI, Request
from fastapi.responses import RedirectResponse, Response
from fastapi.staticfiles import StaticFiles
from starlette.exceptions import HTTPException as StarletteHTTPException
from starlette.types import Scope

_REVALIDATE_FILES = frozenset({"index.html", "sw.js", "manifest.webmanifest"})
_ASSET_CACHE_CONTROL = "public, max-age=31536000, immutable"
_REVALIDATE_CACHE_CONTROL = "no-cache"
_DEFAULT_CACHE_CONTROL = "public, max-age=3600"


class SpaStaticFiles(StaticFiles):
    async def get_response(self, path: str, scope: Scope) -> Response:
        try:
            return await super().get_response(path, scope)
        except StarletteHTTPException as exc:
            if exc.status_code == 404 and not Path(path).suffix:
                return await super().get_response("index.html", scope)
            raise

    def file_response(
        self,
        full_path: str | os.PathLike[str],
        stat_result: os.stat_result,
        scope: Scope,
        status_code: int = 200,
    ) -> Response:
        response = super().file_response(full_path, stat_result, scope, status_code=status_code)
        if response.status_code != 304 and Path(full_path).suffix.lower() == ".js":
            content_type = response.headers.get("content-type", "")
            if "javascript" not in content_type.lower():
                response.headers["content-type"] = "text/javascript; charset=utf-8"
        response.headers["Cache-Control"] = self._cache_control(full_path)
        return response

    def _relative_static_path(self, full_path: str | os.PathLike[str]) -> Path | None:
        resolver = os.path.abspath if self.follow_symlink else os.path.realpath
        resolved_file = Path(resolver(full_path))
        for directory in self.all_directories:
            resolved_dir = Path(resolver(directory))
            try:
                return resolved_file.relative_to(resolved_dir)
            except ValueError:
                continue
        return None

    def _cache_control(self, full_path: str | os.PathLike[str]) -> str:
        relative = self._relative_static_path(full_path)
        if relative is None:
            return _REVALIDATE_CACHE_CONTROL
        if len(relative.parts) >= 2 and relative.parts[0] == "assets":
            return _ASSET_CACHE_CONTROL
        if relative.as_posix() in _REVALIDATE_FILES or relative.suffix.lower() == ".html":
            return _REVALIDATE_CACHE_CONTROL
        return _DEFAULT_CACHE_CONTROL


def mount_static_files(app: FastAPI, *, directory: Path) -> None:
    static_files = SpaStaticFiles(
        directory=directory,
        html=True,
        check_dir=False,
    )

    @app.get("/", include_in_schema=False)
    async def redirect_root() -> RedirectResponse:
        return RedirectResponse("/static/", status_code=307)

    @app.api_route("/sw.js", methods=["GET", "HEAD"], include_in_schema=False)
    async def service_worker(request: Request) -> Response:
        return await static_files.get_response("sw.js", request.scope)

    app.mount(
        "/static",
        static_files,
        name="static",
    )
