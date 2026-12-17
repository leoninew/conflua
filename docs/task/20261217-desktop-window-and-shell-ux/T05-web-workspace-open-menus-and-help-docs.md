# Task / 任务：T05-web-workspace-open-menus-and-help-docs

最后修改时间: 2026-12-17 16:40:00

## Task status / 任务状态

Todo

## Links / 关联文档

- Plan: [20261217-desktop-window-and-shell-ux.md](../../plan/20261217-desktop-window-and-shell-ux.md)
- Depends on: [T03-web-ui-zoom-desktop-bridge-and-i18n.md](./T03-web-ui-zoom-desktop-bridge-and-i18n.md)

## Goal / 目标

在项目标签菜单、项目总览行菜单与频道侧栏菜单中仅针对本机桌面壳环境克制接入「在文件管理器中打开」与「在终端中打开」入口（严格通过 `roomId` / `channelId` 调用白名单 Bridge，控制远程设备或纯浏览器/移动端绝不展示），并同步更新中英文帮助文档。

## Scope and boundaries / 范围与边界

- **仅允许修改以下文件**：
  - `web/src/domains/room/RoomSwitcher.vue`
  - `web/src/domains/room/RoomOverviewDialog.vue`
  - `web/src/domains/room/RoomOverviewItem.vue`
  - `web/src/domains/channel/ChannelBar.vue`
  - `web/tests/domains/room/RoomOverviewDialog.test.ts`
  - `web/tests/domains/channel/ChannelBar.test.ts`
  - `help/content/reference/settings-updates.md`
  - `help/content/en/reference/settings-updates.md`
  - `help/content/collaboration/projects-channels.md`
  - `help/content/en/collaboration/projects-channels.md`
  - 本任务单（回填交付证据）
- **禁止修改**：`src/`、`mobile/`、`web/src/i18n/*`、`web/src/services/*`、`web/src/App.vue`、`web/src/domains/settings/*`、`web/src/domains/room/RoomPage.vue`；禁止运行全局 `format:write` 或 `git commit`/`git push`。

## Implementation details / 实施要求

1. **严格显示守卫**：
   - 使用 `T03` 导出的 `canOpenLocalDesktopWorkspace`（即 `isDesktopShell() && !activePeer.value`）；仅在为真且非移动视口时展示目录打开菜单项。
   - **项目入口**（`RoomSwitcher.vue` 顶栏项目 `...` 下拉菜单 + `RoomOverviewItem.vue` 项目总览行 `...` 下拉菜单）：
     - 仅当 `canOpenLocalDesktopWorkspace && Boolean(room.workspacePath)` 时展示两项：
       - `<AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}` → `openWorkspaceInExplorer(room.id)`
       - `<AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}` → `openWorkspaceInTerminal(room.id)`
     - （`RoomOverviewItem` 可直接通过 emit 冒泡给 `RoomOverviewDialog`/`RoomSwitcher` 处理，或在本地统一封装调用与错误 Toast，确保点击后合理收起或保留焦点并反馈失败原因）。
   - **频道入口**（`ChannelBar.vue` 频道 `...` 下拉菜单，覆盖 `default`/`custom`/`archived`）：
     - 仅当 `canOpenLocalDesktopWorkspace` 且存在有效路径时（如 `Boolean(item.value.channel.workingPath)` 或通过 `roomId` 打开对应频道工作目录）展示两项：
       - `<AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}` → `openWorkspaceInExplorer(props.roomId, item.value.channel.id)`
       - `<AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}` → `openWorkspaceInTerminal(props.roomId, item.value.channel.id)`
     - 失败结果按 `result.status` / `result.code` 映射清晰 Toast 提示：
       - `"missing_path"` / `"not_found"` → `toasts.error({ key: "desktopShell.openPathMissing" })`
       - `"unsupported"` 且 `code === "terminal_unavailable"` → `toasts.error({ key: "desktopShell.openTerminalUnavailable" })`
       - 其他非 `"ok"` → `toasts.error({ key: "desktopShell.openFailed" })`
2. **中英文帮助文档同步**：
   - `help/content/reference/settings-updates.md` & `help/content/en/reference/settings-updates.md`：补充桌面端界面缩放（`Ctrl/Cmd + +/-/0` 与外观设置 85%–130% 档位）、桌面窗口行为设置（窗口位置/最大化记忆、单实例唤起、托盘常驻与关闭行为三选一）。
   - `help/content/collaboration/projects-channels.md` & `help/content/en/collaboration/projects-channels.md`：补充桌面端在项目菜单与频道菜单中「在文件管理器中打开 / 在终端中打开」说明（注明仅限本机桌面壳、连接远程设备时不显示）。

## Acceptance criteria / 验收标准

- 桌面本机环境下项目菜单、项目总览与频道菜单均展示两个目录打开入口，点击仅传递 `roomId`/`channelId`（不传原始路径），失败时弹对应 Toast。
- 纯浏览器、移动端、以及桌面端连接远程 PC（`activePeer` 非空）时完全不渲染这两个菜单项。
- 4 篇中英文帮助文档更新准确、简洁、符合项目文档风格。
- 对应单测、`typecheck`、文件范围 `eslint`/`prettier --check`、`git diff --check` 全部通过。

## Delivery log / 交付记录

- **接收与状态**：已于 `2026-12-17 16:40` 由 `前端开发-3`（`0SJ8Y234802Z9`，分配编号 `UX3-D05`）依据频道 `0SJ7226KM03SQ` 消息 `#56` 接收，频道任务 `0SJ9F2P7400KZ` 已置为并保持 `in_progress` 待验收。
- **交付范围（严格限定在 T05 边界内）**：
  - `web/src/domains/room/RoomSwitcher.vue`：顶栏项目 `...` 菜单在 `canOpenLocalDesktopWorkspace && !mobile && Boolean(room.workspacePath)` 时展示「在文件管理器中打开」（`folder-open`）与「在终端中打开」（`terminal`），仅传 `room.id` 调用 `openWorkspaceInExplorer` / `openWorkspaceInTerminal`；透传 `:can-open-workspace="canOpenLocalWorkspace"` 至 `RoomOverviewDialog` 并处理 `@open-explorer` / `@open-terminal`；按 `missing_path`/`not_found` → `desktopShell.openPathMissing`、`unsupported` + `terminal_unavailable` → `desktopShell.openTerminalUnavailable`、其他异常/非 `ok` → `desktopShell.openFailed` 弹 Toast。
  - `web/src/domains/room/RoomOverviewItem.vue` & `web/src/domains/room/RoomOverviewDialog.vue`：项目总览行 `...` 菜单同步接入两个目录打开入口并通过 `openExplorer` / `openTerminal` 冒泡给 `RoomSwitcher.vue`（点击后收起总览弹窗并执行打开与错误反馈）。
  - `web/src/domains/channel/ChannelBar.vue`：在 `default`、`custom`、`archived` 三类频道 `...` 菜单中仅当 `canOpenLocalDesktopWorkspace && !mobile && Boolean(effectiveRoomId) && Boolean(channel.workingPath?.trim())` 时渲染「在文件管理器中打开」与「在终端中打开」，仅传 `(roomId, channel.id)` 调用 Bridge 并映射同等 Toast 失败提示。
  - 单测：`web/tests/domains/room/RoomOverviewDialog.test.ts`、`web/tests/domains/channel/ChannelBar.test.ts`。
  - 帮助文档：`help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`、`help/content/collaboration/projects-channels.md`、`help/content/en/collaboration/projects-channels.md`。
- **校验结果**：
  - `pnpm --dir web exec vitest run tests/domains/room/RoomOverviewDialog.test.ts tests/domains/channel/ChannelBar.test.ts --reporter=default --silent=false --no-color`：2 文件 9 用例全部通过，无警告；
  - `pnpm --dir web typecheck`：通过（0 errors）；
  - `pnpm --dir web exec eslint`（T05 全部 6 个前端/测试文件）：0 errors, 0 warnings；
  - `pnpm --dir web exec prettier --check`（T05 全部 6 个前端/测试文件）与 `git diff --check`（含 4 篇帮助文档）：均通过。
