# Task / 子任务 T05：integration-and-verification

最后修改时间: 2026-12-15 21:31:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-member-activity-drawer.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-member-activity-drawer.md`（任务 `T05`，方案修订 `r1`）
- 交付与验收：完成 `T01`–`T04` 合并后全仓前后端质量门禁回归、真实浏览器端到端核验（明暗双主题、活动流清爽概览、Conflua MCP 语义化摘要、原始日志切换、旧协议降级兼容、多运行时验证及无残留退订）并产出 `docs/verification/20261215-member-activity-drawer.md`（验收编号：`A05`）。
- 工作范围与直接依赖：
  - **直接前置任务**：`T02`（`backend-runtime-event-adapters`）与 `T04`（`web-activity-drawer-ui`）均已审查通过（`accepted`）。
  - **可写文件范围**：
    - `docs/verification/20261215-member-activity-drawer.md`（通过 SpecFlow 脚本生成并填写验收证据）
    - 如核验发现小范围偏差，由主责协调归口原任务或范围内修正并复验；严禁擅自执行 `git commit` / `git push`。
  - **共享约束**：隔离测试环境运行，不得污染用户既有数据库、运行中成员会话或留下残留进程/端口。
- 技术方案与检查：
  1. **全仓静态检查与测试门禁**：
     - 后端：
       - `uv run --locked --no-sync mypy src tests`
       - `uv run --locked --no-sync ruff check .`
       - `uv run --locked --no-sync ruff format --check .`
       - `uv run --locked --no-sync pytest tests/unit`
       - `uv run --locked --no-sync pytest tests/thread/test_terminal_thread.py`
     - 前端（`web/`）：
       - `corepack.cmd pnpm format`
       - `corepack.cmd pnpm lint`
       - `corepack.cmd pnpm typecheck`
       - `corepack.cmd pnpm test -- --reporter=default --silent=false --no-color`
       - `corepack.cmd pnpm build`
     - 仓库卫生：`git diff --check`
  2. **真实浏览器端到端核验清单**：
     - 入口与外壳：从成员树和成员详情页打开「查看终端」，验证 `Esc`、关闭、全屏、发送消息快捷 `@`、忙碌态一键打断、切频道/删除成员自动关闭；
     - 清爽概览体验：验证流式思考实时可见、完成后自动折叠；命令/工具起止合并，成功折叠、失败高亮自动展开；文件变更可展开红绿 Diff；计划卡就地刷新；助手正文 Markdown 完整渲染且支持复制；
     - Conflua MCP 语义化摘要：触发实际或隔离模拟的 `message_publish` / `member_context` / `task_update` 调用，核对主行显示人话摘要而非转义 JSON 墙，展开后可查看格式化 JSON；
     - 视图与滚动交互：验证「活动流 ↔ 原始日志」无重连切换、「全部 ↔ 精简」过滤、一键全部展开/收起、上翻暂停贴底与「回到底部」浮钮、清屏与重连；
     - 主题与兼容：核验浅色 / 深色主题视觉层次与可读性、移动端窄屏布局、多运行时输出（至少覆盖本机可用 Codex 及 ACP/Claude 运行时）及旧版 `?format=ansi` 兼容路径；
     - 清理确认：关闭抽屉后核对后端订阅计数归零、底层智能体会话不受影响、测试临时进程/端口零残留。
  3. **产出验证报告**：
     - 运行 `python "<specflow-skill>/scripts/create_document.py" verification 20261215-member-activity-drawer --project "D:\SourceCodes\mywork\conflua-1215"` 并完整填入实际命令、结果、逐项 `A01`–`A05` 核对结论与遗留风险。

## Handoff and reception / 交接与接收

- 分配与授权：分配编号 `A01-T05` / 频道任务 `T6`（`0SHPM5W7M01WX`），由主责 `产品`（`0SHPEARGW02KP`）在 `T02`、`T04` 全部验收通过后统筹执行
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1215`（分支 `conflua/1215`，基线 `8b5c02f`），前置版本 `T01`–`T04` 全部 `accepted`
- 回报位置与渠道：已写入本文档「进展与交付」与 `docs/verification/20261215-member-activity-drawer.md`，并在 Conflua 频道 `0SHPE6MT4019G` 向 `用户`（`0SHPE73R0037M`）汇报最终验收结果
- 接收记录：`2026-12-15 21:12:00` 由主责接手启动全仓门禁回归与真实 Chromium 端到端实测

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全仓后端/前端质量门禁回归、真实 Chromium 端到端核验与视觉走查，并产出验证报告，无阻塞。
- 交付：
  - 新增验证报告 `docs/verification/20261215-member-activity-drawer.md`；
  - 真实浏览器视觉走查中发现并现场顺手修复两处体验细节：`web/src/services/terminal/confluaMcpSummary.ts`（+ 单测 `confluaMcpSummary.test.ts`）移除 `taskUpdateWithStatus` 与标题重复的状态徽标；`web/src/domains/room/MemberTerminalDrawer.vue` 与 `member-terminal.css` 优化 `<= 720px` 移动端双行顶栏布局（关闭按钮锚定首行右侧，活动流切换控件独占第二行），随后全量复跑前端门禁、生产构建与 Chromium E2E 全部通过。
- 版本和证据：工作区当前未提交（`git status --short` 仅含本次变更文件，零临时脚本残留），全套检查输出与 `A01`–`A05` 逐项证据已记录于 `docs/verification/20261215-member-activity-drawer.md`。
- 检查和验收：后端 `mypy`（452 文件 0 问题）、`ruff check`、`ruff format --check`（1051 文件）、`pytest tests/unit tests/thread/test_terminal_thread.py`（1115 passed）、`pytest tests/integration`（11 passed）；前端 `format`、`lint`、`typecheck`、`test`（114 文件 833 passed，0 警告）、`build`；`git diff --check`；真实 Chromium E2E（Codex / ACP / Claude、明暗主题、桌面与 `390×844` 移动端、`activeReservations == 0` 及旧 `?format=ansi` 二进制流兼容）全绿。
- 风险与未完成项：无阻塞项；按要求未执行 `git commit` / `git push`，且保留两个临时开发成员等待用户指示去留。
