# Task / 子任务 T02：registry-and-stream-mux

最后修改时间: 2027-01-01 03:05:00

## Review status / 审查状态

Accepted

## Parent plan / 所属计划

- 总计划：[20270101-rust-conflua-gate-service.md](../../plan/20270101-rust-conflua-gate-service.md)
- 意图文档：[20270101-rust-conflua-gate-service.md](../../intent/20270101-rust-conflua-gate-service.md)
- 直接前置依赖：`T01`

## Scope / 范围与可写文件

- `crates/conflua-gate/src/registry/{mod,session,stream}.rs`

## Implementation requirements / 实施要点

1. 对标 `gate/internal/registry/registry.go` 实现 `Registry`：`/tunnel/v1` WebSocket 握手（`AuthHello` 超时校验、`AuthOk { serverDeviceId, generation }`、失败回 `AuthError` + Close `4401`、同设备新代接管向旧代发送 Close `4001`、会话断开仅按身份匹配移除、`CloseAll` 优雅关闭）；
2. 对标 `gate/internal/registry/session.go` 实现 `TunnelSession`：控制通道（256）严格抢占数据通道（1024）写入循环、心跳（`HeartbeatInterval` 发 `Ping` + `HeartbeatTimeout` 等 `Pong` 超时断开）、控制面 RPC（`CheckAccess`、`RequestDeviceAuthChallenge`、`RequestDeviceAuthExchange`、`SendPairRequest`）、`PairDecision` 回调分发、`GrantRevoked` 中止匹配 `grantId` 活跃流并回 `GrantRevokedAck`、`StreamWindow` 补充窗口、`StreamReset` 与收件箱溢出中止；
3. 对标 `gate/internal/registry/stream.go` 实现 `StreamHandle`：每会话 64 并发流上限、每流收件箱上限 1024（溢出写 `StreamReset(upstream_timeout)` 并通知写回 reset）、`Next` / `TryNext`、`ReplenishWindow`、`AcquireWindow`（支持 `ErrStreamClosed` / `ErrEarlyResponse` / 取消唤醒，防止慢消费者死锁）。

## Checks / 验收检查

- `cargo test -p conflua-gate --locked` 完整覆盖 `registry_test.go`、`session_test.go`、`stream_test.go` 全部场景（TOFU、多代接管、心跳超时、控制帧抢占、流上限、背压窗口、早响应打断、收件箱溢出与 `GrantRevoked`）。
