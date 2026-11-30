# Intent / 意图：统一超时分档与配置治理（消除零散、不一致的超时设置）

最后修改时间: 2026-11-30 22:16:00

## Review status / 审查状态

Accepted

## Background / 背景

在频道协作中通过 MCP 调用 `member_add` 创建 Antigravity 托管会话时，连续两次触发 `transport_error`（`outcome: "unknown"`），但服务端实际在 20–40 秒后成功完成了会话创建与成员绑定。全仓核查所有超时定义后，发现根因是**缺乏按操作语义分档的统一超时契约，存在多处倒挂与零散硬编码**：

1. **调用方与下游 RPC 超时倒挂（核心问题）**：
   - `src/conflua/interfaces/cli.py:123`：`ConfluaClient`（CLI 与 MCP 共用）默认 `--timeout`（`CONFLUA_HTTP_TIMEOUT`）为 **`10.0s`**。
   - `config/conflua.yaml` / `src/conflua/bootstrap/settings.py`：服务端 `codex.rpc_timeout` 与 `antigravity.rpc_timeout` 默认均为 **`30.0s`**；且一次业务请求（如新建 Antigravity 会话、批量关闭分组/频道/聊天室会话）可能串联多次 RPC，合法耗时可达 **20–60s+**。
   - `src/conflua/interfaces/client.py:361`：仅 `preferences_apply_codex_proxy` 单点硬编码了 `timeout=max(self.timeout, 65.0)`，其余所有慢接口全裸跑在 `10.0s`，极易提前断连产生 `outcome: unknown`。
2. **前后端客户端超时风格割裂、魔法数字重复**：
   - `web/src/services/api.ts:111`：`apiClient` 无全局默认超时（无限等待）；
   - `web/src/services/appInfoApi.ts:17` 零散写死 `5000ms`；
   - `web/src/services/preferencesApi.ts:51, 67` 零散写死 `5000ms` 与 `65000ms`；
   - `web/src/services/roomApi.ts` / `channelApi.ts` 均未设超时，慢请求无统一上限与错误反馈。
3. **服务端运行时派生超时散落且与 `RUNTIME=60s` 临界竞争**：
   - `src/conflua/infrastructure/codex/rpc.py:179`（`restart_codex_daemon` 写死 `60s`，与客户端 `RUNTIME=60s` 无余量缓冲）、`rpc.py:142`（`start_codex_daemon` 写死 `min(max(config.timeout, 10.0), 30.0)`）、`infrastructure/git/worktrees.py:18`（写死 `30s`）、`infrastructure/acp/session.py:296, 325`（写死 `5.0s`）。

## Goals / 目标

1. **建立清晰的「操作语义分档（Timeout Profiles）」单一权威定义**（已按用户 `seq: 43` 确认数值：`15s / 60s / 120s`）：
   - **`FAST`（纯本地 DB / 配置 / 历史查询与写入）**：`15s`（`15.0` / `15_000 ms`）。
   - **`RUNTIME`（单次外部运行时 / Git / 代理重启 / 图片上传）**：`60s`（`60.0` / `60_000 ms`）。
   - **`BATCH_RUNTIME`（多会话串行关闭或批处理）**：`120s`（`120.0` / `120_000 ms`）。
2. **统一 `ConfluaClient` 与 CLI/MCP 超时策略（方案 B：显式传参优先）**：
   - 引入集中式 `src/conflua/interfaces/timeouts.py` 定义三档常量与解析函数；
   - CLI `--timeout` / `CONFLUA_HTTP_TIMEOUT` **未显式传入时（`None`）**，按每个接口声明的分档自动选择 `15s / 60s / 120s`；
   - **显式传入 `--timeout X` 或设置 `CONFLUA_HTTP_TIMEOUT=X` 时**，严格尊重用户指定值 `X`（同时支持放大与排障快速失败）。
3. **统一 Web 前端 HTTP 超时策略（静态共享基准）**：
   - 在 `web/src/services/api.ts` 集中定义与后端对称的 `HTTP_TIMEOUT_MS = { fast: 15_000, runtime: 60_000, batchRuntime: 120_000 }`，为 `apiClient` 配置默认 `HTTP_TIMEOUT_MS.fast`；
   - 替换 `appInfoApi.ts`、`preferencesApi.ts` 的零散硬编码，并为 `roomApi.ts`、`channelApi.ts` 全部接口按操作语义归属分档。
4. **收拢服务端运行时与 Git 派生超时预算**：
   - 新增 `src/conflua/infrastructure/timeouts.py` 收拢 `restart_codex_daemon`、`start_codex_daemon`、`git worktree`、`codex config` 与 `acp cancel/close` 超时常量与派生函数，确保 `restart_codex_daemon` 派生预算（默认 `45s`，上限 `55s`）严格低于客户端 `RUNTIME`（`60s`），避免客户端与服务端临界竞态。

## Non-goals / 非目标

- 不将 UI 交互延迟阈值（`WINDOW_REVEAL_TIMEOUT_SECONDS = 3.0`、`DEFAULT_EXIT_FORCE_TIMEOUT_MS = 3000`）、子进程收尾等待（`wait(timeout=3)`）、WebSocket 心跳轮询（`0.5s/1s`）与 SQLite `busy_timeout` 揉入客户端 HTTP 超时分档。
- 不修改现有 HTTP 路由路径、请求体结构或业务错误码契约。
- 不触碰工作区中用户未提交的 `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py`。
- 不自动执行 `git commit` 或 `git push`。

## Scenarios / 场景

- **场景 1（MCP / CLI 拉起 Antigravity 成员）**：未显式指定 `--timeout` 时，`member_add` / `session_create` 自动使用 `RUNTIME`（`60s`），20–40s 正常冷启动不再误报 `transport_error`。
- **场景 2（批量关闭会话）**：`member_group_delete`、`channel_archive`、`room_delete` 在 `close_session=True` 时自动使用 `BATCH_RUNTIME`（`120s`）；`close_session=False` 时走 `FAST`（`15s`）。
- **场景 3（方案 B 显式覆盖）**：用户传入 `--timeout 3` 或 `CONFLUA_HTTP_TIMEOUT=180` 时，所有请求均严格使用 `3s` 或 `180s` 覆盖默认分档。
- **场景 4（Web 端统一控时）**：前端所有请求均走 `HTTP_TIMEOUT_MS` 三档（默认 `15s`、运行时 `60s`、批量关会话 `120s`），不再有零散 `5000`/`65000` 魔法数字或无限挂起请求。
- **场景 5（Codex 代理重启超时分层）**：服务端 `restart_codex_daemon` 派生超时默认 `45s`（上限 `55s`），严格小于客户端 `RUNTIME`（`60s`），超时时客户端稳定收到服务端结构化 `503`，不提前断连。

## Acceptance criteria / 验收标准

- **A01（后端客户端分档与方案 B 覆盖）**：新增 `src/conflua/interfaces/timeouts.py`（`15s / 60s / 120s`），`ConfluaClient` 全部方法显式归属分档且消除单点硬编码；CLI `--timeout` / `CONFLUA_HTTP_TIMEOUT` 未传走分档、显式传参覆盖全接口；单测完整覆盖分档映射与方案 B 行为。
- **A02（服务端派生超时收拢）**：新增 `src/conflua/infrastructure/timeouts.py` 收拢 `codex/rpc.py`、`git/worktrees.py`、`acp/session.py` 的派生与外部命令超时，`restart_codex_daemon` 严格低于 `RUNTIME=60s`；单测覆盖派生边界与各调用点。
- **A03（Web 前端统一超时分档）**：`web/src/services/api.ts` 导出 `HTTP_TIMEOUT_MS`（`15_000 / 60_000 / 120_000`）并设 `apiClient` 默认 `15_000`；消除 `appInfoApi.ts`/`preferencesApi.ts` 零散硬编码，完整覆盖 `roomApi.ts`/`channelApi.ts` 全接口分档；前端单测覆盖分档传递且全绿。
- **A04（跨端一致性核验与全量门禁）**：核对前后端三档基准与全接口映射一致、零遗留魔法数字（`5000`/`65000`/`65.0`）、不触碰 `desktop.py`，全量后端与前端门禁及测试通过。

## Workload and decomposition / 工作量与拆分

- 按零写冲突原则拆分为 4 个子任务：
  - `T01`：后端客户端超时分档、`ConfluaClient` 与 CLI 方案 B（`A01`）
  - `T02`：服务端运行时与 Git 派生超时收拢（`A02`）
  - `T03`：Web 前端 `apiClient` 统一超时分档与单测（`A03`）
  - `T04`：跨端一致性核验与全量门禁回归（`A04`，依赖 `T01`、`T02`、`T03`）

## Questions and decisions / 问题与决策

- **已确认决策（用户频道 `seq: 43`）**：
  1. 分档数值：`FAST = 15s`、`RUNTIME = 60s`（由 65 改为 60）、`BATCH_RUNTIME = 120s`。
  2. CLI `--timeout` / `CONFLUA_HTTP_TIMEOUT` 采用 **方案 B**：未显式传参时按分档自动选值；显式传参时严格覆盖单次请求超时。
  3. 前后端采用静态共享基准（各自唯一权威常量模块），保持 `15s / 60s / 120s` 一致。

## Risks / assumptions / 风险 / 假设

- 现有部分后端单测（`test_cli_client.py`）和前端单测（`appInfoApi.test.ts`）对旧硬编码值（`10` / `5000`）有断言，需在 `T01` 与 `T03` 中同步更新为新分档断言并保留显式覆盖校验。
- 工作区当前存在用户未提交的 `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py`（共 `+2` 行），全部任务须严格避开这两个文件。

## User review notes / 用户审查记录

- 用户在频道 `seq: 32` 要求记录并评估，在 `seq: 43` 明确确认“采纳建议，方案B 拆分任务，仅 65 改成 60”，授权推进 Plan、拆分派发与审查验收。
