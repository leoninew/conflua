import io
import sys
from types import SimpleNamespace
from unittest.mock import Mock

import pytest

from conflua import desktop


@pytest.mark.parametrize(
    ("frozen", "platform", "arguments", "cli_arguments", "attaches_console"),
    [
        (False, "win32", [], None, False),
        (True, "win32", [], None, False),
        (True, "win32", ["mcp"], ["mcp"], True),
        (True, "win32", ["migrate"], ["migrate"], True),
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
    attaches_console: bool,
) -> None:
    desktop_main = Mock()
    cli_main = Mock(return_value=2)
    attach = Mock()
    monkeypatch.setitem(
        sys.modules, "conflua.bootstrap.desktop.pywebview.app", SimpleNamespace(main=desktop_main)
    )
    monkeypatch.setitem(sys.modules, "conflua.interfaces.cli", SimpleNamespace(main=cli_main))
    monkeypatch.setitem(
        sys.modules,
        "conflua.bootstrap.logging",
        SimpleNamespace(configure_console_encoding=Mock()),
    )
    monkeypatch.setattr(desktop, "_attach_parent_console", attach)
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
    assert attach.call_count == int(attaches_console)


def test_attach_parent_console_skips_when_streams_exist(monkeypatch: pytest.MonkeyPatch) -> None:
    kernel32 = Mock()
    monkeypatch.setattr(sys, "stdin", io.StringIO())
    monkeypatch.setattr(sys, "stdout", io.StringIO())
    monkeypatch.setattr(sys, "stderr", io.StringIO())
    monkeypatch.setattr("ctypes.windll", SimpleNamespace(kernel32=kernel32), raising=False)

    desktop._attach_parent_console()

    kernel32.AttachConsole.assert_not_called()


def test_attach_parent_console_binds_only_missing_streams(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    kernel32 = Mock()
    kernel32.GetConsoleWindow.return_value = 0
    kernel32.AttachConsole.return_value = 1
    existing_stdin = io.StringIO("piped")
    opened: list[tuple[str, str]] = []

    def fake_open(path: str, mode: str, **_kwargs: object) -> io.StringIO:
        opened.append((path, mode))
        return io.StringIO()

    monkeypatch.setattr(sys, "stdin", existing_stdin)
    monkeypatch.setattr(sys, "stdout", None)
    monkeypatch.setattr(sys, "stderr", None)
    monkeypatch.setattr("ctypes.windll", SimpleNamespace(kernel32=kernel32), raising=False)
    monkeypatch.setattr("builtins.open", fake_open)

    desktop._attach_parent_console()

    kernel32.AttachConsole.assert_called_once_with(-1)
    assert sys.stdin is existing_stdin
    assert sys.stdout is not None
    assert sys.stderr is not None
    assert opened == [("CONOUT$", "w"), ("CONOUT$", "w")]


@pytest.mark.parametrize(
    ("raised", "expected_exit"),
    [
        (BrokenPipeError("pipe closed"), 0),
        (KeyboardInterrupt(), 130),
        (ExceptionGroup("task error", [RuntimeError("boom")]), 1),
    ],
)
def test_desktop_entrypoint_prevents_uncaught_cli_popups(
    monkeypatch: pytest.MonkeyPatch, raised: BaseException, expected_exit: int
) -> None:
    stderr = io.StringIO()
    monkeypatch.setattr(sys, "frozen", True, raising=False)
    monkeypatch.setattr(sys, "platform", "win32")
    monkeypatch.setattr(sys, "stderr", stderr)
    monkeypatch.setattr(desktop, "_attach_parent_console", Mock())
    monkeypatch.setattr("conflua.bootstrap.logging.configure_console_encoding", Mock())
    monkeypatch.setattr("conflua.interfaces.cli.main", Mock(side_effect=raised))

    assert desktop.main(["mcp"]) == expected_exit
    if expected_exit == 1:
        assert "RuntimeError: boom" in stderr.getvalue()
