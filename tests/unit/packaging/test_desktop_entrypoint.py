import sys
from unittest.mock import Mock

import pytest

from conflua import desktop


@pytest.mark.parametrize(
    ("frozen", "platform", "arguments", "cli_arguments", "detaches_console"),
    [
        (False, "win32", [], None, False),
        (True, "win32", [], None, True),
        (True, "win32", ["mcp"], ["mcp"], False),
        (True, "darwin", [], None, False),
        (True, "darwin", ["-psn_0_123"], None, False),
        (True, "darwin", ["-psn_0_123", "--help"], ["--help"], False),
    ],
)
def test_desktop_entrypoint_routes_arguments(
    monkeypatch: pytest.MonkeyPatch,
    frozen: bool,
    platform: str,
    arguments: list[str],
    cli_arguments: list[str] | None,
    detaches_console: bool,
) -> None:
    desktop_main = Mock()
    cli_main = Mock(return_value=2)
    detach = Mock()
    monkeypatch.setattr("conflua.bootstrap.desktop.main", desktop_main)
    monkeypatch.setattr("conflua.interfaces.cli.main", cli_main)
    monkeypatch.setattr("conflua.bootstrap.logging.configure_console_encoding", Mock())
    monkeypatch.setattr(desktop, "_detach_private_console", detach)
    monkeypatch.setattr(sys, "frozen", frozen, raising=False)
    monkeypatch.setattr(sys, "platform", platform)

    result = desktop.main(arguments)

    if cli_arguments is None:
        assert result == 0
        desktop_main.assert_called_once_with()
        cli_main.assert_not_called()
    else:
        assert result == 2
        cli_main.assert_called_once_with(cli_arguments)
        desktop_main.assert_not_called()
    assert detach.call_count == int(detaches_console)
