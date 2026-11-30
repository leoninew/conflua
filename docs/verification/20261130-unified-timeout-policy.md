# Verification / 验证：统一超时分档与配置治理

最后修改时间: 2026-11-30 22:49:00

## Review status / 审查状态

Accepted

## Intent alignment / 意图对齐

- 对照已接受意图 [20261130-unified-timeout-policy.md](../intent/20261130-unified-timeout-policy.md) 与用户确认决策（频道 `seq: 43`）：
  - 全仓前后端 HTTP 客户端超时统一收敛为唯一三档基准：**`FAST = 15s`**、**`RUNTIME = 60s`**、**`BATCH_RUNTIME = 120s`**，消除客户端 10s 与服务端 30s RPC 的倒挂以及零散硬编码（`5000`、`65000`、`65.0`）。
  - CLI `--timeout` / `CONFLUA_HTTP_TIMEOUT` 严格实现**方案 B**：未显式传入（`None`）时自动按操作分档选择 `15s / 60s / 120s`；显式传入（无论放大或缩小）时精确覆盖所有请求。
  - 服务端外部命令与派生超时统一收拢至 `src/conflua/infrastructure/timeouts.py`，其中 `codex_daemon_restart_timeout` 默认 `45s`、上限 `55s`，严格低于客户端 `RUNTIME = 60s`，消除客户端与服务端临界竞态。
  - 非目标全部遵守：未改动 UI 交互定时阈值（如 `DEFAULT_EXIT_FORCE_TIMEOUT_MS`）、子进程 `wait(3)`、WS 心跳轮询、SQLite `busy_timeout`；未触碰用户工作区原有的 `desktop.py` / `test_desktop.py`；未执行 `git commit`/`git push`。

## Plan alignment / 计划对齐

- 对照总计划 [20261130-unified-timeout-policy.md](../plan/20261130-unified-timeout-policy.md)（修订 1）：
  - `T01`（`interfaces/timeouts.py`、`client.py`、`cli.py`）、`T02`（`infrastructure/timeouts.py`、`codex/rpc.py`、`git/worktrees.py`、`acp/session.py`）、`T03`（`web/src/services/*`）按零写冲突范围并行实施并通过架构逐项复审；
  - `T04-01` 全量 `pytest` 捕获 1 处旧断言（`test_runtime_interfaces.py:541` 沿用旧 `timeout >= 65.0`），经 `T01-02` 修复与 `T04-02` 终验全绿闭环，方案修订保持为 `1`。

## Task deliveries and integration / 子任务交付与集成

| ID | 当前有效交付版本 / 位置 | 必要检查与审查证据 | 集成与基线核对 | 验收归属与结果 |
| --- | --- | --- | --- | --- |
| T01 | `UTP-20261130-T01-02`（6 源码/测试文件），基线 `6af78f0` | `ruff`/`mypy` 全仓 0 问题，定向 `test_timeouts`/`test_cli_client`/`test_mcp_catalog`/`test_runtime_interfaces` 全绿 | 与 `T03` 共享三档基准 `15/60/120s` 逐接口对齐，架构复审 `accepted` | `A01` 通过 |
| T02 | `UTP-20261130-T02-01`（6 源码/测试文件），基线 `6af78f0` | `ruff`/`mypy` 0 问题，`pytest` 225 项基础设施单测全绿 | `restart_codex_daemon` 上限 `55s < RUNTIME 60s`，架构复审 `accepted` | `A02` 通过 |
| T03 | `UTP-20261130-T03-01`（`web/` 10 源码/测试文件），基线 `6af78f0` | `typecheck`/`lint`/`format` 通过，`vitest` 50 文件 / 361 测试全绿 | 与 `T01` 共用接口分档 1:1 对齐，架构复审 `accepted` | `A03` 通过 |
| T04 | `UTP-20261130-T04-02`（22 文件合并 SHA-256 `43af3896...75f0`），基线 `6af78f0` | 全量前后端门禁 + 隔离 MCP 实测 + 全仓魔法数字扫描 + `desktop.py` blob 核对全通过 | 覆盖全部 22 个产品与测试文件，架构复审 `accepted` | `A04` 通过 |

## Corrections and scope / 修复与范围

| 对齐依据 | 发现的偏差 | 实际修复 | 复验结果与证据 |
| --- | --- | --- | --- |
| `A01` / 方案 B（显式 `--timeout` / `ConfluaClient(..., 5.0)` 精确覆盖） | `T04-01` 全量 `pytest` 捕获 `tests/unit/interfaces/test_runtime_interfaces.py:541` 仍断言旧逻辑 `timeout >= 65.0` | `T01-02` 将 `:541` 更新为 `timeout == 5.0`，并新增 `test_mcp_preferences_apply_codex_proxy_uses_default_runtime_timeout` 验证未传 `timeout` 时默认 `60.0s` | `T04-02` 复跑 `test_runtime_interfaces.py` 11/11 通过、全量 `pytest` 1082/1082 通过 |

- **最终 diff 范围**：基线 `6af78f0` 之上共 22 个产品与测试文件（后端生产文件 7 个、后端测试 5 个、前端生产文件 5 个、前端测试 5 个）及本功能 SpecFlow 过程文档（意图、总计划、T01–T04 任务文档与本文）。用户原有的 `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py` 2 行修改经 blob 核对完全保留未改动。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `T01-02` 单测 + `T04-01/02` 隔离 MCP 实测（`member_add` 60s、`room_delete` 120s/15s、`apply_codex_proxy` 60s；显式 3/5/180s 精确覆盖）全部通过 |
| A02 | 通过 | `T02` 225 项基础设施单测 + `T04` 核验 `infrastructure/timeouts.py` 派生边界（`restart` 默认 `45s`、上限 `55s < 60s`）全部通过 |
| A03 | 通过 | `T03` `typecheck`/`lint`/`format` + Vitest 50 文件 / 361 测试 + `T04` 全仓扫描确认零散 `5000`/`65000` 已清除 |
| A04 | 通过 | `T04-02` 跨端一致性核验、全量后端与前端门禁及 `git diff --check` 全部通过 |

## Check results / 检查结果

| 命令 / 检查 | 实际结果 | 未运行原因 |
| --- | --- | --- |
| `uv run --locked --no-sync mypy src tests migrations` | 通过（332 source files, 0 issues） | 无 |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） | 无 |
| `uv run --locked --no-sync ruff format --check .` | 通过（645 files already formatted） | 无 |
| `uv run --locked --no-sync pytest` | 通过（1082 passed） | 无 |
| `uv run --locked --no-sync pytest tests/integration` | 通过（19 passed） | 无 |
| `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | 通过（50 test files / 361 tests passed） | 无 |
| `git diff --check` | 通过（exit code 0） | 无 |

## Risks and incomplete items / 风险与未完成项

- **剩余边界说明（非阻塞）**：本次验证覆盖了真实 MCP 工具分派与替身 HTTP opener/子进程，未触发真实共享 Codex daemon 重启或真实 Antigravity 冷启动耗时测量。

## Conclusion / 结论

- 本次需求 `A01`–`A04` 全部验收通过，前后端与服务端派生超时均已收敛至唯一权威分档，全量门禁全绿，达到可交付提交状态。
