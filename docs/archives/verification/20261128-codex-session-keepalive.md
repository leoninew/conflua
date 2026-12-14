# Verification / 验证记录：Codex 共享会话长连接订阅保活（Case B）
最后修改时间: 2026-11-28 17:15:00

## 关联文档

- 意图：[docs/intent/20261128-codex-session-keepalive.md](../intent/20261128-codex-session-keepalive.md)（`Accepted`）
- 计划：[docs/plan/20261128-codex-session-keepalive.md](../plan/20261128-codex-session-keepalive.md)（`Accepted`）

## 实际改动

- [`src/conflua/infrastructure/codex/rpc.py`](../../src/conflua/infrastructure/codex/rpc.py)：抽取 `CodexRpc` 协议与 `_ProxyTransport` 共享传输基类，新增线程安全多路复用长连接 `PersistentProxyRpc`（单一后台读线程持续消费通知、`-32601` 响应服务端请求、`thread/status/changed` 实时回调、断连自动唤醒全部未决 `Future`、优雅关闭清理）。
- [`src/conflua/infrastructure/codex/driver.py`](../../src/conflua/infrastructure/codex/driver.py) 与 [`dependencies.py`](../../src/conflua/infrastructure/codex/dependencies.py)：`CodexDriver` 新增 `persistent` 模式与统一 `@contextmanager def _rpc(...)` 借用入口（含 `create_session` 统一收口、断连自动重连、设置页 CLI 路径变更重建连接、`close()` 统一关闭常驻代理连接）。
- [`src/conflua/bootstrap/http.py`](../../src/conflua/bootstrap/http.py)：服务端启用 `create_codex_driver(..., persistent=True)` 并挂载 `codex_driver.set_activity_callback(presence_runner.request_refresh)`。
- [`tests/unit/infrastructure/codex/test_persistent_rpc.py`](../../tests/unit/infrastructure/codex/test_persistent_rpc.py)：覆盖并发多路复用、通知消费与回调、服务端请求回复、断连失败传播、长连接复用/断连重连/配置变更重建与关闭清理。

## 自动化质量门禁（2026-11-28）

| 检查项 | 命令 | 结果 |
| --- | --- | --- |
| Python 类型检查（含 migrations） | `uv run --locked mypy src tests migrations` | 通过（275 个文件，0 错误） |
| Python Lint | `uv run --locked ruff check .` | 通过（0 错误） |
| Python 格式检查 | `uv run --locked ruff format --check .` | 通过（523 个文件已格式化） |
| 后端单元测试 | `uv run --locked pytest -q` | 通过（583 passed） |
| 后端集成测试 | `uv run --locked pytest -m integration -q tests/integration` | 通过（16 passed） |

## 真实 75 秒端到端保活验证（`codex 0.172.0` 共享 daemon）

在隔离临时目录使用 `CodexDriver(["codex", "app-server", "proxy"], 15.0, persistent=True, on_activity_change=...)` 实测：

1. 创建真实 Codex 会话 `01a2216e-1bb7-76e1-879a-78d31f8ac81f`（`gpt-6.2-sol`），完成第 1 轮消息投递与回复，实时收到 `thread/status/changed` 回调 2 次（`active` → `idle`）。
2. 空闲等待 **75 秒**（跨越 ~55–60 秒自动卸载窗口），每 15 秒采样均保持 `status=idle, usable=True`（15s / 30s / 45s / 60s / 75s 全程在线）。
3. 75 秒空闲后发送第 2 轮消息，立即正常接收并完成回复（累计实时回调 4 次）。
4. 调用 `close_session()` 返回 `status='closed'` 成功卸载归档；调用 `driver.close()` 后常驻代理连接退出，无残留子进程。

## 意图验收对照（A01–A04）

- **A01（空闲超 90s / 75s 窗口保活与续投）**：通过（实测 75s 空闲后仍 `idle` 且第 2 轮正常收发）。
- **A02（并发多路复用、通知消费与服务端请求响应）**：通过（`test_persistent_rpc.py` + 真实 4 次 `thread/status/changed` 回调）。
- **A03（关闭会话释放与服务退出零残留）**：通过（`close_session` 归档卸载 + `driver.close()` 清理）。
- **A04（热重载续订与未归档 `notLoaded` 按需恢复，修订 2）**：通过（`test_codex_driver_persistent_resubscribes_loaded_and_resumes_unarchived_not_loaded` 验证已加载会话在重载/重连后仅补发一次 `thread/resume(excludeTurns=True)`，未归档 `notLoaded` 会话按需拉起，已归档会话绝不拉起；全仓 588 单测 + 16 集成测试全绿）。
- **A05（方案 A：`channel-message-heads` 按全站活跃会话启停轮询，修订 2）**：通过（后端 `test_room_reader.py` + `X-Conflua-Active-Agents` 响应头，前端 `channelApi.test.ts` + `navigationActivity.test.ts` 验证无活跃会话时停止 5 秒轮询、`wake()` 立即唤醒恢复轮询）。
