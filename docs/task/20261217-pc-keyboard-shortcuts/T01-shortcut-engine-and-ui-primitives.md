# Task / 子任务 T01：shortcut-engine-and-ui-primitives

最后修改时间: 2026-12-17 15:18:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-pc-keyboard-shortcuts.md`、`docs/plan/20261217-pc-keyboard-shortcuts.md`（任务 ID：`T01`，频道任务 `T1` / `0SJ8Q8QDC01A6`，方案修订：`rev2`）
- 交付与验收：
  - 在 `web/src/services/cacheKeys.ts` 新增客户端存储键 `"keyboard-shortcuts"`；
  - 实现统一的 PC 快捷键注册表、客户端本地覆盖存储（支持自定义修改、取消/禁用 `null`、单项重置、恢复全部默认、冲突检测与替换、录制态暂停锁与按键校验）及全局分发引擎 `web/src/services/keyboardShortcuts.ts`；
  - 扩展 `AppIcon.vue`（补充 `keyboard`、`layout-grid`）与 `AppTooltip.vue`（支持可选 `shortcut` 轻量键帽提示，快捷键被取消时自动隐藏）；
  - 新增 `ShortcutsHelpDialog.vue` 极简分组速查弹窗（实时反映当前生效/已取消键位，底部提供跳转设置 `#settings-shortcuts` 的轻量链接）；
  - 在 `App.vue` 挂载应用级快捷键（`open-settings`、`show-shortcuts`）及 `<ShortcutsHelpDialog>`，在 `AppMenu.vue` & `appMenuPolicy.ts` 中增加「快捷键」菜单项并在桌面菜单项右侧实时展示弱化灰字快捷键；
  - 一次性冻结并补齐 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts` 的全部快捷键与设置管理文案（供 `T02`/`T03`/`T04` 直接复用，避免并行改写 i18n 冲突）；
  - 补齐对应 Vitest 单元测试；
  - 验收覆盖：`A01`、`A05`（设置快捷键）、`A06`（基础 Tooltip、菜单灰字提示与速查弹窗）、`A07`（底层存储/校验/冲突能力）、`A08`（基础部分）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（基线 `c3ff8022`）。
  - **可写文件范围（仅限 `web/`，与 `T02`/`T03`/`T04` 严格隔离）**：
    - `web/src/services/cacheKeys.ts`
    - `web/src/services/keyboardShortcuts.ts`（新增）
    - `web/src/components/AppIcon.vue`
    - `web/src/components/AppTooltip.vue`
    - `web/src/components/ShortcutsHelpDialog.vue`（新增）
    - `web/src/components/AppMenu.vue`
    - `web/src/components/appMenuPolicy.ts`
    - `web/src/App.vue`
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/tests/services/cacheKeys.test.ts`
    - `web/tests/services/keyboardShortcuts.test.ts`（新增）
    - `web/tests/components/AppTooltip.test.ts`（新增）
    - `web/tests/components/ShortcutsHelpDialog.test.ts`（新增）
    - `web/tests/components/appMenuPolicy.test.ts`
  - **共享约束**：禁止改动 `web/src/domains/room/`、`web/src/domains/remote/`、`web/src/domains/channel/`、`web/src/domains/settings/`、`src/`、`mobile/`、`help/`；不得破坏 `AppTooltip` 无 `shortcut` 时的现有行为与移动端菜单策略；遵循既有语义 CSS Token 与 Reka UI 规范。
- 技术方案与检查：
  1. **存储与引擎（`cacheKeys.ts` + `keyboardShortcuts.ts`）**：
     - `ClientResource` 新增 `"keyboard-shortcuts"`；
     - 冻结 13 个 `ShortcutId` 与默认键位表 `PC_SHORTCUTS`（严格对齐总计划 `rev2` §1–§2）；
     - 响应式 `overrides` 读写 `clientCacheKey("keyboard-shortcuts")`（读盘严格校验，丢弃非法条目）；导出 `getDefaultShortcutBinding`、`getEffectiveShortcutBinding`、`isShortcutCustomized`、`hasAnyShortcutOverrides`、`findShortcutConflict`、`setShortcutBinding`、`clearShortcutBinding`、`resetShortcutBinding`、`resetAllShortcuts`；
     - 导出录制态控制 `setShortcutRecording` / `isShortcutRecording` 与按键捕获校验 `captureShortcutFromEvent`（过滤纯修饰键、不支持主键、缺少主修饰键、浏览器核心保留键）；
     - 导出格式化 `formatShortcutComboKeys`、`formatShortcutComboText`、`formatShortcutKeys`（已取消返回 `[]`）、`formatShortcutText`（已取消返回 `""`）、`formatAriaKeyshortcuts`（已取消返回 `undefined`）；
     - 全局单例 `window.keydown` 分发器：在录制态、IME 组合态、`repeat`、移动端/Android 壳、非自开关模态弹窗下拦截不触发；每次分发动态读取 `getEffectiveShortcutBinding(id)`（已取消项自动跳过）。
  2. **UI 原语与速查弹窗**：
     - `AppIcon.vue`：引入 `@lucide/vue` 的 `Keyboard`（`"keyboard"`）与 `LayoutGrid`（`"layout-grid"`）；
     - `AppTooltip.vue`：扩展 `shortcut?: string | readonly string[]`，空串/空数组时不渲染键帽；
     - `ShortcutsHelpDialog.vue`：基于 `AppDialog.vue` 分三组实时展示当前生效绑定（`null` 显示弱化「未设置」），底部保留输入框交互提示并提供「管理快捷键」链接按钮，点击关闭弹窗并跳转设置页 `#settings-shortcuts`。
  3. **应用级接入与全量 i18n（`App.vue` + `AppMenu.vue` + `appMenuPolicy.ts` + `zh-CN.ts` + `en.ts`）**：
     - `appMenuPolicy.ts` 新增 `showShortcutsItem: boolean`（PC `!isMobileClient` 可见）；
     - `AppMenu.vue` 在「设置」与新增「快捷键」项右侧响应式显示弱化灰字快捷键（已取消时自动不显示）；
     - `App.vue` 挂载 `<ShortcutsHelpDialog>` 及应用级 `show-shortcuts` / `open-settings`（工作区打开设置、设置页原路返回）快捷键；
     - 冻结并补齐中英文全量文案（含 `shortcuts.*`、`shortcuts.settings.*`、`navigation.openProjectSwitcher`），通过 `web/tests/i18n.test.ts`。
  4. **检查入口**：
     - `pnpm --dir web typecheck`
     - `pnpm --dir web lint`
     - `pnpm --dir web format`
     - `pnpm --dir web test`
     - `git diff --check`

## Handoff and reception / 交接与接收

- 分配与授权：已登记于权威总计划 `docs/plan/20261217-pc-keyboard-shortcuts.md`（`rev2`）；频道任务 `T1`（`0SJ8Q8QDC01A6`）；分配编号 `D01`；执行者 `前端开发-1`（`0SJ8TW59003CJ`，`antigravity`/`gemini-4-hydrogen`/`high`）；授权依据：频道 `0SJ7226KM03SQ` 消息 `#10`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `c3ff8022`），无前置依赖。
- 回报位置与渠道：执行者在本文件「接收记录」「进展与交付」写入记录后，于频道 `0SJ7226KM03SQ` 定向 `@产品` 回报并引用派发消息。
- 接收记录：`2026-12-17 15:07:30` `前端开发-1`（`0SJ8TW59003CJ`）已接收任务 `T01`（`T1` / `0SJ8Q8QDC01A6`，分配编号 `D01`），核对工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `c3ff8022`）一致，已将频道任务 `T1` 更新为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T01` 全部实现与全量前端门禁检查，无阻塞，等待主责审查验收（频道任务 `T1` 保持 `in_progress`）。
- 交付：
  - `web/src/services/cacheKeys.ts`：`ClientResource` 新增 `"keyboard-shortcuts"`（`conflua:client:keyboard-shortcuts`）。
  - `web/src/services/keyboardShortcuts.ts`（新增）：冻结 13 个 `ShortcutId` 与 `PC_SHORTCUTS` 默认表（严格对齐 `rev2` §1–§2）；实现客户端 `localStorage` 响应式覆盖存储（读盘白名单校验）、修改/取消 `null`/单项重置/恢复全部默认、冲突检测与 `replaceConflict` 替换、录制态暂停锁 `setShortcutRecording`/`isShortcutRecording`、按键捕获校验 `captureShortcutFromEvent`、Win/macOS 格式化与 `null` 空返回（`formatShortcutKeys`→`[]`、`formatShortcutText`→`""`、`formatAriaKeyshortcuts`→`undefined`）、`matchesShortcutEvent`（IME/`repeat`/`event.code`+`keyFallback`）、`hasBlockingModalOpen`、全局单例 `window.keydown` 分发器与 `useKeyboardShortcut`，以及 `provideShortcutsHelp`/`useOptionalShortcutsHelp` 控制器。
  - `web/src/components/AppIcon.vue`：引入并注册 `keyboard`（`Keyboard`）、`layout-grid`（`LayoutGrid`）、`ban`（`Ban`）。
  - `web/src/components/AppTooltip.vue`：扩展可选 `shortcut?: string | readonly string[]` 轻量 `<kbd>` 键帽，空串/空数组时不渲染键帽，保持现有无 `shortcut` 行为不变。
  - `web/src/components/ShortcutsHelpDialog.vue`（新增）：基于 `AppDialog` 按 `switch` / `chat` / `workspace` 三组实时展示当前生效键位（已取消项显示弱化「未设置」），底部附输入框交互提示与直达设置 `#settings-shortcuts`（本地 `preferences` / 远程浏览器 `client-settings`）链接按钮。
  - `web/src/components/appMenuPolicy.ts` & `web/src/components/AppMenu.vue`：新增 PC 端 `showShortcutsItem`、新增「快捷键」菜单项，并在「设置」与「快捷键」右侧弱化灰字实时展示当前快捷键（已取消时自动隐藏）。
  - `web/src/App.vue`：提供并挂载 `<ShortcutsHelpDialog>`，注册应用级 `show-shortcuts`（支持自关闭）与 `open-settings`（工作区打开设置、设置页原路调用 `leaveSecondaryPage()` 返回）。
  - `web/src/i18n/zh-CN.ts` & `web/src/i18n/en.ts`：一次性冻结并补齐 `navigation.openProjectSwitcher`、`shortcuts.*` 与 `shortcuts.settings.*` 全量中英文文案，可供 `T02`/`T03`/`T04` 直接复用。
  - 测试：`web/tests/services/cacheKeys.test.ts`、`web/tests/services/keyboardShortcuts.test.ts`（新增）、`web/tests/components/AppTooltip.test.ts`（新增）、`web/tests/components/ShortcutsHelpDialog.test.ts`（新增）、`web/tests/components/appMenuPolicy.test.ts`。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`，基于 `c3ff8022` 未提交工作区变更）；仅修改/新增上述 `T01` 授权范围内 `web/` 文件，未触及 `domains/`、`src/`、`mobile/`、`help/`。
- 检查和验收：
  - `pnpm --dir web typecheck`：通过（0 错误）
  - `pnpm --dir web lint`：通过（0 错误、0 警告）
  - `pnpm --dir web format`：通过（`All matched files use Prettier code style!`）
  - `pnpm --dir web test`：通过（136 个测试文件、956 条用例全部通过，含 `i18n.test.ts` 及全部 `T01` 新增/更新单测）
  - `git diff --check`：通过（无空白字符或冲突标记问题）
- 风险与未完成项：无遗留阻塞；`T02`/`T03`/`T04` 依赖的冻结契约与 i18n 文案已就绪，待主责审查后可进入阶段 2 并行实施。
