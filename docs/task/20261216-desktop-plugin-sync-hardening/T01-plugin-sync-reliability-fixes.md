# Task / 子任务 T01：plugin-sync-reliability-fixes

最后修改时间: 2026-12-16 08:06:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[20261216-desktop-plugin-sync-hardening.md](../../intent/20261216-desktop-plugin-sync-hardening.md) / [20261216-desktop-plugin-sync-hardening.md](../../plan/20261216-desktop-plugin-sync-hardening.md)；任务 ID：`T01`；方案修订：1
- 交付与验收：修复 `src/conflua/bootstrap/plugin_sync.py` 的 5 项可靠性缺陷并补全测试与隔离实测证据，覆盖 `A01`–`A06`
- 工作范围与直接依赖：
  - **可写代码文件**：`src/conflua/bootstrap/plugin_sync.py`、`tests/unit/bootstrap/test_plugin_sync.py`
  - **可写文档章节**：本文档 `## Handoff and reception`（接收记录）与 `## Progress and submission`
  - **禁止修改**：`agent.json`、`plugins/conflua/**`、`scripts/agent.py`、`web/**`、`mobile/**`、`gate/**`、其他业务模块；严禁修改用户真实 `~/.codex`、`~/.claude`、`~/.grok`、`~/.gemini`；严禁执行 `git commit` / `git push`
  - **直接前置依赖**：无（当前工作区干净，基线为 `develop` `79dbdb3e`）
- 技术方案与检查：
  1. **隔离实机探针（只读/临时目录，不动真实配置）**：
     - 独立 `GROK_HOME` 核实 `grok --no-auto-update plugin disable conflua` 后 `plugin list --json` 的精确字段；
     - 独立 `CLAUDE_CONFIG_DIR` 核实同版本换源刷新（`uninstall` + `install`）及禁用态恢复命令；
     - 独立 `CODEX_HOME` 核实同版本换源 `plugin add` 是否刷新缓存内 `.codex-plugin/mcp.json`，以及 `old_stage` 被删除时 `codex` 查询命令的表现。
  2. **实现 `A01`–`A05`**（详见总计划 `Technical decisions`）：
     - `A02`：`HostCli.run()` 失败附带精炼有界 `stderr`（空则 `stdout`，最多 3 行 / 300 字符）；
     - `A01`：`agy` Windows（`sys.platform == "win32"`）遇 `Access is denied` / `being used by another process` 先在 deadline 预算内短退避重试，仍锁且通过目录安全校验（绝对路径、非 symlink/junction、目录名为 `conflua`、存在合法 `.antigravity-plugin/plugin.json` 且 `name == "conflua"`）时回退 `_sync_directory_in_place`（跳过字节一致文件、原子替换变更文件+短重试、清理残留文件与空目录、不跟随链接）；
     - `A03`：`installed_version == bundled_version` 且 `host.name != "agy"` 时，仅当当前解析出的 CLI 可执行文件存在、且已安装插件中的 `conflua` MCP `command` 为磁盘上已不存在的绝对路径（或 Codex 已装 `source.path` / Grok 已装 `path` 目录已不存在）时，触发同版本自愈刷新并保持 `enabled` 状态；否则保持严格只读跳过；
     - `A04`：`_codex_install()` 仅当 `old_stage.exists()` 时调用 `_check_marketplace(old_stage)`，保留防劫持自定义市场守卫的同时容忍旧目录已删除；
     - `A05`：识别并在升级/修复重装后保留 Grok 禁用态（`plugin disable conflua`）与回查断言。
  3. **单测与门禁检查**：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/bootstrap/test_plugin_sync.py tests/unit/bootstrap/test_desktop.py -q`
     - `uv run --locked --no-sync pytest tests/unit -q`
     - `git diff --check`
  4. **风险提示**：
     - 实测确认 `agy` CLI 忽略 `GEMINI_CONFIG_DIR`/`AGY_CONFIG_DIR`（直接读 `USERPROFILE`），因此**绝不要**对真实环境直接跑 `agy plugin install`；`agy` 锁冲突重试与原地同步用单元测试及独立临时目录验证即可。
     - 保持 `test_existing_plugin_that_does_not_need_upgrade_is_read_only` 等全部既有单测语义不回归。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `Tasks and coordination` `T01` 行；分配编号 `T01-20261216-001`；频道任务 `T1`（`0SHVEQJVM0076`）；执行者 `后端开发（0SHVENQN802ST）`；授权来源：频道 `0SHQWAJKG02B9` 消息 `seq: 33`
- 工作区、基线和前置版本：`D:\SourceCodes\mywork\conflua`，分支 `develop`，基线提交 `79dbdb3ecf63f3767388685013ee7ffe24b9aadc`（工作区干净）
- 回报位置与渠道：写入本文档 `## Handoff and reception`（接收记录）与 `## Progress and submission`，并通过 Conflua 频道 `0SHQWAJKG02B9` 调用 `message_publish` `@测试2`（`0SHQWQRNM00NA`）汇报
- 接收记录：2026-12-16 07:57:00 由 `后端开发（0SHVENQN802ST）` 接收并开始执行；已核对有效分配编号 `T01-20261216-001`、频道任务 `T1`（`0SHVEQJVM0076`，已更新为 `in_progress`）、工作区 `D:\SourceCodes\mywork\conflua`、分支 `develop` 与基线 `79dbdb3ecf63f3767388685013ee7ffe24b9aadc`（工作区仅含主责 SpecFlow 文档改动）。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部 5 项可靠性修复（`A01`–`A05`）、单元测试扩充、隔离宿主实机探针与端到端验证及全套后端质量门禁；无阻塞，已交付待主责审查与验收（未执行 `git commit` / `git push`）。
- 交付：
  - 代码变更（基线 `develop` `79dbdb3ecf63f3767388685013ee7ffe24b9aadc`）：
    - `src/conflua/bootstrap/plugin_sync.py`（`+471 / -28`）：
      1. `A02`：新增 `_summarize_output(stderr, stdout)`，在 `HostCli.run()` 非零退出时优先提取 `stderr`（全空则回退 `stdout`），压缩空白、最多 3 行 `" | "` 拼接、上限 300 字符附入 `RuntimeError`；无输出时保持原错误格式。
      2. `A01`：新增 `_agy_install()`、`_is_agy_windows_lock_error()`、`_has_agy_retry_budget()`、`_validate_agy_in_place_target()`、`_sync_directory_in_place()` 与 `_retry_on_permission_error()`。Windows（`sys.platform == "win32"`）遇 `Access is denied` / `being used by another process` 先在 `host.deadline` 剩余预算内短退避重试至多 3 次（`0.25s / 0.50s / 0.75s`），仍锁且通过安全校验（绝对路径、非 symlink/junction、目录名为 `conflua`、合法非链接 `.antigravity-plugin/plugin.json` 且 `name == "conflua"`）时回退原地文件同步（不跟随任何链接、跳过内容一致文件、原子替换变更文件+短重试、清理残留文件与空目录、记 warning 日志），随后继续保留 `enabled` 状态与版本确认。
      3. `A03`：新增 `_needs_same_version_mcp_repair()`、`_read_mcp_command()`、`_is_missing_absolute_file()`。同版本且非 `agy` 宿主时，仅在当前 `resolve_frozen_cli_executable(executable.absolute())` 存在且已装插件的 `conflua` MCP `command` 为磁盘上已不存在的绝对路径（或 Codex `source.path` / Grok `path` 目录已不存在）时触发同版本自愈刷新：Claude 走 `uninstall` + `install` +（禁用态时）`disable conflua@conflua-local --scope user`；Codex 走重指市场 + `plugin add`（实测已刷新同版本缓存且保留 `enabled=False` 恢复预算）；Grok 走 `uninstall --confirm --keep-data` + `install --trust` +（禁用态时）`disable conflua`。裸命令名 `"conflua"`、有效路径、更高版本、缺失路径字段或 `agy` 严格保持只读跳过。
      4. `A04`：`_codex_install()` 改为仅当 `old_stage.exists()` 时调用 `_check_marketplace(old_stage)`（保留防劫持自定义市场守卫）；并针对隔离实测发现（当 `config.toml` 中 `marketplaces.conflua-local.source` 指向已删目录时，`codex plugin list --marketplace conflua-local --json` 本身即返回退出码 1），补充 `_codex_heal_missing_marketplace()`：仅当 `marketplaces.conflua-local` 为 `source_type == "local"` 且其绝对路径在磁盘上确实不存在时，安全重指至新 `stage` 并触发同版本缓存刷新与 `enabled` 保留；若原目录存在则绝不介入、原样抛错。
      5. `A05`：新增 `_installed_enabled()` / `_grok_enabled()` / `_grok_config_path()`。依据隔离实测发现（真实 `grok plugin list --json` 即使 `disable` 后仍报 `status: "installed"` 且无 `enabled` 字段，禁用态实际持久化在 `<GROK_HOME>/config.toml` 的 `[plugins] enabled = [] / disabled = ["conflua"]`，且重装会写入同时含两者的冲突态，再执行 `grok plugin disable conflua` 后恢复干净禁用态），同时兼容未来 JSON `enabled`/`status == "disabled"` 字段与真实 `config.toml` 解析，并在 `_grok_install()` 完成后对禁用态补调 `plugin disable conflua` 及在最终回查中校验状态一致。
    - `tests/unit/bootstrap/test_plugin_sync.py`（`+677`）：新增覆盖 `A01`–`A05` 的 13 组单元测试（含参数化用例共新增 29 项，涵盖 stderr/stdout 摘要截断、Windows 锁重试成功/预算耗尽/原地同步与链接拒绝/安全校验拦截、三端同版本失效路径自愈与禁用态保留、只读快路径不变量、Codex 缺失 `old_stage` 与悬空市场恢复/防劫持守卫、Grok `config.toml` 与状态字段禁用态保留及回查失败断言）。
- 版本和证据：
  - 工作区基线：`develop` `79dbdb3ecf63f3767388685013ee7ffe24b9aadc`（未提交改动仅限 `src/conflua/bootstrap/plugin_sync.py`、`tests/unit/bootstrap/test_plugin_sync.py` 与本任务文档）。
  - 隔离实机探针与端到端实测（均使用 `tempfile.TemporaryDirectory`，结束自动销毁，未触碰用户真实配置与 `agy` CLI）：
    - **Grok（独立 `GROK_HOME`）**：实测确认 `grok --no-auto-update plugin list --json` 不含 `enabled`、`disable` 后 `status` 仍为 `"installed"`，禁用态存在 `<GROK_HOME>/config.toml` 的 `[plugins]`；端到端调用 `_sync_host` 验证：初始安装 -> `disable` -> 路径有效时只读跳过 -> 删除旧 `exe1` 后用 `exe2` 自愈刷新 `.claude-plugin/mcp.json` 且保留 `{'enabled': [], 'disabled': ['conflua']}`（`GROK E2E PASS`）。
    - **Claude（独立 `CLAUDE_CONFIG_DIR`）**：实测确认同版本 `plugin update` 不会更新 `installPath` 缓存中的 `.claude-plugin/mcp.json`，而 `uninstall` + `install` 会刷新缓存并重置 `enabled` 为 `true`，补调 `plugin disable conflua@conflua-local --scope user` 恢复 `enabled: false`；端到端调用 `_sync_host` 验证通过（`CLAUDE E2E PASS`）。
    - **Codex（独立 `CODEX_HOME`）**：实测确认同版本修改 `marketplaces.conflua-local.source` 后直接 `plugin add conflua@conflua-local --json` 会刷新缓存内 `.codex-plugin/mcp.json`；同时实测确认删除 `old_stage` 目录会导致 `codex plugin list --marketplace conflua-local --json` 报退出码 1；端到端调用 `_sync_host` 验证了只读跳过、删除旧 `exe1` 同版本自愈并保留 `enabled=False`、以及删除整个旧 `stage` 目录后自动从悬空 `conflua-local` 市场自愈并刷新缓存且保留 `enabled=False`（`CODEX E2E PASS`）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests` -> 通过（`Success: no issues found in 454 source files`）
  - `uv run --locked --no-sync ruff check .` -> 通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .` -> 通过（`1065 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit/bootstrap/test_plugin_sync.py tests/unit/bootstrap/test_desktop.py -q` -> 通过（`105 passed in 2.73s`）
  - `uv run --locked --no-sync pytest tests/unit -q` -> 通过（`1188 passed in 46.86s`）
  - `git diff --check` -> 通过（无空白/冲突标记问题）
- 风险与未完成项：
  - `agy` CLI 因忽略 `GEMINI_CONFIG_DIR`/`AGY_CONFIG_DIR` 会直读 `USERPROFILE`，按约束未在真实环境运行 `agy plugin install`，`agy` 锁重试与原地同步均通过单测及临时目录充分验证。
  - 按授权边界未执行 `git commit` / `git push`，待主责审查真实 `git diff` 并独立复验后推进 `Verification`。
