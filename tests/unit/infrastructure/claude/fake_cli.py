import json
import os
import sys
from pathlib import Path
from typing import Any


def emit(frame: dict[str, Any]) -> None:
    print(json.dumps(frame), flush=True)


def main() -> None:
    projects = Path(os.environ["TEST_CLAUDE_PROJECTS"])
    if sys.argv[-2:] == ["auth", "status"]:
        emit(
            {
                "loggedIn": os.environ.get("TEST_CLAUDE_AUTH") != "false",
                "projectsDirectory": str(projects),
            }
        )
        return
    session_id = os.environ["CONFLUA_SESSION_ID"]
    log = projects / (session_id + ".log")
    plugin = {"name": "plugin:conflua:conflua", "status": "connected"}
    servers = [{"name": "conflua", "status": "connected"}, plugin]
    with log.open("a", encoding="utf-8") as handle:

        def record(data: Any) -> None:
            handle.write(json.dumps(data) + "\n")
            handle.flush()

        record(
            {
                "argv": sys.argv[1:],
                "url": os.environ["CONFLUA_URL"],
                "cwd": str(Path.cwd()),
                "proxy": os.environ.get("HTTPS_PROXY"),
            }
        )
        for line in sys.stdin.buffer:
            frame = json.loads(line)
            record(frame)
            if frame["type"] == "user":
                project = projects / "encoded-cwd"
                project.mkdir(exist_ok=True)
                with (project / f"{session_id}.jsonl").open("a", encoding="utf-8") as file:
                    file.write(
                        json.dumps(frame | {"cwd": str(Path.cwd()), "sessionId": session_id}) + "\n"
                    )
                emit({"type": "system", "subtype": "init", "mcp_servers": servers})
                continue
            request = frame["request"]
            subtype = request["subtype"]
            response: dict[str, Any] = {}
            if subtype == "initialize":
                response = {
                    "account": {"tokenSource": os.environ.get("TEST_CLAUDE_TOKEN", "apiKey")},
                    "models": [
                        {
                            "value": "group/ds",
                            "displayName": "DeepSeek",
                            "description": "custom",
                            "supportedEffortLevels": ["high"],
                        },
                        {
                            "value": "group/ds[1m]",
                            "resolvedModel": "group/ds",
                            "supportedEffortLevels": ["low", "high"],
                        },
                    ],
                    "commands": [{"name": "conflua:conflua", "description": "Collaborate"}],
                }
            elif subtype == "mcp_status":
                response = {"mcpServers": servers}
            elif subtype == "mcp_toggle":
                assert request["serverName"] == plugin["name"] and request["enabled"] is False
                plugin["status"] = "disabled"
            emit(
                {
                    "type": "control_response",
                    "response": {
                        "subtype": "success",
                        "request_id": frame["request_id"],
                        "response": response,
                    },
                }
            )
            if subtype == "interrupt":
                emit(
                    {
                        "type": "result",
                        "subtype": "error_during_execution",
                        "terminal_reason": "aborted_streaming",
                        "is_error": True,
                    }
                )


if __name__ == "__main__":
    main()
