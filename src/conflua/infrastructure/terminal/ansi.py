import re
from typing import Any

RESET = b"\x1b[0m"
DIM = b"\x1b[90m"
THOUGHT = b"\x1b[90;3m"
CYAN = b"\x1b[36m"
YELLOW = b"\x1b[1;33m"
MAGENTA = b"\x1b[35m"
GREEN = b"\x1b[32m"
RED = b"\x1b[31m"
NEWLINE = b"\r\n"
TRUNCATED = DIM + "… (truncated)".encode() + RESET

_BARE_LF = re.compile(r"(?<!\r)\n")
_CONTROL = re.compile(
    r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\|$)"
    r"|[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]"
)


def normalize_crlf(text: str) -> str:
    return _BARE_LF.sub("\r\n", text)


def bounded_text(text: str, max_bytes: int) -> tuple[bytes, bool]:
    prefix = text[:max_bytes]
    data = normalize_crlf(_CONTROL.sub("", prefix)).encode("utf-8", "replace")
    if len(data) > max_bytes:
        return data[:max_bytes].decode("utf-8", "ignore").encode(), True
    return data, len(prefix) < len(text)


def truncate_text(text: str, max_chars: int) -> str:
    prefix = normalize_crlf(_CONTROL.sub("", text[:max_chars]))
    return prefix + (TRUNCATED.decode() if len(text) > max_chars else "")


def text_value(value: Any) -> str:
    return value if isinstance(value, str) else ""


def render(text: str, style: bytes = b"", *, max_bytes: int = 16 * 1024) -> bytes:
    data, truncated = bounded_text(text, max_bytes)
    if style and data:
        data = style + data + RESET
    return data + (TRUNCATED if truncated else b"")


def line(text: str, style: bytes = b"") -> bytes:
    return render(text, style) + NEWLINE


def separator() -> bytes:
    return line("─" * 48, DIM)


def prompt_line(blocks: Any) -> bytes:
    if isinstance(blocks, list):
        for block in blocks:
            if isinstance(block, dict) and block.get("type") == "text":
                text = text_value(block.get("text"))
                if text:
                    first_line = text[:241].partition("\n")[0].rstrip("\r")
                    summary = truncate_text(first_line, 240).encode("utf-8", "replace")
                    return CYAN + "› ".encode() + summary + RESET + NEWLINE
    return line("›", CYAN)


def plan_lines(entries: Any, text_key: str) -> bytes:
    if not isinstance(entries, list):
        return b""
    result = [line("Plan:", YELLOW)]
    for entry in entries[:128]:
        if not isinstance(entry, dict):
            continue
        text = text_value(entry.get(text_key))[:512]
        if text:
            mark = "✓" if entry.get("status") == "completed" else "·"
            result.append(line(f"  {mark} {text}"))
    return b"".join(result)
