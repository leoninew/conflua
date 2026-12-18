# Task / 子任务 T02：web-multi-gateway-settings-and-address-ui

最后修改时间: 2026-12-18 13:02:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 意图：[20261218-multi-gateway-access.md](../../intent/20261218-multi-gateway-access.md)
  - 总计划：[20261218-multi-gateway-access.md](../../plan/20261218-multi-gateway-access.md)（`T02`、`rev-1`）
- **交付与验收**：
  - 按已确认的「思路 1」（D02）升级前端远程桥接、「设置 → 连接 → 网关」卡片（宽屏 + 窄屏/触屏响应式交互及点按查看二维码弹层）、「本机连接地址」多网关弹窗、Vite mock、双语文案及前端单元测试；
  - 覆盖意图验收编号：`A03`、`A04`（前端门禁部分）。
- **工作范围与直接依赖**：
  - 直接前置任务：无（按总计划第 4 节冻结契约可与 `T01` 并行；端到端联调需 `T01` 交付）。
  - 可写文件范围（独占前端 `web/` 域，与 `T01`/`T03` 零重叠）：
    - `web/src/services/remoteAccessBridge.ts`
    - `web/src/domains/settings/RemoteGatewaysCard.vue`
    - `web/src/domains/remote/localConnectionAddresses.ts`
    - `web/src/domains/remote/LocalConnectionAddressDialog.vue`
    - `web/scripts/viteRemoteGateMock.ts`
    - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - `web/tests/services/remoteAccessBridge.test.ts`
    - `web/tests/domains/settings/RemoteGatewaysCard.test.ts`
    - `web/tests/domains/settings/RemoteSettingsQrHover.test.ts`
    - `web/tests/domains/remote/localConnectionAddresses.test.ts`
    - `web/tests/domains/remote/LocalConnectionAddressDialog.test.ts`
  - 禁止修改：`src/`、`gate/`、`mobile/`、`help/`。
- **技术方案与检查**：
  1. **桥接层适配（`remoteAccessBridge.ts`）**：
     - 扩展 `RemoteGatewayItem` 类型：新增可选字段 `enabled?`、`connectionStatus?`、`lastError?`、`connectedAt?`、`pairingUrl?`（`parseRemoteAccessSnapshot` 校验存在时的字段合法性并兼容旧快照）；
     - `UpdateRemoteGatewayInput` 增加 `enabled?: boolean`；新增便捷方法 `setGatewayEnabled(id, enabled)`（复用 `updateGateway(id, { enabled })`），单网关刷新/重连复用 `selectGateway(id)`；
     - 同步更新 `web/scripts/viteRemoteGateMock.ts` 以支持前端独立调试多网关。
  2. **网关卡片「思路 1 / 宽屏 1B」响应式实现（`RemoteGatewaysCard.vue`）**：
     - 卡片主体改为非点击静态行（对齐 `RemoteLanAccessCard.vue`，防止误触断网）；每条 `<li>` 采用上行内容/操作区 + 下行按需展示单网关 `field-error`（移除列表底部单一 `snapshot.lastError`）；
     - 右侧锚点顺序：`...` 贴最右边缘（与下方「连接管理 / 授权管理」垂直对齐），`SwitchRoot` 紧贴 `...` 左侧；
     - 宽屏（`> 640px` 且精确指针）：已启用网关显示 `[QR hover] [复制] [Switch] [...]`（1B 已锁定），未启用网关仅显示 `[Switch] [...]`；
     - 窄屏 / 触屏（`<= 640px` 或 `pointer: coarse`）：行内统一收敛为 **`[Switch] [...]`**（仅 2 个大触控目标 `>= 36px`）；
     - `...` 菜单项：已启用网关显示「查看二维码」（点击打开轻量二维码 `AppDialog`，展示 `<QrCodeSvg>` + URL + 一键「复制地址」，补齐触屏不可 hover 问题）、「复制地址」、「刷新」（调 `selectGateway(gw.id)` 重连当前网关）、「重命名」、「删除」（已启用时禁用）；未启用网关显示「重命名」、「删除」。
  3. **本机连接地址弹窗多网关支持（`localConnectionAddresses.ts` & `LocalConnectionAddressDialog.vue`）**：
     - 新增 `gateItems` 列表解析，逐条展示所有已启用网关（复用 `lanItems` 同款行样式：图标、URL、网关名 tag、在线/连接中/报错状态、悬停二维码、复制按钮与行下错误）；
     - 无已启用网关时展示既有禁用/未配置提示行。
  4. **双语文案与单元测试**：
     - `zh-CN.ts` / `en.ts` 补齐切换单个网关开关 `aria-label`、菜单「查看二维码」等文案；
     - 更新并补充 5 个前端测试文件，覆盖多网关独立开关、宽屏/窄屏入口、点击查看二维码弹层、逐行报错、已启用禁删及多网关连接地址弹窗，确保零 Vue / Vitest 警告。
  5. **检查入口**：
     - `cd web && pnpm exec eslint . --max-warnings=0`
     - `cd web && pnpm run format`
     - `cd web && pnpm run typecheck`
     - `cd web && pnpm exec vitest run tests/services/remoteAccessBridge.test.ts tests/domains/settings/RemoteGatewaysCard.test.ts tests/domains/settings/RemoteSettingsQrHover.test.ts tests/domains/remote/localConnectionAddresses.test.ts tests/domains/remote/LocalConnectionAddressDialog.test.ts --reporter=default --silent=false --no-color`
  6. **主要风险**：
     - 窄屏断点与 `pointer: coarse` 媒体查询需同时覆盖窄桌面窗和真实触屏设备；
     - 需与 `RemoteLanAccessCard.vue` 共用同一 `.entity-card` 视觉体系，避免重复样式或高度不一致。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev-1`、分配编号 `A2`、执行者 `前端开发`（`0SJJ7Q83000Y6`，会话 `915da142-1f25-49ee-a305-3fdd02600beb`，`antigravity/gemini-4-neon/high`）、频道任务 `T2`（`0SJJ7XE1G02BW`）、2026-12-18 用户授权实施
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `4a6d80b7`（`develop`），按冻结契约与 `T01` 并行
- 回报位置与渠道：在 Conflua 频道 `0SJJ7ERWR001M` 通过 `message_publish` 定向 `@用户` 汇报，并将交付摘要回填至本文件「Progress and submission」章节
- 接收记录：2026-12-18 `前端开发`（`0SJJ7Q83000Y6`）确认接收 `A2` / `T2` 并按冻结契约完成实施

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部前端多网关改造、双语文案与单元测试，无阻塞（与 `T01` 后端联调待 `T01` 交付后在 `T04` 执行）。
- 交付：
  - `web/src/services/remoteAccessBridge.ts`：`RemoteGatewayItem` 新增可选逐网关字段 `enabled?`、`connectionStatus?`、`lastError?`、`connectedAt?`、`pairingUrl?`，`parseRemoteAccessSnapshot` 在字段存在时做合法性校验且兼容旧快照；`UpdateRemoteGatewayInput` 新增 `enabled?: boolean`；新增 `setGatewayEnabled(id, enabled)` 复用 `updateGateway(id, { enabled })`；单网关刷新/重连继续复用 `selectGateway(id)`。
  - `web/scripts/viteRemoteGateMock.ts`：新增可选多网关本地 mock（`options.mockLocalRemoteAccess` 或 `VITE_REMOTE_ACCESS_MOCK=1`）及 `/gate/__dev/gateway/:id/state` 调试控制，支持多网关独立开关、重连与禁删校验，且默认关闭不干扰本地真实后端代理。
  - `web/src/domains/settings/RemoteGatewaysCard.vue`：按「思路 1 / 宽屏 1B」对齐 `RemoteLanAccessCard.vue` 的 `.entity-card` 体系：卡片左侧改为静态 `.gateway-main`（取消整行点击切换防误触断网）；每条 `<li>` 上行为主内容与操作区、下行按需展示独立 `.gateway-error`（移除列表底部单一 `snapshot.lastError`）；右侧固定锚点顺序 `[Switch] [...]`（`...` 贴右边缘与下方卡片垂直对齐）；宽屏（`> 640px` 且精确指针）已启用行展示 `[QR hover] [复制] [Switch] [...]`，窄屏 / 触屏（`<= 640px` 或 `pointer: coarse`）行内隐藏快捷图标并收敛为 `[Switch] [...]`（大触控目标 `>= 36px`）；仅已启用且非 `connected` 状态显示状态徽章；`...` 菜单已启用项提供「查看二维码」（打开轻量 `AppDialog` 展示 `<QrCodeSvg>` + 扫码提示 + 配对 URL + 一键复制按钮）、「复制地址」、「刷新」、「重命名」、「删除」（已启用禁删），未启用项提供「重命名」、「删除」；兼容无逐网关字段的旧快照回退。
  - `web/src/domains/remote/localConnectionAddresses.ts` 与 `web/src/domains/remote/LocalConnectionAddressDialog.vue`：新增 `resolved.gateItems` 解析所有已启用网关（保留 `resolved.gate` 汇总兼容及旧快照回退）；网关区复用 `lanItems` 多行样式（图标、URL、网关名 tag、在线/连接中/报错状态、悬停 QR、复制按钮与行下错误），无已启用网关时展示既有禁用/未配置占位行。
  - `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`：新增 `gateways.toggleGateway` 与 `remoteAccess.viewQrCode` 双语文案。
  - 测试更新（5 个测试文件）：
    - `web/tests/services/remoteAccessBridge.test.ts`：覆盖逐网关字段合法性/非法值校验、`setGatewayEnabled` 在 PyWebView 与本地 HTTP 传输下的载荷与旧快照兼容；
    - `web/tests/domains/settings/RemoteGatewaysCard.test.ts`：覆盖静态行结构、多网关独立开关与状态徽章、逐行错误隔离、`...` 菜单项与已启用禁删、触屏二维码弹层打开/复制/停用自动关闭及旧快照回退；
    - `web/tests/domains/settings/RemoteSettingsQrHover.test.ts`：补充多网关并发悬停二维码与状态徽章验证；
    - `web/tests/domains/remote/localConnectionAddresses.test.ts`：覆盖多网关 `gateItems` 解析、回退 URL 拼接、禁用过滤与全停用空列表；
    - `web/tests/domains/remote/LocalConnectionAddressDialog.test.ts`：覆盖多网关行展示、网关名 tag、通道 `aria-label`、悬停 QR SVG 与逐行报错。
- 版本和证据：工作基线 `develop`（`4a6d80b7`），仅修改 `web/` 下 12 个指定文件及本任务文档（未执行 `git commit`）。
- 检查和验收（从 `web/` 目录执行，全部通过、零警告）：
  - `pnpm exec eslint . --max-warnings=0`：通过（0 errors, 0 warnings）
  - `pnpm run format`：通过（`prettier --check .` 全量匹配）
  - `pnpm run typecheck`：通过（`vue-tsc --build` 退出码 0）
  - `pnpm exec vitest run tests/services/remoteAccessBridge.test.ts tests/domains/settings/RemoteGatewaysCard.test.ts tests/domains/settings/RemoteSettingsQrHover.test.ts tests/domains/settings/RemoteLanAccessCard.test.ts tests/domains/remote/localConnectionAddresses.test.ts tests/domains/remote/LocalConnectionAddressDialog.test.ts tests/i18n.test.ts --reporter=default --silent=false --no-color`：7 个测试文件、34 条用例全部通过，零 Vue / Vitest 警告。
- 风险与未完成项：端到端真机/双网关实连与全量 `pnpm run build` 留待 `T01` 交付后在 `T04` 集成阶段统一联调验证。
