# Intent / 意图：remote-tunnel-proxy-fallback

最后修改时间: 2026-12-06 15:35:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 场景：用户在 Windows 环境带有代理环境变量（`HTTP_PROXY` / `HTTPS_PROXY` / `ALL_PROXY=http://127.0.0.1:7890`、`NO_PROXY=localhost,127.0.0.1,.lvh.me`）运行 `make desktop`，在设置页填写远程 Gate 地址（如 `https://conflua.preflite.cn`）开启远程访问。
- 问题：
  1. `RemoteAccessTunnelClient` 使用 `websockets.asyncio.client.connect` 默认 `proxy=True`，经本地代理执行 `CONNECT` 后的 TLS 握手（`loop.start_tls`）时被代理复位连接，持续触发 `ConnectionResetError` 并循环重连。
  2. `websockets 17.4` 在 HTTP 代理建立 `wss://` 连接且 `start_tls` 失败时，已通过 `transport.set_protocol(connection)` 绑定协议但尚未执行 `connection.connection_made()`，导致 `Connection.connection_lost()` 调用 `self.recv_messages.close()` 时在事件循环回调中持续抛出 `AttributeError: 'ClientConnection' object has no attribute 'recv_messages'`。
- 目标：在不改动用户本机代理环境变量与代理规则的前提下，消除 `websockets` 提前断连时的 `AttributeError` 异常栈，并在代理建连失败且目标可直连时自动回退直连以保持隧道可用。

## Scope / 范围

- 包含：
  - `src/conflua/infrastructure/remote_access/tunnel.py` 的默认连接器（`_TunnelClientConnection`、`_TunnelConnectContext`、`_default_connect`）。
  - `tests/unit/infrastructure/remote_access/test_tunnel.py` 的对应单元测试。
- 不包含：
  - 不修改用户本地代理配置或环境变量要求。
  - 不变更 `RemoteAccessTunnelClient` 对外注入 `connect_fn` 的签名、认证协议帧格式、前端设置页面及 Go Gate 服务端逻辑。

## Acceptance criteria / 验收标准

- A01：当 `ClientConnection.connection_lost` 在 `connection_made` 之前被调用时，不再抛出 `AttributeError: 'ClientConnection' object has no attribute 'recv_messages'`，协议状态收敛为 `CLOSED` 且 `connection_lost_waiter` 正常完成。
- A02：当目标 URL 命中代理且代理建连/握手阶段（`__aenter__`）因网络、代理或握手错误失败时，自动记录告警并回退至 `proxy=None` 直连；未命中代理时直接以 `proxy=None` 连接；建连成功后的会话运行期异常不触发 `__aexit__` 内的重复回退。
- A03：远程访问相关后端单元测试、类型检查与代码风格检查全部通过，且 `make desktop` 实测远程隧道在同样代理环境下稳定连接、不再持续报错断连。

## Workload and decomposition / 工作量与拆分

- 改动聚焦于单一模块 `tunnel.py` 及其单元测试，范围小、无跨端协调或独立子系统修改，采用单一计划（不拆分子任务）即可完成并验证。

## Questions and decisions / 未决问题与决定

- 是否要求用户修改 `NO_PROXY` 或本地代理配置？
  - 决定：否。频道 `0SE2NZX8W01DC` 消息 `#9` 明确指示“代理问题先不处理，我们来完成代码侧改进”，因此保留“先走配置代理、建连失败自动回退直连”的兼容策略。

## Risks and review / 风险与审查记录

- 授权与确认来源：Conflua 频道 `0SE2NZX8W01DC`，用户消息 `#5`、`#6` 报告现象与日志，`#9` 授权实施代码侧修复，`#11` 确认已验证并要求按 SpecFlow 记录任务。
- 剩余风险：若代理对请求既不快速拒绝也不重置、而是长期黑洞超时，每次重连首跳需等待 `websockets` 的 `open_timeout` 后才会回退直连；当前环境代理为立即复位（`ConnectionResetError`），不受此影响。
