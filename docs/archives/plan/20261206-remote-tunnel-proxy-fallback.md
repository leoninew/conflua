# Plan / 计划：remote-tunnel-proxy-fallback

最后修改时间: 2026-12-06 15:35:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20261206-remote-tunnel-proxy-fallback.md`
- 已确认范围：仅修改远程隧道默认 WebSocket 连接建立与早断防护（`tunnel.py` 及对应单元测试），不改动代理环境、协议帧与 Gate。
- 验收编号：`A01`、`A02`、`A03`。

## Technical decisions / 技术设计与决策

1. **修复 `websockets 17.4` 未完成 `connection_made` 时的 `connection_lost` 崩溃**：
   - `websockets.asyncio.client.connect` 支持 `create_connection` 工厂参数。
   - 定义 `_TunnelClientConnection(ws_client.ClientConnection)`，覆写 `connection_lost(self, exc: Exception | None)`：若 `not hasattr(self, "recv_messages")`，先用 `Assembler(self.max_queue_high, self.max_queue_low)` 初始化 `self.recv_messages`，再调用 `super().connection_lost(exc)`，确保协议关闭、异常记录与 `connection_lost_waiter` 正常收口。
2. **默认连接器增加代理失败自动直连回退**：
   - 将 `_default_connect(url)` 改为返回 `_TunnelConnectContext(url)`（`AbstractAsyncContextManager`）。
   - 在 `__aenter__` 中通过 `get_proxy(parse_uri(self._url))` 判断是否命中代理：
     - 未命中代理时直接调用 `_open_ws_connection(self._url, proxy=None).__aenter__()`。
     - 命中代理时先调用 `_open_ws_connection(self._url, proxy=True).__aenter__()`；仅捕获建连阶段的 `(OSError, TimeoutError, InvalidHandshake, InvalidProxy, ImportError)`（绝不吞掉 `asyncio.CancelledError`），记录 `WARNING` 日志（不打印可能含凭据的代理 URL）后回退至 `proxy=None` 直连。
   - 使用 `self._active_cm` 记录实际进入成功的上下文管理器，`__aexit__` 仅委托给 `self._active_cm`，保证会话建立后的运行期断连不会在 `__aexit__` 中误触发二次建连。
3. **兼容性与恢复**：
   - `ConnectFn` 签名不变，已有通过 `connect_fn` 注入 mock 的所有隧道单测保持兼容。
   - 回退仅作用于连接建立阶段；若后续环境需要纯代码回滚，只需恢复 `tunnel.py` 的 `_default_connect`。

## Implementation steps / 实施步骤

1. 在 `src/conflua/infrastructure/remote_access/tunnel.py` 中实现 `_TunnelClientConnection`、`_open_ws_connection`、`_TunnelConnectContext` 与 `_default_connect`。
2. 在 `tests/unit/infrastructure/remote_access/test_tunnel.py` 中补充 `A01`、`A02` 对应的 4 项单元测试。
3. 执行相关单元测试、`mypy`、`ruff check` 与 `ruff format --check`，并验证桌面端日志中的真实建连与重连表现。

## Tasks and coordination / 子任务与协调

小变更在本计划直接记录实施与验证安排，不拆分子任务；在 Conflua 频道 `0SE2NZX8W01DC` 同步登记对应渠道任务记录。

- 方案修订、权威协调根与主责：`D:/SourceCodes/mywork/conflua`（基线 `6094de1`），主责兼执行：`高级开发`（`0SEQJHNER032G`）。
- 阶段授权：频道 `0SE2NZX8W01DC` 消息 `#9`（用户 `0SE2NZXBG00PA` 授权代码侧修复），消息 `#11`（确认已验证并登记 SpecFlow）。

## Checks and review / 检查与审查记录

- 检查入口：`pytest`（remote_access 相关单测）、`mypy`、`ruff check`、`ruff format --check` 与 `make desktop` 实机日志核验。
- 审查结论：用户已在频道消息 `#11` 反馈已验证通过。
