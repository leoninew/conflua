# Task / 子任务 T04：settings-shortcut-management

最后修改时间: 2026-12-17 15:21:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-pc-keyboard-shortcuts.md`、`docs/plan/20261217-pc-keyboard-shortcuts.md`（任务 ID：`T04`，频道任务 `T4` / `0SJ8QAFWR0259`，方案修订：`rev2`）
- 交付与验收：
  - 新增 `web/src/domains/settings/ShortcutsSettingsCard.vue`，按三组展示全部 PC 快捷键，提供完整的**修改（按键录制 + 校验 + 冲突检测与一键替换）**、**取消/禁用（清空为未设置）**、**单项重置**与**恢复全部默认**能力；
  - 在 `settingsNavigation.ts` 注册 `#settings-shortcuts` 锚点，并在 `SettingsPage.vue` 通用分组（`user-name` 与 `about` 之间，PC 视口可见）与 PC 远程连接 `ClientSettingsPage.vue` 挂载 `ShortcutsSettingsCard`；
  - 补齐对应 Vitest 单元测试（录制态锁、合法/非法按键校验、内部冲突检测与替换、取消禁用、单项与全部重置、锚点解析）；
  - 验收覆盖：`A07`、`A08`（设置域部分）。
- 工作范围与直接依赖：
  - **直接前置任务**：`T01`（已审查接受），复用其冻结的 `keyboardShortcuts.ts` 状态读写/校验/录制锁 API 及 `zh-CN.ts`/`en.ts` 文案。
  - **可写文件范围（与 `T02`、`T03` 严格零重叠）**：
    - `web/src/domains/settings/ShortcutsSettingsCard.vue`（新增）
    - `web/src/domains/settings/settingsNavigation.ts`
    - `web/src/domains/settings/SettingsPage.vue`
    - `web/src/domains/remote/ClientSettingsPage.vue`
    - `web/tests/domains/settings/ShortcutsSettingsCard.test.ts`（新增）
    - `web/tests/domains/settings/settingsNavigation.test.ts`（如有，更新；无则新增或合入测试）
  - **共享约束**：禁止修改 `T01`、`T02`、`T03` 负责的文件（不得改动 `App.vue`、`keyboardShortcuts.ts`、`RoomPage.vue`、`i18n/`）；遵循现有 `SettingsCard.vue` 与 `6px` 小圆角设计语言，不引入冗余嵌套边框；录制态卸载/失焦时必须可靠释放 `setShortcutRecording(false)`，绝不可永久锁死全局快捷键。
- 技术方案与检查：
  1. **`ShortcutsSettingsCard.vue`（基于 `SettingsCard.vue`）**：
     - 头部 `#actions` 槽放「恢复全部默认」次级按钮（`variant="secondary"`，`:disabled="!hasAnyShortcutOverrides()"`），点击调用 `resetAllShortcuts()` 并弹轻提示 Toast；
     - 正文按 `switch` / `chat` / `workspace` 三组渲染全部 13 个快捷键条目；每行包含：
       - 操作名称（带轻微「已自定义」/「已取消」语义态，克制不喧宾夺主）；
       - 可点击键帽/录制触发按钮：常规态展示当前 `<kbd>` 组合（`null` 时显示弱化「未设置」）；点击后进入该行录制态（调用 `setShortcutRecording(true)`，按钮获得焦点并显示「请按下组合键…」）；
       - 行内轻操作：录制/修改按钮、取消快捷键按钮（当前非 `null` 时可用，点击调 `clearShortcutBinding(id)`）、单项重置按钮（`isShortcutCustomized(id)` 为真时可用，点击调 `resetShortcutBinding(id)`）。
     - **录制态键盘处理**：
       - `event.preventDefault(); event.stopPropagation();`
       - 无修饰键 `Escape`：退出录制并清空当前行错误/冲突态；
       - 无修饰键 `Backspace` / `Delete`：执行 `clearShortcutBinding(id)` 并退出录制；
       - 调用 `captureShortcutFromEvent(event, isMac)`：
         - `modifier_only`：忽略继续等待主键；
         - `missing_modifier` / `reserved_browser` / `unsupported_key`：在当前行下方展示内联 `role="alert"` 校验错误，允许立即重按；
         - 合法组合键 → 调 `setShortcutBinding(id, combo)`：若返回 `conflictId`，在该行下方展示内联冲突提示（点名冲突操作）与「替换」/「取消」按钮；点击「替换」调 `setShortcutBinding(id, combo, { replaceConflict: true })` 并退出录制；无冲突直接生效退出录制；
       - 单项重置遇到默认键被另一项自定义键占用时，复复用同款行内冲突提示与「替换」确认；
       - `onBeforeUnmount` 与 `onDeactivated` 中无条件确保释放 `setShortcutRecording(false)`。
  2. **导航与页面集成（`settingsNavigation.ts`、`SettingsPage.vue`、`ClientSettingsPage.vue`）**：
     - `settingsNavigation.ts`：`GENERAL_MAP` 增加 `"#settings-shortcuts": { sectionId: "shortcuts", elementId: "settings-shortcuts" }`；
     - `SettingsPage.vue`：使用 `(max-width: 720px)` 响应式判断 PC 视口，仅在 PC（`!mobile`）向 `general` 分组 `navGroups` 与内容区加入 `shortcuts` 项与 `<ShortcutsSettingsCard section-id="settings-shortcuts" />`；
     - `ClientSettingsPage.vue`：在 PC 远程访问（`!mobile && !isAndroidShell()`）下挂载 `<ShortcutsSettingsCard section-id="settings-shortcuts" />`。
  3. **检查入口**：
     - `pnpm --dir web typecheck`
     - `pnpm --dir web lint`
     - `pnpm --dir web format`
     - `pnpm --dir web test`
     - `git diff --check`

## Handoff and reception / 交接与接收

- 分配与授权：已登记于权威总计划 `docs/plan/20261217-pc-keyboard-shortcuts.md`（`rev2`）；频道任务 `T4`（`0SJ8QAFWR0259`）；分配编号 `D04`；执行者 `前端开发-3`（`0SJ8Y234802Z9`，`antigravity`/`gemini-4-hydrogen`/`high`）；授权依据：频道 `0SJ7226KM03SQ` 消息 `#10`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基线 `c3ff8022` + 已审查接受的 `T01` 未提交工作区交付）。
- 回报位置与渠道：执行者在本文件「接收记录」「进展与交付」写入记录后，于频道 `0SJ7226KM03SQ` 定向 `@产品` 回报并引用派发消息。
- 接收记录：已于 `2026-12-17 15:23` 由 `前端开发-3`（`0SJ8Y234802Z9`，分配编号 `D04`）依据频道 `0SJ7226KM03SQ` 消息 `#18` 接收并置频道任务 `T4`（`0SJ8QAFWR0259`）为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部编码、双端集成与单元验证，无阻塞；频道任务 `T4`（`0SJ8QAFWR0259`）按规范保持 `in_progress` 待验收。
- 交付：
  - 新增 `web/src/domains/settings/ShortcutsSettingsCard.vue`：基于 `SettingsCard.vue` 按 `switch` / `chat` / `workspace` 三组展示 13 项 PC 快捷键；支持点击键帽或「修改」进入按键录制（调用 `setShortcutRecording(true)` 暂停全局分发）、`Escape` 取消、`Backspace`/`Delete` 直接停用、校验错误行内 `role="alert"` 反馈、冲突行内提示与「替换 / 取消」（含单项重置触发的冲突确认）、单项「停用」与「重置」、卡片头部「恢复全部默认」及 Toast 反馈；在 `Escape`、成功保存、失焦（`@blur` / `window.blur` / 外部 `pointerdown`）、`onBeforeUnmount` 与 `onDeactivated` 中确保释放 `setShortcutRecording(false)`。
  - 更新 `web/src/domains/settings/settingsNavigation.ts`：在 `GENERAL_MAP` 注册 `"#settings-shortcuts": { sectionId: "shortcuts", elementId: "settings-shortcuts" }`。
  - 更新 `web/src/domains/settings/SettingsPage.vue`：仅 PC 非 Android 视口（`!mobile && !isAndroidShell()`，监听 `(max-width: 720px)`）在 `general` 导航与内容区（`user-name` 与 `about` 之间）挂载 `shortcuts`（`label: "shortcuts.settings.navLabel"`, `icon: "keyboard"`）与 `<ShortcutsSettingsCard section-id="settings-shortcuts" />`。
  - 更新 `web/src/domains/remote/ClientSettingsPage.vue`：仅 PC 非 Android 视口挂载 `<ShortcutsSettingsCard section-id="settings-shortcuts" />`，并支持 `#settings-shortcuts` 锚点聚焦与滚动定位（含 `onMounted`、`onActivated` 与 `route.hash` 监听）。
  - 新增/更新测试：`web/tests/domains/settings/ShortcutsSettingsCard.test.ts`、`web/tests/domains/settings/settingsNavigation.test.ts`、`web/tests/domains/settings/SettingsPage.test.ts`。
- 版本和证据：基线 `c3ff8022` + `T01` 工作区交付之上新增/修改上述 8 个边界内文件（未改动 `web/src/i18n/*`、`web/src/services/keyboardShortcuts.ts`、`web/src/App.vue` 及 `T02`/`T03` 文件）。
- 检查和验收：
  - `pnpm --dir web exec prettier --check src/domains/settings/ShortcutsSettingsCard.vue src/domains/settings/settingsNavigation.ts src/domains/settings/SettingsPage.vue src/domains/remote/ClientSettingsPage.vue tests/domains/settings/ShortcutsSettingsCard.test.ts tests/domains/settings/settingsNavigation.test.ts tests/domains/settings/SettingsPage.test.ts`：通过；
  - `pnpm --dir web exec vitest run tests/domains/settings/ShortcutsSettingsCard.test.ts tests/domains/settings/settingsNavigation.test.ts tests/domains/settings/SettingsPage.test.ts --reporter=default --silent=false --no-color`：3 文件 11 用例全部通过，无警告；
  - `pnpm --dir web typecheck`：通过（0 errors）；
  - `pnpm --dir web exec eslint ...`（T04 全部 7 个前端/测试文件）：0 errors, 0 warnings；`pnpm --dir web lint`：0 errors（14 warnings 均来自并行 `T03` 文件 `tests/domains/room/roomWorkbenchShortcuts.test.ts`）；
  - `git diff --check -- <T04 改动文件>`：通过。
- 风险与未完成项：无阻塞风险；待 `T02`/`T03`/`T04` 合并后由 `T05` 统筹全量门禁与交互联调。
