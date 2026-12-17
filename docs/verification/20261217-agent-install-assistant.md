# Verification / 验证：agent-install-assistant

最后修改时间: 2026-12-17 09:42:00

## Review status / 审查状态

Draft（全量前后端门禁、构建与只读实机探测冒烟已由主责独立复验通过，待用户终审与授权提交）

## Scope and integration / 范围与集成

- **意图与计划对齐**：完整覆盖 `docs/intent/20261217-agent-install-assistant.md`（`Accepted`）与 `docs/plan/20261217-agent-install-assistant.md`（`Accepted`，修订 `r1`）全部 6 项验收标准（`A01`–`A06`），无范围外修改（未改动数据库表结构、CLI/MCP 命令、Go Gate 或 Android 原生壳；未执行 `git commit` / `git push`）。
- **工作区与基线**：`D:/SourceCodes/mywork/conflua-1217-2`（分支 `conflua/1217-2`，基线 `ac95ef29`）。
- **子任务有效交付与集成核对**：
  - `T01`（频道 `T1` / `A01-T01`，`后端开发` `0SJ69C0E400KY`）：已审查验收通过。新增 `application/{dto,errors,agent_setup}` 与 `infrastructure/agent_setup/{catalog,locator,runner}.py`，统一改造 `codex/rpc.py`、`acp/rpc.py`、`claude/protocol.py`、`bootstrap/plugin_sync.py` 路径回退，新增 `sync_host_plugin_async` 与 36 项后端单测。
  - `T02`（频道 `T3` / `A01-T02`，`后端开发` `0SJ69C0E400KY`）：已审查验收通过。新增 `interfaces/http/preferences/agent_setup_routes.py`（6 端点 + 严格本机回环/同源 `Origin` 守卫）与 20 项 HTTP 单测，接入 `routes.py`、`middleware.py`（免 DB 事务）、`exception_handlers.py`（6 类错误码映射）、`preferences/routes.py`（改配置失效缓存）、`bootstrap/{dependencies,http,desktop}.py`（lifespan 清理残留子进程 + 仅冻结态桌面端回调触发单端插件同步）。
  - `T03`（频道 `T2` / `A01-T03`，`前端开发` `0SJ69D6RG03JD`）：已审查验收通过。新增 `agentSetupApi.ts`、`stores/agentSetup.ts`、`AgentInstallGuidePanel.vue`、`AgentInstallDialog.vue`，改造 `AgentSettingsCard.vue`、`useAgentRuntimeModels.ts` 与中英 `i18n`，新增/补充 4 组前端单测。
  - `T04`（频道 `T4`，主责 `产品` `0SJ62JMPR03GD`）：已完成真实 diff 跨端契约核对，顺手补齐 3 项细分错误码（`install_download_failed` / `install_timeout` / `install_failed`）双语映射、`pluginSyncTriggered` 装后提示与 `status === "installed"` 模型刷新守卫，同步更新中英文帮助文档 `help/content/getting-started/agents.md` 与 `help/content/en/getting-started/agents.md`，并独立复跑全部门禁、生产构建与只读实机探测冒烟。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | 四端检测状态（`installed`/`missing`/`invalid_path`）、版本号与解析路径均已实现并在 `AgentSettingsCard.vue` 呈现；Windows 实机只读冒烟成功探测 `codex 0.178.0`、`agy 1.5.32`、`grok 1.0.112`、`claude 2.1.348`（含 Git Bash `satisfied=true`）；四大 runtime 与 `plugin_sync.py` 统一复用官方默认目录与刷新后 PATH 回退；`invalid_path + detectedDefaultPath` 支持一键采纳路径（`test_agent_setup_runner.py`、`AgentSettingsCard.test.ts`）。 |
| A02 | 通过 | 后端 `catalog.py` 按 `windows`/`macos`/`linux` 维护 4 端官方免 Node 原生命令、官方文档与备选方式（`npm`/`brew`/`winget`）；前端 `AgentInstallGuidePanel.vue` 实现未安装默认展开、已安装默认折叠且支持「重新安装 / 更新」与一键复制（`test_agent_setup_runner.py`、`AgentSettingsCard.test.ts`）。 |
| A03 | 通过 | 点击安装/重装必须经 `AgentInstallDialog.vue` 确认（展示完整命令、官方域名、默认目录与代理状态，默认焦点在取消）并发送 `{"confirmed": true}`；后端强制校验 `StartAgentInstallRequest(extra="forbid", strict=True)` 且仅从静态白名单拼装命令；`agent_setup_routes.py` 对 `conflua_remote`、非回环 IP、非法或多值 `Origin` 一律拦截返回 `403 local_only_operation`（`test_agent_setup_routes.py` 9 类守卫矩阵通过）。 |
| A04 | 通过 | 安装引擎支持单智能体并发互斥（`409 agent_install_in_progress`）、600s 超时、400 行/500 字符有界缓冲与 `after` 增量轮询（600ms）、Windows `taskkill /T /F` 与 POSIX `os.killpg` 进程树取消、`lifespan` 关闭清理；自动透传已保存 `HTTPS_PROXY`（Windows 优先 `pwsh` 或 PowerShell 5.1 包装脚本设置 `Tls12` + `DefaultWebProxy`，Codex 注入 `CODEX_NON_INTERACTIVE=1`）；装完强制重探测、刷新模型，并在冻结态桌面端异步触发 `sync_host_plugin_async`（`test_agent_setup_service.py`、`test_agent_setup_runner.py`、`test_agent_setup_routes.py`、`agentSetup.test.ts`）。 |
| A05 | 通过 | 指南与装后态均提供登录/校验命令复制，本机支持时提供白名单「打开终端登录」（透传代理，不可用返回 `503 login_terminal_unavailable`）；当状态明确为 `missing` / `invalid_path` 时 `useAgentRuntimeModels` 跳过模型请求并展示引导文案，安装成功且检测为 `installed` 后自动触发 `loadAllModels(true)`（`useAgentRuntimeModels.test.ts`、`AgentSettingsCard.test.ts`）。 |
| A06 | 通过 | 中英文 `i18n`（含 `tests/i18n.test.ts` 键值对称性检查）与中英文帮助文档同步完成；全量后端/前端门禁与生产构建、以及 `git diff --check` 全绿；所有测试均使用 mock/fake subprocess 与临时目录，无真实外部安装或污染用户配置目录。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过：`Success: no issues found in 474 source files` |
| `uv run --locked --no-sync ruff check .` | 通过：`All checks passed!` |
| `uv run --locked --no-sync ruff format --check .` | 通过：`1103 files already formatted` |
| `uv run --locked --no-sync pytest tests/unit` | 通过：`1284 passed in 31.65s`（含 `test_agent_setup_service.py` 8 项、`test_agent_setup_runner.py` 26 项、`test_agent_setup_routes.py` 20 项、`test_plugin_sync.py` 新增 2 项） |
| `web/`: `corepack.cmd pnpm run format` | 通过：`All matched files use Prettier code style!` |
| `web/`: `corepack.cmd pnpm run lint` | 通过（退出码 `0`） |
| `web/`: `corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build`，退出码 `0`） |
| `web/`: `corepack.cmd pnpm run test` | 通过：`126 passed (126)` / `908 passed (908)` |
| `web/`: `corepack.cmd pnpm run build` | 通过（`vue-tsc --build && vite build --mode prod`，32.11s） |
| 只读实机探测冒烟（`LocalAgentEnvironmentInspector().probe`） | 通过：Windows 本机 4 端均正确识别路径与版本（`codex 0.178.0`、`agy 1.5.32`、`grok 1.0.112`、`claude 2.1.348` + `git-bash: true`） |
| `git diff --check` | 通过（退出码 `0`） |
| 真实外部网络一键安装脚本实跑 / macOS & Linux 实机验证 | 未运行：按测试红线不在验收环境向真实本机执行第三方覆盖安装脚本，且当前环境为 Windows；脚本 URL 连通性与非交互参数已于需求阶段只读核验，三平台命令构建/代理包装/取消逻辑均由单元测试覆盖。 |

## Risks and conclusion / 风险与结论

- **剩余风险与后续关注**：
  1. 若未来某厂商变更官方安装脚本 URL 或默认安装目录，仅需同步更新单一白名单文件 `src/conflua/infrastructure/agent_setup/catalog.py` 与 `locator.py`；
  2. macOS / Linux 上的终端拉起与 Shell 脚本真实安装流建议在后续对应平台发版回归时顺带抽测一次；
  3. 桌面端界面交互建议用户在本地运行 `make desktop` 打开「设置 → 智能体」直观确认视觉排版后授权提交。
- **验收结论**：全部 4 项子任务均已审查验收通过，前后端全量门禁与生产构建全绿，满足交付条件，等待用户终审与提交授权。
- **建议提交信息**：
  - `feat(settings): add agent CLI detection, install guides, and confirmed local installer`
