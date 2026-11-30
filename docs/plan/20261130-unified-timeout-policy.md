# Plan / 计划：统一超时分档与配置治理

最后修改时间: 2026-11-30 22:49:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 关联已接受意图：[20261130-unified-timeout-policy.md](../intent/20261130-unified-timeout-policy.md)
- 用户确认决策（频道 `seq: 43`）：分档 `FAST = 15s`、`RUNTIME = 60s`、`BATCH_RUNTIME = 120s`；CLI `--timeout` / `CONFLUA_HTTP_TIMEOUT` 采用**方案 B**（未显式传参按分档，显式传参覆盖）；静态共享基准；按 SpecFlow 拆分并由架构审查验收。

## Technical decisions / 技术设计与决策

### 1. 共享契约：前后端统一超时三档基准（T01、T02、T03 共享）

| 档位 | Python (`src/conflua/interfaces/timeouts.py`) | Web (`web/src/services/api.ts`) | 语义与适用范围 |
| --- | --- | --- | --- |
| `FAST` | `15.0` s | `15_000` ms | 纯本地 DB / 配置 / 历史 / 状态查询与写入（不触发外部运行时或 Git 子进程） |
| `RUNTIME` | `60.0` s | `60_000` ms | 单次外部运行时 RPC（Codex/Antigravity 建会话/恢复/绑定/列表/模型/能力/打断/单关/改名）、Git worktree 创建、Codex 代理重启、图片上传 |
| `BATCH_RUNTIME` | `120.0` s | `120_000` ms | 多会话串行关闭批处理（`member_group_delete`、`channel_archive`、`room_delete` 在 `close_session=True` 时） |

### 2. 方案 B：CLI `--timeout` / `CONFLUA_HTTP_TIMEOUT` 覆盖规则（T01）
- `ConfluaClient.__init__(self, base_url: str, timeout: float | None = None, ...)`：
  - 若 `timeout is not None`：校验 `math.isfinite(timeout) and timeout > 0`（否则抛 `invalid_timeout`），作为用户显式覆盖值 `self.timeout = timeout`。
  - 若 `timeout is None`：`self.timeout = None`，每次请求调用 `resolve_http_timeout(profile, self.timeout)` 返回对应分档秒数（`15.0` / `60.0` / `120.0`）。
  - `for_session` / `for_channel` 原样透传 `self.timeout`。
- `cli.py`：`--timeout`（`envvar="CONFLUA_HTTP_TIMEOUT"`）默认改为 `None`（`default=None`），帮助文本清晰说明「未指定时按操作类型自动分档（常规 15s / 运行时 60s / 批量关会话 120s）；显式指定时覆盖单次请求超时」。
- MCP 服务通过 CLI 入口构造 `ConfluaClient`，默认 `timeout=None` 因此自动获得分档超时，`member_add` 等慢操作自然使用 `60.0s`，不再被 10s 截断。

### 3. 服务端派生超时约束（T02）
- 新增 `src/conflua/infrastructure/timeouts.py` 作为服务端基础设施外部进程超时的唯一定义点：
  - `GIT_WORKTREE_TIMEOUT_SECONDS = 30.0`
  - `CODEX_CONFIG_COMMAND_TIMEOUT_SECONDS = 8.0`
  - `ACP_CANCEL_MAX_TIMEOUT_SECONDS = 5.0`
  - `ACP_CLOSE_TIMEOUT_SECONDS = 5.0`
  - `codex_daemon_start_timeout(rpc_timeout: float) -> float`：`min(max(rpc_timeout, 10.0), 30.0)`
  - `codex_daemon_restart_timeout(rpc_timeout: float) -> float`：`min(max(rpc_timeout * 1.5, 30.0), 55.0)`（默认 `rpc_timeout=30s` 时为 `45.0s`，上限 `55.0s` 严格小于客户端 `RUNTIME = 60.0s`，留出至少 5s 结构化错误返回缓冲！）

### 4. Web 前端统一分档（T03）
- `web/src/services/api.ts` 导出 `HTTP_TIMEOUT_MS = { fast: 15_000, runtime: 60_000, batchRuntime: 120_000 } as const`，并在 `axios.create({ timeout: HTTP_TIMEOUT_MS.fast, ... })` 中设为全局默认。
- 清除 `appInfoApi.ts`（`5000`）和 `preferencesApi.ts`（`5000` / `65000`）中的零散硬编码；在 `preferencesApi.ts`、`channelApi.ts`、`roomApi.ts` 中对 `RUNTIME` 与 `BATCH_RUNTIME` 接口显式传递 `timeout: HTTP_TIMEOUT_MS.runtime` / `HTTP_TIMEOUT_MS.batchRuntime`，其余纯本地接口统一继承默认 `HTTP_TIMEOUT_MS.fast`。

### 5. 零冲突文件隔离约束
- `T01` 仅改 `src/conflua/interfaces/timeouts.py`、`client.py`、`cli.py` 及 `tests/unit/interfaces/` 对应测试。
- `T02` 仅改 `src/conflua/infrastructure/timeouts.py`、`codex/rpc.py`、`git/worktrees.py`、`acp/session.py` 及 `tests/unit/infrastructure/` 对应测试。
- `T03` 仅改 `web/`。
- **全部任务严禁修改** `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py`（用户未提交修改）。

## Implementation steps / 实施步骤

1. **并行批次 1（`T01`、`T02`、`T03` 零冲突并行）**：
   - `T01` 实现后端客户端超时分档与方案 B 覆盖（`A01`）。
   - `T02` 收拢服务端基础设施派生超时与外部命令常量（`A02`）。
   - `T03` 实现 Web 前端 `apiClient` 统一超时分档治理（`A03`）。
2. **主会话（架构）逐项代码复审与门禁验收 `T01`、`T02`、`T03`**。
3. **批次 2（`T04`）**：`T01`–`T03` 全部 `accepted` 后放行 `测试-Codex-1` 执行跨端一致性核验与全量门禁回归（`A04`）。
4. **整体验证收尾（架构）**：落盘 `docs/verification/20261130-unified-timeout-policy.md` 并汇报用户。

## Files to change / 修改范围

- **T01**：`src/conflua/interfaces/timeouts.py`（新增）、`src/conflua/interfaces/client.py`、`src/conflua/interfaces/cli.py`、`tests/unit/interfaces/test_cli_client.py`、`tests/unit/interfaces/test_timeouts.py`（新增）
- **T02**：`src/conflua/infrastructure/timeouts.py`（新增）、`src/conflua/infrastructure/codex/rpc.py`、`src/conflua/infrastructure/git/worktrees.py`、`src/conflua/infrastructure/acp/session.py`、`tests/unit/infrastructure/test_timeouts.py`（新增）、`tests/unit/infrastructure/codex/test_processes.py`
- **T03**：`web/src/services/api.ts`、`web/src/services/appInfoApi.ts`、`web/src/services/preferencesApi.ts`、`web/src/services/channelApi.ts`、`web/src/services/roomApi.ts`、`web/tests/services/api.test.ts`、`web/tests/services/appInfoApi.test.ts`、`web/tests/services/channelApi.test.ts`、`web/tests/services/roomApi.test.ts`、`web/tests/services/preferencesApi.test.ts`（新增或更新）

## Tasks and coordination / 子任务与协调

### Coordination / 协调信息

- 方案修订：1
- 权威协调根：`d:/sourcecodes/mywork/conflua`（总计划：`docs/plan/20261130-unified-timeout-policy.md`）
- 仲裁会话：架构（`0SCW2E6MC02HK`，频道 `0SCW24SD8000D`）
- 阶段授权：用户在频道 `0SCW24SD8000D` `seq: 43` 确认采纳建议、方案 B、`65 -> 60` 并授权按 SpecFlow 拆分实施与验收（不含 Git 提交/推送）。

### Task definitions / 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `docs/task/20261130-unified-timeout-policy/T01-client-timeout-profiles.md` | 无 | `interfaces/timeouts.py` 三档定义（15/60/120s）、`ConfluaClient` 全方法分档映射、CLI 方案 B 覆盖语义与单测；静态检查与定向 pytest 通过 | A01 |
| T02 | `docs/task/20261130-unified-timeout-policy/T02-server-derived-timeouts.md` | 无 | `infrastructure/timeouts.py` 收拢运行时与 Git 派生超时（`restart_codex_daemon` `< 60s`）及单测；静态检查与定向 pytest 通过 | A02 |
| T03 | `docs/task/20261130-unified-timeout-policy/T03-web-http-timeout-profiles.md` | 无 | `api.ts` `HTTP_TIMEOUT_MS`（15s/60s/120s）与默认超时、`appInfoApi`/`preferencesApi`/`channelApi`/`roomApi` 全分档对齐与单测；前端门禁通过 | A03 |
| T04 | `docs/task/20261130-unified-timeout-policy/T04-cross-layer-timeout-verification.md` | T01、T02、T03 全部经主会话审查为 `accepted` | 跨前后端分档一致性核验、遗留魔法数字排查、方案 B 与服务端余量校验、全量前后端门禁回归报告 | A04 |

### Execution registry / 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发-Codex-1（0SCW4B08M0190） | UTP-20261130-T01-02 | 基线 `6af78f0` 工作区快照（`T01-02` 测试断言更新） | 2026-11-30 22:42 架构复审验收通过（`test_runtime_interfaces.py` 显式 `5.0s` 覆盖与默认 `60.0s` 均通过，`ruff`/`mypy` 0 问题、11 项定向测试全绿） |
| T02 | accepted | 开发-AGY-2（0SCWHVZMW01WT） | UTP-20261130-T02-01 | 基线 `6af78f0` 工作区快照（`infrastructure/timeouts.py` 等 6 文件） | 2026-11-30 22:23 架构独立复审与门禁验收通过（`ruff`/`mypy` 0 问题、`pytest` 225 passed，`restart_codex_daemon` 上限 `55s < 60s` 且零越界） |
| T03 | accepted | 开发-AGY-1（0SCW4ERTC004H） | UTP-20261130-T03-01 | 基线 `6af78f0` 工作区快照（`web/` 9 修改 + 1 新增） | 2026-11-30 22:26 架构独立复审与门禁验收通过（`HTTP_TIMEOUT_MS` 15/60/120s 全量对齐、零散硬编码清除、`typecheck`/`lint`/`format` 与 `vitest` 50 files / 361 tests 全绿） |
| T04 | accepted | 测试-Codex-1（0SCW4DG0C02F2） | UTP-20261130-T04-02 | 基线 `6af78f0` + 22 文件共享工作区快照（SHA-256 `43af3896...75f0`） | 2026-11-30 22:49 架构整体验收通过：前后端 `15/60/120s` 逐接口对齐、方案 B 显式覆盖、服务端重启预算 `< 60s` 与全量前后端门禁全绿，用户桌面 2 行修改原样保留 |

由主会话按协作契约更新执行状态；task 的方案 Accepted 不代表交付已接受。

### DAG and integration / DAG 与集成

```mermaid
flowchart LR
  T01["T01 后端客户端分档与方案B"] --> T04["T04 跨端一致性与全量回归"]
  T02["T02 服务端派生超时收拢"] --> T04
  T03["T03 前端 apiClient 分档治理"] --> T04
```

- **合法执行顺序**：`T01`、`T02`、`T03` 零文件重叠，第一批次并行实施；三者均经主会话审查 `accepted` 后放行 `T04`。
- **集成责任**：主会话在审查 `T01`–`T03` 时对照共享契约表逐方法校验分档一致性，并在 `T04` 中做全仓魔法数字与全量测试复核。

### Assignment history / 分配历史

| 时间 | ID | 分配编号 | 执行者 | 动作与依据 |
| --- | --- | --- | --- | --- |
| 2026-11-30 22:16:00 | T01 | UTP-20261130-T01-01 | 开发-Codex-1（0SCW4B08M0190） | 初始分配；依据频道 `seq: 43` 用户授权与总计划修订 1 |
| 2026-11-30 22:16:00 | T02 | UTP-20261130-T02-01 | 开发-AGY-2（0SCWHVZMW01WT） | 初始分配；依据频道 `seq: 43` 用户授权与总计划修订 1 |
| 2026-11-30 22:16:00 | T03 | UTP-20261130-T03-01 | 开发-AGY-1（0SCW4ERTC004H） | 初始分配；依据频道 `seq: 43` 用户授权与总计划修订 1 |
| 2026-11-30 22:28:30 | T04 | UTP-20261130-T04-01 | 测试-Codex-1（0SCW4DG0C02F2） | 前置 T01/T02/T03 均经主会话审查 accepted 后放行分配；依据频道 `seq: 43` 用户授权与总计划修订 1 |
| 2026-11-30 22:36:30 | T01 | UTP-20261130-T01-02 | 开发-Codex-1（0SCW4B08M0190） | 验证修复：更新 `tests/unit/interfaces/test_runtime_interfaces.py:541` 旧 `timeout >= 65.0` 断言以对齐方案 B |
| 2026-11-30 22:42:30 | T04 | UTP-20261130-T04-02 | 测试-Codex-1（0SCW4DG0C02F2） | T01-02 已审查 accepted，派发终验复跑全量门禁 |

## Verification plan / 检查与验证安排

- 后端门禁（Windows 统一加 `--no-sync`）：`mypy src tests migrations`、`ruff check .`、`ruff format --check .`、`pytest`、`pytest tests/integration`。
- 前端门禁：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。
- 跨端契约审计：核验全仓 `timeout` 定义无零散 `5000`/`65000`/`65.0` 残留，确认 `desktop.py` 未被触碰。

## Risks and recovery / 风险与恢复

- 严禁修改用户工作区现有的 `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py`。
- 若发现某些接口在特殊参数下涉及外部运行时（如 `member_update` 传 `session_name`、`queue_clear` 传 `clear_codex=True`），须按实际是否触碰外部运行时动态选档，避免误归 `FAST`。

## User review notes / 用户审查记录

- 用户在频道 `seq: 43` 确认采纳方案 B、数值 `15s / 60s / 120s` 并授权拆分派发与验收。
