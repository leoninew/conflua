# Task / 子任务 T03：mobile-shell-and-pairing

最后修改时间: 2026-12-04 23:59:30

## Review status / 审查状态

Draft

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：[意图](../../intent/20261204-remote-mobile-access.md)、[总计划 R1](../../plan/20261204-remote-mobile-access.md) `T03`。
- **交付与验收**：交付 `web/dist-mobile/` 独立移动构建与基础 PWA 清单、`/i/{instanceID}/` 路由与配对流程、`runtimeContext.ts`（能力表 + 规范路径/传输 URL 拆分 + 实例作用域）及多实例缓存键隔离；覆盖 **A02、A06、A07、A08**。
- **工作范围与直接依赖**：
  - 直接前置任务：`T01` 已验收的 `gate/protocol/v1/` 契约与 `fixtures/{errors,pairing,routes}.json`。
  - 可写范围：`web/mobile.html`、`web/public/manifest.webmanifest`、`web/vite.config.ts`、`web/package.json`、`web/src/mobileMain.ts`、`web/src/mobile/`、`web/src/services/{runtimeContext,pairingApi,cacheKeys}.ts`、`web/tests/{mobile,services}/`。
  - 严禁修改：`gate/`、`src/conflua/`、`web/src/domains/settings/`、`web/src/services/remoteAccessBridge.ts`（归 `T02`）；工作台业务组件裁剪留给 `T04`，公共 `web/src/i18n/` 注册交主责 `架构` 串行合并。
- **技术方案与检查**：
  1. **双构建与 PWA**：新增 `web/mobile.html`（含 viewport-fit=cover 与 manifest 链接）与 `web/public/manifest.webmanifest`；在 `web/vite.config.ts` 与 `web/package.json` 新增 `build:mobile`（`base: "/"`，输出 `web/dist-mobile/`），验证与 `pnpm build`（`base: "/static/"` → `web/dist/`）交替执行互不覆盖，且 `web/dist-mobile/` 产物体积不包含 `@xterm/xterm`。
  2. **运行时上下文（`web/src/services/runtimeContext.ts`）**：定义 `desktop` 与 `mobile` 能力配置表；清晰拆分 `canonicalChannelPath`（保持 `/api/channel/{id}/...` 供 Markdown 编解码校验）与 `resolveApiUrl` / `resolveWsUrl`（移动模式前缀为 `/i/{instanceID}/api/...`，解析前校验同源与受支持路径形态）；提供响应式 `currentInstanceId` 与实例切换清理钩子。
  3. **多实例缓存键隔离（`web/src/services/cacheKeys.ts`）**：在移动模式下为实例级业务键（`rooms-order`、`message-dots-initialized`、房间/频道/草稿/`publication`/`seen-seq`/`task-dag-positions` 等）自动注入 `conflua:i:${encodeURIComponent(instanceId)}:` 前缀；浏览器全局仅保留 `appearance`（主题/语言）与 `known-instances`（非秘密已知实例历史）。
  4. **移动入口、路由与配对流（`web/src/mobileMain.ts`、`web/src/mobile/`、`web/src/services/pairingApi.ts`）**：
     - `mobileMain.ts` 仅加载本地外观偏好，不调用 `/api/preferences`。
     - `mobileRouter.ts` 支持 `/`（已知实例选择 + 手动输入）、`/i/:instanceId/pair`、`/i/:instanceId/`、`/i/:instanceId/room/:roomId`、`/i/:instanceId/channel/:channelId`。
     - 打开或刷新任意 `/i/{instanceID}/...` 先调 `GET /i/{instanceID}/access`：已授权直接进入工作台（并缓存只读 `appInfo` 与 `userDisplayName`），未配对或已撤销进入 `PairingPage.vue`，实例离线显示可重试断线页。
     - `PairingPage.vue` 支持发起配对、展示 6 位短确认码、区分待批准/拒绝/超时/离线，批准后调用 `claim` 领取持久 Cookie 并记录当前 `instanceId` 到浏览器已知实例列表，不保存任何凭据明文。
     - `MobileApp.vue` 提供顶部实例切换栏与按 `instanceId` 绑定的 `<KeepAlive>` 边界。
  5. **检查入口**：`cd web && pnpm typecheck && pnpm lint && pnpm format && pnpm test && pnpm build && pnpm build:mobile`；用 `T01` 夹具测试配对状态机、深链接、Cookie 领取、缓存键隔离及双产物完整性（核查 `dist-mobile` 无 `xterm`）。

## Handoff and reception / 交接与接收

- 分配与授权：执行登记见[总计划](../../plan/20261204-remote-mobile-access.md)；待 `T01` 验收且获实施授权后派发。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，待登记实际基线与所用 `T01` 夹具版本。
- 回报位置与渠道：回报写入本文件「进展与交付」并在频道 `0SDZVDPWM030V` 定向回报主责 `架构（0SDZVJ3KM00S2）`。
- 接收记录：待派发。

## Progress and submission / 进展与交付

- 进展与阻塞：待实施。
- 交付：待实施。
- 版本和证据：待记录提交哈希、双构建产物清单与 `xterm` 剔除核验结果。
- 检查和验收：待记录前端门禁、单测与模拟 Gate 路由/配对测试输出。
- 风险与未完成项：待核对。
