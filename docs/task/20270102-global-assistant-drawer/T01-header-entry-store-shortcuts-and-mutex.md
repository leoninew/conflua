# Task / 子任务 T01：header-entry-store-shortcuts-and-mutex

最后修改时间: 2027-01-02 02:26:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20270102-global-assistant-drawer.md`、`docs/plan/20270102-global-assistant-drawer.md`（Rev 1，对应频道任务 `T23`，父任务 `T10`）
- **交付目标与验收**：完成全局管家抽屉 Pinia Store、可自定义快捷键注册、`App.vue` 顶栏右上角设置图标右侧「管家 / 助手」图标与显隐/提示点、与 `MemberActivityDrawer` 严格互斥、普通项目间常驻及多 PC 切换防串台逻辑，满足验收 `A01`、`A02`、`A05` 壳层要求。
- **可写范围与前置依赖**：
  - 前置依赖：意图 3（`T6`）验收提交
  - 建议角色：前端（Web）
  - 可写文件边界：
    - `web/src/stores/{assistantDrawer,memberActivity,remoteSession}.ts`
    - `web/src/services/keyboardShortcuts.ts`
    - `web/src/App.vue`
    - `web/src/domains/settings/ShortcutsSettingsCard.vue`
    - `web/src/components/ShortcutsHelpDialog.vue`
    - `web/tests/{stores,services,components}/**`
- **实施步骤与检查入口**：
  1. 新增 `web/src/stores/assistantDrawer.ts`（并接入 `resetInstanceStores`）：管理 `open`、默认项目最近活跃 `selectedChannelId` 及上下文胶囊关闭态；提供 `open()` / `close()` / `toggle()` 与打开前自动关闭 `memberActivityStore`。
  2. 在 `web/src/stores/memberActivity.ts` 中反向联动：打开成员活动抽屉时自动关闭 `assistantDrawerStore`，保证右侧浮层严格互斥。
  3. 在 `web/src/services/keyboardShortcuts.ts`、`ShortcutsSettingsCard.vue` 与 `ShortcutsHelpDialog.vue` 注册 `toggle-assistant` 快捷键（核验默认键不与现有 13 组快捷键冲突）。
  4. 在 `web/src/App.vue` 顶栏 `AppMenu` 设置图标右侧新增「管家 / 助手」图标按钮（仅在普通项目工作区显示，默认项目与设置/连接/配对二级页隐藏，支持后台未读/流式生成轻提示点）；监听路由变化（切到默认项目或二级页自动收起，普通项目间切换保持打开）、目标 PC 切换（防串台收起）、`Esc` 与移动端 `useBackHandler` 返回栈优先关闭。
  5. 补齐 Store、快捷键冲突检测、显隐规则、互斥与切机重置的 Vitest 单测。
  6. 必跑检查：`pnpm --dir web run typecheck && pnpm --dir web run lint && pnpm --dir web run test`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`/Users/hui/Documents/SourceCodes/conflua`，基线 `develop @ a998e9ac`（严守 `web/**` 边界，未修改 `crates/**` / `src/`，未执行 `git commit`）。
- 实际变更与偏差：
  - 新增 `web/src/stores/assistantDrawer.ts`（并接入 `web/src/stores/remoteSession.ts` 的 `resetInstanceStores`）：维护 `open`、`selectedChannelId`、`contextAttachmentDismissedScope`；提供 `openDrawer(channelId?)`、`close()`、`toggle()`、`setSelectedChannel(channelId)`、`resolveDefaultChannelId()`（优先 `entryChannelId` 并在未加载活跃列表前兼容回退 `preferredChannel`）、`isContextDismissed(scopeKey)`、`dismissContextScope(scopeKey)`、`restoreContextScope()`、`reset()`；导出纯函数 `shouldShowAssistantButton` 与 `hasDirectAssistantActivity`。
  - 双向严格互斥：`assistantDrawer.openDrawer()` 自动调用 `useMemberActivityStore().close()`；`web/src/stores/memberActivity.ts` 的 `open()` 反向自动调用 `useAssistantDrawerStore().close()`。
  - 快捷键注册：`web/src/services/keyboardShortcuts.ts` 新增 `toggle-assistant`（`workspace` 组，默认 `Mod+Shift+A` / `Ctrl + Shift + A` / `⌘⇧A`，无冲突），`ShortcutsSettingsCard.vue` 与 `ShortcutsHelpDialog.vue` 动态读取 `PC_SHORTCUTS` 无需硬编码修改。
  - 顶栏入口与生命周期：`web/src/App.vue` 在 `.app-header` 最右侧 `AppMenu` 设置图标右侧新增 `bot` 图标按钮（含 `AppTooltip` 快捷键提示、`aria-expanded`、`aria-keyshortcuts` 与未读/流式 `--new-message` 轻提示点）；精确显隐于 `canRunWorkspaceSession && isWorkspaceRouteName(route.name) && !isCurrentRoomDirect`；普通项目间切换保持打开不断流并在作用域变化时自动恢复上下文胶囊；切到内置默认项目或二级页自动 `close()`；`activePeerId` 变化自动 `reset()`；支持桌面 `Esc`（避让 dialog / defaultPrevented）与移动端 `useBackHandler` LIFO 返回栈。
  - 双语与测试：补齐 `web/src/i18n/{zh-CN,en}.ts` 的 `shortcuts.actions.toggleAssistant` 与 `assistant.*` 文案；新增 `web/tests/stores/assistantDrawer.test.ts` 并更新 `web/tests/services/keyboardShortcuts.test.ts`（14 组快捷键）与 `web/tests/stores/remoteSession.test.ts`（验证 `gate`/`peer` 切换重置）。
  - 偏差说明：无实质偏差；`ShortcutsSettingsCard.vue` 与 `ShortcutsHelpDialog.vue` 已通过 `PC_SHORTCUTS` 自动包含新快捷键，故未产生多余改动。
- 检查结果（`cd web && corepack pnpm`）：
  - `typecheck` (`vue-tsc --build`)：PASS
  - `lint` (`eslint .`)：PASS
  - `format` (`prettier --check .`)：PASS
  - 定向 `--silent=false` 零警告检查（`assistantDrawer` / `remoteSession` / `memberActivity` / `keyboardShortcuts` / `ShortcutsHelpDialog` / `ShortcutsSettingsCard` / `i18n`）：`7 passed (7)`，`30 passed (30)`，`0` `[Vue warn]`
  - 全量 `test`：`242 passed (242)`，`1593 passed (1593)`，`0` `[Vue warn]`
  - `git diff --check -- web/`：PASS
- 风险与阻塞：无。
