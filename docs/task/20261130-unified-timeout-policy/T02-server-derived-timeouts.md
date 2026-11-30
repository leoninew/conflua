# Task / 子任务 T02：服务端运行时与 Git 派生超时收拢

最后修改时间: 2026-11-30 22:22:00

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261130-unified-timeout-policy.md`
- 权威总计划：`d:/sourcecodes/mywork/conflua` -> `docs/plan/20261130-unified-timeout-policy.md`；任务 ID：`T02`；方案修订：`1`

## Goal and acceptance / 目标与验收

- 对应意图验收：`A02`。
- 交付结果：
  1. 新增 `src/conflua/infrastructure/timeouts.py` 作为服务端外部进程与派生超时的唯一权威定义模块：
     - `GIT_WORKTREE_TIMEOUT_SECONDS = 30.0`
     - `CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS = 8.0`
     - `ACP_CANCEL_MAX_TIMEOUT_SECONDS = 5.0`
     - `ACP_CLOSE_TIMEOUT_SECONDS = 5.0`
     - `codex_daemon_start_timeout(rpc_timeout: float) -> float` -> `min(max(rpc_timeout, 10.0), 30.0)`
     - `codex_daemon_restart_timeout(rpc_timeout: float) -> float` -> `min(max(rpc_timeout * 1.5, 30.0), 55.0)`（默认 `rpc_timeout=30.0` 时为 `45.0s`，上限 `55.0s` 严格小于客户端 `RUNTIME = 60.0s`，消除客户端与服务端 60s 临界竞态）
  2. 替换以下文件中的散落硬编码超时数字为上述权威常量/函数：
     - `src/conflua/infrastructure/codex/rpc.py`（`write_codex_config`、`start_codex_daemon`、`restart_codex_daemon`）
     - `src/conflua/infrastructure/git/worktrees.py`（Git 子进程超时）
     - `src/conflua/infrastructure/acp/session.py`（`cancel` 上限与 `session/close` 超时）
  3. 新增 `tests/unit/infrastructure/test_timeouts.py` 并更新 `tests/unit/infrastructure/codex/test_processes.py`（以及必要的 git/acp 测试）验证派生超时边界与调用传递，通过静态检查与定向测试。

## Scope and files / 范围与文件

- **允许修改范围**（严格禁止修改 `T01` 文件 `interfaces/*`、`T03` 文件 `web/` 及用户未提交的 `bootstrap/desktop.py`、`tests/unit/bootstrap/test_desktop.py`）：
  - `src/conflua/infrastructure/timeouts.py`（新增）
  - `src/conflua/infrastructure/codex/rpc.py`
  - `src/conflua/infrastructure/git/worktrees.py`
  - `src/conflua/infrastructure/acp/session.py`
  - `tests/unit/infrastructure/test_timeouts.py`（新增）
  - `tests/unit/infrastructure/codex/test_processes.py`（按需更新断言）
- **非目标**：不修改 `bootstrap/desktop.py`、`interfaces/`、`web/`、`SQLite busy_timeout`、`process.wait(timeout=3)` 收尾等待；不执行 `git commit`/`git push`。

## Inputs / 输入

- 前置任务：无。
- 须严格保证 `codex_daemon_restart_timeout(rpc_timeout)` 上限 `55.0s < RUNTIME (60.0s)`。

## Technical decisions / 局部技术设计

- 仅收拢服务端“外部命令/派生 RPC 预算”超时至 `src/conflua/infrastructure/timeouts.py`，不把底层进程 `wait(3)`、线程 `join(3)`、SQLite `busy_timeout` 等基础设施内部机制硬塞进来，保持职责清晰。
- `write_codex_config` 参数默认值使用 `CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS`（`8.0`），保持向后兼容（`plugin_sync.py` 传入 callable `host.timeout` 仍照常工作）。

## Implementation outline / 实施安排

1. 新增 `src/conflua/infrastructure/timeouts.py`。
2. 更新 `codex/rpc.py`、`git/worktrees.py`、`acp/session.py` 引用统一常量/派生函数。
3. 新增 `tests/unit/infrastructure/test_timeouts.py` 并核对/更新 `tests/unit/infrastructure/codex/test_processes.py` 等受影响测试。
4. 运行静态检查与定向测试，填写交付记录并 `@架构` 汇报。

## Checks and risks / 检查与风险

- 检查命令（Windows 统一 `--no-sync`）：
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_timeouts.py tests/unit/infrastructure/codex tests/unit/infrastructure/acp`（以及相关 git worktree 测试）
- 风险注意：严禁触碰 `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py`。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md`、`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\references\task-coordination.md`
- 分配与授权：总计划 `docs/plan/20261130-unified-timeout-policy.md`（修订 1）；用户频道 `seq: 43` 授权；分配编号 `UTP-20261130-T02-01`；执行者：`开发-AGY-2（0SCWHVZMW01WT）`。
- 工作区与基线：`d:/sourcecodes/mywork/conflua`，Git 基线 `6af78f0`；无前置依赖。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止修改总计划登记表）。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构（0SCW2E6MC02HK）` 汇报交付摘要（接收无需单独发空消息）。

## Reception and progress / 接收与进展

产品修改前填写接收记录并输出摘要；关键进展、阻塞或方案变化时更新记录。

- 接收：2026-11-30 22:19:40，已核对协议入口、总意图、总计划（修订 `1`）与 T02 任务方案均可读，方案为 Accepted；确认分配编号 `UTP-20261130-T02-01`、执行者 `开发-AGY-2（0SCWHVZMW01WT）`、基线 `6af78f0`、频道 `seq: 43` 授权及无前置依赖。按授权开始实施 `src/conflua/infrastructure/timeouts.py`、`codex/rpc.py`、`git/worktrees.py`、`acp/session.py` 与对应基础设施单测（严格避开 `interfaces/`、`web/` 与 `desktop.py`/`test_desktop.py`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 22:19:40 | `UTP-20261130-T02-01` / 开发-AGY-2（0SCWHVZMW01WT） | 已接收 T02，完成目标文件与现有单测核对，开始新增 `infrastructure/timeouts.py` 并替换硬编码超时。 | 本节接收记录；协议入口见 `C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md` 与 `references/task-coordination.md` |
| 2026-11-30 22:22:00 | `UTP-20261130-T02-01` / 开发-AGY-2（0SCWHVZMW01WT） | 已完成 `infrastructure/timeouts.py`、`codex/rpc.py`、`git/worktrees.py`、`acp/session.py` 改造与单测验证，交架构审查。 | 本文「交付与审查」 |

## Delivery and review / 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- **交付**：`T02` / `UTP-20261130-T02-01` / 方案修订 `1`，执行者为开发-AGY-2（`0SCWHVZMW01WT`）。输入为已接受的总意图、总计划（修订 `1`）与本文方案，无前置依赖。请 `@架构（0SCW2E6MC02HK）` 复核 `A02` 交付。
- **实际变更与范围偏差**：无范围偏差，严格限于 T02 允许文件且未触碰 `interfaces/`、`web/`、`src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py`，未执行 `git commit`/`git push`。
  - 新增 `src/conflua/infrastructure/timeouts.py`：定义 `GIT_WORKTREE_TIMEOUT_SECONDS = 30.0`、`CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS = 8.0`、`ACP_CANCEL_MAX_TIMEOUT_SECONDS = 5.0`、`ACP_CLOSE_TIMEOUT_SECONDS = 5.0`、`codex_daemon_start_timeout(rpc_timeout)`（`min(max(float(rpc_timeout), 10.0), 30.0)`）与 `codex_daemon_restart_timeout(rpc_timeout)`（`min(max(float(rpc_timeout) * 1.5, 30.0), 55.0)`）。
  - 更新 `src/conflua/infrastructure/codex/rpc.py`：`write_codex_config` 默认超时改用 `CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS`，`start_codex_daemon` 改用 `codex_daemon_start_timeout(config.timeout)`，`restart_codex_daemon` 改用 `codex_daemon_restart_timeout(config.timeout)`。
  - 更新 `src/conflua/infrastructure/git/worktrees.py`：`GitWorktrees.run` 改用 `timeout=GIT_WORKTREE_TIMEOUT_SECONDS`。
  - 更新 `src/conflua/infrastructure/acp/session.py`：`ManagedAcpSession.cancel` 上限改用 `ACP_CANCEL_MAX_TIMEOUT_SECONDS`，`ManagedAcpSession.close(close_remote=True)` 改用 `timeout=ACP_CLOSE_TIMEOUT_SECONDS`。
  - 新增 `tests/unit/infrastructure/test_timeouts.py` 并更新 `tests/unit/infrastructure/codex/test_processes.py`。
- **验收**：对应 `A02`。`test_timeouts.py` 验证 4 个常量值、`codex_daemon_start_timeout`（`[10s, 30s]` 边界）与 `codex_daemon_restart_timeout`（`[30s, 55s]` 边界及 `< 60.0s`）、`GitWorktrees.run`、`write_codex_config` 默认超时以及 `ManagedAcpSession.cancel`/`close` 调用点传递；`test_processes.py` 验证 `start_codex_daemon` 与 `restart_codex_daemon` 派生超时传递。
- **版本**：Git 基线 `6af78f0`，工作区 `d:/sourcecodes/mywork/conflua`。T02 涉及 2 个新增文件（`src/conflua/infrastructure/timeouts.py`、`tests/unit/infrastructure/test_timeouts.py`）、4 个已跟踪文件修改（`+56/-6`：`codex/rpc.py`、`git/worktrees.py`、`acp/session.py`、`test_processes.py`）及本文更新。
- **检查与修复**：在仓库根目录执行（Windows `--no-sync`），修正 `test_timeouts.py` 中 `AcpOpenState`/`FakeDialect` 与 `wait_futures` 的 `mypy` 报错后复跑，结果如下：
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）。
  - `uv run --locked --no-sync ruff format --check src tests migrations docs/task/20261130-unified-timeout-policy/T02-server-derived-timeouts.md`：通过（`332 files already formatted`）。注：全仓 `ruff format --check .` 当前因 T01 文档 `docs/task/20261130-unified-timeout-policy/T01-client-timeout-profiles.md` 第 51-60 行 Python 代码块格式问题返回非零（该文件属 T01 范围，T02 未触碰；其余 642 个文件均已格式化）。
  - `uv run --locked --no-sync mypy src tests migrations`：通过（`Success: no issues found in 330 source files`）。
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/test_timeouts.py tests/unit/infrastructure/codex tests/unit/infrastructure/acp`：通过（`225 passed in 1.72s`）。
  - T02 文件范围内的 `git diff --check`：通过。
- **未完成项与风险**：无阻塞。全仓 `ruff format --check .` 需待 T01 文档代码块格式对齐后通过；全仓回归与跨端一致性核验由 T04 统筹。
