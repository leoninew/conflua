# 子任务 T03｜接通 Claude Code 用户入口与协作文档

最后修改时间: 2026-12-02 13:47:30

## 审查状态

Accepted（方案修订 2；2026-12-02 频道 `seq: 7` 获实施授权，基线 `fcdf580`）。

## 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261202-claude-code-integration.md)、[总计划](../../plan/20261202-claude-code-integration.md)（任务 `T03`，方案修订 2）。
- 交付与验收：在 HTTP、CLI、MCP、Web UI、i18n、帮助文档与 Conflua Skill 中完整暴露 `claude` 运行时与可操作错误提示（归属 A04）。
- 直接依赖：`T02` 已接受的后端类型、配置、驱动与恢复码交付。
- 可写文件范围：
  - 后端接口层：`src/conflua/interfaces/client.py`、`src/conflua/interfaces/mcp.py`、`src/conflua/interfaces/http/exception_handlers.py`、`src/conflua/interfaces/cmds/{channel,member,preferences,session}.py`
  - Web 前端：`web/src/services/{roomApi,preferencesApi,runtimeRegistry,api,memberTerminal}.ts`、`web/src/stores/preferences.ts`、`web/src/components/{AppIcon.vue,BrandIcons.ts}`、`web/src/domains/room/{MessageDetails.vue,RoomComposer.vue}`、`web/src/i18n/{zh-CN,en}.ts`
  - 文档与 Skill：`README.md`、`help/content/guide/quickstart.md`、`plugins/conflua/skills/conflua/SKILL.md`
  - 测试：`tests/unit/interfaces/test_preferences.py`、`tests/unit/interfaces/test_runtime_interfaces.py`、`web/tests/services/{api,runtimeRegistry}.test.ts`、`web/tests/stores/preferences.test.ts`
- 技术方案与检查：
  1. 对齐 Grok 接入模式，在 CLI（`--runtime claude`、`preferences set --claude-*`）与 MCP 工具参数/描述（`claude_path`、`claude_permission`、`claude_models`、`claude_https_proxy`）完整接线。
  2. 在 `ConfluaClient._raise_http_error` 与 Web `describeApiError` 映射 `check_claude_cli` / `check_claude_login` 中英文固定文案；在 `RUNTIME_REGISTRY` 注册 `claude` 与 3 档权限选项（`full-access` 置首并作默认）及 Claude 品牌图标；同步将 Web `stores/preferences.ts` 中 Grok 默认权限与 `runtimeRegistry.ts` 选项顺序对齐为 `full-access` 优先。
  3. 更新 `plugins/conflua/skills/conflua/SKILL.md` 说明 `claude` 的会话、权限、MCP 身份与忙碌延后投递行为。
  4. 检查：后端接口与偏好单测、`mypy`、`ruff`，以及 `cd web && corepack pnpm run typecheck && corepack pnpm run lint && corepack pnpm run format:check && corepack pnpm run test`。

## 交接与接收

- 分配与授权：有效分配 `T03-20261202-fe-01`，执行者 `前端开发（0SDDQ6FAW021S）`，依据频道 `0SDD6VWA80059` `seq: 11`（`架构` 按 `seq: 9` 授权并行派发前端、文档与 Skill 部分）。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `fcdf580`（`develop`），按已锁定的方案修订 2 契约与 `T02` 物理隔离并行推进。
- 回报位置与渠道：写入本文件“进展与交付”，并通过 Conflua 频道 `0SDD6VWA80059` 定向回报 `架构（0SDD6ZB5W01X7）`。
- 接收记录：2026-12-02 13:40:41 `前端开发（0SDDQ6FAW021S）` 接收 `T03-20261202-fe-01`，核对基线 `fcdf580` 与 `914e741` 参考改动后直接实施 Web UI、i18n、品牌图标、错误恢复映射、前端单测及文档/Skill 更新（严守隔离边界，未修改 `src/**` 与 `tests/**`）。

## 进展与交付

- 进展与阻塞：`T03-20261202-fe-01`（Web 前端、前端单测、`README.md`、`help/content/guide/quickstart.md`、`plugins/conflua/skills/conflua/SKILL.md`）已全部完成且实跑通过，无阻塞。
- 交付：
  1. **Web 运行时与偏好契约**：
     - `web/src/services/roomApi.ts`：`AgentRuntime` 扩展为 `"codex" | "antigravity" | "grok" | "claude"`。
     - `web/src/services/preferencesApi.ts`：新增 `ClaudePermission = "full-access" | "accept-edits" | "default"`、`AgentPreferences.claude` 与 `DEFAULT_AGENT_PREFERENCES.claude`（`path: "claude"`、`permission: "full-access"`、`models: []`）；同步将 `DEFAULT_AGENT_PREFERENCES.grok.permission` 对齐为 `"full-access"`。
     - `web/src/services/runtimeRegistry.ts`：注册 `claude`（展示名 `"Claude Code"`，权限顺序 `full-access` → `accept-edits` → `default`，不暴露 `plan`），并将 `grok` 权限顺序调整为 `full-access` 在前、`default` 在后。
     - `web/src/stores/preferences.ts`：`cloneDefaultAgents()` 与 `apply()` 补全 `claude` 默认值与深拷贝逻辑（默认 `"full-access"`，同时对齐 `grok` 默认 `"full-access"`）。
     - 复核 `web/src/services/memberTerminal.ts`、`web/src/domains/room/{MessageDetails.vue,RoomComposer.vue}` 等全量引用点：已由 `RUNTIME_REGISTRY` / `AGENT_RUNTIMES` / `isAgentRuntime` 统一驱动，无需重复硬编码。
  2. **品牌图标、i18n 与 HTTP 503 错误恢复映射**：
     - `web/src/components/BrandIcons.ts` 与 `web/src/components/AppIcon.vue`：新增单色 `currentColor` SVG 图标 `ClaudeBrandIcon`（12 瓣 Anthropic/Claude 星芒造型，24×24 视框适配明暗主题），并注册图标键 `claude`。
     - `web/src/services/api.ts`：`describeApiError` 支持 `session_model_unavailable` 下 `recovery` 码 `check_claude_cli` 与 `check_claude_login` 映射（与 `check_grok_cli` / `check_grok_login` 共用白名单集合）。
     - `web/src/i18n/{zh-CN,en}.ts`：补全 `setup.runtimeClaude`、`settings.claudeSection`、`settings.permissions.claude.{fullAccess,acceptEdits,default}` 及 `errors.{check_claude_cli,check_claude_login}` 中英文文案。
  3. **前端单测**：
     - `web/tests/services/runtimeRegistry.test.ts`：校验 4 个运行时顺序 `["codex", "antigravity", "grok", "claude"]`、调整后的 Grok 权限顺序与 Claude 权限顺序，以及 `zh-CN`/`en` 文案完整性。
     - `web/tests/services/api.test.ts`：覆盖 `grok` 与 `claude` 的 `check_*_cli`、`check_*_login` 503 `recovery` 本地化与未知 `recovery` 回退。
     - `web/tests/stores/preferences.test.ts`：校验 `grok` 与 `claude` 默认 `"full-access"`、`claude` 偏好读写（含 `HTTPS_PROXY`）以及变更 `claude.models` 触发活跃会话模型缓存失效。
     - `web/tests/domains/room/memberSessionName.test.ts`：补充 `grok`、`claude` 的 `memberMarkerIcon` 断言。
  4. **文档与 Skill**：
     - `README.md`：更新受支持智能体列表（Codex、Antigravity、Grok Build、Claude Code）与 CLI 前提说明（`claude`）。
     - `help/content/guide/quickstart.md`：补充 Claude Code 安装、认证检查（`claude auth status`）、设置项、添加成员与忙碌排队/恢复说明。
     - `plugins/conflua/skills/conflua/SKILL.md`：补全 `claude` 运行时身份识别（`CONFLUA_SESSION_ID`）、`member_add`/`member_bind`/`session_models`/`member_sessions`/`member_resume`/`member_remove`/`channel_skills`/`member_mcp` 说明、偏好参数（`claude_path`、`claude_permission`、`claude_models`、`claude_https_proxy`，同步将 `grok_permission` 选项顺序更新为 `full-access|default`）以及 `stream-json` 托管进程忙碌延后投递说明。
- 版本和证据：基线 `fcdf580` 上未提交工作区变更（仅限 `web/**`、`README.md`、`help/content/guide/quickstart.md`、`plugins/conflua/skills/conflua/SKILL.md` 及本任务文档，未执行 `git commit` / `git push`）。
- 检查和验收：
  - `cd web && corepack pnpm run typecheck`（`vue-tsc --build`）：通过（exit code 0）。
  - `cd web && corepack pnpm run lint`（`eslint .`）：通过（exit code 0）。
  - `cd web && corepack pnpm run format`（`prettier --check .`，注：`web/package.json` 脚本名为 `format`，对应 `prettier --check .`；原指派中的 `format:check` 脚本不存在）：通过（`All matched files use Prettier code style!`）。
  - `cd web && corepack pnpm run test`（`vitest run`）：**52 个测试文件、387 项单测全部通过**（exit code 0）。
- 风险与未完成项：
  - 本交付仅覆盖 `T03-20261202-fe-01`（前端、单测、文档与 Skill）；`T03` 原规划中的 Python 接口层（`src/conflua/interfaces/**`、`tests/unit/interfaces/**`）由 `后端开发` 按隔离分工并行交付或后续联调核验。
  - 需核对 HTTP 503 错误摘要继续保持通用 `"Service Unavailable"`，仅通过可选 `recovery` 字段在调用方展示具体中英文提示（已在前端 `api.test.ts` 用模拟 503 响应验证）。
