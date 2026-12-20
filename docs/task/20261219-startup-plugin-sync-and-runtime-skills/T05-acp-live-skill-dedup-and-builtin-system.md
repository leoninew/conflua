# Task / 子任务 T05：acp-live-skill-dedup-and-builtin-system

最后修改时间: 2026-12-20 12:12:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[20261219-startup-plugin-sync-and-runtime-skills.md](../../intent/20261219-startup-plugin-sync-and-runtime-skills.md)、[20261219-startup-plugin-sync-and-runtime-skills.md](../../plan/20261219-startup-plugin-sync-and-runtime-skills.md)（任务 ID：`T05`，方案修订：`rev-2`）
- 交付与验收：修复 Antigravity/ACP 活会话无前缀插件别名导致的双份重复，补齐 ACP `list_skills` 工作区匹配过滤，按选项 A 将未命中磁盘的 ACP 活命令标为 `system` 并把 AGY 内置 Skill 目录（`antigravity-cli/builtin/skills`）纳入磁盘兜底，覆盖 `A03`、`A05`、`A06` 与 `D06`。
- 工作范围与直接依赖：
  - 直接前置任务：`T02`、`T04`（`rev-1` 已合入 `develop@13152e8`，当前基线 `develop@d7892f8`）
  - 可写文件：`src/conflua/infrastructure/acp/_helpers.py`、`src/conflua/infrastructure/acp/adapter.py`、`src/conflua/infrastructure/runtimes/skills.py`、`src/conflua/infrastructure/runtimes/router.py`、`tests/unit/infrastructure/acp/test_acp_adapter.py`、`tests/unit/infrastructure/runtimes/test_local_skills.py`、`tests/unit/infrastructure/runtimes/test_router.py`、以及本变更 SpecFlow 文档。
  - 共享约束：不修改前端 `web/`（前端 `SkillOption.source` 已原生支持 `"system"`）、不修改 `bootstrap/plugin_sync.py`、不污染用户真实宿主目录、未经授权不执行 `git commit` / `git push`。
- 技术方案与检查：
  1. `src/conflua/infrastructure/acp/_helpers.py`：`build_skill_catalog()` 将 ACP 活命令默认标为 `scope="system"`、`source="system"`、`plugin_id=None`。
  2. `src/conflua/infrastructure/acp/adapter.py`：`AcpRuntimeAdapter.list_skills(workspace_path)` 按 `normalize_workspace_identity` 仅匹配同工作区存活 worker，无法规范化时返回空目录。
  3. `src/conflua/infrastructure/runtimes/skills.py`：
     - `_parse_frontmatter()` 解析 `disable-slash-command: true`，`_scan_skills_dir()` 跳过声明了 `disable-slash-command: true` 的 Skill；
     - `discover_runtime_skills()` 为 `antigravity` 增加 `rt_home.parent / "antigravity-cli" / "builtin" / "skills"`（`scope="system"`、`source="system"`）磁盘扫描；
     - 新增 `filter_live_skill_aliases(live_skills, disk_skills)` 过滤无前缀且命中磁盘插件 `<plugin>:<skill>` 后缀、同时磁盘无独立同名裸技能的活会话条目。
  4. `src/conflua/infrastructure/runtimes/router.py`：`_discover_runtime_skills()` 在合并 `live_skills` 与 `disk_skills` 去重前调用 `filter_live_skill_aliases()`。
  5. 补齐 `test_acp_adapter.py`、`test_local_skills.py`、`test_router.py` 单元测试，运行全量质量门禁与本机只读实测。
  - 检查入口：`make check`、`make test` 及本机只读验证脚本。
  - 风险：需确保磁盘同时存在独立 `repo`/`user` 裸名技能与插件同名技能时不被误删，以及多端交集（如 `antigravity + codex`）不受影响。

## Handoff and reception / 交接与接收

- 分配与授权：总计划 `rev-2`、分配编号 `T05-A1`、执行者 `产品 (0SK6AV8FR034R)`、授权依据 Conflua 频道 `0SK6ASA2M019W` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`、`develop@d7892f8`（`v0.225.0`）、前置 `rev-1`（`13152e8`）已合入
- 回报位置与渠道：本文件「Progress and submission」章节 + `docs/verification/20261219-startup-plugin-sync-and-runtime-skills.md` + Conflua 频道 `0SK6ASA2M019W`
- 接收记录：2026-12-20 12:06 `产品 (0SK6AV8FR034R)` 已接收 `T05-A1`，核对工作区洁净状态与 `develop@d7892f8` 基线，按 `rev-2` 计划开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：2026-12-20 12:12 已按 `rev-2` 完成实施、单元测试、静态检查与本机只读实测，无阻塞。
- 交付：
  - `src/conflua/infrastructure/acp/_helpers.py`：`build_skill_catalog()` 将 ACP 活命令默认标为 `scope="system"`、`source="system"`、`plugin_id=None`。
  - `src/conflua/infrastructure/acp/adapter.py`：`AcpRuntimeAdapter.list_skills(workspace_path)` 按 `normalize_workspace_identity` 过滤同工作区存活 worker，非法路径返回空目录不抛错。
  - `src/conflua/infrastructure/runtimes/skills.py`：`_parse_frontmatter()` 与 `_scan_skills_dir()` 支持跳过 `disable-slash-command: true`；`discover_runtime_skills()` 为 `antigravity` 增加 `rt_home.parent / "antigravity-cli" / "builtin" / "skills"`（`scope="system"`、`source="system"`）磁盘扫描；新增 `filter_live_skill_aliases()` 过滤无前缀且命中磁盘插件 `<plugin>:<skill>` 后缀、同时磁盘无独立同名裸技能的活会话别名。
  - `src/conflua/infrastructure/runtimes/router.py`：`_discover_runtime_skills()` 在合并 `live_skills` 与 `disk_skills` 去重前调用 `filter_live_skill_aliases()`。
  - 单测：`tests/unit/infrastructure/acp/test_acp_adapter.py`、`tests/unit/infrastructure/runtimes/test_local_skills.py`、`tests/unit/infrastructure/runtimes/test_router.py` 补齐工作区过滤、AGY 内置目录扫描与 `disable-slash-command: true` 跳过、插件裸名别名过滤及单端/多端交集回归用例。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua`（基线 `develop@d7892f8`，未执行 `git commit`）；改动严格限定在 `T05` 可写范围（4 个源码文件 + 3 个单测文件 + SpecFlow 文档），未改动 `web/` 与 `bootstrap/plugin_sync.py`。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests` → `Success: no issues found in 505 source files`
  - `uv run --locked --no-sync mypy migrations` → `Success: no issues found in 10 source files`
  - `uv run --locked --no-sync ruff check .` → `All checks passed!`
  - `uv run --locked --no-sync ruff format --check .` → `1220 files already formatted`
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/runtimes/ tests/unit/infrastructure/acp/ -q` → **60 passed in 0.55s**
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py -q` → **1506 passed in 43.66s**
  - 本机只读实测（复现原 61 条 AGY ACP 活会话命令 + 本机真实宿主目录）：Antigravity 重复组数由 **47 组降至 0 组**（113 条 → 75 条唯一项），`/conflua:specflow` / `/conflua:conflua` / `/conflua:lead` 均只保留 1 条 `plugin · conflua`，23 条内置命令/技能归类为 `system`（5 条 `disable-slash-command: true` 内部技能已过滤），`agy+codex` / `agy+claude` / `agy+grok` / 四端交集均为 47 条且严格先 `repo` 后 `global`。
- 风险与未完成项：本机正在运行的 Conflua 服务/桌面端需重启后加载本次后端修复；前端未变更（`SkillOption.source` 已原生支持 `"system"`），待用户确认是否提交。
