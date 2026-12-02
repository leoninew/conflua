from typing import Any

from conflua.infrastructure.terminal import ansi
from conflua.infrastructure.terminal.hub import SessionTerminalHub


class ClaudeAnsiFormatter:
    def __init__(self, hub: SessionTerminalHub) -> None:
        self._hub = hub

    def __call__(self, session_id: str, event: str, data: dict[str, Any]) -> None:
        output = b""
        if event == "prompt_submitted":
            output = ansi.separator() + ansi.prompt_line(data.get("prompt"))
        elif event == "stream_event":
            stream = data.get("event", {})
            delta = stream.get("delta", {})
            if delta.get("type") == "text_delta":
                output = ansi.render(ansi.text_value(delta.get("text")))
            elif delta.get("type") == "thinking_delta":
                output = ansi.render(ansi.text_value(delta.get("thinking")), ansi.THOUGHT)
            elif stream.get("type") == "content_block_stop":
                output = ansi.NEWLINE
        elif event == "assistant":
            output = b"".join(
                ansi.line("● " + ansi.text_value(block.get("name")), ansi.YELLOW)
                for block in data.get("message", {}).get("content", [])
                if isinstance(block, dict) and block.get("type") == "tool_use"
            )
        elif event == "result":
            output = ansi.line(
                ansi.text_value(data.get("terminal_reason") or data.get("subtype")),
                ansi.RED if data.get("is_error") else ansi.GREEN,
            )
        if output:
            self._hub.append(session_id, output)
