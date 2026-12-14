# Task / 子任务 T03：public-gate-proxy

最后修改时间: 2026-12-05 09:12:30

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：[意图](../../intent/20261204-remote-mobile-access.md)、[总计划 R2](../../plan/20261204-remote-mobile-access.md) `T03`。
- **交付与验收**：交付 `gate/` 独立 Go module 公网通用 L7 代理服务、`gate instance` CLI 与 `Dockerfile`，替换本地 Mock Gate 完成双 PC + 真机公网 HTTPS 全量终验；覆盖 **A01–A06** 最终闭环。
- **工作范围与直接依赖**：
  - 直接前置任务：`T02` 已验收的 PC 端与 Web 端交付及 `gate/protocol/v1/fixtures/` 夹具。
  - 可写范围：`gate/` 全部文件、`Makefile` 新增独立 `gate` 构建/测试目标、最终验证报告 `docs/verification/20261204-remote-mobile-access.md`。
  - 严禁修改：不引入任何 Conflua 业务路由白名单硬编码，不修改桌面打包链。
- **技术方案与检查**：
  1. **协议层（`gate/protocol/v1/`）**：实现与 `fixtures/{frames,errors,pairing}.json` 严格一致的 Go 编解码器与统一 Conflua JSON 错误响应构造器。
  2. **配置与实例 CLI（`internal/config`、`cmd/gate`）**：支持直连 TLS 与可信反代 TLS 双模式、限流与超时配置、受保护实例凭据摘要表；`gate instance add|list|rotate|revoke` 输出一键配置串，Gate 仅持久化凭据摘要。
  3. **多 PC 隧道注册与代次（`internal/registry`）**：处理 `/tunnel/v1` 出站 WSS 连接，常量时间校验 `(instanceID, instanceSecret)`，分配单调递增 `generation` 并在重连时原子替换旧隧道、关闭旧流；发送队列保证控制帧绝对优先、支持双向心跳与单流 512KB 流控。
  4. **配对经纪（`internal/pairing`）**：实现 `/gate/access`、`/gate/pairing`、`/gate/pairing/{requestID}`、`/gate/pairing/{requestID}/claim`；IP + 实例限流、6 位短确认码、120s 申请 TTL、原浏览器短期 HttpOnly 领取 Cookie、60s 内存限时领取并下发 `conflua_grant_<instanceID>`（`Secure; HttpOnly; SameSite=Lax; Path=/`），明文绝不落盘或入日志。
  5. **通用 L7 反向代理与静态托管（`internal/proxy`、`internal/static`）**：
     - 托管同一套 `web/dist/`（`/static/` + SPA 回退），附加严格 CSP、`frame-ancestors 'none'`、`Cross-Origin-Resource-Policy: same-origin`；
     - 通用代理所有 `/api/*` HTTP 与 WebSocket 请求：解析 `X-Conflua-Instance`（或兜底 `?instance=`，冲突直接 `400`），仅提取匹配 `conflua_grant_<instanceID>` 注入 `grantToken` 并剥离全部客户端 `Cookie`/`Authorization`/`X-Conflua-*`，禁止上游 `Set-Cookie`，自动透传普通响应头，写请求与 WS 强校验同源 `Origin`，按 `Content-Type: image/*` 补 `nosniff` 与 `Cache-Control: private, max-age=0, must-revalidate`；
     - 收到 PC 的 `grant.revoked` 立即关闭对应浏览器侧活跃连接并回执。
  6. **公网端到端终验**：使用 `gate/Dockerfile` 部署（或本机真实 HTTPS 反代），接入两台 PC（含相同 `roomId`/`channelId`/`imageId`），在 iOS Safari 与 Android Chrome 真机完成 A01–A06 全部验收（含外部 App 点击深链接、并发审批、全功能操作、相册传图、弱网切换、在线与离线撤销、重启 Gate 自动恢复），输出 `docs/verification/20261204-remote-mobile-access.md`。
  - **检查入口**：`cd gate && go test -race ./... && go vet ./...`、全仓 `make check && make test` 与公网真机验收记录。

## Handoff and reception / 交接与接收

- 分配与授权：执行登记见[总计划 R2](../../plan/20261204-remote-mobile-access.md)；待 `T02` 验收交付后派发。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，待登记所用 `T02` 版本。
- 回报位置与渠道：回报写入本文件「进展与交付」并在频道 `0SDZVDPWM030V` 定向回报主责 `架构（0SDZVJ3KM00S2）`。
- 接收记录：待派发。

## Progress and submission / 进展与交付

- 进展与阻塞：待实施。
- 交付：待实施。
- 版本和证据：待记录提交哈希、镜像/二进制验证及双 PC + 真机公网验收证据。
- 检查和验收：待记录 `go test -race ./...`、`go vet ./...` 与验证文档路径。
- 风险与未完成项：待核对。
