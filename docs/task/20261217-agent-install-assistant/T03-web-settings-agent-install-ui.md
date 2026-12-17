# Task / 子任务 T03：web-settings-agent-install-ui

最后修改时间: 2026-12-17 09:32:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：`docs/intent/20261217-agent-install-assistant.md`（`Accepted`）、`docs/plan/20261217-agent-install-assistant.md`（任务 ID：`T03`，对应频道 `T2` / `0SJ65PZA80045`，方案修订：`r1`）
- **交付与验收**：实现「设置 → 智能体」的检测状态展示、按系统展示原生与备选安装命令、显式授权确认弹窗（含代理提示与未保存代理处理）、一键安装/重装进度与增量日志及取消、装后自动刷新状态与模型、登录终端快捷入口、未安装态跳过模型加载、远端只读降级、中英文 i18n 及前端单元测试（验收归属：`A01`、`A02`、`A03`、`A04`、`A05`、`A06`）。
- **工作范围与直接依赖**：
  - 直接前置任务：无（基线 `ac95ef29`，严格遵循总计划第 2 节锁定契约，可与 `T01` 并行开发）。
  - 允许新增/修改的文件范围：
    - 新增：`web/src/services/agentSetupApi.ts`
    - 新增：`web/src/stores/agentSetup.ts`
    - 新增：`web/src/domains/settings/AgentInstallGuidePanel.vue`
    - 新增：`web/src/domains/settings/AgentInstallDialog.vue`
    - 修改：`web/src/domains/settings/AgentSettingsCard.vue`、`web/src/domains/settings/useAgentRuntimeModels.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
    - 新增/修改单测：`web/tests/services/agentSetupApi.test.ts`、`web/tests/stores/agentSetup.test.ts`、`web/tests/domains/settings/useAgentRuntimeModels.test.ts`、`web/tests/domains/settings/AgentSettingsCard.test.ts`（及按需 `AgentInstallGuidePanel.test.ts`）
  - 禁止修改范围：`src/`、`tests/`（归 `T01`/`T02`）、`help/`（归 `T04`）。
- **技术方案与检查**：
  1. **服务与 Store（`agentSetupApi.ts`、`stores/agentSetup.ts`）**：
     - 类型严格匹配总计划第 2.2 节 JSON 契约，请求透传 `{ local?: boolean }`（复用现有 `apiClient` 本地路由能力）；
     - Store 维护各 runtime 状态、运行中作业增量轮询（600ms + `after` 游标追加日志），切换设置 Tab 不丢安装进度；作业进入终态自动停止轮询并用返回 `agent` 刷新状态，触发模型刷新通知。
  2. **组件交互（遵循项目现有设计令牌、字号层级与无障碍规范）**：
     - `AgentSettingsCard.vue`：CLI 路径下展示检测状态、版本号、解析路径、「重新检测」、安装引导展开开关；`invalid_path` 且存在 `detectedDefaultPath` 时提供「使用检测路径」一键保存；
     - `useAgentRuntimeModels.ts`：新增可选 `enabled?: () => boolean`（默认 `true`，兼容既有单测）；当状态明确为 `missing` 或 `invalid_path` 时跳过拉模型，卡片在模型区展示清晰引导提示；安装完成或路径修正有效后立即恢复并刷新模型；
     - `AgentInstallGuidePanel.vue`：未安装/路径无效默认展开、已安装默认折叠（存在活跃/刚结束安装作业时保持展开）；展示按平台匹配的官方免 Node 安装命令（复制 + 官方文档外链）、前置依赖提醒（如 Windows Claude Code Git Bash）、本机一键安装/重装按钮（远端或 `canInstall === false` 时降级提示仅本机可用）、可折叠等宽日志与取消/重试、登录命令复制及本机「打开终端登录」按钮、可折叠「其他安装方式」；
     - `AgentInstallDialog.vue`：基于 `AppDialog`，清晰列出完整官方命令、来源域名、默认安装目录、代理透传状态；若代理输入框存在未保存的合法更改，提供先保存再安装逻辑（若非法则提示先修正代理格式），默认焦点在「取消」，确认按钮带 loading 态。
  3. **双语与测试**：
     - 完整补齐 `zh-CN.ts` 与 `en.ts` 词条，保持中英文键完全对称（满足现有 `web/tests/i18n.test.ts` 检查）；
     - 检查入口（`web/` 目录）：
       - `corepack.cmd pnpm run typecheck`
       - `corepack.cmd pnpm run lint`
       - `corepack.cmd pnpm run format`
       - `corepack.cmd pnpm run test`
       - `corepack.cmd pnpm run build`

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `r1` ｜ 分配编号 `A01-T03` ｜ 执行者 `前端开发`（`0SJ69D6RG03JD`，`antigravity/gemini-4-neon/high`）｜ 授权依据：频道 `0SJ620RDC01VH` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1217-2` ｜ 分支 `conflua/1217-2` ｜ 基线 `ac95ef29`
- 回报位置与渠道：写入本文件「Progress and submission / 进展与交付」并在 Conflua 频道 `0SJ620RDC01VH` 向 `@产品`（`0SJ62JMPR03GD`）汇报且引用派发消息。
- 接收记录：2026-12-17 09:12:00，执行者 `前端开发`（`0SJ69D6RG03JD`）已接收分配 `A01-T03`（频道 `T2` / `0SJ65PZA80045`），核对基线 `ac95ef29` 与分支 `conflua/1217-2` 一致，已将频道任务 `T2` 设为 `in_progress`。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部前端实现、双语词条与单元测试，并通过全部 5 项必跑检查（无阻塞，待主责审查验收）。
- 交付：
  - 新增：`web/src/services/agentSetupApi.ts`、`web/src/stores/agentSetup.ts`、`web/src/domains/settings/AgentInstallGuidePanel.vue`、`web/src/domains/settings/AgentInstallDialog.vue`
  - 修改：`web/src/domains/settings/AgentSettingsCard.vue`、`web/src/domains/settings/useAgentRuntimeModels.ts`、`web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts`
  - 新增/修改单测：`web/tests/services/agentSetupApi.test.ts`、`web/tests/stores/agentSetup.test.ts`、`web/tests/domains/settings/useAgentRuntimeModels.test.ts`、`web/tests/domains/settings/AgentSettingsCard.test.ts`
  - 范围核对：仅修改授权 `web/` 文件与本任务记录，未触碰 `src/`、`tests/`、`help/`，未执行 `git commit`。
- 版本和证据：
  - 工作区：`D:/SourceCodes/mywork/conflua-1217-2`（分支 `conflua/1217-2`，基线 `ac95ef29`，未提交工作区变更）。
  - 关键实现要点：
    1. `agentSetupApi.ts`：严格对齐总计划第 2.2 节 JSON 契约，完整封装 `/api/preferences/agents/setup`、`/{runtime}/setup`、`/{runtime}/install`（`POST { confirmed: true }` / `GET ?after=`）、`/{runtime}/install/cancel`、`/{runtime}/login-terminal`，全部透传 `{ local?: boolean }`；
    2. `stores/agentSetup.ts`：维护平台、权限、`items`、有界增量日志与 600ms `after` 轮询（切 Tab 不丢状态），支持刷新自动恢复运行中作业、409 `agent_install_in_progress` 自动接管轮询、终态更新快照并触发 `runtimeModels.invalidate` 与 `onInstallSucceeded` 回调；
    3. `useAgentRuntimeModels.ts`：新增可选 `enabled?: () => boolean`（默认 `true`，完全兼容既有单测），在检测状态为 `missing` / `invalid_path` 或首次探测期间跳过模型请求，并在安装成功或路径修正有效后立即恢复并触发 `loadAllModels(true)`；
    4. `AgentSettingsCard.vue`、`AgentInstallGuidePanel.vue`、`AgentInstallDialog.vue`：实现 CLI 状态行（已安装/版本号/解析路径/重新检测/指南开关、`invalid_path` + `detectedDefaultPath` 一键采用）、未安装默认展开/已安装默认折叠（含重装更新）、前置依赖提示（Git Bash 等）、授权确认弹窗（命令/域名/目录/代理/未保存代理先保存再装/非法代理拦截、默认焦点在「取消」）、进度与可折叠等宽日志及取消/重试、登录命令复制与本机「打开终端登录」、远端及 `canInstall === false` 只读降级；
    5. `zh-CN.ts` / `en.ts`：补齐全部状态、指南、弹窗、登录及错误码（`local_only_operation`、`agent_install_in_progress`、`agent_install_not_found`、`installer_unavailable`、`agent_not_installed`、`login_terminal_unavailable`、`install_cancelled`）中英文词条且键值与插值参数完全对称。
- 检查和验收（在 `web/` 目录执行，全部通过）：
  - `corepack.cmd pnpm run typecheck`：通过（退出码 `0`）
  - `corepack.cmd pnpm run lint`：通过（退出码 `0`）
  - `corepack.cmd pnpm run format`：通过（`All matched files use Prettier code style!`，退出码 `0`）
  - `corepack.cmd pnpm run test`：通过（`126 passed (126)` / `908 passed (908)`；新增及改动 5 个测试文件 19 个用例非静默复跑 0 警告）
  - `corepack.cmd pnpm run build`：通过（`vue-tsc --build && vite build --mode prod` 构建成功，退出码 `0`）
  - `git diff --check -- web/ docs/task/20261217-agent-install-assistant/T03-web-settings-agent-install-ui.md`：通过（退出码 `0`）
- 风险与未完成项：
  - 本次与后端 `T01`/`T02` 并行开发，前端单元测试基于总计划第 2.2 节锁定契约通过 adapter/mock 验证，尚未执行真实前后端联调与真实浏览器手工点击验收（留待 `T04` 集成阶段统一验证）。
  - 本机 worktree 恢复了 `web/node_modules`（`corepack.cmd pnpm install --frozen-lockfile`，未修改 `pnpm-lock.yaml`）。
