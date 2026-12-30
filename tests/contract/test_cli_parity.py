from __future__ import annotations

import json
import re
import subprocess
import threading
from collections.abc import Iterator
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any
from uuid import uuid4

from contract.conftest import ContractTarget, IsolatedEnv, LiveServer

EXPECTED_TOP_LEVEL_COMMANDS = frozenset(
    {
        "agy",
        "channel",
        "codex",
        "delivery",
        "image",
        "mcp",
        "member",
        "message",
        "migrate",
        "preferences",
        "queue",
        "room",
        "session",
        "task",
        "worktree",
    }
)
RUST_ONLY_TOP_LEVEL_COMMANDS = frozenset({"inbox"})


def _extract_commands_from_help(help_text: str) -> set[str]:
    commands: set[str] = set()
    in_commands = False
    for line in help_text.splitlines():
        if line.strip() == "Commands:":
            in_commands = True
            continue
        if in_commands:
            match = re.match(r"^\s{2}([a-z][a-z0-9-]*)\s+", line)
            if match:
                commands.add(match.group(1))
    return commands


def _run_json(
    target: ContractTarget,
    args: list[str],
    *,
    env: dict[str, str],
    cwd: Path,
) -> Any:
    result = target.run(args, env=env, cwd=cwd)
    assert result.returncode == 0, (
        f"args={args}, rc={result.returncode}, stdout={result.stdout!r}, stderr={result.stderr!r}"
    )
    assert result.stderr == "", f"args={args}, unexpected stderr={result.stderr!r}"
    payload = json.loads(result.stdout)
    assert isinstance(payload, dict)
    assert "requestId" in payload and "data" in payload
    return payload["data"]


@contextmanager
def _stub_500_server() -> Iterator[str]:
    class _Handler(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            body = json.dumps(
                {
                    "code": "internal_error",
                    "error": "simulated server failure",
                    "requestId": "req_stub_500",
                }
            ).encode("utf-8")
            self.send_response(500)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("X-Request-Id", "req_stub_500")
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, format: str, *args: object) -> None:
            return

    server = ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
    port = int(server.server_address[1])
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{port}"
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5.0)


def test_cli_help_lists_all_top_level_commands(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    result = contract_target.run(["--help"], env=isolated_env.env, cwd=isolated_env.root)
    assert result.returncode == 0, f"stderr={result.stderr!r}"
    commands = _extract_commands_from_help(result.stdout)
    expected = (
        EXPECTED_TOP_LEVEL_COMMANDS | RUST_ONLY_TOP_LEVEL_COMMANDS
        if contract_target.is_rust
        else EXPECTED_TOP_LEVEL_COMMANDS
    )
    assert commands == expected


def test_cli_crud_parity_and_output_flag_positions(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
    live_server: LiveServer,
) -> None:
    env = live_server.cli_env()
    cwd = isolated_env.root
    workspace = cwd / f"cli-ws-{uuid4().hex[:8]}"
    workspace.mkdir(parents=True, exist_ok=True)

    # Global -o json works both before and after the subcommand path.
    prefs_after = _run_json(contract_target, ["preferences", "get", "-o", "json"], env=env, cwd=cwd)
    prefs_before = _run_json(
        contract_target, ["-o", "json", "preferences", "get"], env=env, cwd=cwd
    )
    assert isinstance(prefs_after.get("agents"), dict)
    assert prefs_after["language"] == prefs_before["language"]

    # Room create / list / update.
    room_name = f"cli-room-{uuid4().hex[:6]}"
    room = _run_json(
        contract_target,
        ["room", "create", "--name", room_name, "--workspace-path", str(workspace), "-o", "json"],
        env=env,
        cwd=cwd,
    )
    room_id = str(room["id"])
    rooms = _run_json(contract_target, ["room", "list", "-o", "json"], env=env, cwd=cwd)
    assert any(str(item["id"]) == room_id for item in rooms)

    updated_room = _run_json(
        contract_target,
        ["room", "update", room_id, "--name", f"{room_name}-upd", "-o", "json"],
        env=env,
        cwd=cwd,
    )
    assert updated_room["name"] == f"{room_name}-upd"

    # Channel create / list / get / update.
    channel = _run_json(
        contract_target,
        [
            "channel",
            "create",
            room_id,
            "--name",
            "dev",
            "--description",
            "initial",
            "-o",
            "json",
        ],
        env=env,
        cwd=cwd,
    )
    channel_id = str(channel["id"])
    channels = _run_json(
        contract_target, ["channel", "list", room_id, "-o", "json"], env=env, cwd=cwd
    )
    assert any(str(item["id"]) == channel_id for item in channels["channels"])

    fetched_channel = _run_json(
        contract_target, ["channel", "get", channel_id, "-o", "json"], env=env, cwd=cwd
    )
    assert fetched_channel["id"] == channel_id

    updated_channel = _run_json(
        contract_target,
        [
            "channel",
            "update",
            channel_id,
            "--name",
            "dev-2",
            "--description",
            "updated",
            "-o",
            "json",
        ],
        env=env,
        cwd=cwd,
    )
    assert updated_channel["name"] == "dev-2"
    assert updated_channel["description"] == "updated"

    # Member tree / create / catalog / group create.
    tree = _run_json(
        contract_target,
        ["member", "tree", "--channel-id", channel_id, "-o", "json"],
        env=env,
        cwd=cwd,
    )
    human = next(item for item in tree["members"] if item["kind"] == "human")
    human_id = str(human["id"])

    agent = _run_json(
        contract_target,
        ["member", "create", "--channel-id", channel_id, "--name", "cli-bot", "-o", "json"],
        env=env,
        cwd=cwd,
    )
    agent_id = str(agent["id"])
    catalog = _run_json(
        contract_target,
        ["member", "catalog", agent_id, "--channel-id", channel_id, "-o", "json"],
        env=env,
        cwd=cwd,
    )
    assert catalog["memberId"] == agent_id

    group = _run_json(
        contract_target,
        [
            "member",
            "group",
            "create",
            "--channel-id",
            channel_id,
            "--name",
            "engineering",
            "-o",
            "json",
        ],
        env=env,
        cwd=cwd,
    )
    assert group["name"] == "engineering"

    # Task create / list / get / update / delete.
    task = _run_json(
        contract_target,
        [
            "task",
            "create",
            "--channel-id",
            channel_id,
            "--title",
            "cli-task",
            "--description",
            "parity check",
            "-o",
            "json",
        ],
        env=env,
        cwd=cwd,
    )
    task_id = str(task["id"])
    task_seq = int(task["seq"])
    task_list = _run_json(
        contract_target,
        ["task", "list", "--channel-id", channel_id, "-o", "json"],
        env=env,
        cwd=cwd,
    )
    assert any(str(item["id"]) == task_id for item in task_list["tasks"])

    task_fetched = _run_json(
        contract_target,
        ["task", "get", "--channel-id", channel_id, "--task-seq", str(task_seq), "-o", "json"],
        env=env,
        cwd=cwd,
    )
    assert task_fetched["id"] == task_id

    task_updated = _run_json(
        contract_target,
        [
            "task",
            "update",
            task_id,
            "--channel-id",
            channel_id,
            "--status",
            "in_progress",
            "-o",
            "json",
        ],
        env=env,
        cwd=cwd,
    )
    assert task_updated["status"] == "in_progress"

    _run_json(
        contract_target,
        ["task", "delete", task_id, "--channel-id", channel_id, "-o", "json"],
        env=env,
        cwd=cwd,
    )

    # Queue list / message publish / message list.
    queue = _run_json(
        contract_target,
        ["queue", "list", "--channel-id", channel_id, "-o", "json"],
        env=env,
        cwd=cwd,
    )
    assert queue["totalMessages"] == 0

    pub_id = f"cli-pub-{uuid4().hex[:8]}"
    agent_session_id = str(uuid4())
    live_server.bind_test_session(
        room_id=room_id,
        channel_id=channel_id,
        member_id=agent_id,
        session_id=agent_session_id,
    )
    _run_json(
        contract_target,
        [
            "message",
            "publish",
            "--channel-id",
            channel_id,
            "--publication-id",
            pub_id,
            "--content",
            "hello from cli parity",
            "--mention",
            human_id,
            "--as-member",
            agent_id,
            "-o",
            "json",
        ],
        env=env,
        cwd=cwd,
    )
    messages = _run_json(
        contract_target,
        ["message", "list", "--channel-id", channel_id, "-o", "json"],
        env=env,
        cwd=cwd,
    )
    assert any(item["content"] == "hello from cli parity" for item in messages["messages"])


def test_cli_offline_worktree_and_help(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    help_result = contract_target.run(
        ["worktree", "--help"], env=isolated_env.env, cwd=isolated_env.root
    )
    assert help_result.returncode == 0
    assert "create" in help_result.stdout

    repo = isolated_env.root / "sample-repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-b", "main"], cwd=repo, check=True, capture_output=True)
    subprocess.run(
        ["git", "config", "user.email", "contract@example.com"],
        cwd=repo,
        check=True,
        capture_output=True,
    )
    subprocess.run(
        ["git", "config", "user.name", "Contract Tester"],
        cwd=repo,
        check=True,
        capture_output=True,
    )
    (repo / "README.md").write_text("seed\n", encoding="utf-8")
    subprocess.run(["git", "add", "README.md"], cwd=repo, check=True, capture_output=True)
    subprocess.run(["git", "commit", "-m", "init"], cwd=repo, check=True, capture_output=True)

    wt_data = _run_json(
        contract_target,
        ["worktree", "create", "demo", "--repo", str(repo), "-o", "json"],
        env=isolated_env.env,
        cwd=isolated_env.root,
    )
    wt_path = Path(str(wt_data["path"]))
    assert wt_path.is_dir()
    assert wt_data["branch"] == "conflua/demo"


def test_cli_exit_codes_2_3_4_5(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
    live_server: LiveServer,
) -> None:
    env = live_server.cli_env()
    cwd = isolated_env.root

    # Exit code 2: invalid arguments / missing required option / missing file / missing session.
    missing_name = contract_target.run(["room", "create", "-o", "json"], env=env, cwd=cwd)
    assert missing_name.returncode == 2
    assert json.loads(missing_name.stderr)["error"]["code"] == "invalid_arguments"

    missing_file = contract_target.run(
        [
            "image",
            "upload",
            "--channel-id",
            "any-channel",
            "--file",
            str(cwd / "nonexistent.png"),
            "-o",
            "json",
        ],
        env=env,
        cwd=cwd,
    )
    assert missing_file.returncode == 2

    bad_url = contract_target.run(
        ["preferences", "get", "-o", "json"],
        env=live_server.cli_env(CONFLUA_URL="ftp://invalid-scheme"),
        cwd=cwd,
    )
    assert bad_url.returncode == 2
    assert json.loads(bad_url.stderr)["error"]["code"] == "invalid_base_url"

    no_session = contract_target.run(
        ["member", "catalog", "--channel-id", "any-channel", "-o", "json"],
        env=env,
        cwd=cwd,
    )
    assert no_session.returncode == 2
    assert json.loads(no_session.stderr)["error"]["code"] == "session_required"

    # Exit code 3: HTTP 4xx rejection.
    rejected = contract_target.run(
        ["channel", "get", "nonexistent-id", "-o", "json"],
        env=env,
        cwd=cwd,
    )
    assert rejected.returncode == 3
    rejected_err = json.loads(rejected.stderr)["error"]
    assert 400 <= int(rejected_err["httpStatus"]) < 500

    # Exit code 4: HTTP 5xx server failure.
    with _stub_500_server() as stub_url:
        server_error = contract_target.run(
            ["preferences", "get", "-o", "json"],
            env=live_server.cli_env(CONFLUA_URL=stub_url),
            cwd=cwd,
        )
        assert server_error.returncode == 4
        assert json.loads(server_error.stderr)["error"]["httpStatus"] == 500

    # Exit code 5: transport failure (connection refused).
    transport_error = contract_target.run(
        ["preferences", "get", "-o", "json"],
        env=live_server.cli_env(CONFLUA_URL="http://127.0.0.1:1"),
        cwd=cwd,
    )
    assert transport_error.returncode == 5
    assert json.loads(transport_error.stderr)["error"]["code"] == "transport_error"


@contextmanager
def _stub_session_close_server(status_by_session: dict[str, str]) -> Iterator[str]:
    class _Handler(BaseHTTPRequestHandler):
        def do_POST(self) -> None:
            parts = self.path.strip("/").split("/")
            if (
                len(parts) == 4
                and parts[0] == "api"
                and parts[1] == "session"
                and parts[3] == "close"
            ):
                session_id = parts[2]
                status = status_by_session.get(session_id, "not_found")
                body = json.dumps({"sessionId": session_id, "status": status}).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.send_header("X-Request-Id", f"req_close_{status}")
                self.end_headers()
                self.wfile.write(body)
                return
            self.send_response(404)
            self.end_headers()

        def log_message(self, format: str, *args: object) -> None:
            return

    server = ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
    port = int(server.server_address[1])
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{port}"
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5.0)


def test_cli_session_close_not_found_and_closed_parity(
    contract_target: ContractTarget,
    isolated_env: IsolatedEnv,
) -> None:
    sid_closed = str(uuid4())
    sid_not_found = str(uuid4())
    sid_invalid = str(uuid4())
    cwd = isolated_env.root

    with _stub_session_close_server(
        {
            sid_closed: "closed",
            sid_not_found: "not_found",
            sid_invalid: "unexpected_state",
        }
    ) as stub_url:
        env = {**isolated_env.env, "CONFLUA_URL": stub_url}

        closed_data = _run_json(
            contract_target, ["session", "close", sid_closed, "-o", "json"], env=env, cwd=cwd
        )
        assert closed_data == {"sessionId": sid_closed, "status": "closed"}

        not_found_data = _run_json(
            contract_target, ["session", "close", sid_not_found, "-o", "json"], env=env, cwd=cwd
        )
        assert not_found_data == {"sessionId": sid_not_found, "status": "not_found"}

        text_result = contract_target.run(
            ["session", "close", sid_not_found, "-o", "text"], env=env, cwd=cwd
        )
        assert text_result.returncode == 0, f"stderr={text_result.stderr!r}"
        assert text_result.stderr == ""
        assert text_result.stdout.splitlines() == [
            f"sessionId: {sid_not_found}",
            "status: not_found",
        ]

        invalid_result = contract_target.run(
            ["session", "close", sid_invalid, "-o", "json"], env=env, cwd=cwd
        )
        assert invalid_result.returncode == 4
        invalid_err = json.loads(invalid_result.stderr)["error"]
        assert invalid_err["code"] == "invalid_response"
        assert invalid_err["outcome"] == "unknown"
        assert invalid_err["sessionId"] == sid_invalid
        assert invalid_err["recovery"] == "query_session"
