# Task / 子任务 T02：pc-tunnel-and-grants

最后修改时间: 2026-12-04 23:59:30

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：[意图](../../intent/20261204-remote-mobile-access.md)、[总计划 R1](../../plan/20261204-remote-mobile-access.md) `T02`。
- **交付与验收**：交付 PC 端纯 Python 远程接入核心（独立本地 SQLite 授权库、单连接 WSS 隧道、1-RTT 本地原子核验与双层白名单、进程内 ASGI 分发）、`DesktopWindowBridge` 接线与桌面 `RemoteAccessCard.vue`；覆盖 **A01–A04、A07、A08**。
- **工作范围与直接依赖**：
  - 直接前置任务：`T01` 已验收的 `gate/protocol/v1/` 契约与 `fixtures/` 黄金夹具。
  - 可写范围：
    - 后端：`src/conflua/application/{dto,errors}/remote_access.py`、`src/conflua/application/remote_access/`、`src/conflua/infrastructure/remote_access/`、`src/conflua/bootstrap/{remote_access,desktop,settings}.py`、`src/conflua/application/config.py`、`tests/unit/`。
    - 桌面前端：`web/src/services/remoteAccessBridge.ts`、`web/src/domains/settings/RemoteAccessCard.vue`、`web/src/domains/settings/SettingsPage.vue`、`web/tests/services/remoteAccessBridge.test.ts`（桌面设置文案先留在同目录模块，需改 `web/src/i18n/` 公共注册时交主责 `架构` 串行合并）。
  - 严禁修改：`gate/`、`web/src/mobile/`、`web/vite.config.ts`、`packaging/conflua.spec`、`scripts/binary.py`、`.github/workflows/build-desktop.yml`、以及业务数据库 `database.url` / Alembic 迁移。
- **技术方案与检查**：
  1. **应用层（`application/remote_access/`）**：定义 `RemoteAccessStore` / `TunnelRuntime` 端口、稳定实例配置管理、配对请求审批（防重复批准、超时拒绝、并发区分、一次批准产生唯一 `grantID` 与 256-bit 随机 `deviceToken`）、令牌核验与离线/在线撤销用例，以及与 `fixtures/routes.json` 100% 对齐的第二层 API 白名单 `allowlist.py`。
  2. **独立本地存储（`infrastructure/remote_access/store.py`）**：基于 `bootstrap/paths.py` 的 `user_data_root()` 创建 `~/.conflua/remote_access.db`（WAL + `BEGIN IMMEDIATE`、POSIX `0600` 权限），仅持久化 `instance_id`、受保护连接凭据与设备授权摘要（`SHA-256`、`grant_id`、`request_id`、`device_label`、`created_at`、`first_used_at`、`last_used_at`、`revoked_at`），严禁写入或记录 `deviceToken` 明文。
  3. **纯 Python 隧道与进程内 ASGI 分发（`infrastructure/remote_access/{protocol,tunnel,asgi_dispatch}.py`）**：复用 `websockets` 实现 v1 帧编解码（通过 `fixtures/frames.json` 黄金单测）、出站 WSS 连接与指数退避重连、ping/pong 保活；收到 HTTP/WS 帧先原子核验授权与第二层白名单，随后通过 `await app(scope, receive, send)` 进程内分发（不依赖回环端口）；按 `grant_id` 索引活跃任务，收到撤销或断开指令时毫秒级 cancel 进程内活动流并向 Gate 发送 `grant.revoked`。
  4. **桌面桥接与设置卡片**：新增 `RemoteAccessSettings` 并映射到 `AppConfig`；在 `bootstrap/desktop.py` 扩展现有 `DesktopWindowBridge` 挂入 `DesktopRemoteAccessBridge`（支持读取状态/配置、保存接入配置、启停连接、列出待审批请求与已授权设备、批准/拒绝、撤销），确保不在 `interfaces/http/` 暴露任何远程管理接口；退出桌面时随 `DesktopExitBridge` 回调优先断开隧道。在 `RemoteAccessCard.vue` 提供配置串导入、连接状态、`/i/{instanceID}/` 配对二维码与链接复制、并发审批短确认码核对和单设备撤销入口。
  5. **检查入口**：`make check`、`uv run --locked --no-sync pytest`（含消费 `gate/protocol/v1/fixtures/` 的协议/白名单/授权库/隧道/ASGI/桥接单测）、`cd web && pnpm typecheck && pnpm test`，并验证与 `T01` 真实 Gate 联通且敏感凭据不入日志。

## Handoff and reception / 交接与接收

- 分配与授权：执行登记见[总计划](../../plan/20261204-remote-mobile-access.md)；待 `T01` 验收且获实施授权后派发。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，待登记实际基线与所用 `T01` 协议版本。
- 回报位置与渠道：回报写入本文件「进展与交付」并在频道 `0SDZVDPWM030V` 定向回报主责 `架构（0SDZVJ3KM00S2）`。
- 接收记录：待派发。

## Progress and submission / 进展与交付

- 进展与阻塞：待实施。
- 交付：待实施。
- 版本和证据：待记录提交哈希、所用 `T01` 夹具版本及本地存储/隧道/桥接验证证据。
- 检查和验收：待记录 `make check`、`pytest` 与模拟/真实 Gate 联通结果。
- 风险与未完成项：待核对。
