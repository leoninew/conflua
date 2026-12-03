# Task / 子任务 T02：web-path-picker-ui

最后修改时间: 2026-12-03 23:03:30

## Review status / 审查状态

Accepted。`架构` 已核对 `git diff` 并复验 `web/` 门禁（`typecheck`、`lint`、`format`、`vitest` 58 文件 435 项全通过）。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261203-webview-path-picker.md)、[总计划](../../plan/20261203-webview-path-picker.md)（T02，频道任务 `T3` / `0SDVYVDFM01Q4`）。
- 交付与验收：交付前端桌面端路径选择桥接服务、`RoomSetupDialog.vue` 与 `AgentSettingsCard.vue` 的点选接入、i18n 文案与前端单元测试，保证纯 Web 端维持现状，对应意图 A01–A04、A05。
- 工作范围与直接依赖：
  - 可写文件：`web/src/services/desktopPathPicker.ts`（及必要时与 `web/src/services/desktopExit.ts` 协调全局 `Window.pywebview` 类型定义）、`web/src/domains/room/RoomSetupDialog.vue`、`web/src/domains/settings/AgentSettingsCard.vue`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`、`web/tests/` 对应测试文件。
  - 禁止修改：`src/`、`tests/`、`migrations/`、频道创建/编辑弹窗及后端 API 服务层。
  - 直接依赖：无（按总计划冻结的 `window.pywebview.api.pick_directory(initialPath)` 与 `window.pywebview.api.pick_file(initialPath)` 契约并行实施）。
- 技术方案与检查：
  1. 在 `web/src/services/desktopPathPicker.ts` 实现：`isDesktopDirectoryPickerAvailable`、`isDesktopFilePickerAvailable`、`useDesktopPathPickerCapabilities`（支持 `pywebviewready` 事件自动刷新并清理监听）、`pickDesktopDirectory` 与 `pickDesktopFile`（严格校验返回对象结构）。
  2. 在 `RoomSetupDialog.vue` 的 `mode === 'room'` 工作目录字段右侧条件渲染「浏览」按钮（仅当 `canPickDirectory` 为真时显示）；点击时传入当前 `workspacePath`，选中回填并清除校验错误，取消保留原值，异常展示错误提示；弹窗选择期间协同禁用按钮避免重复弹出。
  3. 在 `AgentSettingsCard.vue` 的 CLI 路径字段右侧条件渲染「浏览」按钮（仅当 `canPickFile` 为真时显示）；点击时传入当前 `agentPath`，选中后清除错误、更新输入框并立即触发 `commitPath()` 保存，取消保留原值；注意与输入框 `@blur="commitPath"` 协调，避免点击浏览按钮时出现意外竞态或误覆盖。
  4. 补充 `zh-CN.ts` 与 `en.ts` 文案，并在 `web/tests/` 补充 `desktopPathPicker` 服务单测、UI 交互/Web 端隐藏回归与 `i18n` 校验。
  5. 通过 `pnpm` 运行 `vue-tsc`、`eslint`、`prettier --check`、`vitest run` 与 `vite build`。

## Handoff and reception / 交接与接收

- 分配与授权：频道 `0SDV56DAW02FP` 依据用户消息 `seq:7` 派发给 `高级开发`（`0SDVYZZV800GJ`），分配编号 `A02-20261203-T02`，对应频道任务 `T3`（`0SDVYVDFM01Q4`）。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，`develop@1338840`，共享工作区（与 `T2` 修改范围隔离在 `web/` 与 `src/`/`tests/`）。
- 回报位置与渠道：写入本文件「Progress and submission」章节并调用 `message_publish` 在频道 `0SDV56DAW02FP` 定向 @ 架构（`0SDVVXQ6W00TQ`）回报。

## Progress and submission / 进展与交付

- 交付状态：已完成实施与自检，提交 `架构` 验收（分配编号 `A02-20261203-T02`，频道任务 `T3` / `0SDVYVDFM01Q4`）。
- 交付清单：
  1. [desktopExit.ts](../../../web/src/services/desktopExit.ts) 与 [desktopPathPicker.ts](../../../web/src/services/desktopPathPicker.ts)：
     - 通过全局 `interface PyWebViewApi` 合并协调 `window.pywebview?.api` 类型，新增 `PyWebViewPathApi`（`pick_directory` / `pick_file`）。
     - 实现 `isDesktopDirectoryPickerAvailable`、`isDesktopFilePickerAvailable`、`useDesktopPathPickerCapabilities`（支持 `pywebviewready` 监听、`onMounted` 同步及 `onScopeDispose` 清理）、`pickDesktopDirectory` 与 `pickDesktopFile`（保留 `this` 绑定并严格校验 `{ status: "selected" | "cancelled", path }` 响应）。
     - 抽取共享字段选择控制器 `useDesktopPathPickerField`，统一管理能力门控、并发忙碌锁、过期上下文/卸载防护、取消保持原值及在 `onSelected` 提交前释放忙碌状态。
  2. [RoomSetupDialog.vue](../../../web/src/domains/room/RoomSetupDialog.vue)：
     - 在 `mode === 'room'` 工作目录字段保留原 `#setup-path` `AppInput`（手输、粘贴、清空与校验），仅 `canPickDirectory` 为真时在右侧渲染「浏览」`AppButton`（`.setup-path-row.has-action`）。
     - 点击传入当前 `workspacePath`；选中后回填并清除 `errors.workspacePath`，取消保持原值，异常设置 `setup.browsePathFailed`；选择期间通过 `dialogBusy` 协同禁用输入框、浏览按钮、取消/关闭与提交按钮。
  3. [AgentSettingsCard.vue](../../../web/src/domains/settings/AgentSettingsCard.vue)：
     - 保留 CLI 路径 `AppInput`（手输、粘贴命令名或路径、清空、回车/失焦提交），仅 `canPickFile` 为真时在右侧渲染「浏览」`AppButton`（`.agent-path-row.has-action`）。
     - 浏览按钮绑定 `@mousedown.prevent` 防止点击时先触发输入框 `@change`/`@blur` 提交旧值或空值报错，并将 `pickingPath` 纳入 `controlsDisabled`；选中后清除 `pathError`、回填 `agentPath` 并立即调用 `commitPath()` 保存，取消保留原值，异常设置 `settings.browseAgentPathFailed`。
  4. [zh-CN.ts](../../../web/src/i18n/zh-CN.ts) 与 [en.ts](../../../web/src/i18n/en.ts)：
     - 补齐 `setup.browsePath`、`setup.browsePathLabel`、`setup.browsePathFailed` 及 `settings.browseAgentPath`、`settings.browseAgentPathLabel`、`settings.browseAgentPathFailed` 中英文文案。
  5. [desktopPathPicker.test.ts](../../../web/tests/services/desktopPathPicker.test.ts)：
     - 覆盖纯 Web 不可用降级、`pick_directory`/`pick_file` 桥接调用与严格响应校验、`pywebviewready` 能力更新与卸载清理、`useDesktopPathPickerField` 忙碌锁/提交前解锁/取消保留原值/错误与过期上下文防护。
- 验证结果（均在 `D:/SourceCodes/mywork/conflua/web` 执行且全部通过）：
  - `pnpm typecheck` (`vue-tsc --build`)：通过
  - `pnpm lint` (`eslint .`)：通过
  - `pnpm format` (`prettier --check .`)：通过
  - `pnpm test` (`vitest run`)：58 个测试文件、435 项测试全部通过（含 `tests/services/desktopPathPicker.test.ts` 5 项、`tests/i18n.test.ts` 4 项）
  - `pnpm build` (`vue-tsc --build && vite build --mode prod`)：构建成功（产物输出至 `web/dist/`）
