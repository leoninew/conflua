#!/usr/bin/env python3
"""Mock sidecar implementing the D02 JSON Lines protocol for Tauri shell development."""

from __future__ import annotations

import argparse
import http.server
import json
import os
import secrets
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any

DEFAULT_ICON_PATH = Path(__file__).resolve().parent.parent / "icons" / "conflua.png"

INDEX_HTML = """<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8">
  <title>Conflua Mock Sidecar</title>
  <style>
    body {
      font-family: system-ui, sans-serif;
      padding: 24px;
      background: #f5f7fa;
      color: #111827;
    }
    .card {
      background: #fff;
      border: 1px solid #d1d5db;
      border-radius: 8px;
      padding: 16px;
      max-width: 640px;
    }
    pre {
      background: #f3f4f6;
      padding: 12px;
      border-radius: 6px;
      overflow: auto;
    }
    button { margin-right: 8px; margin-top: 8px; padding: 6px 12px; }
  </style>
</head>
<body>
  <div class="card">
    <h1>Conflua Tauri Shell Smoke Test</h1>
    <pre id="status">Loading...</pre>
    <button id="btn-unread">Set Unread (2)</button>
    <button id="btn-clear">Clear Unread</button>
    <button id="btn-lang-en">Lang EN</button>
    <button id="btn-lang-zh">Lang zh-CN</button>
    <button id="btn-exit">Exit App</button>
  </div>
  <script>
    const statusEl = document.getElementById("status");
    const marker = window.__confluaDesktopShell;
    const invoke = window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke;
    window.__confluaRequestDesktopExit = ({ activeSessionCount }) => {
      statusEl.textContent = "Exit requested with activeSessionCount=" + activeSessionCount;
      return true;
    };
    async function refreshInfo() {
      let info = null;
      if (invoke) {
        info = await invoke("shell_info");
      }
      statusEl.textContent = JSON.stringify({
        markerKind: marker && marker.kind,
        apiVersion: marker && marker.apiVersion,
        hasToken: Boolean(marker && marker.token),
        shellInfo: info,
      }, null, 2);
    }
    refreshInfo().catch((err) => { statusEl.textContent = String(err); });
    document.getElementById("btn-unread").onclick = () =>
      invoke && invoke("shell_set_unread", { hasUnread: true, count: 2 });
    document.getElementById("btn-clear").onclick = () =>
      invoke && invoke("shell_set_unread", { hasUnread: false, count: 0 });
    document.getElementById("btn-lang-en").onclick = () =>
      invoke && invoke("shell_sync_language", { locale: "en" });
    document.getElementById("btn-lang-zh").onclick = () =>
      invoke && invoke("shell_sync_language", { locale: "zh-CN" });
    document.getElementById("btn-exit").onclick = () =>
      invoke && invoke("exit_app");
  </script>
</body>
</html>
"""

SHELL_MESSAGES: dict[str, dict[str, str]] = {
    "zh-CN": {
        "exitTitle": "退出 Conflua",
        "exitBody": "确定要关闭管理端吗？",
        "trayOpen": "打开 Conflua",
        "trayQuit": "退出 Conflua",
        "trayTooltip": "Conflua",
        "trayTooltipUnread": "Conflua - 有未读消息",
        "trayTooltipUnreadCount": "Conflua - {count} 个频道有未读消息",
    },
    "en": {
        "exitTitle": "Exit Conflua",
        "exitBody": "Close the management app?",
        "trayOpen": "Open Conflua",
        "trayQuit": "Quit Conflua",
        "trayTooltip": "Conflua",
        "trayTooltipUnread": "Conflua - Unread messages",
        "trayTooltipUnreadCount": "Conflua - {count} channels with unread messages",
    },
}


def emit(event_name: str, **payload: Any) -> None:
    record: dict[str, Any] = {"event": event_name, **payload}
    sys.stdout.write(json.dumps(record, ensure_ascii=False) + "\n")
    sys.stdout.flush()


class MockState:
    def __init__(
        self,
        token: str,
        active_sessions: int,
        close_behavior: str,
        language: str,
    ) -> None:
        self.token = token
        self.active_sessions = active_sessions
        self.close_behavior = close_behavior
        self.language = language
        self.shutdown_event = threading.Event()
        self.geometry_updates: list[dict[str, Any]] = []
        self.icon_bytes = DEFAULT_ICON_PATH.read_bytes() if DEFAULT_ICON_PATH.is_file() else b""


def make_handler(state: MockState) -> type[http.server.BaseHTTPRequestHandler]:
    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
            del format, args

        def _check_token(self) -> bool:
            if self.headers.get("X-Conflua-Desktop-Token") != state.token:
                self.send_response(403)
                self.end_headers()
                return False
            return True

        def _send_json(self, code: int, body: dict[str, Any]) -> None:
            raw = json.dumps(body, ensure_ascii=False).encode("utf-8")
            self.send_response(code)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)

        def do_GET(self) -> None:  # noqa: N802
            path = self.path.split("?", 1)[0]
            if path in ("/", "/static", "/static/"):
                raw = INDEX_HTML.encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)
                return
            if path == "/local/desktop/shell":
                if not self._check_token():
                    return
                msgs = SHELL_MESSAGES.get(state.language, SHELL_MESSAGES["zh-CN"])
                self._send_json(
                    200,
                    {
                        "trayAvailable": True,
                        "closeBehavior": state.close_behavior,
                        "platform": sys.platform,
                        "language": state.language,
                        "backgroundColor": "#f5f7fa",
                        "messages": msgs,
                    },
                )
                return
            if path == "/local/desktop/exit/active-sessions":
                if not self._check_token():
                    return
                self._send_json(200, {"count": state.active_sessions, "sessionIds": []})
                return
            if path == "/local/desktop/tray/icon":
                if not self._check_token():
                    return
                if not state.icon_bytes:
                    self.send_response(404)
                    self.end_headers()
                    return
                self.send_response(200)
                self.send_header("Content-Type", "image/png")
                self.send_header("Content-Length", str(len(state.icon_bytes)))
                self.end_headers()
                self.wfile.write(state.icon_bytes)
                return
            self.send_response(404)
            self.end_headers()

        def do_PUT(self) -> None:  # noqa: N802
            path = self.path.split("?", 1)[0]
            if path == "/local/desktop/window/geometry":
                if not self._check_token():
                    return
                length = int(self.headers.get("Content-Length", "0"))
                raw = self.rfile.read(length) if length > 0 else b"{}"
                payload = json.loads(raw.decode("utf-8"))
                state.geometry_updates.append(payload)
                self._send_json(200, {"status": "ok", "geometry": payload})
                return
            self.send_response(404)
            self.end_headers()

        def do_POST(self) -> None:  # noqa: N802
            path = self.path.split("?", 1)[0]
            if path == "/local/desktop/shutdown":
                if not self._check_token():
                    return
                length = int(self.headers.get("Content-Length", "0"))
                if length > 0:
                    self.rfile.read(length)
                self._send_json(200, {"status": "stopping"})
                timer = threading.Timer(0.05, state.shutdown_event.set)
                timer.daemon = True
                timer.start()
                return
            self.send_response(404)
            self.end_headers()

    return Handler


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--shell", default="tauri")
    parser.add_argument("--parent-pid", type=int, default=os.getppid())
    parser.add_argument("--updater-mode", choices=("tauri", "bridge"), default="bridge")
    parser.add_argument(
        "--mode",
        choices=("ready", "error", "already-running", "activate-after"),
        default=os.environ.get("MOCK_SIDECAR_MODE", "ready"),
    )
    parser.add_argument("--active-sessions", type=int, default=0)
    parser.add_argument("--close-behavior", default="ask")
    parser.add_argument("--language", default="zh-CN")
    parser.add_argument("--activate-delay", type=float, default=1.5)
    parser.add_argument("--auto-exit-seconds", type=float, default=0.0)
    args = parser.parse_args()

    if args.mode == "already-running":
        return 3

    if args.mode == "error":
        emit(
            "error",
            code="MOCK_STARTUP_ERROR",
            message="模拟 sidecar 启动失败。",
            logPath=str(Path(tempfile.gettempdir()) / "conflua-mock.log"),
        )
        return 1

    desktop_token = secrets.token_urlsafe(24)
    activation_token = secrets.token_hex(16)
    state = MockState(
        token=desktop_token,
        active_sessions=args.active_sessions,
        close_behavior=args.close_behavior,
        language=args.language,
    )
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), make_handler(state))
    host, port = server.server_address
    base_url = f"http://{host}:{port}"

    server_thread = threading.Thread(target=server.serve_forever, daemon=True)
    server_thread.start()

    temp_root = Path(tempfile.gettempdir()) / "conflua-mock-shell"
    webview_dir = temp_root / "webview"
    webview_dir.mkdir(parents=True, exist_ok=True)

    emit(
        "ready",
        url=base_url,
        activationToken=activation_token,
        desktopToken=desktop_token,
        userRoot=str(temp_root),
        webviewDataDir=str(webview_dir),
        backgroundColor="#f5f7fa",
        window={"width": 1100, "height": 740, "x": None, "y": None, "maximized": False},
        closeBehavior=args.close_behavior,
        language=args.language,
    )

    def watch_stdin() -> None:
        try:
            while sys.stdin.buffer.read(1):
                pass
        except OSError:
            pass
        state.shutdown_event.set()

    threading.Thread(target=watch_stdin, daemon=True).start()

    if args.mode == "activate-after":

        def trigger_activate() -> None:
            time.sleep(args.activate_delay)
            if not state.shutdown_event.is_set():
                emit("activate")

        threading.Thread(target=trigger_activate, daemon=True).start()

    if args.auto_exit_seconds > 0:
        state.shutdown_event.wait(timeout=args.auto_exit_seconds)
    else:
        state.shutdown_event.wait()

    server.shutdown()
    server.server_close()
    emit("stopped")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
