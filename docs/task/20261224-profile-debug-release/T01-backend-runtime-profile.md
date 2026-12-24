# Task / 子任务 T01：backend-runtime-profile

最后修改时间: 2026-12-24 17:41:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261224-profile-debug-release.md](../../intent/20261224-profile-debug-release.md)、[20261224-profile-debug-release.md](../../plan/20261224-profile-debug-release.md)（修订 1），对应频道任务 `T2`。
- 交付目标与验收：完成 Python 后端运行时 `profile` 原语切换（默认 `"release"`、本地调试分支 `"debug"`，零兼容旧值，保留 `"app"` 与自定义 profile）并更新对应单元测试；满足 `A01`、`A05`。
- 可写范围与前置依赖：无前置依赖。可写文件限定于：
  - `src/conflua/bootstrap/{config,http,preferences,ui_order,remote_access}.py`
  - `src/conflua/bootstrap/desktop/host/{server,startup}.py`
  - `src/conflua/application/config.py`
  - `tests/unit/bootstrap/{test_profiles,test_config,test_preferences,test_remote_access,test_server}.py`
  - `tests/unit/interfaces/test_migrate_cli.py`
  - `tests/unit/infrastructure/remote_access/test_device_identity.py`
  - 本任务文档。
- 实施步骤与检查入口：
  1. 将 `config.py` 与 `application/config.py` 默认 `profile` 从 `"prod"` 改为 `"release"`。
  2. 将 6 处 `profile == "dev"` / `profile != "dev"` 判断改为 `"debug"`。
  3. 同步迁移单元测试至 `debug`/`release` 原语（遵循 `testing-policy`，不新增旧值反向断言测试）。
  4. 运行 `mypy src tests`、`ruff check`/`format` 及对应 `pytest` 用例。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：主工作区仓库根目录，基线 `a1ea9bfe`。
- 实际变更与偏差：
  - 运行时 8 个文件全部按计划切换：`src/conflua/bootstrap/{config,http,preferences,ui_order,remote_access}.py`、`src/conflua/bootstrap/desktop/host/{server,startup}.py`、`src/conflua/application/config.py`（默认 `profile="release"`，本地分支判断 `== "debug"` / `!= "debug"`；保留冻结态 `profile="app"` 与自定义 profile）。
  - 单元测试共更新 8 个文件：`tests/unit/bootstrap/{test_profiles,test_config,test_preferences,test_paths,test_shell_env}.py`、`tests/unit/interfaces/{test_migrate_cli,test_ui_order}.py`、`tests/unit/infrastructure/remote_access/test_device_identity.py`。偏差说明：计划原列 `test_remote_access.py` 与 `test_server.py` 经核对无旧 `dev`/`prod` 断言无需改动；额外同步了 `test_paths.py`、`test_shell_env.py` 与 `test_ui_order.py` 中的用例；遵循 `testing-policy` 红线 4，仅迁移正向断言，不新增旧原语反向断言。
- 检查结果：
  - `uv run --locked --no-sync mypy src tests migrations scripts/...`：通过（`539` 源文件零问题）。
  - `uv run --locked --no-sync ruff check .` 与 `ruff format --check .`：通过（`1328` 文件格式一致）。
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`（全量 `1613 passed`）；移除旧原语反向断言后复跑 `tests/unit/bootstrap/{test_profiles,test_preferences}.py` 与 `tests/unit/interfaces/test_ui_order.py`（全绿通过）。
- 风险与阻塞：无。
