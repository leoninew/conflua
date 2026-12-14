# Task / 子任务 T02：frontend-directory-picker-ui

最后修改时间: 2026-12-11 08:35:00

## Review status / 审查状态

Accepted（随总计划 `r1` 同步接受，授权来源：频道 `0SG83BQCW03MX` `seq:4`）。

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 总意图：`docs/intent/20261211-remote-directory-picker.md`
  - 总计划：`docs/plan/20261211-remote-directory-picker.md`（方案修订 `r1`，任务 ID `T02`，频道任务 `T3` / `0SG857A3R02KS`）
- **交付与验收**：
  - 实现前端宿主机目录浏览 API 封装、跨端内嵌目录选择器（窄屏 `AppSheet` / 宽屏 `AppDialog`）、`RoomSetupDialog.vue` 集成与项目名自动预填、中英文 i18n 文案及前端单测；对应意图验收标准 **A02–A06**。
- **工作范围与直接依赖**：
  - 直接前置依赖：无（按总计划冻结的 `GET /api/filesystem/directories` 契约与 T01 并行实施）。
  - **可写范围（仅限前端 `web/` 目录）**：
    - 新增：`web/src/services/filesystemApi.ts`
    - 新增：`web/src/domains/room/directoryPicker.ts`
    - 新增：`web/src/domains/room/DirectoryPickerDialog.vue`
    - 修改：`web/src/domains/room/RoomSetupDialog.vue`
    - 修改：`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 新增测试：`web/tests/services/filesystemApi.test.ts`、`web/tests/domains/room/directoryPicker.test.ts`、`web/tests/domains/room/DirectoryPickerDialog.test.ts`、`web/tests/domains/room/RoomSetupDialog.test.ts`
    - 仅更新本任务文档的「接收记录」与「进展与交付」章节。
  - **禁止修改**：`src/`、`tests/`、`gate/`、`mobile/`、`web/src/domains/settings/AgentSettingsCard.vue`，以及工作区已有未提交文件 **`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/useComposerFocus.ts`、`web/tests/domains/room/useComposerFocus.test.ts`**。
- **技术方案与检查**：
  - 严格对齐总计划冻结的 `GET /api/filesystem/directories` 参数（`path`、`include_hidden`、`limit`）与 camelCase 响应结构（`currentPath`、`parentPath`、`homePath`、`roots`、`entries`、`truncated`、`fallbackFrom`）以及错误码（`directory_permission_denied`、`directory_path_unsupported`、`directory_unreadable`）。
  - `RoomSetupDialog.vue` 始终展示「浏览」按钮：桌面连本机（`canPickDirectory` 为 `true`）保持调用 `roomPicker.browse()` 原生对话框；其余场景（移动端、纯 Web、桌面控远端 Peer）打开 `DirectoryPickerDialog`。
  - 移动端（`<= 720px`）用 `AppSheet`、宽屏用 `AppDialog` 承载，复用内置 `useBackHandler` 返回键拦截，不误关外层 `RoomSetupDialog`；监听 `onRemoteInstanceChange` 与 `getRemoteSessionGeneration()`，切远端主机时中止请求并关闭选择器。
  - 新建项目且名称为空时，选定目录自动预填目录末级名称（根目录不预填、用户已有输入或编辑项目时不覆盖）。
  - 完成后必跑检查（在 `web/` 下）：
    - `corepack pnpm run typecheck`
    - `corepack pnpm run lint`
    - `corepack pnpm run format`
    - `corepack pnpm run test`

## Handoff and reception / 交接与接收

- **分配与授权**：频道 `0SG83BQCW03MX` 任务 `T3`（`0SG857A3R02KS`），分配编号 `A02-20261211-T02`，执行者 `开发2`（`0SG84ZX5C02RF`），授权依据 `seq:4`。
- **工作区、基线和前置版本**：`D:/SourceCodes/mywork/conflua`，基线 `develop@68c2141`（**务必避开**工作区未提交的 `web/src/domains/room/RoomPage.vue`、`web/src/domains/room/useComposerFocus.ts`、`web/tests/domains/room/useComposerFocus.test.ts`），无前置产物依赖。
- **回报位置与渠道**：先在本文件「接收记录」与「进展与交付」记录，再在频道 `0SG83BQCW03MX` 通过 `message_publish` 定向 `@产品`（`0SG83E1QR02CH`）汇报，并维护本人名下频道任务 `T3` 状态（开工设 `in_progress`，遇阻设 `blocked`）。
- **接收记录**：2026-12-11 08:26 由 `开发2`（`0SG84ZX5C02RF`）接收分配 `A02-20261211-T02`（频道 `0SG83BQCW03MX` 任务 `T3` / `0SG857A3R02KS`，已置 `in_progress`）。核对工作区 `D:/SourceCodes/mywork/conflua` 当前分支 `develop@62c56cf`（已包含 `68c2141` 及后续移动端聚焦修复提交 `62c56cf`，`web/` 当前工作树干净），将严格限定在 `web/` 授权范围与本任务文档内按冻结契约实施。

## Progress and submission / 进展与交付

- **进展与阻塞**：已完成 T02 全部前端实现与单元测试，无阻塞，等待主责（T03）审查 diff 并进行全量合流验证。
- **交付**：
  - 新增 [`web/src/services/filesystemApi.ts`](../../../web/src/services/filesystemApi.ts)：封装 `GET /api/filesystem/directories`（Query：`path`、`include_hidden`、`limit`，支持 `AbortSignal` 与既有 `apiClient` 的 LAN / Gate / Desktop Peer Proxy 路由及 `sessionGeneration` 隔离），对 camelCase 响应体做严格契约校验（不匹配抛 `ApiClientError("...", "contract_mismatch")`）。
  - 新增 [`web/src/domains/room/directoryPicker.ts`](../../../web/src/domains/room/directoryPicker.ts)：实现 `parseDirectoryBreadcrumbs`、`deriveProjectNameFromPath`、`normalizeDirectoryCompareKey`、`extractParentDirectoryPath`、`deriveQuickParentPaths`、`formatDirectoryChipLabel`、`filterDirectoryEntries`，以及 `useDirectoryPicker`、`useDirectoryPickerViewport`、`useRoomWorkspaceDirectoryPicker` 组合式状态控制器。
  - 新增 [`web/src/domains/room/DirectoryPickerDialog.vue`](../../../web/src/domains/room/DirectoryPickerDialog.vue)：窄屏（`<= 720px`）用 `AppSheet`、宽屏用 `AppDialog`，天然复用内置 `useBackHandler` 返回键栈并处理嵌套浮层 `z-index`（54/55）避免被外层弹窗遮挡；提供主目录/多盘符/常用项目父目录快捷芯片、返回上级、自动滚至末段的可滚动面包屑、刷新、当前目录搜索过滤、隐藏目录勾选、回退/截断轻提示、已关联项目与隐藏目录徽标、加载/失败重试态及底部当前路径确认栏；订阅 `onRemoteInstanceChange` 并校验 `getRemoteSessionGeneration()`，切远端实例时中止在途请求、丢弃过时响应并自动关闭。
  - 修改 [`web/src/domains/room/RoomSetupDialog.vue`](../../../web/src/domains/room/RoomSetupDialog.vue)：工作目录右侧始终显示「浏览」按钮；桌面连本机（`canPickDirectory` 为 `true`）保持调用 `pickDesktopDirectory` 原生目录选择器，移动端、纯 Web 及桌面控远端 Peer 打开 `DirectoryPickerDialog`；从 `useRoomsStore()` 推导 `quickPaths` 与 `occupiedPaths`（编辑时排除自身 `props.room.id`）；任意来源选定非根目录后，新建项目且项目名称为空时自动预填末级目录名（上限 80 字符，不覆盖已有输入或编辑模式名称）。
  - 修改 [`web/src/i18n/zh-CN.ts`](../../../web/src/i18n/zh-CN.ts)、[`web/src/i18n/en.ts`](../../../web/src/i18n/en.ts)：补齐 `directoryPicker.*` 全部中英文文案与 `errors.directory_permission_denied`、`errors.directory_path_unsupported`、`errors.directory_unreadable` 错误翻译。
  - 新增单元测试：[`web/tests/services/filesystemApi.test.ts`](../../../web/tests/services/filesystemApi.test.ts)、[`web/tests/domains/room/directoryPicker.test.ts`](../../../web/tests/domains/room/directoryPicker.test.ts)、[`web/tests/domains/room/DirectoryPickerDialog.test.ts`](../../../web/tests/domains/room/DirectoryPickerDialog.test.ts)、[`web/tests/domains/room/RoomSetupDialog.test.ts`](../../../web/tests/domains/room/RoomSetupDialog.test.ts)。
- **版本和证据**：工作区 `D:/SourceCodes/mywork/conflua`（`develop@62c56cf` 之上未提交增量），仅改动上述 `web/` 授权范围文件与本任务文档；未触碰 `src/`、`tests/`、`gate/`、`mobile/`、`AgentSettingsCard.vue` 及任何避让文件；`git diff --check -- web/ docs/task/20261211-remote-directory-picker/T02-frontend-directory-picker-ui.md` 通过。
- **检查和验收**：在 `web/` 下实跑全部必跑项均通过（0 报错、0 警告）：
  - `corepack pnpm run typecheck`（`vue-tsc --build`）：通过
  - `corepack pnpm run lint`（`eslint .`）：通过
  - `corepack pnpm run format`（`prettier --check .`）：通过
  - `corepack pnpm run test`（`vitest run`）：104 个测试文件、758 条用例全部通过；专项详细日志模式（`vitest run --reporter=default --silent=false --no-color` 覆盖 4 个新增测试文件及 `tests/i18n.test.ts`，共 29 条用例）零警告通过。
- **风险与未完成项**：前端单测按仓库现有 Vitest Node 环境约定验证 API、纯函数、组合式状态机、响应式视口切换、`useBackHandler` 返回栈与 `i18n` 一致性；完整前后端联调、真机/浏览器视觉交互验收与 `pnpm build` 归属 T03 联调审查阶段执行。
