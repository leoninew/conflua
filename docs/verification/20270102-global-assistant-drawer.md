# Verification / 验证：global-assistant-drawer

最后修改时间: 2027-01-02 02:50:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`develop @ a998e9ac`，对照 [意图文档](../intent/20270102-global-assistant-drawer.md)（`A01`–`A06`、`D01`–`D02`）与 [总计划](../plan/20270102-global-assistant-drawer.md)（Rev 1）对 `T01`–`T02` 全部 13 个修改文件与 6 个新增文件（`assistantDrawer.ts`、`assistantContextRef.ts`、`GlobalAssistantDrawer.vue` 及 3 份 Vitest 单测）完成两轮独立 diff 审查与全仓端到端质量门禁实测。
- **首轮打回与复验闭环**：
  1. **首轮发现并打回的 4 项实质缺陷**：
     - **#1（A02 互斥/活动抽屉作用域污染）**：`GlobalAssistantDrawer.handleOpenActivity` 直接调用 `memberActivityStore.setActiveScope({ roomId: "r-direct", channelId })` 再 `open(...)`，导致关闭直聊活动抽屉后 `activeScope` 永久停留在内置直聊项目、原普通项目的 `MemberActivityDrawer` 无法再次打开，且 `activityIsDifferentScope` 误判为同作用域。
     - **#2（A01 顶栏显隐精确性）**：`App.vue` 解析当前房间回退了 `roomsStore.preferredRoomId()` 且 `shouldShowAssistantButton` 未排除 `"room"`（`/`）重定向页和未解析房间状态，导致冷启动直达默认项目前按钮闪现、深链进入未缓存直聊频道时误判为普通项目。
     - **#3（A01 快捷键提示缺失）**：`App.vue:69` 向 `AppTooltip` 错传 `:shortcut-keys`（实际 prop 为 `:shortcut`），悬停顶栏按钮不渲染快捷键徽标。
     - **#4（A02 `Esc` 分层关闭串关）**：`handleAssistantEscape` 调用的 `hasBlockingModalOpen()` 排除了 `.model-popover` 且未检测打开中的 `[role="menu"][data-state="open"]`，在抽屉内打开模型 Popover 或对话下拉菜单时按 `Esc` 会连同整个抽屉一并关闭。
  2. **定向修复复验（4 项全部闭环）**：
     - **修复 #1**：[web/src/stores/memberActivity.ts](../../web/src/stores/memberActivity.ts) 新增独立跨作用域目标 `overrideTarget` 与 `openCrossScope(next)`（不修改 `activeScope`、互斥关闭 `assistantDrawerStore`，在 `open` / `close` / `reset` 中清空，并在 `closeForMember` / `interruptTarget` 同步维护），[GlobalAssistantDrawer.vue](../../web/src/domains/direct/GlobalAssistantDrawer.vue) 改调 `memberActivityStore.openCrossScope(...)`；[assistantDrawer.test.ts](../../web/tests/stores/assistantDrawer.test.ts) 补齐回归单测验证关闭后普通项目活动抽屉恢复与 `activeScope.roomId !== target.roomId`。
     - **修复 #2**：[web/src/App.vue](../../web/src/App.vue) 仅按 `currentRouteRoomId()` 解析当前房间（移除 `preferredRoomId()` 回退）；[web/src/stores/assistantDrawer.ts](../../web/src/stores/assistantDrawer.ts) 更新 `shouldShowAssistantButton` 排除 `routeName === "room"` 并要求 `hasResolvedRoom && !isCurrentRoomDirect`，新增 `shouldCloseAssistantDrawer` 配合 `assistantDrawerKeepAliveVisible` 仅在明确离开工作区或已解析为直聊房间时自动收起（普通项目间切换过渡不断流）。
     - **修复 #3**：[web/src/App.vue](../../web/src/App.vue) 已修正为 `:shortcut="assistantShortcutKeys"`，与 [AppTooltip.vue](../../web/src/components/AppTooltip.vue) 契约一致。
     - **修复 #4**：[web/src/stores/assistantDrawer.ts](../../web/src/stores/assistantDrawer.ts) 新增 `hasOpenAssistantOverlay` 检测 `[role="dialog"][data-state="open"], [role="menu"][data-state="open"]` 并接入 `App.vue` 的 `handleAssistantEscape`，首次 `Esc` 仅关闭子浮层/菜单，再次 `Esc` 才关闭抽屉；`assistantDrawer.test.ts` 补齐单测。
- **各子任务集成与范围边界核对**：
  - **T01**（[T01 任务文档](../task/20270102-global-assistant-drawer/T01-header-entry-store-shortcuts-and-mutex.md)）：`assistantDrawer` Store、双向 `MemberActivityDrawer` 互斥、`toggle-assistant`（`Mod+Shift+A`）注册（自动纳入设置页与帮助弹窗、无冲突）、`App.vue` 顶栏设置右侧图标与未读/生成轻提示点、焦点恢复及 `resetInstanceStores` 切机复位均核验通过。
  - **T02**（[T02 任务文档](../task/20270102-global-assistant-drawer/T02-drawer-component-context-chip-and-tests.md)）：`GlobalAssistantDrawer.vue` 与 `assistantContextRef.ts` 实现桌面无遮罩右侧轻悬浮（`440px`、`z-index: 20` 低于 Dialog/Menu/Popover `z-index: 50`）、100% 复用 `DirectChatStage`、对话切换/`+ 新建对话`/「全屏打开」（保留 Gate `device` query）与未读清零（`activity.presented`）、当前普通项目/频道上下文轻胶囊（路由过渡防过期、点 `×` 取消与一键恢复）、移动端全宽 `useVisualViewport` 安全区与 `useBackHandler` LIFO 返回栈，以及双语文案与单测。
  - **隔离红线**：已核实 `git status --porcelain -- crates/ src/ web/pnpm-lock.yaml` 为空（零 Rust / Python `src/` / 锁文件改动）；本验证阶段未执行 `git commit` 或 `git push`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | [web/src/App.vue](../../web/src/App.vue) 在 `.app-header` 中 `AppMenu` 设置图标右侧挂载 `assistant-header-button`（带 `:shortcut="assistantShortcutKeys"` 与未读/流式 `assistant-header-dot` 轻提示点）；[assistantDrawer.ts](../../web/src/stores/assistantDrawer.ts) `shouldShowAssistantButton` 严格限定为 `canRunWorkspaceSession && isWorkspaceRouteName && routeName !== "room" && hasResolvedRoom && !isCurrentRoomDirect`，冷启动 `/`、未解析直聊深链、内置直聊项目与设置/连接/配对二级页均精确隐藏；`assistantDrawer.test.ts` 全绿。 |
| A02 | 通过 | [GlobalAssistantDrawer.vue](../../web/src/domains/direct/GlobalAssistantDrawer.vue) 桌面端宽 `440px`、`position: absolute; z-index: 20` 无全屏黑遮罩，不挤占 `RoomWorkbench` 三栏且不阻断左侧操作（严格低于 `AppDialog`/`AppMenu`/内部 Popover `z-index: 50`）；普通项目间切换通过 `assistantDrawerKeepAliveVisible` 保持打开不断流，切入默认项目或二级页自动收起；与 `MemberActivityDrawer` 双向严格互斥且经 `openCrossScope` 保护普通项目 `activeScope`；[keyboardShortcuts.ts](../../web/src/services/keyboardShortcuts.ts) 注册 `toggle-assistant`（`Mod+Shift+A`，无冲突，自动入设置与帮助弹窗）；`Esc` 分层避让子 Popover/Menu/Dialog 并恢复关闭前焦点。 |
| A03 | 通过 | [GlobalAssistantDrawer.vue](../../web/src/domains/direct/GlobalAssistantDrawer.vue) 100% 复用 [DirectChatStage.vue](../../web/src/domains/direct/DirectChatStage.vue)（共享 `useDirectChatStore`），默认载入内置默认项目最近活跃/默认频道，未就绪时展示加载态与失败重试按钮；顶栏提供对话下拉切换器、`+ 新建对话` 与「全屏打开」（跳转 `{ name: "channel", params: { channelId } }` 保留 Gate `device` query 并收起抽屉，同源流式零断流），通过 `handleMessagesUpdated` 调 `activity.presented` 同步清理未读红点；`GlobalAssistantDrawer.test.ts` 全绿。 |
| A04 | 通过 | [assistantContextRef.ts](../../web/src/domains/direct/assistantContextRef.ts) 严格校验 `/channel/:channelId` 与 `/room/:roomId` 路由下的非直聊房间与频道归属，路由过渡期返回 `null` 防发出过期旧项目上下文；[GlobalAssistantDrawer.vue](../../web/src/domains/direct/GlobalAssistantDrawer.vue) 通过 `#before-composer` 渲染可点 `×` 取消并支持一键恢复的轻量上下文胶囊（切至新普通项目/频道自动恢复附带），启用态随请求透传只读 `contextRef`、关闭后传 `null`，绝不改变 `<user_root>/chats` 工作目录；`assistantContextRef.test.ts` 与 `GlobalAssistantDrawer.test.ts` 全绿。 |
| A05 | 通过 | [GlobalAssistantDrawer.vue](../../web/src/domains/direct/GlobalAssistantDrawer.vue) 在 `<= 720px` 渲染全宽覆盖抽屉与轻遮罩，适配 `--app-viewport-height` / `--app-viewport-offset-top`（`useVisualViewport`）与 `safe-area-inset-*` 及 `44px` 触控热区；[web/src/App.vue](../../web/src/App.vue) 注册 `useBackHandler` LIFO 返回栈优先关闭抽屉；监听 `activePeerId` 变更并接入 [remoteSession.ts](../../web/src/stores/remoteSession.ts) `resetInstanceStores`，切主机自动收起并清空 `selectedChannelId` 防串台；`remoteSession.test.ts` 全绿。 |
| A06 | 通过（待提交） | Web `typecheck`、`lint`、`format`、`test`（零告警）、`build` 及全仓 `make check`、`make test-python`、`cargo test --workspace --exclude conflua-workspace --locked`、`git diff --check` 全绿；按分工本次不自行提交，交由主责复核后按 `/commit` 规范执行意图 4 独立提交，完成全部 4 个意图交付闭环。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cd web && corepack pnpm run typecheck` | **通过**（exit 0）：`vue-tsc --build` 0 errors。 |
| `cd web && corepack pnpm run lint` | **通过**（exit 0）：`eslint .` 0 errors / 0 warnings。 |
| `cd web && corepack pnpm run format` | **通过**（exit 0）：`prettier --check .` `All matched files use Prettier code style!`。 |
| `cd web && corepack pnpm run test` | **通过**（exit 0）：Vitest `Test Files 244 passed (244)`、`Tests 1601 passed (1601)`（较意图 3 基线净增 13 项，含 `assistantDrawer.test.ts` 6、`GlobalAssistantDrawer.test.ts` 4、`assistantContextRef.test.ts` 3，零 Vue/stderr 告警）。 |
| `cd web && corepack pnpm run build` | **通过**（exit 0）：`vue-tsc --build && vite build --mode release` — `✓ built in 42.11s`（异步分包 `GlobalAssistantDrawer` JS `9.27 kB` / gzip `3.35 kB`，CSS `5.82 kB` / gzip `1.31 kB`）。 |
| `make check` | **通过**（exit 0）：`mypy` 14 source files 0 issues、`ruff check .` 全过、`ruff format --check .` 1046 files、`web` check 全过、`cargo fmt --all --check` & `cargo clippy --workspace --all-targets -- -D warnings` 0 warnings。 |
| `make test-python` | **通过**（exit 0）：`pytest tests/unit/packaging scripts/test_agent.py` — `219 passed in 5.19s`。 |
| `cargo test --workspace --exclude conflua-workspace --locked` | **通过**（exit 0，首轮于同一零 Rust 变更基线 `a998e9ac` 实跑全绿）：12 个工作区 crate 共 **565 passed, 0 failed, 4 ignored**（4 项为 `conflua-gate` 显式忽略压测；复验确认 `git status --porcelain -- crates/` 为空且 `make check` 中 `cargo fmt`/`clippy` 再次全绿）。 |
| `git diff --check` | **通过**（exit 0）：全仓 0 空白/冲突标记告警。 |
| `conflua-workspace` 基线单测与 PostgreSQL 实库环境 | **沿用既定非阻塞口径**：未改动的 `crates/conflua-workspace` macOS `/var -> /private/var` 软链基线单测（`local_git_history.rs:1386`）维持在范围外；本地无 `CONFLUA_TEST_POSTGRES_URL` 实例，PG 实库演进留待 CI/PG 环境联跑。 |
| 真实浏览器/移动端实机视觉点检 | **未在本轮纯命令行单测环境运行**：所有显隐矩阵、层级 `z-index`、快捷键、`Esc` 分层关闭、跨作用域互斥、安全区 CSS 与返栈逻辑均已完成代码与 Vitest/SSR 核验；建议端到端联调时在桌面与移动端（H5/Android）抽检一次抽屉悬浮、软键盘弹出与全屏切换动画体验。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**。意图 4（`20270102-global-assistant-drawer`）的 `A01`–`A06`（除提交收口外）全部满足，首轮审查打回的 4 项实质缺陷均已定向修复并通过回归单测与端到端全仓门禁复验；可交由主责统筹统一复核后按 `/commit` 规范执行意图 4 独立提交，至此内置直聊与全局管家助手全部 4 个意图完整交付闭环。
- **剩余风险与后续关注项（非阻塞）**：
  1. **真机/真实浏览器联调点检**：建议在桌面端与移动端（Android / H5）实测一次从普通项目打开管家抽屉 → 附带 `contextRef` 调 Conflua MCP 创建任务/频道 → 点击「查看完整活动」后关闭再看当前项目成员活动 → 点击「全屏打开」无缝续看流式输出的端到端闭环体验。
  2. **既有跨意图环境项**：本地未配置 `CONFLUA_TEST_POSTGRES_URL` 的 PG 实库验证与独立的 `crates/conflua-workspace` macOS 软链测试小修仍按前序验证报告记录留待后续跟进。
