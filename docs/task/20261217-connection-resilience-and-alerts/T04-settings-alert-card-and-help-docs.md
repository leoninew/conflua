# Task / 子任务 T04：settings-alert-card-and-help-docs

最后修改时间: 2026-12-17 16:14:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261217-connection-resilience-and-alerts.md`、`docs/plan/20261217-connection-resilience-and-alerts.md`（`rev1`，频道任务 `UX2-T04` / `0SJ9ABVK000KZ`）
- 直接前置：`T01`（已审查接受）。
- 可写文件范围：
  - `web/src/domains/settings/AlertSettingsCard.vue`（新增）
  - `web/src/domains/settings/settingsNavigation.ts`
  - `web/src/domains/settings/SettingsPage.vue`
  - `web/src/domains/remote/ClientSettingsPage.vue`
  - `web/tests/domains/settings/AlertSettingsCard.test.ts`（新增）
  - `web/tests/domains/settings/settingsNavigation.test.ts`
  - `web/tests/domains/settings/SettingsPage.test.ts`
  - `help/content/reference/settings-updates.md`
  - `help/content/en/reference/settings-updates.md`
  - `help/content/collaboration/messages-terminal.md`
  - `help/content/en/collaboration/messages-terminal.md`
  - `docs/task/20261217-connection-resilience-and-alerts/T04-settings-alert-card-and-help-docs.md`

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev1`；频道任务 `UX2-T04`（`0SJ9ABVK000KZ`）；分配编号 `UX2-D04`；执行者 `前端开发-3`（`0SJ8Y234802Z9`）。
- 接收记录：已于 `2026-12-17 16:20` 由 `前端开发-3`（`0SJ8Y234802Z9`，分配编号 `UX2-D04`）依据频道 `0SJ7226KM03SQ` 消息 `#45` 接收并置频道任务 `UX2-T04`（`0SJ9ABVK000KZ`）为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部编码、双端集成、帮助文档同步与单元验证，无阻塞；频道任务 `UX2-T04`（`0SJ9ABVK000KZ`）保持 `in_progress` 待验收。
- 交付：
  - 新增 `web/src/domains/settings/AlertSettingsCard.vue`：基于 `SettingsCard.vue`（默认 `section-id="settings-alerts"`）提供「失焦系统通知」开关（点击时若权限为 `default` 则 `await requestNotificationPermission()`，仅 `granted` 保存 `true`，被拒保持 `false` 并展示 `alerts.permissionDeniedHint`，不支持环境禁用并展示 `alerts.permissionUnsupportedHint`）、「消息到达轻提示音」开关（开启调用 `unlockAlertAudio()` + `setSound(true)`）及「试听」按钮（`unlockAlertAudio()` + `playAlertChime()`）、以及受 `desktopEnabled || sound` 激活的触发范围二选一（`mentions` / `all`）。
  - 更新 `web/src/domains/settings/settingsNavigation.ts`：`GENERAL_MAP` 新增 `"#settings-alerts": { sectionId: "alerts", elementId: "settings-alerts" }`。
  - 更新 `web/src/domains/settings/SettingsPage.vue`：`general` 导航在 `auto-read` 后新增 `{ id: "alerts", label: "alerts.navLabel", icon: "bell" }`，并在 `<AutoReadSettingsCard>` 下方挂载 `<AlertSettingsCard section-id="settings-alerts" />`。
  - 更新 `web/src/domains/remote/ClientSettingsPage.vue`：在 `<AutoReadSettingsCard>` 下方挂载 `<AlertSettingsCard section-id="settings-alerts" />`，并支持 `#settings-alerts` 锚点聚焦与滚动定位。
  - 新增/更新测试：`web/tests/domains/settings/AlertSettingsCard.test.ts`、`web/tests/domains/settings/settingsNavigation.test.ts`、`web/tests/domains/settings/SettingsPage.test.ts`。
  - 同步中英文帮助文档：`help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`、`help/content/collaboration/messages-terminal.md`、`help/content/en/collaboration/messages-terminal.md`。
- 版本和证据：基线 `db4ee9bb` + `UX1` + `UX2-T01` 工作区之上完成上述 12 个边界内文件（未改动 `web/src/i18n/*`、`AppIcon.vue`、`App.vue`、`RoomPage.vue` 及 `T01`/`T02`/`T03` 文件）。
- 检查和验收：
  - `pnpm --dir web exec vitest run tests/domains/settings/AlertSettingsCard.test.ts tests/domains/settings/settingsNavigation.test.ts tests/domains/settings/SettingsPage.test.ts tests/domains/settings/ShortcutsSettingsCard.test.ts --reporter=default --silent=false --no-color`：4 文件 16 用例全部通过，无警告；
  - `pnpm --dir web typecheck`：通过（0 errors）；
  - `pnpm --dir web exec eslint`（UX2-T04 全部 7 个前端/测试文件）：0 errors, 0 warnings；
  - `pnpm --dir web exec prettier --check`（UX2-T04 全部 7 个前端/测试文件）与 `git diff --check`（含 4 篇帮助文档）：均通过。
- 风险与未完成项：无阻塞风险；待 `UX2-T05` 统筹全量门禁与审查验收。
