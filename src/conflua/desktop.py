import sys
from collections.abc import Sequence


def _detach_private_console() -> None:
    import ctypes

    processes = (ctypes.c_ulong * 1)()
    console = ctypes.windll.kernel32
    if console.GetConsoleProcessList(processes, len(processes)) != 1:
        return
    console_streams = [
        name
        for name in ("stdin", "stdout", "stderr")
        if (stream := getattr(sys, name)) is not None and stream.isatty()
    ]
    if console.FreeConsole():
        for name in console_streams:
            setattr(sys, name, None)


def main(argv: Sequence[str] | None = None) -> int:
    if getattr(sys, "frozen", False):
        arguments = list(sys.argv[1:] if argv is None else argv)
        if sys.platform == "darwin" and arguments and arguments[0].startswith("-psn_"):
            arguments.pop(0)
        if arguments:
            from conflua.bootstrap.logging import configure_console_encoding
            from conflua.interfaces.cli import main as cli_main

            configure_console_encoding()
            return cli_main(arguments)
        if sys.platform == "win32":
            _detach_private_console()

    from conflua.bootstrap.desktop import main as desktop_main

    desktop_main()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
