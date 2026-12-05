# Task / 子任务 T01：protocol-and-gate

最后修改时间: 2026-12-04 23:59:30

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：[意图](../../intent/20261204-remote-mobile-access.md)、[总计划 R1](../../plan/20261204-remote-mobile-access.md) `T01`。
- **交付与验收**：交付 `gate/` 独立 Go module、v1 单连接 WSS 复用协议与跨语言黄金夹具、完整 Go Gate 服务端与 `gate instance` CLI；覆盖 **A01、A02、A03、A08**。
- **工作范围与直接依赖**：
  - 直接前置任务：无（基线 `develop@51cf6ff`）。
  - 可写范围：`gate/` 全部文件及 `Makefile` 中新增的独立 `gate` 构建/测试目标；不修改 `src/conflua/`、`web/`、`packaging/` 或现有 CI。
  - 冻结产物：`gate/protocol/v1/fixtures/`（`frames.json`、`routes.json`、`errors.json`、`pairing.json`）作为 `T02` 与 `T03` 的权威输入契约；后续若需修订须由主责 `架构` 串行协调。
- **技术方案与检查**：
  1. 定义 v1 单连接 WSS 复用帧（`frames.go`：控制帧、64KB HTTP 分块帧、WS 事件流帧、流控与 ping/pong 保活），并生成跨语言黄金夹具 `frames.json`。
  2. 实现规范化 API 白名单矩阵（`routes.go` 与 `routes.json`，包含只读 Tasks `GET C/task*`、已归档频道查询、透传 `X-Conflua-Active-Agents` 与 `X-Conflua-Total-Count`、默认拒绝所有写管理面与偏好/终端/诊断接口）及统一 Conflua 错误体 `{ code, error, requestId }`（`errors.go` 与 `errors.json`）。
  3. 实现 `internal/config`（直连 TLS 与可信反代 TLS 双模式、限流/超时配置、受保护实例凭据摘要文件）、`cmd/gate`（`gate serve` 与 `gate instance add|list|rotate|revoke` 输出一键配置串）。
  4. 实现 `internal/registry`（常量时间校验实例凭据、单调 `generation` 替换旧隧道并关闭旧流）、`internal/pairing`（IP + 实例双维度限流、短确认码、120s TTL、原浏览器短期 HttpOnly 领取 Cookie、60s 内存限时领取、下发 `Secure; HttpOnly; SameSite=Lax; Path=/i/{instanceID}/` 持久 Cookie，明文绝不落盘或入日志）。
  5. 实现 `internal/proxy`（1-RTT 随帧注入 `grantToken`、剥离客户端 `Cookie`/`Authorization`/`X-Conflua-*`、写请求与 WS 握手强制 `Origin` 校验、图片响应 `nosniff` 与 `Cache-Control: private, max-age=0, must-revalidate`、`grant.revoked` 立即关闭浏览器侧连接）与 `internal/static`（托管 `web/dist-mobile/`、`/i/{instanceID}/` 深链接回退、严格 CSP 与 `frame-ancestors 'none'`）。
  6. 编写双模拟 PC + 双 Cookie Jar 测试，覆盖：同 ID 重连替换、错实例/无凭据接管拒绝、并发配对/超时/迟到批准/跨浏览器领取拒绝、1-RTT 代理与白名单拦截、图片缓存头与响应头透传、撤销断流、Gate 重启恢复、直连/反代 TLS 配置校验。
  - **检查入口**：`cd gate && go test -race ./... && go vet ./...`。

## Handoff and reception / 交接与接收

- 分配与授权：执行登记见[总计划](../../plan/20261204-remote-mobile-access.md)；待用户接受 R1 计划并授权后派发。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `develop@51cf6ff`，无前置产物。
- 回报位置与渠道：回报写入本文件「进展与交付」并在频道 `0SDZVDPWM030V` 定向回报主责 `架构（0SDZVJ3KM00S2）`。
- 接收记录：待派发。

## Progress and submission / 进展与交付

- 进展与阻塞：待实施。
- 交付：待实施。
- 版本和证据：待记录提交哈希、黄金夹具清单与协议版本。
- 检查和验收：待记录 `go test -race ./...` 与 `go vet ./...` 实际输出。
- 风险与未完成项：待核对。
