# Verification / 验证：member-activity-drawer

最后修改时间: 2026-12-15 21:33:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：
  - 本次变更完全对齐 `docs/intent/20261215-member-activity-drawer.md`（`Accepted`）与 `docs/plan/20261215-member-activity-drawer.md`（`Accepted`，方案修订 `r1`），落地**方案 B（结构化实时活动流抽屉）**、**清爽概览默认策略**、**Conflua MCP 语义化摘要**及**Codex / Antigravity / Grok Build / Claude Code 四运行时一次性统一覆盖**。
  - 严守范围边界：未触碰数据库持久化与 `room_events`；不处理 ACP / Claude 服务重启后历史回填；「抽屉内关键字搜索 + 快捷发消息」已按用户指示拆分为频道独立后续任务 `T7`（`0SHPM6THG00EM`），不在本次变更中实现；未擅自执行 `git commit` / `git push`。
- **子任务交付、审查与集成核对**（基线 `conflua/1215` @ `8b5c02f`，协调根 `D:/SourceCodes/mywork/conflua-1215`）：
  - **T01（`A01-T01` / 频道 `T2`，`后端开发` `0SHPN3CYM0209`，`accepted`）**：统一 11 种结构化 `TerminalActivityEvent` DTO、单锁有界环形缓冲 `SessionTerminalHub`（512 KiB/会话、64 会话 LRU、256 队列慢订阅者丢旧保新、原子快照+订阅与 `close_all()`）、纯规则 Conflua MCP 摘要器（`conflua_mcp.py`）、纯事件 → ANSI 兼容渲染器（`ansi.py`）、WS `?format=events` / `?format=ansi` 协议协商与后端单测。主责审查 diff 并补正 `message_publish` 纯人类接收者时优先读取 `recipientIds` 及 `member_tree` 根成员 + 分组嵌套成员合并计数。
  - **T02（`A01-T02` / 频道 `T3`，`后端开发` `0SHPN3CYM0209`，`accepted`，前置 `T01 accepted`）**：一次性接入四大运行时结构化归一化——Codex（全实时通知 + 空缓冲最近 3 轮结构化历史回填）、Antigravity & Grok Build（ACP `toolCallId` 起止关联、入参/输出聚合、unified diff 与孤立完成帧兜底）、Claude Code（`stream_event`、`assistant.tool_use` 分类去重、`user.tool_result` 返回/报错与 `Edit`/`MultiEdit`/`Write` diff、`result` 耗时）及 `bootstrap/dependencies.py` 接线。主责审查 diff 并补强 Claude `content_block_stop` 重复关闭幂等保护。
  - **T03（`A01-T03` / 频道 `T4`，`前端开发` `0SHPN4PRG0235`，`accepted`）**：前端冻结协议类型守卫（`activityEvents.ts`）、WS 客户端 `?format=events` 协商与老服务端 `ready.protocol` 缺失自动降级 `ansi`（`memberTerminalClient.ts`）、活动流归约状态机（`activityStreamModel.ts`）、Conflua MCP 双语映射与嵌套 JSON 格式化（`confluaMcpSummary.ts`）、抽屉控制器（`useMemberTerminalDrawer.ts`）与 Node Vitest 单测。主责审查 diff 并补齐 `StepFinishedEvent.title` 对齐后端，并在端到端视觉走查后优化 `taskUpdateWithStatus` 去掉与标题内联状态重复的徽标。
  - **T04（`A01-T04` / 频道 `T5`，`前端开发` `0SHPN4PRG0235`，`accepted`，前置 `T03 accepted`）**：安全 Markdown 渲染（`activityMarkdown.ts`，禁原始 HTML 防 XSS）、7 个活动流子组件（`web/src/domains/room/terminal/`）、`MemberTerminalDrawer.vue` 活动流/原始日志/过滤/批量展开收起/顶部活跃计时条/智能贴底滚动/旧版 `xterm.js` 降级、`member-terminal.css` 明暗双主题与响应式布局、`AppIcon.vue` 图标及 `zh-CN.ts` / `en.ts` 双语词条。主责审查 diff 并补齐失败步骤 `error`/`output` 同文去重与剪贴板异常保护；真实浏览器移动端走查后优化 `<= 720px` 头部双行布局，避免关闭按钮被挤到第三行。
  - **T05（`A01-T05` / 频道 `T6`，`产品` `0SHPEARGW02KP`，`accepted`，前置 `T02`+`T04 accepted`）**：全仓后端静态检查、单测/线程测试/集成测试、前端格式/Lint/类型/单测/生产构建、真实 Chromium 端到端核验（Codex / Antigravity / Claude 多运行时、明暗双主题、桌面与移动端布局、旧 `?format=ansi` 降级兼容及退订资源归零）与本验证报告产出。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `tests/unit/infrastructure/terminal/test_hub.py`、`tests/unit/application/test_terminal_service.py` 与 `tests/thread/test_terminal_thread.py` 全部通过，验证了单锁原子快照+订阅、512 KiB/会话裁剪、64 会话 LRU、256 队列丢旧保新、`seed_events_if_empty` 实时优先及 `close_all()` 唤醒退出；WS 路由复用 `/api/channel/{channel_id}/member/{member_id}/terminal/stream` 并保留 LAN/Gate 代理兼容；真实浏览器 E2E 实测 `?format=events` 协商成功返回 `ready(protocol="events")` / `snapshot` / `event`，且不带参数连接同一端点返回 `ready(protocol="ansi")` 与 `818` 字节兼容 ANSI 二进制流。 |
| A02 | 通过 | `tests/unit/infrastructure/codex/test_terminal.py`、`tests/unit/infrastructure/acp/test_acp_terminal.py`、`tests/unit/infrastructure/claude/test_claude_terminal.py` 与 `test_protocol.py`（共 45 项定向单测）全绿，覆盖 Codex 实时事件与最近 3 轮结构化回填、ACP（Antigravity / Grok）`toolCallId` 关联与 unified diff、Claude `tool_use` 分类与 `user.tool_result` 返回/报错；真实 Chromium E2E 通过真实 `CodexEventNormalizer`、`AcpEventNormalizer` 与 `ClaudeEventNormalizer` 注入全链路渲染核验通过。 |
| A03 | 通过 | 后端 `tests/unit/infrastructure/terminal/test_conflua_mcp.py` 与前端 `web/tests/services/confluaMcpSummary.test.ts` 全绿，覆盖 Codex / ACP / Claude 跨运行时识别及全部专项 Conflua MCP 工具；真实浏览器核验 Codex 显示 `更新任务 T1 → 已完成  修复单测`（无重复状态徽标）、Agy 显示 `发送频道消息 #5  @1  @架构师 已完成检查，全部 5 项提交合规。`（原始 JSON 默认收起）、Claude 显示 `读取频道上下文（4 条消息）`，点击展开后展示 2 空格缩进 JSON。 |
| A04 | 通过 | 前端 `MemberTerminalDrawer.test.ts`、`activityStreamModel.test.ts`、`activityMarkdown.test.ts`、`memberTerminal.test.ts`、`i18n.test.ts` 全绿；真实 Chromium 核验：顶部忙碌活跃条与实时计时（`正在执行命令 uv run pytest tests/unit · 2s`）、已完成思考默认折叠且 `v-if` 惰性不渲染 DOM、成功步骤折叠与失败步骤高亮自动展开（且同文 `error`/`output` 去重）、文件变更红绿 Diff、计划卡就地刷新（`1/2`）、助手回复 Markdown 完整渲染且 `<script>`/`<img onerror>` XSS 字面转义未执行、`全部/精简` 过滤、`活动流/原始日志` 零 WS 重连切换、上翻推送新帧出现「回到底部 · 有新输出」浮钮并点击贴底、浅色/深色主题及 `390×844` 移动端零横向溢出双行头部布局、`Esc` 与关闭按钮退订后后端 `activeReservations == 0`；老服务端 `ready.protocol` 缺失降级 `xterm.js` 由 `MemberTerminalDrawer.test.ts` 与 `memberTerminal.test.ts` 单测覆盖通过。 |
| A05 | 通过 | 后端 `mypy`、`ruff check`、`ruff format --check`、`pytest tests/unit`（1111 项）、`pytest tests/thread/test_terminal_thread.py`（4 项）、`pytest tests/integration`（11 项）全绿；前端 `format`、`lint`、`typecheck`、`test`（114 文件 833 项，0 警告）、`build` 全绿；`git diff --check` 无告警；隔离 Chromium E2E 全断言通过且零残留进程/零污染工作区。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 452 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`1051 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit tests/thread/test_terminal_thread.py` | 通过（`1115 passed`） |
| `uv run --locked --no-sync pytest tests/integration` | 通过（`11 passed`） |
| `web/`: `corepack.cmd pnpm format` | 通过（`All matched files use Prettier code style!`） |
| `web/`: `corepack.cmd pnpm lint` | 通过（0 errors / 0 warnings） |
| `web/`: `corepack.cmd pnpm typecheck` | 通过（`vue-tsc --build` 0 errors） |
| `web/`: `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color` | 通过（`114 test files / 833 tests passed`，0 warnings） |
| `web/`: `corepack.cmd pnpm build` | 通过（`vue-tsc --build && vite build --mode prod`，6.55s） |
| `git diff --check` | 通过（0 输出、0 空白/冲突标记问题） |
| 真实 Chromium 浏览器全链路 E2E（隔离临时 FastAPI + `web/dist` + 真实三类归一化器与 `SessionTerminalHub`） | 通过（`ALL E2E ASSERTIONS PASSED!`，0 页面报错，0 API 报错，覆盖浅色/深色主题、Codex/ACP/Claude、清爽概览、Conflua MCP 摘要、Diff/JSON/Markdown/XSS、精简过滤、原始日志零重连、智能贴底、移动端 `390×844` 双行顶栏、关闭后 `activeReservations == 0` 及旧 `?format=ansi` 二进制流兼容；测试脚本与截图置于会话临时目录，未污染代码仓） |

## Risks and conclusion / 风险与结论

- **验收结论**：`A01`–`A05` 全部满足，端到端功能、视觉层次与全仓质量门禁均已通过，用户已于频道 `0SHPE6MT4019G` `seq: 18` 确认本地提交并合并回主目录。
- **已知边界与说明**：
  1. **不涉及重启后历史回填**：按已确认范围，ACP（Antigravity / Grok）与 Claude 仍仅使用进程内有界环形缓冲，服务重启前历史不落盘；Codex 保持空缓冲回填最近 3 轮结构化历史。
  2. **独立后续任务已登记**：抽屉内关键字搜索与底部快捷发消息已单列为频道任务 `T7`（`0SHPM6THG00EM`，状态 `todo`，依赖 `T1`），后续可独立排期实施。
  3. **真实上游 CLI 实机演练范围**：本次浏览器 E2E 挂载了真实的生产后端服务、前端生产包与 Codex / ACP / Claude 归一化器并按真实协议报文驱动，未在验收环境中直接启动收费/外部真实模型 CLI 进程；在真实频道成员运行期间如需进一步观察长会话流式手感，可在本地启动应用直接点开活跃成员「查看终端」体验。
- **待用户确认事项**：
  1. **是否授权提交 Git**：当前工作区变更保留在 `conflua/1215` 分支且尚未 `git commit`（参考提交信息：`feat(terminal): upgrade member terminal drawer to structured activity stream`）。
  2. **临时开发角色会话处置**：本次按 Lead 拉起的两个临时开发成员——`后端开发`（`0SHPN3CYM0209`，会话 `c6f873c5-633e-4cfc-b5e5-f85f1b232d3c`）与 `前端开发`（`0SHPN4PRG0235`，会话 `6153daee-2260-4347-a5d5-128bc62615a1`）均已完工待命，请确认保留复用（如后续直接用于 `T7`）还是移除/关闭。
