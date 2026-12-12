from pathlib import Path, PureWindowsPath
from unittest.mock import Mock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from conflua.application.dto.filesystem import DirectoryRoot
from conflua.application.errors.filesystem import DirectoryAccessError
from conflua.application.filesystem.service import DirectoryBrowseService
from conflua.domain.rooms.rules import normalize_workspace_path
from conflua.interfaces.http.exception_handlers import register_exception_handlers
from conflua.interfaces.http.filesystem.dependencies import get_directory_browse_service
from conflua.interfaces.http.middleware import RequestTransactionMiddleware
from conflua.interfaces.http.routes import api_router


def _create_client(service: DirectoryBrowseService) -> TestClient:
    app = FastAPI()
    register_exception_handlers(app)
    transaction_factory = Mock(side_effect=AssertionError("unexpected database transaction"))
    app.add_middleware(RequestTransactionMiddleware, transaction_factory=transaction_factory)
    app.include_router(api_router)
    app.dependency_overrides[get_directory_browse_service] = lambda: service
    return TestClient(app)


def test_get_directories_returns_camel_case_contract_and_skips_transaction(
    tmp_path: Path,
) -> None:
    home = tmp_path / "home"
    home.mkdir()
    work = home / "work"
    work.mkdir()
    (work / "alpha").mkdir()
    (work / ".hidden").mkdir()
    (work / "file.txt").write_text("content", encoding="utf-8")

    service = DirectoryBrowseService(
        home_provider=lambda: home,
        drives_provider=lambda: ["C:\\", "D:\\"],
        is_windows=True,
    )

    with _create_client(service) as client:
        response = client.get("/api/filesystem/directories", params={"path": str(work)})
        assert response.status_code == 200
        body = response.json()
        expected_work = normalize_workspace_path(str(work))
        assert body == {
            "currentPath": expected_work,
            "rawCurrentPath": str(PureWindowsPath(expected_work)),
            "parentPath": normalize_workspace_path(str(home)),
            "homePath": normalize_workspace_path(str(home)),
            "roots": [
                DirectoryRoot(name="C:", path="C:/").model_dump(by_alias=True),
                DirectoryRoot(name="D:", path="D:/").model_dump(by_alias=True),
            ],
            "entries": [
                {
                    "name": "alpha",
                    "path": f"{expected_work}/alpha",
                    "hidden": False,
                }
            ],
            "truncated": False,
            "fallbackFrom": None,
        }

        with_hidden = client.get(
            "/api/filesystem/directories",
            params={"path": str(work), "include_hidden": "true", "limit": 1},
        )
        assert with_hidden.status_code == 200
        hidden_body = with_hidden.json()
        assert hidden_body["truncated"] is True
        assert hidden_body["entries"] == [
            {
                "name": ".hidden",
                "path": f"{expected_work}/.hidden",
                "hidden": True,
            }
        ]


def test_get_directories_error_mapping_and_validation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    service = DirectoryBrowseService(home_provider=lambda: tmp_path, is_windows=True)

    with _create_client(service) as client:
        unc_response = client.get("/api/filesystem/directories", params={"path": r"\\server\share"})
        assert unc_response.status_code == 422
        unc_body = unc_response.json()
        assert unc_body["code"] == "directory_path_unsupported"
        assert unc_body["requestId"]

        nul_response = client.get("/api/filesystem/directories", params={"path": "C:/bad\x00dir"})
        assert nul_response.status_code == 422
        assert nul_response.json()["code"] == "validation_error"

        bad_limit = client.get("/api/filesystem/directories", params={"limit": 501})
        assert bad_limit.status_code == 422
        assert bad_limit.json()["code"] == "validation_error"

        zero_limit = client.get("/api/filesystem/directories", params={"limit": 0})
        assert zero_limit.status_code == 422
        assert zero_limit.json()["code"] == "validation_error"

        too_long = client.get("/api/filesystem/directories", params={"path": "a" * 1001})
        assert too_long.status_code == 422
        assert too_long.json()["code"] == "validation_error"

        def deny_browse(*_args: object, **_kwargs: object) -> object:
            raise DirectoryAccessError(
                "Permission denied",
                code="directory_permission_denied",
                status_code=403,
            )

        monkeypatch.setattr(service, "browse", deny_browse)
        perm_response = client.get("/api/filesystem/directories", params={"path": str(tmp_path)})
        assert perm_response.status_code == 403
        perm_body = perm_response.json()
        assert perm_body["code"] == "directory_permission_denied"
        assert perm_body["requestId"]

        def unreadable_browse(*_args: object, **_kwargs: object) -> object:
            raise DirectoryAccessError(
                "Unreadable",
                code="directory_unreadable",
                status_code=422,
            )

        monkeypatch.setattr(service, "browse", unreadable_browse)
        unreadable_response = client.get(
            "/api/filesystem/directories", params={"path": str(tmp_path)}
        )
        assert unreadable_response.status_code == 422
        assert unreadable_response.json()["code"] == "directory_unreadable"
