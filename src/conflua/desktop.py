import sys
from collections.abc import Sequence
from contextlib import suppress


def _attach_parent_console() -> None:
    if all(getattr(sys, name) is not None for name in ("stdin", "stdout", "stderr")):
        return
    import ctypes

    console = getattr(getattr(ctypes, "windll", None), "kernel32", None)
    if console is None:
        return
    if not console.GetConsoleWindow() and not console.AttachConsole(-1):
        return
    stream_specs = (
        ("stdin", "CONIN$", "r", -1),
        ("stdout", "CONOUT$", "w", 1),
        ("stderr", "CONOUT$", "w", 1),
    )
    for name, device, mode, buffering in stream_specs:
        if getattr(sys, name) is None:
            with suppress(OSError):
                stream = open(  # noqa: SIM115 - bound to sys stdio for process lifetime
                    device, mode, buffering=buffering, encoding="utf-8", errors="replace"
                )
                setattr(sys, name, stream)


def main(argv: Sequence[str] | None = None) -> int:
    if getattr(sys, "frozen", False):
        arguments = list(sys.argv[1:] if argv is None else argv)
        if sys.platform == "darwin" and arguments and arguments[0].startswith("-psn_"):
            arguments.pop(0)
        if arguments:
            if sys.platform == "win32":
                _attach_parent_console()
            from conflua.bootstrap.logging import configure_console_encoding
            from conflua.interfaces.cli import main as cli_main

            configure_console_encoding()
            return cli_main(arguments)

    from conflua.bootstrap.desktop import main as desktop_main

    desktop_main()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
