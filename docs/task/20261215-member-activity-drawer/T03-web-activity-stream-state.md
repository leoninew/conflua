# Task / 子任务 T03：web-activity-stream-state

最后修改时间: 2026-12-15 20:57:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-member-activity-drawer.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-member-activity-drawer.md`（任务 `T03`，方案修订 `r1`）
- 交付与验收：落地前端结构化事件流 WS 客户端（含 `?format=events` 协商与老服务端自动降级）、纯 TypeScript 活动流归约状态机（清爽概览默认展开策略、步骤合并、活跃计时、过滤与原始日志生成）、Conflua MCP 双语摘要格式化器、抽屉 controller 升级与完整 Vitest 单元测试（验收编号：`A01`、`A03`、`A04`、`A05`）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（基线 `8b5c02f`，遵循总计划已冻结线协议契约，与 `T01` 目录完全隔离可并行）。
  - **可写文件范围**（仅限前端服务层与测试，严禁修改 `src/`、`tests/` 及 `web/src/domains/room/*.vue`、`member-terminal.css`、`AppIcon.vue`、`i18n/`）：
    - `web/src/services/terminal/activityEvents.ts`（新增：线协议 TypeScript 类型与轻量运行时校验守卫）
    - `web/src/services/terminal/activityStreamModel.ts`（新增：纯函数事件归约器、清爽概览折叠策略、过滤、活跃动作推导与原始日志格式化）
    - `web/src/services/terminal/confluaMcpSummary.ts`（新增：Conflua MCP 摘要文案键与参数映射 + JSON 格式化辅助）
    - `web/src/services/terminal/memberTerminalClient.ts`
    - `web/src/services/terminal/useMemberTerminalDrawer.ts`
    - `web/src/services/memberTerminal.ts`
    - `web/tests/services/memberTerminal.test.ts`
    - `web/tests/services/activityStreamModel.test.ts`（新增）
    - `web/tests/services/confluaMcpSummary.test.ts`（新增）
    - `web/tests/domains/room/MemberTerminalDrawer.test.ts`
  - **共享约束**：
    - 保持现有 `MemberTerminalDrawer.vue` 在 `T03` 独立交付时**完全可编译通过**（保留 `useMemberTerminalDrawer` 既有返回字段与签名兼容，新增字段由 `T04` 消费）；
    - 严格遵守 `docs/design/backend-architecture.md` 前端单测规范：仅在 Node 环境测试纯状态转换、协议编解码与 composable 逻辑，不挂载 Vue 组件、不依赖真实 DOM。
- 技术方案与检查：
  1. **协议类型与 WS 客户端升级（`activityEvents.ts` + `memberTerminalClient.ts`）**：
     - 定义与总计划 1-to-1 对应的 `TerminalActivityEvent`（11 种联合类型）、`ConfluaMcpSummary`、`TerminalStreamProtocol = "events" | "ansi"`；
     - `buildMemberTerminalUrl(roomId, channelId, memberId, baseUrl?, format = "events")`：默认附带 `?format=events`（当 `format === "ansi"` 时不附加或附 `format=ansi`），与 `resolveTargetWsUrl` 叠加 `?device=...` 及 `/local/remote-proxy/...` 完全兼容；
     - `MemberTerminalReady` 新增 `protocol: TerminalStreamProtocol`（服务端 `ready` 未返回 `protocol` 时回退为 `"ansi"`，实现老远端设备无缝降级）；
     - `MemberTerminalCallbacks` 新增 `onSnapshot?: (events: TerminalActivityEvent[]) => void` 与 `onEvent?: (event: TerminalActivityEvent) => void`，保留 `onOutput?: (bytes: Uint8Array) => void` 处理旧服务端二进制帧；
     - 解析文本 JSON 帧中的 `snapshot` 与 `event`（对畸形载荷安全忽略不抛错），保持既有 `connectionGeneration` 竞态隔离、`grant_revoked` 监听与 `ping`/`pong`。
  2. **活动流归约状态机与清爽概览策略（`activityStreamModel.ts`）**：
     - 维护 `ActivityStreamState`：`turns: ActivityTurn[]`、`lastSeq: number`（按 `seq` 去重防重放）；
     - 归约规则：
       - `turn_started` 新建轮次（若已存在同 `turnId` 且无 `prompt` 则补充 `prompt`/`hasImages`）；
       - `reasoning_delta` / `reasoning_completed` 按 `(turnId, itemId)` 追加文本并在完成时置 `status = "completed"`；
       - `step_started` / `step_output_delta` / `step_finished` 按 `(turnId, itemId)` 合并为单一 `ActivityStepItem`（支持孤立 `step_finished` 自动兜底建项，保留 `input`、流式/聚合 `output`、`progressLines`、`files`、`exitCode`、`durationMs`、`error`、`truncated`、`confluaSummary`）；
       - `plan_updated` 就地更新当前轮次已有 `ActivityPlanItem`（不存在则追加）；
       - `assistant_delta` / `assistant_completed` 按 `(turnId, itemId)` 合并 Markdown 正文（已流式收到增量时完成帧不重复拼接，空增量时用 `text` 兜底）；
       - `error` 追加轮次内或顶层 `ActivityErrorItem`；`turn_finished` 完结轮次并关闭该轮仍标 `running` 的思考/正文状态；
     - **清爽概览默认展开规则**（`isItemExpanded(item, manualOverrides, bulkState)`）：
       - 用户单独点击某项后写入 `manualOverrides` 优先尊重；
       - 默认态：`reasoning` 仅在 `status === "running"` 展开、完成后自动收起；`step` 仅在 `status === "failed"` 自动展开、`completed` 与 `running` 默认收起详情（可手动点开看实时日志）；`plan` / `assistant` / `error` 默认展开；
     - **活跃操作与精简过滤**：
       - `resolveActiveOperation(turns)`：返回当前正在执行的最后一项步骤或思考（`kind`、`label`、`startedAtMs`），用于顶栏实时状态与秒级计时；
       - `filterTurnItems(turn, mode)`：`all` 返回全部项；`concise` 过滤掉已完成的普通思考与成功普通工具，仅保留进行中/失败步骤、Conflua MCP 消息/任务关键调用、执行计划、错误与助手正文；
       - `formatTurnsAsRawLog(turns)`：纯函数输出可读的带时间戳、轮次分割、工具入参/出参/diff 原文的等宽纯文本日志，供「原始日志」视图零重连展示与复制。
  3. **Conflua MCP 语义化文案映射（`confluaMcpSummary.ts`）**：
     - 将后端 `ConfluaMcpSummary` 映射为前端 i18n key 与插值参数（不硬编码语言，输出 `{ summaryKey, summaryParams, badgeText?, previewText? }`），覆盖 `message_publish`、`message_get`/`publication_get`、`member_context`/`message_list`、`member_catalog`/`member_tree`、`task_*`、`member_*`、`channel_*`、`queue_*`、`image_upload` 及通用 `generic` 兜底；
     - 提供 `formatJsonDetail(value)` 辅助函数：将工具入参对象或嵌套 JSON 字符串安全 pretty-print 为 2 空格缩进文本（非 JSON 原样返回）。
  4. **抽屉控制器升级（`useMemberTerminalDrawer.ts` & `memberTerminal.ts`）**：
     - 暴露新响应式状态与方法：`protocol`（`"events" | "ansi"`）、`viewMode`（`"activity" | "raw"`）、`filterMode`（`"all" | "concise"`）、`turns`、`activeOperation`、`elapsedSeconds`（仅 `activeOperation` 存在时每秒刷新，切空闲/关抽屉立即清理定时器）、`rawLogText`、`expandedOverrides`、`isItemExpanded`、`toggleItemExpanded`、`expandAll`、`collapseAll`、`setViewMode`、`setFilterMode`；
     - **延迟初始化 `xterm.js`**：仅当 `protocol === "ansi"`（老服务端降级）时才调用 `createViewport` 初始化 `xterm.js`，结构化 `events` 模式下零 xterm 实例开销；
     - `clear()` 在 `events` 模式下清空本地 `turns` 与覆盖表（不中断连接，后续新事件继续流入），在 `ansi` 模式下继续调用 `viewport?.clear()`；切成员/切会话/重连自动重置全部结构化状态；
     - 保持 `memberTerminal.ts` 统一桶导出。
  5. **测试与检查入口**：
     - 更新 `web/tests/services/memberTerminal.test.ts`（验证 `?format=events` URL、远端代理与 `?device=` 组合、`ready.protocol` 解析与缺失回退 `"ansi"`、`snapshot`/`event` 分发）；
     - 新增 `web/tests/services/activityStreamModel.test.ts`（覆盖 11 种事件归约、步骤起止合并、孤立完成帧兜底、计划就地更新、清爽概览自动折叠与手动覆盖、全部/精简过滤、活跃步骤推导与原始日志生成）；
     - 新增 `web/tests/services/confluaMcpSummary.test.ts`（覆盖核心 Conflua MCP 动作键映射与 JSON 格式化）；
     - 更新 `web/tests/domains/room/MemberTerminalDrawer.test.ts`（覆盖 `events` 模式状态机生命周期、`clear`/`reconnect`/切成员重置、计时器清理，以及旧服务端自动降级 `ansi` + `xterm.js` 主题联动）；
     - 在 `web/` 目录执行：
       - `corepack.cmd pnpm format`
       - `corepack.cmd pnpm lint`
       - `corepack.cmd pnpm typecheck`
       - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`
       - `corepack.cmd pnpm build`
  6. **风险提示**：
     - `useMemberTerminalDrawer` 的 `watch` 当前依赖 `hostElement.value` 才建连；在 `events` 模式下抽屉打开时即便不挂载 xterm host 也必须能正常建连（保留 `hostElement` 仅在降级 `ansi` 时按需挂载 `viewport.open(host)`），务必验证切回旧版 `ansi` 服务端时 `hostElement` 出现后立即写入已收到的二进制输出不丢失。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-member-activity-drawer.md`（`r1`），频道任务 `T4`（`0SHPM41YG00PT`），分配编号 `A01-T03`，执行者 `前端开发`（`0SHPN4PRG0235`），授权依据频道 `0SHPE6MT4019G` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1215`，基线 `8b5c02f`，无前置交付依赖
- 回报位置与渠道：写入本文档「进展与交付」章节，并在 Conflua 频道 `0SHPE6MT4019G` 定向回报主责 `产品`（`0SHPEARGW02KP`）
- 接收记录：2026-12-15 20:45:40 前端开发（`0SHPN4PRG0235`）已接收分配 `A01-T03`（频道任务 `T4` / `0SHPM41YG00PT` 已置 `in_progress`），基于分支 `conflua/1215` 基线 `8b5c02f` 启动实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成实施与全量前端验证，待主责审查验收（无阻塞）
- 交付：
  - 新增 `web/src/services/terminal/activityEvents.ts`：定义 11 种 `TerminalActivityEvent` camelCase 线协议类型、`ConfluaMcpSummary`、`TerminalStreamProtocol` 及安全忽略畸形载荷的轻量运行时校验守卫（`parseTerminalActivityEvent` / `parseTerminalActivityEvents` / `parseConfluaMcpSummary`）。
  - 新增 `web/src/services/terminal/activityStreamModel.ts`：纯函数活动流归约器（按 `seq` 去重、按 `turnId` 分组与隐式轮次补建、按 `itemId` 合并步骤起止与增量、孤立完成帧兜底、`plan_updated` 就地更新、`turn_finished` 收口残留运行态项）、清爽概览默认展开/自动收起与手动覆盖/批量展开收起策略、`resolveActiveOperation`、`filterTurnItems`（`all` / `concise`）与 `formatTurnsAsRawLog` 无重连原始日志格式化。
  - 新增 `web/src/services/terminal/confluaMcpSummary.ts`：将 Conflua MCP 摘要（`message_publish`、`message_get`/`publication_get`、`member_context`/`message_list`、`member_catalog`/`member_tree`、`task_*`、`member_*`、`channel_*`、`queue_*`、`image_upload` 及 `generic` 兜底）映射为前端 i18n key 与参数（`terminal.confluaMcp.*` 与既有 `tasks.states.*`），提供 `renderConfluaMcpSummary` 与嵌套 JSON 2 空格格式化辅助 `formatJsonDetail`。
  - 更新 `web/src/services/terminal/memberTerminalClient.ts`：`buildMemberTerminalUrl` 默认附带 `?format=events`（支持显式 `"ansi"`，保持 `resolveTargetWsUrl` 的 `?device=` 与 `/local/remote-proxy/...` 兼容）；`ready.protocol` 缺省自动回退 `"ansi"`；新增 `snapshot` / `event` 帧解析回调，保留既有二进制帧、代际竞态隔离与 `grant_revoked` 逻辑。
  - 更新 `web/src/services/terminal/useMemberTerminalDrawer.ts` 与 `web/src/services/memberTerminal.ts`：暴露 `protocol`、`viewMode`、`filterMode`、`turns`、`activeOperation`、`elapsedSeconds`（仅活跃流式状态每秒计时，空闲/断开/清理/关闭立即停表）、`rawLogText`、`expandedOverrides`、`bulkExpandState` 及展开/模式控制方法；实现 `events` 模式下零 xterm 实例开销且无需等待 `hostElement` 即建连；降级 `ansi` 时缓存早期二进制帧并在 `hostElement` 挂载后按序冲刷不丢失，保留与现有 `MemberTerminalDrawer.vue` 的完全编译兼容。
  - 新增/更新 Node 环境 Vitest 单测：`web/tests/services/memberTerminal.test.ts`、`web/tests/services/activityStreamModel.test.ts`、`web/tests/services/confluaMcpSummary.test.ts`、`web/tests/domains/room/MemberTerminalDrawer.test.ts`（不挂载 Vue 组件、不依赖真实 DOM）。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1215`，分支 `conflua/1215`，基于基线 `8b5c02f` 的未提交工作区变更（严守 `T03` 文件边界，未修改 `src/`、`tests/`、`web/src/domains/room/*.vue`、`member-terminal.css`、`AppIcon.vue`、`web/src/i18n/`，未执行 `git commit`/`git push`）。
- 检查和验收（2026-12-15 在 `web/` 执行全部通过）：
  - `corepack.cmd pnpm format`：通过（`All matched files use Prettier code style!`）
  - `corepack.cmd pnpm lint`：通过（0 errors / 0 warnings）
  - `corepack.cmd pnpm typecheck`：通过（现有 `MemberTerminalDrawer.vue` 全仓可编译）
  - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`：通过（113 test files / 830 tests passed，含新增与更新的 4 个终端测试文件共 25 个用例，0 warnings）
  - `corepack.cmd pnpm build`：通过（`vue-tsc --build && vite build --mode prod` 6.25s 构建成功）
  - `git diff --check -- web/ docs/task/20261215-member-activity-drawer/T03-web-activity-stream-state.md`：通过（0 问题）
- 风险与未完成项：
  - `confluaMcpSummary.ts` 输出的 `terminal.confluaMcp.*` 词条键需由后续 `T04` 在 `web/src/i18n/{zh-CN,en}.ts` 中补齐完整中英文翻译（任务状态已复用现有 `tasks.states.*`）。
