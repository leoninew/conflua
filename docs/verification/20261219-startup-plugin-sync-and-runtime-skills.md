# Verification / 验证：startup-plugin-sync-and-runtime-skills

最后修改时间: 2026-12-20 12:12:00

## Review status / 审查状态

Draft

## Scope and integration / 范围与集成

- 对照 [20261219-startup-plugin-sync-and-runtime-skills.md](../intent/20261219-startup-plugin-sync-and-runtime-skills.md)（`Accepted`）与 [20261219-startup-plugin-sync-and-runtime-skills.md](../plan/20261219-startup-plugin-sync-and-runtime-skills.md)（`Accepted`、`rev-1` + `D05`）逐项核对全部差异，基于 `develop@2f392839` 变更源码、测试、`Makefile` 与使用文档（未触碰 `/` 触发与键盘交互边界、Go Gate、Android、数据库迁移与 `scripts/agent.py`），无越界改动，未执行 `git commit`。
- **增量收口（D05，`seq: 44` 用户确认选项 1）**：将 `Makefile` 的 `make install` 精简为仅安装全局可编辑 `conflua` CLI（`scripts/install_cli.py` + `conflua --version`），移除与启动期 `plugin_sync` 重叠且冲突的 `scripts/agent.py check/apply`；同步更新 `scripts/refresh_plugin.py`、`src/conflua/infrastructure/codex/delivery.py`、`README.md`、`README.en.md` 与 `help/content/`（8 处中英文帮助文档）。`make uninstall` 保留完整卸载（CLI + 插件 + 市场注册），`scripts/agent.py` 保留用于 `sync` 派生与清单校验。
- 子任务交付与独立 diff 审查结论：
  - **T01（`T01-A1`，执行者 `启动同步开发` `0SJZS388403QT`，审查结果 `accepted`）**：
    - `src/conflua/bootstrap/plugin_sync.py`、`src/conflua/bootstrap/desktop.py`、`src/conflua/server.py`
    - `tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/bootstrap/test_desktop.py`、`tests/unit/bootstrap/test_server.py`、`tests/unit/interfaces/test_agent_setup_routes.py`
    - 核验要点：`_resolve_mcp_command()` 复用 `resolve_conflua_mcp_command()`，开发态写入 `[sys.executable, "-m", "conflua.cli", "mcp"]`、冻结态写入 `[resolved_cli, "mcp"]`，哈希覆盖 `command + args`（`-v5` stage 目录隔离）；`_needs_same_version_mcp_repair()` 同步核验文件存在性与 `args` 并保留裸命令 `"conflua"` 只读快路径；`desktop.py` 移除 `_is_frozen()` 限制；`server.py` 在 `main()` 仅触发一次（`--reload` 子进程不重复触发）并在 `create_server_app()` 注入 `on_agent_install_succeeded`，`build_app()` 保持零自动同步副作用。
  - **T02（`T02-A1`，执行者 `后端开发` `0SJZS4B8M03DP`，审查结果 `accepted`）**：
    - 新增：`src/conflua/infrastructure/runtimes/skills.py`、`tests/unit/infrastructure/runtimes/test_local_skills.py`
    - 修改：`src/conflua/infrastructure/runtimes/router.py`、`src/conflua/application/runtimes/ports.py`、`src/conflua/infrastructure/claude/driver.py`、`src/conflua/application/capabilities/ports.py`、`src/conflua/application/capabilities/service.py`、`src/conflua/interfaces/http/capabilities/routes.py`、`src/conflua/interfaces/_client_rooms.py`、`src/conflua/interfaces/cmds/channel.py`、`tests/unit/infrastructure/runtimes/test_router.py`、`tests/unit/infrastructure/claude/test_runtime.py`、`tests/unit/application/test_capabilities.py`、`tests/unit/interfaces/test_runtime_interfaces.py`
    - 核验要点：重构覆盖早期四端并集初稿；实现严格 SemVer 2.0.0 解析与非语义化/缺失退化 `SKILL.md` `mtime` 比较、平局 `repo > global`；按 `name.casefold()` 全局去重（`repo`/`global` 同名仅留 1 条）；严格按先 `repo` 后 `global`、组内 `name.casefold()` 升序排列；单端仅扫目标端且零冷启 Claude/零 503；多端求 `enabled=True` 键交集且在含 `codex` 时保留 Codex RPC 权威 `id`；零 Agent 时回退工作区 `.agents/skills` + Conflua 自带 `plugins/conflua/skills`；`GET /api/channel/{channel_id}/skills`、HTTP client、CLI `--runtime` 与 MCP `channel_skills` 均兼容单值与多值。
  - **T03（`T03-A1`，执行者 `前端开发` `0SJZS5KCW02BM`，审查结果 `accepted`）**：
    - 新增：`web/src/domains/room/skillTargetRuntimes.ts`、`web/tests/domains/room/skillTargetRuntimes.test.ts`
    - 修改：`web/src/services/roomApi.ts`、`web/src/domains/room/useRoomCapabilities.ts`、`web/src/domains/room/RoomPage.vue`、`web/tests/services/roomApi.test.ts`、`web/tests/domains/room/useRoomCapabilities.test.ts`
    - 核验要点：纯函数按当前收件人活跃 Agent 推导去重排序的运行时集合，无收件人时回退至频道全部活跃 Agent，无成员返回 `[]`；`fetchRoomSkills` 通过 `URLSearchParams` 发送重复 `runtime` 参数；`useRoomCapabilities` 将运行时集合纳入缓存键并在切换目标时优先命中缓存或自动刷新，并发旧请求通过 `skillVersion` 防覆写。
  - **T04（`T04-A1`，执行者 `开发` `0SJCC5K8800XR`）**：独立审查上述三组 diff、执行全仓 `make check` / `make test` 与隔离实机联调，产本验证报告。
  - **T05（`rev-2` 缺陷修复，`T05-A1`，执行者 `产品` `0SK6AV8FR034R`，2026-12-20 频道 `0SK6ASA2M019W` `seq: 5` 授权）**：
    - 修改：`src/conflua/infrastructure/acp/_helpers.py`、`src/conflua/infrastructure/acp/adapter.py`、`src/conflua/infrastructure/runtimes/skills.py`、`src/conflua/infrastructure/runtimes/router.py`、`tests/unit/infrastructure/acp/test_acp_adapter.py`、`tests/unit/infrastructure/runtimes/test_local_skills.py`、`tests/unit/infrastructure/runtimes/test_router.py`
    - 核验要点：基于 `develop@d7892f8` 解决实机反馈的 `/conflua:specflow`（`plugin · conflua`）与 `/specflow`（`user`）重复问题；ACP `build_skill_catalog()` 默认归类为 `scope="system"` / `source="system"`；`AcpRuntimeAdapter.list_skills()` 严格按 `normalize_workspace_identity(worker.cwd) == normalize_workspace_identity(workspace_path)` 匹配存活 worker；`skills.py` 补充扫描 Antigravity `antigravity-cli/builtin/skills`（`system`）、支持跳过 `disable-slash-command: true`，并通过 `filter_live_skill_aliases()` 过滤无前缀且命中磁盘插件后缀的 ACP 活会话别名（保留独立裸名 `repo`/`user` 技能与非插件内置命令）。未改动 `web/` 与 `bootstrap/plugin_sync.py`，未执行 `git commit`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `desktop.py` 与 `server.py` 在开发态与冻结态均触发 `start_plugin_sync` 及 `on_agent_install_succeeded`；隔离临时目录实测 `_stage()` 生成 `0.220.0-ca576a08689bdda07041d830-v5`，双 `mcp.json` 写入 `command=<venv python>` 与 `args=["-m", "conflua.cli", "mcp"]`；`test_plugin_sync.py` / `test_desktop.py` / `test_server.py` / `test_agent_setup_routes.py`（162 passed）+ `test_development_reload.py`（8 passed）覆盖开发态/冻结态、哈希隔离、`args` 自愈、`ENOEXEC` 隔离及 `build_app()` 零副作用。 |
| A02 | 通过 | 实机环境（本机 `codex` 与 `claude` CLI 均处于损坏态）通过 FastAPI `TestClient` 请求 `/api/channel/ch-verify/skills`：无 Agent 兜底返回 `200 OK`（4 条：1 条 `repo` + 3 条自带 `conflua:*`，`errors=[]`），`codex` 返回 `200 OK`（59 条，RPC 失败静默降级本地磁盘，`errors=[]`），`claude` 返回 `200 OK`（42 条，不冷启子进程，`errors=[]`）；`test_missing_all_clis_channel_skills_returns_200_with_empty_errors` 与 `test_runtime_router_list_skills_never_fails_when_all_agents_unavailable` 全部通过；非法 `runtime=invalid-rt` 仍返回 `422`。 |
| A03 | 通过 | 实机单端验证：`antigravity`（54 条）、`codex`（59 条）、`claude`（42 条）、`grok`（20 条）均仅包含对应运行时的工作区/全局/插件技能，且严格满足 `repo`（`orbit-build-deploy`）排在全部 `global` 技能之前；`test_discover_local_skills_scopes_per_runtime_and_respects_disabled_plugins` 与 `test_runtime_router_single_runtime_scoping_ordering_and_claude_no_cold_probe` 通过。 |
| A04 | 通过 | 实机多端验证：`antigravity + codex` 返回 45 条（严格等于两端集合交集），`antigravity + grok` 返回 20 条（严格等于两端集合交集），`errors=[]` 且先 `repo` 后 `global`；`test_runtime_router_multi_runtime_intersection_preserves_codex_id_and_latest_metadata` 验证含 Codex 时保留 Codex RPC 原生 `id`、排除 Codex `enabled=False` 项、与入参顺序无关。 |
| A05 | 通过 | `test_parse_semver_strict_and_non_semver_degradation`、`test_discover_local_skills_deduplicates_repo_and_global_by_version_mtime_and_repo_tiebreak`、`test_is_newer_version_and_mtime_matrix` 覆盖严格 SemVer 比较、非语义化版本（`dev`/`abc1234`/`2026-12-19`/缺省）退化 `mtime`、`repo` 与 `global` 同名仅保留 1 条且平局 `repo` 优先；**`rev-2 / T05` 增补**：`test_filter_live_skill_aliases_collapses_plugin_bare_names_only`、`test_discover_local_skills_scans_antigravity_builtin_and_skips_disable_slash_command`、`test_acp_runtime_adapter_list_skills_filters_by_workspace_path` 与 `test_runtime_router_antigravity_deduplicates_acp_plugin_bare_aliases_and_keeps_system_commands` 全部通过；本机实测 61 条真实 AGY ACP 命令合并磁盘后 47 组插件重复全部归零（113 → 75 唯一项），23 条内置项归类 `system` 且 5 条 `disable-slash-command: true` 内部技能已过滤。 |
| A06 | 通过 | 前端 `skillTargetRuntimes.test.ts`（6/6）、`roomApi.test.ts`（24/24）、`useRoomCapabilities.test.ts`（8/8）、`composerQuery.test.ts`（23/23）及全量前端 178 files / 1154 tests 全部通过；`make check` 与 `make test` 全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | 通过（exit code 0，无空白/冲突标记问题） |
| `make check`（macOS arm64，Python 3.12.10 + pnpm） | 通过（D05 复验 30s）：`mypy src tests`（505 files 无问题）、`mypy migrations`（10 files 无问题）、`ruff check .`（All checks passed）、`ruff format --check .`（1219 files formatted）、`vue-tsc --build`、`eslint .`、`prettier --check .` 全绿 |
| `make test`（macOS arm64） | 通过（35s）：后端 `pytest tests/unit scripts/test_agent.py` **1500 passed, 2 skipped**（2 条为既有的非 Windows 平台跳过项）；前端 `vitest` **178 test files / 1154 tests passed** |
| `make install`（D05 解耦后实测） | 通过：仅校验/安装可编辑 `conflua` CLI 并输出 `conflua, version 0.220.0`，零触碰外部 Agent CLI、零市场源冲突 |
| `uv run --locked --no-sync pytest tests/unit/infrastructure/codex/ scripts/test_agent.py`（D05 增量回归） | 通过：**249 passed in 1.74s** |
| 本机隔离实测脚本（只读宿主目录 + 临时 `stage` 目录） | 通过：验证开发态 `_stage()` 渲染 `mcp.json`（`command` + `args=["-m", "conflua.cli", "mcp"]`）；验证实机损坏 `codex`/`claude` 下 `/api/channel/{id}/skills` 全部 7 组单端/多端/兜底请求均返回 `200 OK`、`errors=[]`、严格先 `repo` 后 `global`、无重复名、交集精确匹配，非法 `runtime` 返回 `422` |
| `rev-2 / T05` 后端静态检查（Windows，`mypy` + `ruff`） | 通过：`mypy src tests`（505 files 无问题）、`mypy migrations`（10 files 无问题）、`ruff check .`（All checks passed）、`ruff format --check .`（1220 files formatted）、`git diff --check` 零问题 |
| `rev-2 / T05` 后端单测（Windows，`pytest`） | 通过：定向 `tests/unit/infrastructure/{runtimes,acp}/` **60 passed in 0.55s**；全量 `pytest tests/unit scripts/test_agent.py` **1506 passed in 43.66s** |
| `rev-2 / T05` 本机只读实测（真实 61 条 AGY ACP 命令 + 真实宿主目录） | 通过：Antigravity 重复组数由 47 降至 **0**（113 → 75 唯一项，`/conflua:specflow` / `/conflua:conflua` / `/conflua:lead` 各 1 条 `plugin · conflua`，23 条内置项为 `system`）；`agy`/`codex`/`claude`/`grok` 单端与 `agy+codex`/`agy+claude`/`agy+grok`/四端交集（47 条）全部先 `repo` 后 `global` 且零重复 |
| 前端 `web/` 检查 | 本次 `rev-2 / T05` 未触碰 `web/`（前端 `SkillOption.source` 与 `ComposerAutocompletePopup.vue` 已原生支持 `"system"`），沿用 `rev-1` 全绿记录 |

## Risks and conclusion / 风险与结论

- **结论**：`A01`–`A06` 全部验证通过，前后端契约一致，质量门禁与全量测试全绿，可向用户交付验收。
- **需注意与待用户决策事项**：
  1. **生效方式**：当前正在运行的 Conflua 服务端/桌面端需重启后才会加载本次后端代码并在启动时触发开发态 `plugin_sync`；前端构建/刷新后生效。
  2. **职责边界已彻底解耦（D05）**：`make install` 不再与开发态 `plugin_sync` 争抢 `conflua-local` 市场源；日常开发直接启动 Conflua 即自动分发插件，仅在需要全局 `conflua` CLI 时执行 `make install`，需要彻底清理时执行 `make uninstall`。
  3. **临时协作角色收口**：本次并行实施创建的 3 个临时成员（`启动同步开发`、`后端开发`、`前端开发`）待用户确认是否保留或关闭移除。
  4. **Git 提交授权**：当前 `rev-2 / T05` 改动停留在工作区（未 `git commit` / `git push`），`rev-1` 已合入 `develop@13152e8`。如需提交本次修复，建议 commit message：
     `fix(skills): deduplicate ACP plugin aliases and classify builtin commands as system`
