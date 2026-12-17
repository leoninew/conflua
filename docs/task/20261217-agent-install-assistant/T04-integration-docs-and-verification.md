# Task / 子任务 T04：integration-docs-and-verification

最后修改时间: 2026-12-17 09:42:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：`docs/intent/20261217-agent-install-assistant.md`（`Accepted`）、`docs/plan/20261217-agent-install-assistant.md`（任务 ID：`T04`，对应频道 `T4` / `0SJ65S190030A`，方案修订：`r1`）
- **交付与验收**：由主责逐项审查 `T01`、`T02`、`T03` 真实 diff 与前后端契约逐字段一致性，同步更新中英文帮助文档，执行全量前后端质量门禁与构建复验，生成并填写 `docs/verification/20261217-agent-install-assistant.md`（验收归属：`A01`–`A06`）。
- **工作范围与直接依赖**：
  - 直接前置任务：`T01`、`T02`、`T03`（全部审查验收通过）。
  - 允许新增/修改的文件范围：
    - 修改：`help/content/getting-started/agents.md`、`help/content/en/getting-started/agents.md`（同步说明设置页自动检测、免 Node 原生安装指引、一键授权安装与打开终端登录）
    - 新增：`docs/verification/20261217-agent-install-assistant.md`
    - 同步更新总计划执行状态、分配历史与审查结论：`docs/plan/20261217-agent-install-assistant.md`
    - 仅在发现集成契约微偏差时协调修复并复验
- **技术方案与检查**：
  1. 对照总计划第 2 节锁定契约逐项核对后端 DTO 别名、路由路径、HTTP 状态码、错误码与前端 `agentSetupApi.ts` / `agentSetup.ts` / i18n 错误映射完全一致；
  2. 核对安全边界：远端 `conflua_remote` / 非回环 IP / 非回环 `Origin` 无法触发安装、取消或打开终端；无任意命令注入入口；测试未污染用户真实配置目录；
  3. 同步更新中英帮助文档 `help/content/getting-started/agents.md` 与 `help/content/en/getting-started/agents.md`；
  4. 独立复跑全量门禁：
     - 后端：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit`
     - 前端（`web/`）：`corepack.cmd pnpm run typecheck`、`corepack.cmd pnpm run lint`、`corepack.cmd pnpm run format`、`corepack.cmd pnpm run test`、`corepack.cmd pnpm run build`
     - 卫生检查：`git diff --check`
  5. 落盘验证报告 `docs/verification/20261217-agent-install-assistant.md`，向用户汇报验收结果并附建议提交信息（未经用户明确授权不执行 `git commit` / `git push`）。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1` ｜ 分配编号 `A01-T04` ｜ 执行者 `产品`（`0SJ62JMPR03GD`）｜ 授权依据：频道 `0SJ620RDC01VH` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1217-2` ｜ 分支 `conflua/1217-2` ｜ 前置 `T01`、`T02`、`T03` 均已审查验收通过
- 回报位置与渠道：落盘 `docs/verification/20261217-agent-install-assistant.md`，在 Conflua 频道 `0SJ620RDC01VH` 向 `@用户`（`0SJ62141R00QT`）汇报整体验证结论。
- 接收记录：2026-12-17 09:40:59，主责 `产品`（`0SJ62JMPR03GD`）接收 `T04`（频道 `T4` / `0SJ65S190030A`）并设为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部集成审查、帮助文档同步、全量独立门禁复跑与验证报告落盘，无阻塞。
- 交付：
  - 修改：`help/content/getting-started/agents.md`、`help/content/en/getting-started/agents.md`（同步设置页智能体自动检测、官方免 Node 原生安装、授权一键安装与打开终端登录说明）
  - 集成微调：`web/src/i18n/{zh-CN,en}.ts`（补齐 `install_download_failed` / `install_timeout` / `install_failed` 与 `jobSucceededDetectedWithPluginSync` 双语词条）、`web/src/domains/settings/AgentInstallGuidePanel.vue`（展示插件同步提示）、`web/src/domains/settings/AgentSettingsCard.vue`（仅在检测到 `installed` 时装后自动刷新模型）
  - 新增验证报告：`docs/verification/20261217-agent-install-assistant.md`
  - 同步总计划：`docs/plan/20261217-agent-install-assistant.md`
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1217-2`（分支 `conflua/1217-2`，基线 `ac95ef29`，未提交）。
- 检查和验收：全量后端 `mypy`（474 文件）/ `ruff check` / `ruff format --check` / `pytest tests/unit`（1284 passed）、全量前端 `format` / `lint` / `typecheck` / `test`（126 文件 908 passed）/ `build`（prod）、只读实机探测冒烟与 `git diff --check` 全部通过，详见 `docs/verification/20261217-agent-install-assistant.md`。
- 风险与未完成项：真实第三方覆盖安装脚本实跑及 macOS/Linux 实机验证未在本机执行（详见验证报告）；未执行 `git commit` / `git push`，待用户终审授权。
