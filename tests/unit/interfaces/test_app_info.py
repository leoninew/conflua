import tomllib
from pathlib import Path
from unittest.mock import Mock

import pytest
from fastapi.testclient import TestClient

from conflua.bootstrap import http
from conflua.bootstrap.config import load_settings
from conflua.bootstrap.settings import SessionSettings
from conflua.infrastructure.codex.driver import CodexDriver
from conflua.infrastructure.persistence.orm.database import Database
from conflua.interfaces.http.app_info import get_app_info
from conflua.interfaces.http.persistence import get_independent_room_id


def test_app_info_uses_runtime_version(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr("conflua.interfaces.http.app_info.__version__", "1.2.3")
    assert get_app_info().model_dump(by_alias=True) == {
        "version": "1.2.3",
        "sessionNameMaxLength": 40,
    }


def test_runtime_version_matches_project() -> None:
    project = tomllib.loads(
        (Path(__file__).resolve().parents[3] / "pyproject.toml").read_text(encoding="utf-8")
    )
    assert get_app_info().version == project["project"]["version"]


def test_configured_session_name_limit_reaches_driver_app_info_and_rename_routes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    settings = load_settings().model_copy(update={"session": SessionSettings(name_max_length=4)})
    driver = Mock(spec=CodexDriver)
    create_codex_driver = Mock(return_value=driver)
    create_delivery_runner = Mock()
    monkeypatch.setattr(http, "create_codex_driver", create_codex_driver)
    monkeypatch.setattr(http, "create_delivery_runner", create_delivery_runner)
    monkeypatch.setattr(http, "create_presence_runner", Mock())
    app = http.build_app(
        settings=settings,
        database=Mock(spec=Database, path=tmp_path / "test.db"),
        static_directory=tmp_path,
        preferences_service=Mock(),
    )
    app.dependency_overrides[get_independent_room_id] = lambda: "room"
    client = TestClient(app)

    assert create_codex_driver.call_args.kwargs["session_name_max_length"] == 4
    assert create_delivery_runner.call_args.kwargs["name_max_length"] == 4
    assert client.get("/api/app").json() == {
        "version": get_app_info().version,
        "sessionNameMaxLength": 4,
    }
    session_rename = client.patch(
        "/api/session/00000000-0000-4000-8000-000000000001", json={"name": "12345"}
    )
    member_update = client.patch(
        "/api/channel/channel/member/member", json={"sessionName": "12345"}
    )
    for response in (session_rename, member_update):
        assert response.status_code == 422
        assert response.json()["code"] == "session_name_too_long"
    driver.rename_session.assert_not_called()
