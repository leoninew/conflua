# Task / 子任务 T04：verification-and-review

最后修改时间: 2026-12-28 17:42:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261228-channel-scoped-db-locks.md](../../intent/20261228-channel-scoped-db-locks.md)
  - 计划：[20261228-channel-scoped-db-locks.md](../../plan/20261228-channel-scoped-db-locks.md)（修订 1）
  - 频道任务：`T5`（负责人：`审查`，`agy + gemini-4-neon`）
- **交付目标与验收**：对应 `A01`–`A06` 全量独立审查、防死锁审计、质量门禁复验及验证文档交付。
  1. 基于真实 `git status` / `git diff` 逐条核对 `A01`–`A06` 与总计划 `C01`–`C05`。
  2. 执行专项审计：
     - **全写路径锁覆盖审计**：排查全仓所有 `scope.write()`（含 `update_member` 动态 scope），核实不存在遗漏加锁、不存在“先读可变状态再加锁”、不存在违反 `Level 0 工作区 -> Level 1 rooms -> Level 2 升序 channels -> Level 3 子表` 锁序的死锁风险；
     - **零长连接与零泄露审计**：核实已无 `PostgresDispatchLock` / `pg_try_advisory_lock` / 服务端 `tcp_keepalives_*` GUC 残留，所有新增租约与锁日志均严格脱敏；
     - **迁移与 Schema 对齐审计**：核实 `0005_dispatch_leases` 双端迁移无硬编码 `public` schema、历史迁移未被篡改、ORM `Base.metadata` 与 SQLite 迁移完全一致；
     - **配置兼容性审计**：核实 `config/conflua.yaml` 精简后 `DatabaseSettings` 既有字段与环境变量覆盖仍 100% 兼容。
  3. 独立运行全部检查命令并产出 `docs/verification/20261228-channel-scoped-db-locks.md`。
- **可写范围与前置依赖**：
  - 前置依赖：`T01`（`T2`）、`T02`（`T3`）、`T03`（`T4`）全部完成并通过主责初审。
  - 可写范围：
    - `docs/verification/20261228-channel-scoped-db-locks.md`（使用 Flow 脚本创建并填写）
    - 本任务文档 `docs/task/20261228-channel-scoped-db-locks/T04-verification-and-review.md`（交付证据段）
    - 若发现 P0/P1 代码缺陷，先不越界大改，附精确文件、行号与修复建议通过 `message_publish` 回报 `产品` 处理。
- **实施步骤与检查入口**：
  1. 运行 `git status --short`、`git diff --stat`、`git diff` 通读全部真实变更。
  2. 运行全套验证命令（逐项如实记录真实输出）：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync mypy migrations`
     - `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py`
     - `uv run --locked --no-sync pytest tests/integration`
     - `git diff --check`
  3. 编写 `docs/verification/20261228-channel-scoped-db-locks.md`，更新本任务文档交付证据，并通过 `message_publish` 向 `产品` 汇报审查结论。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `dbcd7e66`（全部改动位于工作区未提交，未执行 `git commit` / `git push`）。
- 实际变更与偏差：
  - 仅写入本子任务授权范围内的验证报告 `docs/verification/20261228-channel-scoped-db-locks.md` 及本任务文档交付证据段，未改动任何业务或测试代码。
  - 完成全量真实 diff（37 个已修改文件、+1166/-383 行及全部新建迁移与测试文件）逐项核对 `A01`–`A06` 与 `C01`–`C05`，确认零死代码残留、零越界误改、零历史迁移篡改、`DatabaseSettings` 100% 向后兼容、`PostgresDispatchLease` 零长连接与零敏感日志泄露。
  - 完成全仓 `src/conflua/application/` 全部 46 处 `scope.write`（含 `MemberService.update_member` 动态 scope 及 HTTP 请求事务边界核查）防死锁专项审计：45 处业务写路径严格遵循 `Level 0 工作区 -> Level 1 rooms -> Level 2 升序 channels -> Level 3 子表` 锁序，`ContextService.provide()` 保持不抢占频道写锁，`DeliveryService` 空闲轮询零写事务零锁。
  - **审查结论**：**通过（无 P0/P1 缺陷）**；已在验证报告记录 2 项非阻断 P2 观察项（`bump_activation_attempt()` 读/写窗口二次条件守卫建议，以及 `READ COMMITTED` 下动态会话绑定频道查询与加锁间的极窄窗口说明）。
- 检查结果（全部独立复验通过，退出码 0）：
  - `uv run --locked --no-sync mypy src tests` → `Success: no issues found in 540 source files`
  - `uv run --locked --no-sync mypy migrations` → `Success: no issues found in 12 source files`
  - `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/uninstall.py scripts/version_calc.py` → `Success: no issues found in 6 source files`
  - `uv run --locked --no-sync ruff check .` → `All checks passed!`
  - `uv run --locked --no-sync ruff format --check .` → `1392 files already formatted`
  - `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` → `1711 passed in 154.06s (0:02:34)`
  - `uv run --locked --no-sync pytest tests/integration` → `12 passed in 0.84s`
  - `git diff --check` → 通过
- 风险与阻塞：无阻塞。本机未配置外部真实 PostgreSQL 16+ 实机环境，未实测真实 PG 多进程行锁并发、自定义 schema `0005` 实跑与租约过期抢占，已在 `docs/verification/20261228-channel-scoped-db-locks.md` 如实注明验证边界与建议的预发实机冒烟项。
