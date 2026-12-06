# Verification / 验证：remote-tunnel-proxy-fallback

最后修改时间: 2026-12-06 15:35:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 意图文档：`docs/intent/20261206-remote-tunnel-proxy-fallback.md`
- 计划文档：`docs/plan/20261206-remote-tunnel-proxy-fallback.md`
- 代码基线：`6094de1`
- 实际变更文件：
  - `src/conflua/infrastructure/remote_access/tunnel.py`
  - `tests/unit/infrastructure/remote_access/test_tunnel.py`

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_tunnel_client_connection_handles_connection_lost_before_connection_made` 直接构造未调用 `connection_made` 的 `_TunnelClientConnection` 并触发 `connection_lost(ConnectionResetError("proxy reset"))`，断言无 `AttributeError`、`protocol.state is CLOSED`、`connection.connection_exc` 为原异常且 `connection_lost_waiter.done()` 为 `True`。在 `http://127.0.0.1:7890` 实测中 `ERROR asyncio` 回调异常不再出现。 |
| A02 | 通过 | `test_default_connect_falls_back_to_direct_when_proxy_handshake_fails`、`test_default_connect_does_not_retry_direct_on_session_error_after_proxy_connect` 与 `test_default_connect_skips_proxy_probe_when_no_proxy_configured` 全部通过，分别验证代理建连失败回退直连、建连后会话异常不重复回退、无代理跳过探测。 |
| A03 | 通过 | 实机带代理环境下直接调用 `_default_connect("wss://conflua.preflite.cn/tunnel/v1")` 记录 `Remote tunnel proxy connection failed (ConnectionResetError); retrying direct connection` 后成功建立连接（`state: 1`）；桌面端日志 `C:\Users\wangm25\.conflua\logs\conflua.log` 在 `07:27:07` 记录回退直连后未再出现持续断连与 `AttributeError`，且用户于频道 `0SE2NZX8W01DC` 消息 `#11` 确认「已验证」。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `.\.venv\Scripts\pytest.exe tests/unit/infrastructure/remote_access/ tests/unit/bootstrap/test_remote_access.py tests/unit/application/remote_access/` | 通过：`39 passed in 12.59s`（未运行全仓其余模块测试与前端构建/单测，本次未改动前端与其它模块）。 |
| `.\.venv\Scripts\mypy.exe src/conflua/infrastructure/remote_access/tunnel.py tests/unit/infrastructure/remote_access/test_tunnel.py` | 通过：`Success: no issues found in 2 source files`。 |
| `.\.venv\Scripts\ruff.exe check src/conflua/infrastructure/remote_access/tunnel.py tests/unit/infrastructure/remote_access/test_tunnel.py` | 通过：`All checks passed!`。 |
| `.\.venv\Scripts\ruff.exe format --check src/conflua/infrastructure/remote_access/tunnel.py tests/unit/infrastructure/remote_access/test_tunnel.py` | 通过：`2 files already formatted`。 |
| 带代理实机连接探针与 `C:\Users\wangm25\.conflua\logs\conflua.log` 核验 | 通过：`_default_connect("wss://conflua.preflite.cn/tunnel/v1")` 经 `http://127.0.0.1:7890` 复位后回退直连成功（`state: 1`）；重启桌面端后日志 `07:27:07` 回退直连，之后至 `07:33:37` 无新断连或 `AttributeError`。 |

## Risks and conclusion / 风险与结论

- `A01`–`A03` 均已满足并通过本地测试与真机桌面端验证，可以收口或按用户授权单独提交。
- 剩余说明：若将来运行在「代理对 TCP 包黑洞超时」的网络中，首跳需等待 `websockets` 的 `open_timeout` 才会触发直连回退；本次变更未引入新依赖或契约变更。
- 建议提交信息：`fix(remote-access): guard early connection_lost and fall back to direct tunnel connect`
