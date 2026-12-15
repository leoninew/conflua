# Task / 子任务 T04：web-activity-drawer-ui

最后修改时间: 2026-12-15 21:09:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-member-activity-drawer.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-member-activity-drawer.md`（任务 `T04`，方案修订 `r1`）
- 交付与验收：完成结构化实时活动流抽屉 UI 升级（清爽概览默认展示、顶部活跃状态与实时计时条、五类块差异化组件、Conflua MCP 语义化摘要行、Diff 红绿预览、Markdown 助手正文与一键复制、活动流/原始日志切换、全部/精简过滤、智能贴底滚动、旧服务端 xterm 降级兼容）及中英文 i18n 与明暗双主题样式（验收编号：`A03`、`A04`、`A05`）。
- 工作范围与直接依赖：
  - **直接前置任务**：`T03`（`web-activity-stream-state`）审查通过（`accepted`）。
  - **可写文件范围**（仅限以下前端 UI、样式、图标与 i18n 文件，严禁修改 `src/`、`tests/` 及 `web/src/services/terminal/` 状态核心逻辑）：
    - `web/src/domains/room/MemberTerminalDrawer.vue`
    - `web/src/domains/room/member-terminal.css`
    - `web/src/domains/room/terminal/activityMarkdown.ts`（新增：基于 `markdown-it` 的轻量只读活动流 Markdown 渲染器）
    - `web/src/domains/room/terminal/ActivityTurnBlock.vue`（新增）
    - `web/src/domains/room/terminal/ActivityReasoningRow.vue`（新增）
    - `web/src/domains/room/terminal/ActivityStepRow.vue`（新增）
    - `web/src/domains/room/terminal/ActivityDiffPreview.vue`（新增）
    - `web/src/domains/room/terminal/ActivityPlanCard.vue`（新增）
    - `web/src/domains/room/terminal/ActivityAssistantBlock.vue`（新增）
    - `web/src/domains/room/terminal/ActivityRawLogView.vue`（新增）
    - `web/src/components/AppIcon.vue`（仅按需补充本视图图标，如 `brain`、`file-diff`、`wrench`、`alert-circle`、`chevrons-up-down`、`file-text` 等，不改动已有图标名）
    - `web/src/i18n/zh-CN.ts`
    - `web/src/i18n/en.ts`
    - `web/tests/domains/room/activityMarkdown.test.ts`（新增：验证纯 Markdown 渲染器安全转义与基本语法，不挂载 DOM）
  - **共享约束**：
    - 保持 `MemberTerminalDrawer.vue` 的外部 Props（`open`, `roomId`, `channelId`, `member`, `sessionName`, `runtime`, `interrupting`）与 Emits（`close`, `interrupt`, `message`）完全兼容，不破坏 `RoomDialogsHost.vue`、`MemberPanel.vue`、`MessageDetails.vue`；
    - 严格遵循 Conflua 设计系统 CSS 变量（`--background`、`--card`、`--muted`、`--border`、`--foreground`、`--muted-foreground`、`--destructive`、`--popover` 等）与 Typography 层次，明暗主题均保持高对比度与克制极简风格（拒绝笨重花哨的大卡片堆砌）；
    - 不引入任何新第三方 npm 依赖（直接复用项目已安装的 `markdown-it`、`reka-ui`、`@lucide/vue` 与 `@xterm/xterm`）。
- 技术方案与检查：
  1. **顶栏与活跃状态条（`MemberTerminalDrawer.vue`）**：
     - 顶栏左侧保留 `MemberIdentity` + 在线状态标签；
     - 顶栏操作区：
       - 在 `protocol === "events"` 时，左侧新增紧凑轻量化视图切换「活动流 / 原始日志」，活动流模式下提供「全部 / 精简」过滤切换及「全部展开 / 全部收起」图标按钮（移动端窄屏下合理紧凑排列不溢出）；
       - 右侧沿用既有动作顺序：「发送消息」「打断（仅忙碌态）」「清屏」「全屏/还原」「关闭」；
     - **顶部活跃状态条**：当 `protocol === "events"` 且成员忙碌存在 `activeOperation` 时，在顶栏下方轻呈现一行实时活动条（呼吸状态点 + 当前动作语义摘要 + 秒级耗时，如 `正在执行命令 pytest ... · 18s` / `正在思考 · 6s`）。
  2. **分轮次与五类块组件（`web/src/domains/room/terminal/`）**：
     - `ActivityTurnBlock.vue`：轻量轮次分隔头，展示触发提示词首行摘要（超长点击可展开完整 prompt）、图片附件提示、轮次状态徽标（运行中 / 完成 / 已打断 / 失败）与耗时；
     - `ActivityReasoningRow.vue`：流式思考时默认展开且带柔和斜体/次级色风格；思考完成后自动折叠为单行「已思考 · 点击展开」，点击可展开完整 Markdown；
     - `ActivityStepRow.vue`：统一步骤行，按 `kind`（`command` / `file_change` / `mcp` / `tool` / `web_search`）配语义图标与状态标识（运行中旋转/成功翠绿勾/失败警示红叉）+ 耗时/退出码：
       - **Conflua MCP 语义化行**：命中 `confluaSummary` 时通过 `formatConfluaMcpSummary` 展示人话摘要主行（如 `发送频道消息 #5`、`更新任务 T1 → 已完成`、`读取频道上下文（12 条消息）`）与简短副文预览，点击展开区展示格式化缩进后的入参/出参 JSON；
       - **命令执行**：默认展示 `$ command` + 退出码/耗时，成功默认折叠、失败自动展开报错，展开区呈现等宽代码块 + 截断提示 + 一键复制（复用 `useTimedCopy` / `utils/clipboard.ts`）；
       - **文件变更**：主行展示变更文件计数或首文件名，展开区展示文件操作徽标（新增/修改/删除）与 `ActivityDiffPreview.vue` 红绿高亮 Diff；
       - **通用工具 / MCP / 搜索**：展示语义标题 + 状态/耗时，展开区展示格式化入参、进度日志与输出结果（支持一键复制）；
     - `ActivityPlanCard.vue`：紧凑勾选清单，随 `plan_updated` 就地更新完成状态，不重复堆叠；
     - `ActivityAssistantBlock.vue`：通过 `activityMarkdown.ts`（`MarkdownIt({ breaks: true, html: false })`，外链加 `target="_blank" rel="noopener noreferrer"`，禁原始 HTML 防 XSS）渲染完整富文本 Markdown，提供右上角一键复制 Markdown 原文按钮（带短暂“已复制”反馈）；视觉上与过程折叠行清晰分层；
     - `ActivityRawLogView.vue`：等宽纯文本日志容器，支持浏览器原生选字复制与右上角「复制全部」按钮；
     - **旧服务端兼容**：当 `protocol === "ansi"` 时渲染原有 `terminalHost` `xterm.js` 画布，沿用明暗主题实时同步。
  3. **智能贴底滚动**：
     - 复用 `useTimelineStickyBottom` / `isTimelineAtEnd`：新事件到达且当前贴底时自动滚动至底部；用户向上回看时自动暂停贴底，在内容区底部浮现紧凑「回到底部」（有新输出时带轻提示点）按钮，点击一键跳底并恢复跟随。
  4. **双语 i18n（`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`）**：
     - 保留既有 `terminal.open`（`查看终端` / `View terminal`）等全部存量键不破坏；
     - 补充 `terminal.activity.*` 与 `terminal.confluaMcp.*` 完整中英文词条（视图切换、过滤模式、全部展开/收起、状态条、轮次状态、思考/命令/文件/MCP/计划/助手标签、复制反馈、回到底部、Conflua MCP 各操作摘要文案）。
  5. **测试与检查入口**：
     - 补充 `web/tests/domains/room/activityMarkdown.test.ts` 验证 Markdown 安全渲染（关闭原始 HTML、标题/列表/代码块/外链属性正确）；
     - 在 `web/` 目录执行：
       - `corepack.cmd pnpm format`
       - `corepack.cmd pnpm lint`
       - `corepack.cmd pnpm typecheck`
       - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`
       - `corepack.cmd pnpm build`
  6. **风险提示**：
     - 未展开的步骤/思考/Diff 必须使用 `v-if` 惰性渲染内部详情区，避免长会话下大量大块 JSON / Diff DOM 拖慢滚动帧率；
     - Markdown 渲染务必保持 `html: false`，严禁让模型输出中的任意 HTML 片段注入执行。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-member-activity-drawer.md`（`r1`），频道任务 `T5`（`0SHPM53SW03K8`），分配编号 `A01-T04`，执行者 `前端开发`（`0SHPN4PRG0235`），授权依据频道 `0SHPE6MT4019G` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1215`，前置版本 `T03 accepted`
- 回报位置与渠道：写入本文档「进展与交付」章节，并在 Conflua 频道 `0SHPE6MT4019G` 定向回报主责 `产品`（`0SHPEARGW02KP`）
- 接收记录：2026-12-15 21:00:00 前端开发（`0SHPN4PRG0235`）已接收分配 `A01-T04`（频道任务 `T5` / `0SHPM53SW03K8` 已置 `in_progress`），基于分支 `conflua/1215` 与已验收 `T03` 启动实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成实施与全量前端验证，待主责审查验收（无阻塞）
- 交付：
  - 新增 `web/src/domains/room/terminal/activityMarkdown.ts`：基于 `MarkdownIt({ breaks: true, html: false, linkify: true })` 的安全活动流 Markdown 渲染器，禁用原始 HTML 防 XSS，外链统一附加 `target="_blank" rel="noopener noreferrer"`。
  - 新增 7 个活动流抽屉子组件（`web/src/domains/room/terminal/`）：
    - `ActivityTurnBlock.vue`：轮次分隔头（首行提示词摘要，超长/多行可展开完整 prompt；图片附件徽标、状态徽标与耗时）+ 按 `filterMode` 渲染五类块及轮次级错误横幅。
    - `ActivityReasoningRow.vue`：思考折叠行（流式运行态展开呈现柔和斜体/次级色 Markdown，完成后自动收起为「已思考 · 点击展开」，未展开态 `v-if` 惰性不渲染详情 DOM）。
    - `ActivityStepRow.vue`：统一步骤行（按 `command` / `file_change` / `mcp` / `tool` / `web_search` 渲染语义图标、状态图标、退出码与耗时；命中 `confluaSummary` 通过 `renderConfluaMcpSummary` 展示人话摘要主行/徽标/预览，展开区 `v-if` 惰性渲染错误、Diff、格式化入参/出参 JSON 与等宽代码块，复用 `useTimedCopy` 提供一键复制与截断提示）。
    - `ActivityDiffPreview.vue`：文件变更操作徽标（新增/修改/删除/重命名）与明暗主题适配的红绿 Unified Diff 预览。
    - `ActivityPlanCard.vue`：带完成进度计数的紧凑执行计划勾选清单，随 `plan_updated` 就地更新。
    - `ActivityAssistantBlock.vue`：与过程行清晰分层的卡片化 Markdown 助手正文块，右上角集成一键复制 Markdown 原文（带短暂“已复制”反馈）。
    - `ActivityRawLogView.vue`：原生可选中复制的等宽原始日志面板 + 吸顶「复制全部」按钮。
  - 升级 `web/src/domains/room/MemberTerminalDrawer.vue` 与 `web/src/domains/room/member-terminal.css`：
    - 完整保留既有 Props/Emits、`MemberIdentity`、状态标签与操作按钮顺序（发送消息、忙碌打断、清屏、全屏/还原、关闭）；
    - 在 `protocol === "events"` 下新增紧凑「活动流 / 原始日志」与「全部 / 精简」分段切换、一键全部展开/收起按钮及顶栏下方实时活跃动作状态条与秒级计时（`elapsedSeconds`）；
    - 复用 `useTimelineStickyBottom` / `isTimelineAtEnd` + `requestAnimationFrame` 合帧实现智能贴底滚动，上翻暂停贴底并浮现「回到底部（有新输出）」按钮；
    - 当 `protocol === "ansi"`（老服务端降级）时自动挂载 `xterm.js` 只读画布并保持明暗主题联动；
    - 样式全面复用 Conflua 明暗双主题 CSS 变量、字号与行高 token，兼容移动端窄屏换行与 `prefers-reduced-motion`。
  - 更新 `web/src/components/AppIcon.vue`：仅新增活动流所需图标（`activity`、`alert-circle`、`brain`、`check-circle`、`chevrons-down-up`、`chevrons-up-down`、`circle`、`file-diff`、`file-text`、`list-checks`、`loader`、`wrench`、`x-circle`），未改动任何既有图标名。
  - 更新 `web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`：保留全部存量 `terminal.*` 键，补齐全部 `terminal.activity.*` 与 `terminal.confluaMcp.*` 中英文词条，并通过 `tests/i18n.test.ts` 双语键与插值参数一致性校验。
  - 新增 `web/tests/domains/room/activityMarkdown.test.ts`：Node 环境验证空值处理、原始 HTML / `javascript:` XSS 拦截以及标题/列表/代码块/换行/外链安全属性。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1215`，分支 `conflua/1215`，基线 `8b5c02f` + 已验收 `T03` 之上的未提交工作区变更（严守 `T04` 文件边界，未修改 `src/`、`tests/` 及 `web/src/services/terminal/`，未执行 `git commit`/`git push`）。
- 检查和验收（2026-12-15 在 `web/` 执行全部通过）：
  - `corepack.cmd pnpm format`：通过（`All matched files use Prettier code style!`）
  - `corepack.cmd pnpm lint`：通过（0 errors / 0 warnings）
  - `corepack.cmd pnpm typecheck`：通过
  - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`：通过（114 test files / 833 tests passed，含 `activityMarkdown.test.ts` 与 `i18n.test.ts`，0 warnings）
  - `corepack.cmd pnpm build`：通过（`vue-tsc --build && vite build --mode prod` 8.26s 构建成功）
  - `git diff --check -- web/ docs/task/20261215-member-activity-drawer/T04-web-activity-drawer-ui.md`：通过（0 问题）
- 风险与未完成项：
  - 待 `T05` 在真实浏览器中联调后端 `T02` 实时流，实测明暗双主题与多运行时（Codex / Antigravity / Grok / Claude）抽屉视觉和滚动细节。
