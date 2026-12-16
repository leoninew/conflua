# Verification / 验证：desktop-plugin-sync-hardening

最后修改时间: 2026-12-16 08:09:30

## Review status / 审查状态

Accepted（主责 `测试2（0SHQWQRNM00NA）` 已逐行审阅真实 `git diff` 并独立复跑全部后端质量门禁与三端隔离 CLI E2E 验证，依据频道 `0SHQWAJKG02B9` `seq: 33` 授权完成验收）

## Scope and integration / 范围与集成

- **意图与计划对齐结论**：实际变更严格对齐 [20261216-desktop-plugin-sync-hardening.md](../intent/20261216-desktop-plugin-sync-hardening.md) 与 [20261216-desktop-plugin-sync-hardening.md](../plan/20261216-desktop-plugin-sync-hardening.md)，零范围越界；同时已完成历史归档设计/任务文档（`docs/archives/{intent,plan}/20261130-packaged-skill-mcp-readiness.md`、`docs/archives/task/20261130-packaged-skill-mcp-readiness/T03-startup-skill-mcp-version-sync.md`）的 2026-12-16 修订索引补充。
- **实际代码差异位置**（基线 `develop` `79dbdb3ecf63f3767388685013ee7ffe24b9aadc`，未提交/未推送）：
  - `src/conflua/bootstrap/plugin_sync.py`（`+471 / -28`）
  - `tests/unit/bootstrap/test_plugin_sync.py`（`+677`）
- **子任务审查与集成核对**：
  - `T01`（分配编号 `T01-20261216-001` / 频道任务 `T1` `0SHVEQJVM0076` / 执行者 `后端开发（0SHVENQN802ST）`，`antigravity` / `gemini-4-neon` / `high`）：主责逐行复核了 `_summarize_output`、`_agy_install`、`_validate_agy_in_place_target`、`_sync_directory_in_place`、`_needs_same_version_mcp_repair`、`_codex_heal_missing_marketplace`、`_grok_enabled` 及全部新增 29 项单测用例；无安全越界、无符号链接穿越、无只读快路径回归、无未授权文件修改，审查通过并标记 `accepted` / `done`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（`agy` Windows 目录锁重试与原地同步回退） | 通过 | `plugin_sync.py` 已实现 `_agy_install`、`_is_agy_windows_lock_error`、`_has_agy_retry_budget`、`_validate_agy_in_place_target`、`_sync_directory_in_place` 与 `_retry_on_permission_error`。单测覆盖 Windows 锁重试成功、重试耗尽回退原地同步（保留禁用态、跳过字节一致文件、清理过期文件与空目录）、deadline 预算耗尽跳过重试、非 Windows/非锁错误/非法目标路径/符号链接拒绝、以及原子替换遇瞬态 `PermissionError` 重试。 |
| A02（子进程失败错误摘要） | 通过 | `HostCli.run()` 非零退出时通过 `_summarize_output` 优先提取 `stderr`、空则回退 `stdout`，最多 3 行 `" | "` 拼接、上限 300 字符，无输出保持原格式；`test_host_cli_run_includes_bounded_stderr_and_falls_back_to_stdout` 通过。 |
| A03（同版本失效 MCP 路径自愈与只读不变量） | 通过 | `_needs_same_version_mcp_repair` 仅在同版本、非 `agy`、当前可执行文件存在且已装 MCP `command` 为磁盘已不存在的绝对路径（或 Codex `source.path` / Grok `path` 缺失）时自愈；主责独立运行三端隔离 CLI E2E 实测确认：Claude `uninstall`+`install`+`disable`、Codex 重指市场+`plugin add`、Grok `uninstall`+`install`+`disable` 均刷新 `mcp.json` 且保留禁用态，同时验证路径有效/裸命令/高版本/`agy` 保持严格只读跳过。 |
| A04（Codex 缺失 `old_stage` 容错与防劫持守卫） | 通过 | `_codex_install` 仅在 `old_stage.exists()` 时执行 `_check_marketplace(old_stage)`，保留 `test_codex_does_not_redirect_a_marketplace_with_other_plugins` 防劫持断言；针对 `codex plugin list --marketplace conflua-local --json` 在 `old_stage` 整目录删除时直接退出码 1 的实机现象，`_codex_heal_missing_marketplace` 在严格限定 `marketplaces.conflua-local` 为 `local` 且目录不存在时自动重指并刷新缓存，独立隔离 `CODEX_HOME` E2E 实测通过且保留 `enabled=False`。 |
| A05（Grok 禁用状态保留） | 通过 | `_grok_enabled` 同时兼容 JSON 字段与真实 `<GROK_HOME>/config.toml` `[plugins]` 解析；独立隔离 `GROK_HOME` E2E 实测确认：启用态自愈后保持 `enabled = ["conflua"]`，禁用态自愈后保持 `enabled = []`、`disabled = ["conflua"]`，且回查不匹配时报错拦截。 |
| A06（全套质量门禁与隔离实测验收） | 通过 | 主责独立复跑 `mypy`、`ruff check`、`ruff format --check`、定向与全量 `pytest`、`git diff --check` 及三端隔离 CLI E2E 全部通过（见下表）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 454 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`1065 files already formatted`） |
| `uv run --locked --no-sync pytest tests/unit/bootstrap/test_plugin_sync.py tests/unit/bootstrap/test_desktop.py -q` | 通过（`105 passed in 3.05s`） |
| `uv run --locked --no-sync pytest tests/unit -q` | 通过（`1188 passed in 36.93s`） |
| 独立隔离 CLI E2E（临时 `GROK_HOME` / `CLAUDE_CONFIG_DIR` / `CODEX_HOME`） | 通过（`GROK INDEPENDENT E2E: PASS`、`CLAUDE INDEPENDENT E2E: PASS`、`CODEX INDEPENDENT E2E: PASS`，临时目录已自动销毁，未触碰真实用户配置） |
| `git diff --check` | 通过（无空白/冲突标记问题） |
| 真实 `USERPROFILE` 下直接执行 `agy plugin install` | 按安全边界刻意未运行（`agy` CLI 忽略 `GEMINI_CONFIG_DIR`/`AGY_CONFIG_DIR` 会直写真实 `~/.gemini/config/plugins/conflua`）；已由 Windows 锁重试 + 原地同步单元测试与临时目录完整验证。 |

## Risks and conclusion / 风险与结论

- **验收结论**：`A01`–`A06` 全部通过，代码与文档均已就绪，可交付用户确认后续提交/发版安排。
- **剩余说明**：
  1. 本机正在运行的 `dist/conflua` 仍为 `0.186.0` 构建，本次修复需在新版本打包运行后方对本机真实 `agy` 插件触发自动升级（期间不会破坏正在运行的协作会话）。
  2. 本次变更未触碰 `web/`、`mobile/`、`gate/` 或数据库迁移，未执行 `git commit` / `git push`。
  3. 建议提交信息：`fix(plugin-sync): harden Windows agy lock fallback and host sync recovery`。
