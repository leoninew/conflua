# Task / 子任务 T02：web-local-address-modal

最后修改时间: 2026-12-15 16:09:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-lan-default-and-address-modal.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-lan-default-and-address-modal.md`（任务 `T02`，方案修订 `r1`）
- 交付与验收：适配设置页局域网默认选卡与停用选项，在左下角设备切换列表本机设备行右侧新增入口并实现本机连接地址（局域网 + 网关）展示与复制模态窗，补齐双语文案与前端单元测试（验收编号：`A03`、`A04`、`A05`、`A06`）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（基线 `aae3fff`，沿用已锁定的 `RemoteAccessStateSnapshot` / `LanAccessState` 契约，与 `T01` 目录隔离可并行）。
  - **可写文件范围**（仅限 `web/`，严禁修改后端代码及无关文件 `RELEASE.md`）：
    - `web/src/components/AppIcon.vue`
    - `web/src/domains/settings/RemoteLanAccessCard.vue`
    - `web/src/domains/remote/localConnectionAddresses.ts`（新增）
    - `web/src/domains/remote/LocalConnectionAddressDialog.vue`（新增）
    - `web/src/domains/remote/desktopPeerSwitcher.ts`
    - `web/src/domains/remote/desktopPeerModals.ts`
    - `web/src/domains/remote/DesktopPeerModals.vue`
    - `web/src/domains/remote/DesktopPeerSwitcher.vue`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/tests/domains/remote/localConnectionAddresses.test.ts`（新增）
    - `web/tests/domains/remote/desktopPeerSwitcher.test.ts`
    - `web/tests/domains/remote/DesktopPeerModals.test.ts`
    - `web/tests/i18n.test.ts`（如需同步校验新增文案）
  - **共享约束**：遵循 `docs/design/terminology.md` 术语与项目字号/排版及表单/弹窗组件规范（复用 `AppDialog`、`AppButton`、`AppIcon`、`accessStatusTone`、`useTimedCopy`、`useToastsStore`）。
- 技术方案与检查：
  1. **设置页局域网卡片微调（`RemoteLanAccessCard.vue`）**：
     - 将 `NO_HOST` 下拉首项标签改为清晰的停用文案（如 `remoteAccess.lanDisabledOption`：「不启用」/ `Disabled`）；
     - 将下拉禁用判断改为 `:disabled="busy || (!lan.addresses.length && !lan.enabled)"`，确保在局域网已开启但当前无活跃网卡时用户仍可切回停用；
     - 确认默认开启返回最高优先级 `selectedHost` 时自动展示该网卡与可复制地址。
  2. **左下角设备切换列表本机右侧入口（`DesktopPeerSwitcher.vue` + `AppIcon.vue`）**：
     - `AppIcon.vue` 注册 `link`（`Link2`）；
     - 将顶部本机项包入 `.peer-menu-local-row`（flex 行，保持高度、内边距、圆角、激活态与触屏热区风格一致），内部为两个同级 `DropdownMenuItem`：
       - 左侧主体（`peer-menu-local`）：展示本机图标与名称，点击触发 `chooseLocal`；
       - 右侧图标入口（`v-if="remoteAccess.available.value"`，`peer-menu-local-action`）：展示 `link` 图标，带 `title` 与 `aria-label`，点击触发 `openLocalAddresses()`（关闭菜单并打开连接地址模态窗，不切回本机）；
     - 同时兼容展开侧栏与收起 rail 两种弹出形态，以及当前停留在远端设备时仍可打开本机连接地址弹窗。
  3. **弹窗状态与全局挂载（`desktopPeerSwitcher.ts` + `desktopPeerModals.ts` + `DesktopPeerModals.vue`）**：
     - 在 `DesktopPeerSwitcherState` 中增加 `localAddressesOpen`、`openLocalAddresses()`、`closeLocalAddresses()`，与 `managing` / `pairing` / `select` 保持互斥关闭；
     - 在 `DesktopPeerModals.vue` 中挂载 `LocalConnectionAddressDialog`，确保下拉菜单关闭后模态窗正常展示且支持 ESC / 遮罩 / 移动端返回键关闭。
  4. **纯地址解析模块与连接地址模态窗（`localConnectionAddresses.ts` + `LocalConnectionAddressDialog.vue`）**：
     - `localConnectionAddresses.ts` 提取 `resolveLocalConnectionAddresses(snapshot)`：
       - `lan`：输出 `status`、`tone`、`adapterLabel`（来自 `addresses` 匹配 `selectedHost` 的标签，剔除与 `host` 同名）、`url`（`enabled && selectedHost && pairingUrl` 去尾 `/`）、`error`（`lastError`）与 `unavailableReason`（`disabled | no_adapter | not_listening | error`）；
       - `gate`：输出 `status`（`connectionStatus`）、`tone`、`gatewayLabel`（匹配 `gateways` 中当前启用网关的 `label`）、`url`（`config.enabled` 时复用 `config.pairingUrl` 或 `normalizeEndpointOrigin(config.gateUrl) + /remote/pair?device=...`）、`error`（`snapshot.lastError`）与 `unavailableReason`（`disabled | unconfigured`）。
     - `LocalConnectionAddressDialog.vue` 基于 `AppDialog`：
       - 打开时自动 `void bridge.refresh(true)`；仅首次无缓存时显示加载中；
       - 分别展示「局域网」与「网关」两块：通道图标、标题、状态徽标、网卡/网关名、完整等宽可选中 URL 与一键复制按钮（复用 `useTimedCopy()`，复制成功有「已复制」状态切换及 Toast 反馈，失败提示 `remoteAccess.copyFailed`）；不可用或报错时清晰说明原因；
       - 底部左侧提供「连接设置」按钮（关闭弹窗并导航至 `{ name: "preferences", hash: "#settings-remote-lan" }`），右侧提供「关闭」按钮。
  5. **双语文案与单元测试**：
     - 在 `zh-CN.ts` 与 `en.ts` 补全全部中英文 key；
     - 新增 `web/tests/domains/remote/localConnectionAddresses.test.ts`，覆盖 LAN（监听中、已停用、无活跃网卡、监听错误、网卡标签去重）与 Gate（已连接、连接中带地址、已停用、自定义网关名回退、报错）全分支；
     - 更新 `desktopPeerSwitcher.test.ts` 与 `DesktopPeerModals.test.ts`，覆盖 `openLocalAddresses` / `closeLocalAddresses` 与 `managing` / `pairing` / `select` 的互斥流转。
  6. **检查入口**（在 `web/` 下执行）：
     - `corepack.cmd pnpm format`
     - `corepack.cmd pnpm lint`
     - `corepack.cmd pnpm typecheck`
     - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`
     - `corepack.cmd pnpm build`
  7. **风险提示**：
     - 避免在 `DropdownMenuItem` 内嵌套 `<button>` 引发 Reka UI 聚焦/无障碍或事件冒泡问题；
     - 保持弹窗简洁，遵守字号层级与移动端 640px 以下自适应换行（长 URL 使用 `overflow-wrap: anywhere` / `word-break: break-all` 防止撑爆弹窗宽度）。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-lan-default-and-address-modal.md`（`r1`），频道任务 `T2`（`0SHMK8X780256`），分配编号 `A01-T02`，执行者 `前端开发`（`0SHMM1QHG01EP`），授权依据频道 `0SHMFGQ2M01BP` `seq: 7`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `aae3fff`，无前置交付依赖
- 回报位置与渠道：写入本文档「进展与交付」章节，并在 Conflua 频道定向回报主责 `产品`（`0SHMFJDPG006R`）
- 接收记录：`2026-12-15 16:01` `前端开发`（`0SHMM1QHG01EP`）已接收 `A01-T02`（频道任务 `T2` / `0SHMK8X780256`），确认基线 `aae3fff`、仅修改 `web/` 范围与 `RemoteAccessStateSnapshot` 契约，已将频道任务置为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部前端实现、中英文文案与单元测试并通过前端全量门禁与构建，无阻塞，等待主责审查验收（未执行 `git commit`）。
- 交付：
  - 修改 `web/src/components/AppIcon.vue`：注册 `link`（`Link2`）图标。
  - 修改 `web/src/domains/settings/RemoteLanAccessCard.vue`：`NO_HOST` 选项改为 `remoteAccess.lanDisabledOption`（「不启用」/`Disabled`）；放宽禁用判断为 `busy || (!lan.addresses.length && !lan.enabled)`；当 `lan.enabled && !lan.selectedHost` 时将 `:model-value` 置为 `""` 以保留占位提示并确保选择 `NO_HOST` 可触发停用回调。
  - 新增 `web/src/domains/remote/localConnectionAddresses.ts`：实现 `resolveLocalConnectionAddresses(snapshot)`，统一解析本机局域网（状态、色标、网卡标签去重、去尾斜杠 URL、错误与 4 类不可用原因）与网关（状态、色标、网关名匹配及 host 回退、复用 `pairingUrl` 或按 `normalizeEndpointOrigin(gateUrl)` + `serverDeviceId` 构造 URL、错误与 2 类不可用原因）。
  - 新增 `web/src/domains/remote/LocalConnectionAddressDialog.vue`：基于 `AppDialog` 展示本机名称、局域网与网关两块连接状态与可选中等宽地址，打开时调用 `bridge.refresh(true)`（仅无缓存时显示 `AppLoading`），复用 `useTimedCopy()` + Toast 提供一键复制与错误降级反馈，底部提供「连接设置」（关闭并跳 `{ name: "preferences", hash: "#settings-remote-lan" }`）与「关闭」按钮，适配 640px 以下换行与堆叠布局。
  - 修改 `web/src/domains/remote/desktopPeerSwitcher.ts`：新增 `localAddressesOpen`、`openLocalAddresses()`、`closeLocalAddresses()`，与 `managing` / `pairing` / `select` 及退出本地模式互斥关闭。
  - 修改 `web/src/domains/remote/desktopPeerModals.ts` 与 `web/src/domains/remote/DesktopPeerModals.vue`：透传 `localLabel`、`localAddressesOpen`、`closeLocalAddresses` 并挂载 `LocalConnectionAddressDialog`。
  - 修改 `web/src/domains/remote/DesktopPeerSwitcher.vue`：本机行改为 `.peer-menu-local-row` flex 容器包裹两个同级 `DropdownMenuItem`，右侧 `link` 图标入口在 `remoteAccess.available.value` 为真时展示，点击关闭菜单并打开本机连接地址弹窗而不触发 `chooseLocal`（兼容展开侧栏、收起 rail、触屏热区与远端设备上下文）。
  - 修改 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`：同步补全 `remoteAccess` 全部双语文案键。
  - 新增 `web/tests/domains/remote/localConnectionAddresses.test.ts`（6 个用例），补充 `web/tests/domains/remote/desktopPeerSwitcher.test.ts`（+1 个互斥状态流转用例）、`web/tests/domains/remote/DesktopPeerModals.test.ts`（扩展 modals 控制器断言）与 `web/tests/i18n.test.ts`（校验新增中英文关键文案）。
- 版本和证据：
  - 工作区 `D:/SourceCodes/mywork/conflua`，基线 `aae3fff`（工作区未暂存变更，严格限定在 `web/` 与本文档，未触碰 `src/conflua/`、`tests/` 与 `RELEASE.md`）。
  - `git diff --check -- web/` 通过（退出码 0，无空白字符问题）。
- 检查和验收（在 `web/` 下实跑，全部通过且零警告）：
  - `corepack.cmd pnpm format`：通过（`All matched files use Prettier code style!`）
  - `corepack.cmd pnpm lint`：通过（0 errors / 0 warnings）
  - `corepack.cmd pnpm typecheck`：通过（`vue-tsc --build` 退出码 0）
  - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`：通过（111 files, 821 tests passed，零 console / Vue 警告）
  - `corepack.cmd pnpm build`：通过（`vue-tsc --build && vite build --mode prod`，8.25s）
  - 验收覆盖：`A03`、`A04`、`A05`、`A06`（前端部分）均已落地并经单测与构建验证。
- 风险与未完成项：无未完成项；待主责结合 `T01` 后端改动执行联合审查与 `T3` 整体验证。
