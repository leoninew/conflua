from __future__ import annotations

import asyncio
import importlib.util
import json
import subprocess
from pathlib import Path
from typing import Any
from unittest.mock import Mock

import pytest
from fastapi.testclient import TestClient

from conflua.application.dto.members import SessionInfo
from conflua.application.dto.session_models import SessionModelOption
from conflua.bootstrap.http import create_app
from conflua.infrastructure.persistence.dependencies import create_database
from conflua.interfaces.cli import _default_session_id, main
from conflua.interfaces.client import ConfluaClient
from conflua.interfaces.dto import ApiResult
from conflua.interfaces.mcp import create_mcp_server
from conflua.interfaces.transport import HttpResponse


def test_default_session_id_prefers_codex_then_antigravity() -> None:
    assert _default_session_id({}) is None
    assert _default_session_id({"ANTIGRAVITY_CONVERSATION_ID": "agy-conv-1"}) == "agy-conv-1"
    assert (
        _default_session_id(
            {
                "CODEX_THREAD_ID": "codex-thread-1",
                "ANTIGRAVITY_CONVERSATION_ID": "agy-conv-1",
            }
        )
        == "codex-thread-1"
    )


def test_http_session_and_room_routes_forward_runtime_query(tmp_path: Path) -> None:
    import logging

    db = create_database(tmp_path / "conflua.db")
    session_driver = Mock()
    session_driver.list_models.return_value = [
        SessionModelOption(
            id="gemini-3-flash",
            model="gemini-3-flash",
            display_name="Gemini 3 Flash",
            description="Antigravity model",
        )
    ]
    session_driver.find_session.return_value = SessionInfo(
        id="11111111-1111-1111-1111-111111111111",
        provider="antigravity",
        name="Agy",
        status="idle",
        cwd=str(tmp_path),
        runtime="antigravity",
    )
    session_driver.list_sessions.return_value = [
        SessionInfo(
            id="11111111-1111-1111-1111-111111111111",
            provider="antigravity",
            name="Agy",
            status="idle",
            cwd=str(tmp_path),
            runtime="antigravity",
        )
    ]

    app = create_app(
        logging.getLogger("tests.runtime-http"),
        static_directory=tmp_path,
        database=db,
        session_driver=session_driver,
        queue_driver=Mock(),
        capability_driver=Mock(),
    )
    try:
        with TestClient(app) as client:
            models_resp = client.get("/api/session/models", params={"runtime": "antigravity"})
            assert models_resp.status_code == 200
            session_driver.list_models.assert_called_once_with(runtime="antigravity")

            status_resp = client.get(
                "/api/session/11111111-1111-1111-1111-111111111111",
                params={"runtime": "antigravity"},
            )
            assert status_resp.status_code == 200
            assert status_resp.json()["runtime"] == "antigravity"
            session_driver.find_session.assert_called_once_with(
                "11111111-1111-1111-1111-111111111111", runtime="antigravity"
            )

            room = client.post(
                "/api/room", json={"name": "Demo", "workspacePath": str(tmp_path)}
            ).json()
            channels = client.get(f"/api/room/{room['id']}/channel").json()
            default_ch = channels[0]["id"]

            sessions_resp = client.get(
                f"/api/room/{room['id']}/channel/{default_ch}/session",
                params={"runtime": "antigravity"},
            )
            assert sessions_resp.status_code == 200
            assert sessions_resp.json()[0]["runtime"] == "antigravity"
            assert session_driver.list_sessions.call_args.kwargs["runtime"] == "antigravity"
    finally:
        db.close()


def test_cli_runtime_flags_forward_to_client(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    calls: list[tuple[str, tuple[Any, ...], dict[str, Any]]] = []

    def make_stub(name: str) -> Any:
        def stub(_self: ConfluaClient, *args: Any, **kwargs: Any) -> ApiResult:
            calls.append((name, args, kwargs))
            return ApiResult({"ok": name}, "req-1")

        return stub

    monkeypatch.setattr(ConfluaClient, "session_models", make_stub("session_models"))
    monkeypatch.setattr(ConfluaClient, "session_create", make_stub("session_create"))
    monkeypatch.setattr(ConfluaClient, "member_sessions", make_stub("member_sessions"))
    monkeypatch.setattr(ConfluaClient, "member_bind", make_stub("member_bind"))

    assert main(["codex", "session", "models", "--runtime", "antigravity", "-o", "json"]) == 0
    assert (
        main(
            [
                "codex",
                "session",
                "create",
                "--cwd",
                "d:/proj",
                "-m",
                "gemini-3-flash",
                "--runtime",
                "antigravity",
                "-o",
                "json",
            ]
        )
        == 0
    )
    assert (
        main(
            [
                "--channel-id",
                "ch-1",
                "member",
                "sessions",
                "--runtime",
                "antigravity",
                "-o",
                "json",
            ]
        )
        == 0
    )
    assert (
        main(
            [
                "--channel-id",
                "ch-1",
                "member",
                "bind",
                "m-1",
                "--session-id",
                "11111111-1111-1111-1111-111111111111",
                "--runtime",
                "antigravity",
                "-o",
                "json",
            ]
        )
        == 0
    )
    _ = capsys.readouterr()

    assert calls == [
        ("session_models", (), {"runtime": "antigravity"}),
        ("session_create", ("d:/proj", "gemini-3-flash"), {"runtime": "antigravity"}),
        ("member_sessions", (None,), {"runtime": "antigravity"}),
        (
            "member_bind",
            (None, "m-1", "11111111-1111-1111-1111-111111111111"),
            {"runtime": "antigravity"},
        ),
    ]


def test_mcp_accepts_runtime_parameters_for_antigravity() -> None:
    from collections.abc import Mapping
    from dataclasses import dataclass
    from urllib.request import Request

    @dataclass
    class FakeResponse:
        status: int
        headers: Mapping[str, str]
        content: bytes

        def read(self) -> bytes:
            return self.content

        def close(self) -> None:
            pass

    recorded: list[tuple[str, str, dict[str, Any] | None]] = []

    def fake_opener(request: Request, *, timeout: float) -> HttpResponse:
        del timeout
        body = json.loads(request.data.decode("utf-8")) if isinstance(request.data, bytes) else None
        recorded.append((request.get_method(), request.full_url, body))
        if "/api/channel/" in request.full_url:
            return FakeResponse(200, {"X-Request-Id": "req-resolve"}, b'{"roomId":"room-1"}')
        return FakeResponse(200, {"X-Request-Id": "req-ok"}, b'{"ok":true}')

    client = ConfluaClient(
        "http://127.0.0.1:9081",
        5.0,
        opener=fake_opener,
        session_id="agy-session-1",
    )
    server = create_mcp_server(client)

    async def exercise() -> None:
        r1 = await server.call_tool("session_models", {"runtime": "antigravity"})
        r2 = await server.call_tool(
            "member_sessions", {"channel_id": "ch-1", "runtime": "antigravity"}
        )
        r3 = await server.call_tool(
            "member_add",
            {
                "channel_id": "ch-1",
                "name": "Agy Peer",
                "session": {"kind": "new", "model": "gemini-3-flash", "runtime": "antigravity"},
            },
        )
        for res in (r1, r2, r3):
            assert hasattr(res, "content")
            payload = json.loads(res.content[0].text)  # type: ignore[union-attr]
            assert "error" not in payload

    asyncio.run(exercise())

    assert (
        "GET",
        "http://127.0.0.1:9081/api/session/models?runtime=antigravity",
        None,
    ) in recorded
    assert (
        "GET",
        "http://127.0.0.1:9081/api/room/room-1/channel/ch-1/session?runtime=antigravity",
        None,
    ) in recorded
    add_bodies = [body for _m, url, body in recorded if url.endswith("/member/add")]
    assert len(add_bodies) == 1
    assert add_bodies[0] is not None
    assert add_bodies[0]["session"]["runtime"] == "antigravity"


def test_install_agy_script_skips_when_missing_and_validates_when_present(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    script_path = Path(__file__).resolve().parents[3] / "scripts" / "install_agy.py"
    spec = importlib.util.spec_from_file_location("install_agy", script_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)

    plugin_dir = tmp_path / "plugin"
    plugin_dir.mkdir()

    monkeypatch.setattr(module.shutil, "which", lambda _name: None)
    assert module.run_install_agy("check", plugin_dir=plugin_dir) == 0
    assert module.run_install_agy("apply", plugin_dir=plugin_dir) == 0

    executed: list[list[str]] = []

    def fake_run(cmd: list[str], check: bool = False) -> subprocess.CompletedProcess[str]:
        del check
        executed.append(list(cmd))
        return subprocess.CompletedProcess(cmd, 0)

    monkeypatch.setattr(module.shutil, "which", lambda _name: "C:/bin/agy.exe")
    monkeypatch.setattr(module.subprocess, "run", fake_run)

    assert module.run_install_agy("apply", plugin_dir=plugin_dir) == 0
    assert executed == [
        ["C:/bin/agy.exe", "plugin", "validate", str(plugin_dir.resolve())],
        ["C:/bin/agy.exe", "plugin", "install", str(plugin_dir.resolve())],
    ]
