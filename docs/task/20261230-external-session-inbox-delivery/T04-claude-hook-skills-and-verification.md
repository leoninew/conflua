# Task / 子任务 T04：claude-hook-skills-and-verification

最后修改时间: 2026-12-30 22:59:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：`docs/intent/20261230-external-session-inbox-delivery.md`（`Accepted`）、`docs/plan/20261230-external-session-inbox-delivery.md`（`rev1`）；频道任务：待建。
- **交付目标与验收**：补齐 Claude Code 外部终端 `SessionStart` 身份注入 Hook、更新 `plugins/conflua` 协作 Skill 范式，并完成四端评估复核与最终验证报告，满足 `A02`、`A03`、`A06`、`A07`。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`、`T02`（Hook 与 Skill 文案可先并行起草，端到端实测依赖 `T02` 交付 `conflua inbox wait`）。
  - 可写文件边界：
    - `plugins/conflua/hooks.json` 与 `plugins/conflua/hooks/`（新建 Claude `SessionStart` Hook，验证仅对 Claude 生效不破坏其他端 manifest）
    - `scripts/agent.py` 与 `scripts/test_agent.py`（如插件 Hook 分发/校验需适配）
    - `plugins/conflua/skills/conflua/SKILL.md`、`plugins/conflua/skills/lead/SKILL.md`
    - `docs/verification/20261230-external-session-inbox-delivery.md`（验收阶段生成并回填实测证据）
- **实施步骤与检查入口**：
  1. 在 `plugins/conflua/` 实现跨平台（macOS/Linux/Windows）Claude Code `SessionStart` Hook，从 Hook stdin JSON 提取 `session_id` 并安全写入 `$CLAUDE_ENV_FILE`（`CONFLUA_SESSION_ID`），确保不污染 stdout、兼容空格与 Windows 路径，并通过 `scripts/test_agent.py` 校验多端插件打包一致性。
  2. 更新 `plugins/conflua/skills/conflua/SKILL.md` 与 `lead/SKILL.md`：写入外部主责推荐协作流（`hosting_mode="external"` + Worker 正常 `@主责` + 后台 `conflua inbox wait --watch-tasks`），明示 Antigravity / Claude / Codex / Grok 四端适用边界。
  3. 合流 `T01`–`T04` 后独立实测：
     - Antigravity 外部终端 + Conflua 托管 Worker 实测 `inbox wait` 自动唤醒与零撞车；
     - Claude Code `SessionStart` Hook 环境变量注入与 `inbox wait` 实测；
     - 核对全量质量门禁并产出 `docs/verification/20261230-external-session-inbox-delivery.md`。
  4. 必跑检查：`uv run --locked --no-sync pytest scripts/test_agent.py`、`make check`、全量单测与双端/Rust 契约测试、`git diff --check`。

## Delivery and evidence / 交付与验证证据

- **工作区与基线**：`/Users/hui/Documents/SourceCodes/conflua`（分支 `conflua/pure-rust`，基线 `28858435`）；频道任务 `T4`（`0SPJ2CWWM0EDH`）。
- **实际变更与偏差**：
  1. **Claude Code `SessionStart` Hook（跨平台且四端零污染）**：
     - 经本机实测 `claude plugin validate`、`agy plugin validate --strict` 与 `grok plugin validate` 对比：将 Claude Hook 放在包根 `hooks.json` 会导致 `agy --strict` 报解析错误，放在 `hooks/hooks.json` 会导致 `agy --strict` 报 `never loaded` 警告；落位在 `plugins/conflua/.claude-plugin/hooks.json` 并由 `scripts/agent.py sync` 在派生 `plugins/conflua/.claude-plugin/plugin.json` 中自动写入 `"hooks": "./.claude-plugin/hooks.json"`，可同时让 `claude`、`agy --strict`、`grok` 三端校验 100% 零报错零警告通过，且 `.codex-plugin/plugin.json` 与 `.antigravity-plugin/plugin.json` 零变更。
     - 新增 `plugins/conflua/hooks/export_session_id.py`（仅标准库，跨 macOS / Linux / Windows Git Bash）：读取 stdin JSON 的 `session_id`，严格用 `uuid.UUID` 校验并规范化为小写 UUID，以 LF 换行（`newline="\n"`）向 `$CLAUDE_ENV_FILE` 追加单引号安全转义的 `export CONFLUA_SESSION_ID='<uuid>'\n`；不写 stdout/stderr；`$CLAUDE_ENV_FILE` 未设置或入参非法/含注入字符时静默退出 0。
     - `plugins/conflua/.claude-plugin/hooks.json` 命令通过 `sh -c '...' -- "${CLAUDE_PLUGIN_ROOT}/hooks/export_session_id.py"` 传参（兼容含空格路径、无 `$CLAUDE_ENV_FILE` 时立刻 `exit 0` 短路不误伤非 Claude 客户端，并依次探测可用 `python3` / `python` / `py -3` 避开 Windows Store 占位 stub）。
  2. **`scripts/agent.py` 多端打包隔离与单测**：
     - `scripts/agent.py`：`CLIENT_PLUGIN_ROOT_FILES["claude"]` 纳入 `.claude-plugin/hooks.json`；`render_derived_files` 在存在 `.claude-plugin/hooks.json` 时确定性派生 `claude_manifest["hooks"] = "./.claude-plugin/hooks.json"`；`_collect_client_plugin_files` 当插件仅存在 Claude 专用 `.claude-plugin/hooks.json`（无包根 `hooks.json`）时，自动对 `agy` / `codex` / `grok` 跳过 `hooks/` 目录与 `.claude-plugin/hooks.json`，防止 Claude Hook 污染其他三端插件缓存与 AGY 暂存目录。
     - `scripts/test_agent.py`：新增 11 项回归单测（含合法 UUID 写入、含空格路径与实际 `hooks.json` 包装命令执行、9 类非法/注入 stdin 静默忽略、缺失 `CLAUDE_ENV_FILE` 静默退出、四端打包隔离与 Claude 缓存变更刷新、真实仓派生零漂移）。
  3. **Skill 协作范式更新**：
     - `plugins/conflua/skills/conflua/SKILL.md`（19,592 bytes < 24,000）：补充 `hosting_mode="external"` 参数与防碰撞/只读守卫说明，新增「外部非托管会话与收件箱」章节（`inbox pull` / `inbox wait --channel-id CH --watch-tasks -o json` / `inbox ack` 两段式零漏消息契约与 Antigravity / Claude Code / Codex / Grok Build 四端适用策略表）。
     - `plugins/conflua/skills/lead/SKILL.md`（9,256 bytes < 24,000）：新增外部终端主责标准协作流程，用 `hosting_mode="external"` + Worker 正常 `@主责` + 后台 `conflua inbox wait --channel-id <CH> --watch-tasks -o json` 取代“借道 `@用户` + 定时器轮询”。
  4. **范围说明**：按本波任务指令，仅完成插件 Hook、`scripts/agent.py` 适配、Skill 范式更新与对应单测；端到端联体验收报告（`docs/verification/20261230-external-session-inbox-delivery.md`）留交 T05 阶段合流后统一收口。
- **检查结果**：
  - `python3 scripts/agent.py sync`：通过（仅更新 `plugins/conflua/.claude-plugin/plugin.json`，其余 6 个派生文件保持 `up-to-date`）
  - `claude plugin validate plugins/conflua`：通过（`✔ Validation passed`，识别 `hooks: SessionStart`、`mcpServers: conflua`、`skills: 5`）
  - `agy plugin validate --strict plugins/conflua`：通过（`✔ Validation passed`，0 errors / 0 warnings，`hooks 0`）
  - `grok plugin validate plugins/conflua`：通过（`Plugin manifest is valid.`）
  - `uv run --locked --no-sync pytest scripts/test_agent.py -q`：**57 passed in 1.83s**
  - `uv run --locked --no-sync ruff check scripts/ plugins/conflua/hooks/export_session_id.py`：**All checks passed!**
  - `uv run --locked --no-sync ruff format --check scripts/ plugins/conflua/hooks/export_session_id.py`：**9 files already formatted**
  - `uv run --locked --no-sync mypy scripts/ plugins/conflua/hooks/export_session_id.py`：**Success: no issues found in 11 source files**
  - `git diff --check`：通过
- **风险与阻塞**：无阻塞。待 T01–T03 合流并由 T05 完成真实多端 `conflua inbox wait` 联体验收。
