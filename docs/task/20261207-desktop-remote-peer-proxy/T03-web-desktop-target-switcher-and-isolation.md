# Task / 子任务 T03：web-desktop-target-switcher-and-isolation

最后修改时间: 2026-12-07 12:25

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261207-desktop-remote-peer-proxy.md`、`docs/plan/20261207-desktop-remote-peer-proxy.md`（T03，方案修订 `r1`）
- 交付与验收：彻底解耦前端 `isDesktopShell()` 与 `isLocalTarget()`，落地桌面端远端代理 URL 重写、按目标隔离本地缓存与 Pinia Store、隐藏远端目标的本机文件选择器，以及桌面端主机切换器与添加/配对弹窗（对应 `A01`、`A02`、`A03`、`A04`）。
- 工作范围与直接依赖：
  - **直接前置**：阶段 1 `20261207-lan-direct-access` 已合流验收（`/local/remote-peers/*` 与 `/local/remote-proxy/*` 契约已在总计划锁定，可与 T01/T02 并行）。
  - **可写范围**：
    - `web/src/services/remoteContext.ts`、`web/src/services/remotePeersApi.ts`（新增）、`web/src/services/api.ts`、`web/src/services/cacheKeys.ts`、`web/src/services/desktopPathPicker.ts`、`web/src/services/roomEvents.ts`、`web/src/services/memberTerminal.ts`
    - `web/src/stores/remoteSession.ts`
    - `web/src/domains/remote/DesktopPeerSwitcher.vue`（新增）、`web/src/domains/remote/DesktopPeerDialog.vue`（新增）、`web/src/domains/remote/DesktopPeerPairingModal.vue`（新增）
    - `web/src/domains/room/RoomWorkbench.vue`、`web/src/App.vue`、`web/src/router/index.ts`
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 对应 Vitest 单元测试（`web/tests/**`）
  - **禁止修改**：`src/**`、`mobile/**`、`gate/**`。
- 技术方案与检查：
  1. **壳与目标语义拆分**：明确导出 `isDesktopShell()`（`window.pywebview`）与 `isLocalTarget()`（无激活远端 peer 且非 Gate/LAN 远程模式）；将 `desktopPathPicker.ts` 改为仅在 `isDesktopShell() && isLocalTarget()` 时启用原生目录/文件选择对话框。
  2. **统一代理路径重写**：激活桌面远端目标 `activePeerId` 时，所有 `/api/*` 请求（Axios `apiClient`、`resolveRemoteApiUrl` 渲染图片、`roomEvents.ts`、`memberTerminal.ts`）统一路由到 `/local/remote-proxy/${activePeerId}/api/...`；Markdown 消息原文中的图片路径保持 `/api/channel/.../image/...` 不改写；设置页对本机连接管理的调用继续直连本机原生桥不受影响。
  3. **多目标完全隔离**：`cacheKeys.ts` 在 `activePeerId` 存在时使用 `conflua:p:${activePeerId}:` 前缀；切换本机/远端目标时执行 `resetInstanceStores()` 并中断旧 WS；收到远端 `401 grant_revoked` / WS `4401` 时弹出重配对指引并允许一键切回本机。
  4. **主机切换器 UI**：在桌面端工作台提供清晰当前主机指示与切换弹窗（本机 + 已保存的 LAN / Gate PC，标注模式与状态），支持新增目标（选择 LAN 地址或 Gate + 实例 ID）、展示 6 位确认码等待目标机审批并自动切入。
  5. 运行 `web/` 下 `format`、`lint`、`typecheck`、`test`、`build`。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1`｜分配编号 `C-S3-T03-01`｜执行者：`前端开发（0SEZCBCGW01D5）`｜频道任务 `#10`｜授权依据：频道 `0SEYT29PW0113` `#32` / `#35`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，基线 `develop@0b95dc4`
- 回报位置与渠道：更新本文件「进展与交付」并在频道 `0SEYT29PW0113` 向 `@架构` 汇报
- 接收记录：2026-12-07 由前端开发接收频道 `#48` 派发，已核对 `develop@0b95dc4` 与 `r1` 契约，任务 `#10` 已进入 `in_progress`。

## Progress and submission / 进展与交付

- `C-S3-T03-01` 已基于 `develop@0b95dc4` 在共享工作区交付，供 `@审查` 按工作区 diff 复核。授权与接续记录见频道 `#32`、`#35`、`#48`、`#54`、`#56`。
- `App.vue` 在工作台页脚挂载主机切换器。桌面壳支持延迟注入的 `pywebviewready`。按 `#48`，已确认为本地模式的浏览器在本机管理接口探测成功后也显示入口。入口支持 LAN/Gate 目标新增、重命名、删除、六位码配对、审批后切入和一键返回本机。
- 业务 HTTP、房间事件 WS、成员终端 WS 与 Markdown 图片渲染共用按目标生成的本机代理路径。消息存储保留原始 `/api/...` 图片引用。切换会重置业务 Store、关闭旧流，并按编码后的目标 ID 隔离缓存。撤销处理依据请求或连接创建时的目标与会话代数，旧目标的 `401` / `4401` 不会撤销新目标。
- `desktopPathPicker.ts` 仅在桌面壳操作本机时提供原生选择器。远端工作期间，本机退出确认、连接设置和待审批事件仍通过本机原生桥处理。目标切换使用本地路由，桌面消息中的 Markdown 链接使用独立浏览上下文。
- 已执行 `web/` 下的 `corepack.cmd pnpm run format`、`lint`、`typecheck`、`test`、`build`，以及根目录的 `git diff --check -- web docs/task/20261207-desktop-remote-peer-proxy/T03-web-desktop-target-switcher-and-isolation.md`，均通过。Vitest 共 80 个文件、623 项测试。Vite 构建成功，提示主 JS chunk 超过 500 kB。
- 回归证据见 `DesktopPeerSwitcher.test.ts`、`desktopPeerContext.test.ts`、`remotePeersApi.test.ts`、`api.test.ts`、`roomEvents.test.ts`、`memberTerminal.test.ts`、`remoteSession.test.ts`、`remoteAccessBridge.test.ts` 和 `DesktopExitDialog.test.ts`。双进程 LAN/Gate 实机联调与原生窗口复核由 T04 独立验收。
