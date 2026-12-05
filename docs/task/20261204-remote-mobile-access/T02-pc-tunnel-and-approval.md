# Task / 子任务 T02：pc-tunnel-and-approval

最后修改时间: 2026-12-05 09:12:30

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：[意图](../../intent/20261204-remote-mobile-access.md)、[总计划 R2](../../plan/20261204-remote-mobile-access.md) `T02`。
- **交付与验收**：交付 PC 端纯 Python 远程接入核心（独立本地 SQLite 授权库、单连接出站 WSS 复用隧道、1-RTT 本地原子鉴权与进程内 ASGI 通用转发）、`DesktopWindowBridge` 接线、桌面 `RemoteAccessCard.vue` 与全局审批提示，以及轻量本地 Mock Gate 完成 Web ↔ PC 闭环测试；覆盖 **A01–A06**（PC 端与本地全链路部分）。
- **工作范围与直接依赖**：
  - 直接前置任务：`T01` 已验收的 `gate/protocol/v1/fixtures/` 夹具与 Web 远程接入壳。
  - 可写范围：
    - 后端：`src/conflua/application/{dto,errors}/remote_access.py`、`src/conflua/application/remote_access/`、`src/conflua/infrastructure/remote_access/`、`src/conflua/bootstrap/{remote_access,desktop,settings}.py`、`src/conflua/application/config.py`；
    - 桌面设置与审批提示：`web/src/services/remoteAccessBridge.ts`、`web/src/domains/settings/RemoteAccessCard.vue`、`web/src/domains/settings/SettingsPage.vue`、`web/src/App.vue`、`web/src/i18n/{zh-CN,en}.ts`；
    - 测试与本地联调工具：`tests/unit/`、`tests/helpers/mock_gate.py`、`web/tests/services/remoteAccessBridge.test.ts`。
  - 严禁修改：`packaging/conflua.spec`、`scripts/binary.py`、`.github/workflows/build-desktop.yml`、业务数据库 `database.url` / Alembic 迁移，以及不在 `interfaces/http/` 暴露任何远程管理路由。
- **技术方案与检查**：
  1. **应用层（`application/remote_access/`）**：定义存储与隧道端口、实例连接配置、配对审批用例（并发区分、防重复批准、超时拒绝、每次批准生成唯一 `grantID` 与 256-bit 随机 `deviceToken`）、令牌核验（首次核验记录 `first_used_at`）与在线/离线撤销。
  2. **独立本地存储（`infrastructure/remote_access/store.py`）**：位于 `user_data_root()` 下的 `~/.conflua/remote_access.db`（WAL + `BEGIN IMMEDIATE`、线程安全短事务、POSIX `0600` / Windows 用户目录 ACL），仅存实例凭据与设备 Token 的 SHA-256 摘要，严禁落盘或记录明文 `deviceToken`。
  3. **纯 Python 隧道与进程内 ASGI 通用转发（`infrastructure/remote_access/{protocol,tunnel,asgi_dispatch}.py`）**：
     - 基于项目现有 `websockets` 实现 v1 帧编解码（通过 `fixtures/frames.json` 单测）、出站 WSS 建连、双向 20s 心跳看门狗与指数退避重连、控制帧优先发送与 512KB 单流流控；
     - 收到 HTTP / WS 代理帧时先 1-RTT 本地核验 `grantToken` 与实例绑定，核验通过后直接通过 `await app(scope, receive, send)` 通用转发给本机 FastAPI（覆盖全部 `/api/*` HTTP 与 WS，不依赖回环端口）；
     - 进程内按 `grant_id` 索引活跃流任务，撤销或关闭开关时毫秒级 cancel 活动流并向 Gate 发送 `grant.revoked`。
  4. **桌面原生桥与 UI**：
     - 新增 `RemoteAccessSettings` 并映射至 `AppConfig`；
     - 扩展现有 `DesktopWindowBridge` 挂入 `DesktopRemoteAccessBridge`（跨线程操作经 `asyncio.run_coroutine_threadsafe` 投递到 uvicorn 循环），并与 `DesktopExitBridge` 退出关闭联动；
     - `RemoteAccessCard.vue`（仅检测到原生桥时渲染）支持粘贴 Gate 配置、启停隧道、查看连接状态、展示配对链接与二维码、审批与撤销设备；`App.vue` 增加全局待批提醒，不在设置页也能及时处理。
  5. **本地 Mock Gate 闭环验收（`tests/helpers/mock_gate.py`）**：
     - 实现轻量本地模拟 Gate 承接真实桌面端 WSS 隧道与 `web/dist/` 浏览器流量，完成真实配对、短确认码审批、领取 Cookie、全功能远程操作（发消息、传图、任务、成员、终端）、在线撤销瞬时断流与断线离线撤销重连生效验证。
  - **检查入口**：`make check`、`make test`、以及本地 Mock Gate 驱动的 Web ↔ 真实桌面端全链路联调测试。

## Handoff and reception / 交接与接收

- 分配与授权：执行登记见[总计划 R2](../../plan/20261204-remote-mobile-access.md)；待 `T01` 验收交付后派发。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，待登记实际基线与所用 `T01` 版本。
- 回报位置与渠道：回报写入本文件「进展与交付」并在频道 `0SDZVDPWM030V` 定向回报主责 `架构（0SDZVJ3KM00S2）`。
- 接收记录：待派发。

## Progress and submission / 进展与交付

- 进展与阻塞：待实施。
- 交付：待实施。
- 版本和证据：待记录提交哈希、授权库/隧道/桥接测试证据与本地 Mock Gate 闭环验收记录。
- 检查和验收：待记录 `make check`、`make test` 与敏感日志核查结果。
- 风险与未完成项：待核对。
