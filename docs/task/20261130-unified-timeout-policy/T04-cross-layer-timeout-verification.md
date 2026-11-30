# Task / 子任务 T04：跨端超时一致性核验与全量门禁回归

最后修改时间: 2026-11-30 22:45:51

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：`docs/intent/20261130-unified-timeout-policy.md`
- 权威总计划：`d:/sourcecodes/mywork/conflua` -> `docs/plan/20261130-unified-timeout-policy.md`；任务 ID：`T04`；方案修订：`1`

## Goal and acceptance / 目标与验收

- 对应意图验收：`A04`。
- 交付结果：
  1. 逐接口核对 `T01`（`ConfluaClient` + CLI）与 `T03`（Web `apiClient`）的三档超时基准（`15s / 60s / 120s`）一致，确认全仓 HTTP 客户端不再残留零散 `5000`、`65000`、`65.0` 或漏配的 10s 慢接口。
  2. 核对 `T02` 服务端派生超时（`restart_codex_daemon <= 55s < 60s`、`start_codex_daemon <= 30s`、`git worktree 30s`、`acp 5s`）均集中于 `infrastructure/timeouts.py`。
  3. 核对方案 B（未传 `--timeout` / `CONFLUA_HTTP_TIMEOUT` 走分档，显式传入时放大与缩小均覆盖生效），且确认用户未提交的 `desktop.py` / `test_desktop.py` 未被触碰。
  4. 执行全量后端与前端质量门禁并输出验证报告。

## Scope and files / 范围与文件

- **只读验证为主**，不直接修改生产代码；可写回报位置仅限本文「接收与进展」「交付与审查」章节。

## Inputs / 输入

- 直接前置任务：`T01`、`T02`、`T03` 全部经主会话（架构）审查为 `accepted` 后方可派发。

## Technical decisions / 局部技术设计

- 结合全仓 `rg` 超时扫描、源码走查与全量前后端测试套件完成端到端一致性核验。

## Implementation outline / 实施安排

1. 核对 `T01`–`T03` 的实际 diff 与三档基准一致性。
2. 扫描全仓 `timeout` 定义确认无遗留零散魔法数字。
3. 运行全量后端门禁（`mypy`、`ruff check`、`ruff format --check`、`pytest`、`pytest tests/integration`）与前端门禁（`typecheck`、`lint`、`format`、`test`）以及 `git diff --check`。
4. 填写交付记录并 `@架构` 汇报。

## Checks and risks / 检查与风险

- 后端全量门禁（Windows 统一加 `--no-sync`）：`mypy src tests migrations`、`ruff check .`、`ruff format --check .`、`pytest`、`pytest tests/integration`。
- 前端全量门禁：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。

## Handoff basis / 交接依据

- 协议入口：`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\SKILL.md`、`C:\Users\leon\.gemini\config\plugins\specflow\skills\specflow\references\task-coordination.md`
- 分配与授权：总计划 `docs/plan/20261130-unified-timeout-policy.md`（修订 1）；用户频道 `seq: 43` 授权；当前有效分配编号 `UTP-20261130-T04-02`（`T01-02` 已修复 `test_runtime_interfaces.py:541` 旧断言并经架构审查 `accepted`）；执行者：`测试-Codex-1（0SCW4DG0C02F2）`。
- 工作区与基线：`d:/sourcecodes/mywork/conflua`，Git 基线 `6af78f0` + 已由架构验收 `accepted` 的 `T01`（`UTP-20261130-T01-01`）、`T02`（`UTP-20261130-T02-01`）、`T03`（`UTP-20261130-T03-01`）共享工作区快照（注意用户原有未提交的 `desktop.py`/`test_desktop.py` 2 行修改与本功能无关，严禁触碰）。
- 可写回报位置：本文「接收与进展」「交付与审查」章节（禁止修改生产代码与总计划登记表）。
- 回报渠道：写入本文记录后，通过 Conflua `message_publish` `@架构（0SCW2E6MC02HK）` 汇报验收测试结论（接收无需单独发空消息）。

## Reception and progress / 接收与进展

产品修改前填写接收记录并输出摘要；关键进展、阻塞或方案变化时更新记录。

- 接收 `UTP-20261130-T04-01`，方案修订 `1`，执行者 `测试-Codex-1（0SCW4DG0C02F2）`。已核对频道 `seq: 52` 派发与总计划登记的 `seq: 43` 授权，`T01`、`T02`、`T03` 均为 `accepted`。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-30 22:29:30 | `UTP-20261130-T04-01` / 测试-Codex-1 | 接收跨端超时核验与全量门禁 | `HEAD=6af78f0`，用户原有桌面代码与测试分别增加一行 `text_select` 配置及其断言。 |
| 2026-11-30 22:34:02 | `UTP-20261130-T04-01` / 测试-Codex-1 | 完成逐接口分档比对、MCP 方案 B 实测、派生预算核查和全量门禁 | 后端全量复现一处仍依赖旧 `65.0s` 规则的断言，证据见交付章节。 |
| 2026-11-30 22:43:48 | `UTP-20261130-T04-02` / 测试-Codex-1（0SCW4DG0C02F2） | 接收修订 `1` 的终验复跑，复核 `A01`–`A04` | 频道 `seq: 56` 与总计划执行登记。基线 `6af78f0`，`T01-02`、`T02` 和 `T03` 均为 `accepted`。已核对 MCP 断言修复和两处桌面改动。 |
| 2026-11-30 22:45:51 | `UTP-20261130-T04-02` / 测试-Codex-1 | 复验首轮 MCP 断言与全量门禁，核对共享工作区快照 | `A01`–`A04` 验证通过，见第二轮交付记录。 |

## Delivery and review / 交付与审查

宣布交付前填写以下记录；无对应问题时写“无”。

- **交付**　`T04` / `UTP-20261130-T04-01` / 修订 `1`。测试-Codex-1（`0SCW4DG0C02F2`）提交跨端核验和门禁结果，由架构审查。
- **实际变更与范围**　本次仅更新本文。工作区包含前置交付的 21 个产品和测试文件、6 个本功能过程文档，以及用户原有的两处桌面变更。`desktop.py` 只增 `text_select=True`，`test_desktop.py` 只增对应断言。两文件 blob 与接收时一致，分别为 `bbff18a933c30b78898c02289a0d3f0b2320d758`、`e632e4203a45801018f076e47024b1d07acb3760`。
- **验收**　跨端三档、共用接口分档、方案 B 与服务端派生预算符合计划。生产 HTTP 客户端旧超时字面量扫描通过。后端全量单测存在旧契约断言，`A04` 全量门禁未通过，待架构安排修复和复验。
- **版本**　`HEAD=6af78f0ccf55ac8de5d3844d7ca0c888bd5c5f5b`，`T01` 的 5 个文件与交付 blob 一致，`T02` 为 4 修改（`+56/-6`）及 2 新增，`T03` 为 9 修改（`+341/-27`）及 1 新增。21 个产品及测试文件按仓库相对路径序数升序排列 `路径 blob`，用 LF 连接并保留末尾 LF，UTF-8 SHA-256 为 `feba91815521a10b47e0e4ef53474713b4c15309b2a17417a4a65c8419100f83`。

### 跨端逐接口核验

| 接口或分支 | 实际分档与边界 |
| --- | --- |
| 三档权威定义 | `interfaces/timeouts.py` 为 `15.0 / 60.0 / 120.0` 秒，`web/src/services/api.ts` 为 `15_000 / 60_000 / 120_000` 毫秒。通用 `ConfluaClient.request` 与 Axios 实例默认 `FAST`。 |
| 应用信息、偏好 | Web `GET /api/app`、两端偏好查询和更新为 `FAST`。应用 Codex 代理为 `RUNTIME`。 |
| 聊天室 | 两端列表、新建、更新为 `FAST`。删除默认或显式关闭会话时为 `BATCH_RUNTIME`，保留会话为 `FAST`。 |
| 频道 | 两端频道列表、读取、更新、删除、领号为 `FAST`，Web 频道消息头汇总同档。创建频道启用 worktree 为 `RUNTIME`，普通创建为 `FAST`。归档关闭会话为 `BATCH_RUNTIME`，保留会话为 `FAST`。频道清理为 `RUNTIME`。 |
| 快照、历史和队列 | 两端频道快照、元数据、活动、事件、消息列表／单条／更新／发布、队列查询和单条移除为 `FAST`。Python 队列清理默认 `FAST`，`clear_codex=True` 改用 `RUNTIME`。 |
| 成员和分组 | 两端创建或绑定已有／新会话的成员、候选会话列表、绑定、打断、恢复和模型读写为 `RUNTIME`，解绑和分组新增／修改为 `FAST`。成员修改带会话改名时用 `RUNTIME`，成员移除需关会话时用 `RUNTIME`，相应纯本地分支为 `FAST`。分组删除关闭会话为 `BATCH_RUNTIME`，Python 保留会话分支为 `FAST`。Python 无会话的 `member_add` 走 `member_create`，为 `FAST`。 |
| 会话、能力与图片 | 两端会话详情、模型列表、技能目录和图片上传走 `RUNTIME`，会话绑定查询走 `FAST`。Python 独有包装的会话新建／改名／单关与成员 MCP 发现走 `RUNTIME`，成员树／目录／上下文、发布回执及投递历史走 `FAST`。Python `image_read` 生成资源地址。 |

- **方案 B**　`test_cli_uses_operation_profiles_unless_timeout_is_set` 覆盖 CLI 三档自动选择、环境变量 `3.5s` 缩短和参数 `180s` 放大。隔离运行 `uv run --locked --no-sync python -`，以真实 MCP 工具分派和替身 opener 捕获 `member_add`、`room_delete(True)`、`room_delete(False)`、`preferences_apply_codex_proxy`，默认依次为 `60/120/15/60s`，覆盖 `3s`、`180s`、`5s` 时均原值透传。全程使用样例上下文和替身传输。
- **派生预算**　`infrastructure/timeouts.py` 集中定义 Git `30s`、Codex 配置命令默认 `8s`、ACP cancel 上限及 close `5s`。以 `1/30/100s` RPC 配置实测 daemon 启动为 `10/30/30s`，重启为 `30/45/55s`，默认 `45s` 且相对客户端 `60s` 至少留 `5s`。`codex/rpc.py` 将预算传给 `subprocess.run`，定向用例验证调用点传参。
- **全仓遗留扫描**　扫描 Python HTTP opener、Axios、`fetch` 和旧值 `5000`、`65000`、`65.0` 及 `10.0`。生产 HTTP 请求未见这些旧值。`5000` 命中导航刷新间隔、终端回滚行数等。`10.0` 档外命中为服务端派生下限或运行时测试配置。旧 HTTP `65.0` 断言仍存在，见下文。

### 命令结果

| 目录 | 命令 | 结果 |
| --- | --- | --- |
| 根目录 | `uv run --locked --no-sync mypy src tests migrations` | 退出 `0`，332 个源文件无问题 |
| 根目录 | `uv run --locked --no-sync ruff check .` | 退出 `0`，`All checks passed!` |
| 根目录 | `uv run --locked --no-sync ruff format --check .` | 退出 `0`，645 个文件已格式化 |
| 根目录 | `uv run --locked --no-sync pytest` | 退出 `1`，`1 failed, 1080 passed in 9.50s` |
| 根目录 | `uv run --locked --no-sync pytest tests/integration` | 退出 `0`，`19 passed in 2.91s` |
| `web/` | `pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | 退出 `0`，Vitest 50 个文件、361 项通过 |
| 根目录 | `git diff --check`、`git status --short --untracked-files=all` | 空白检查退出 `0`，18 个已跟踪修改、11 个未跟踪文件，索引无暂存改动 |

### 待仲裁事项

`tests/unit/interfaces/test_runtime_interfaces.py:537` 的 `test_mcp_covers_preferences_capabilities_group_preserve_and_antigravity_env` 仍断言应用 Codex 代理的 `timeout >= 65.0`。测试以 `ConfluaClient(..., 5.0)` 构建真实 MCP 分派，方案 B 下应传 `5.0`，与上面的独立 opener 探测一致。单独执行 `uv run --locked --no-sync pytest -q tests/unit/interfaces/test_runtime_interfaces.py::test_mcp_covers_preferences_capabilities_group_preserve_and_antigravity_env --tb=short` 同样失败。请架构安排更新该断言并复跑全量 Python 门禁。

本轮耗时证据来自预算计算、调用点单测与替身传输。真实共享 daemon 重启和真实 Antigravity 冷启动耗时未实测。

### 第二轮终验 `UTP-20261130-T04-02`

修订 `1` 的 `A01`–`A04` 全部通过验证，提交架构终审。首轮 MCP 旧断言已修复，`test_runtime_interfaces.py` 全部 11 项通过，其中 `:541` 验证显式 `5.0s` 精确覆盖，`:576` 新增默认 `60.0s` 的代理应用用例。两项均通过真实 MCP 工具分派，由替身 HTTP opener 捕获请求超时。

| 验收项 | 终验证据 |
| --- | --- |
| `A01` | Python 常量和逐接口分档维持首轮核验结果，CLI 和环境变量的放大、缩小覆盖测试通过。MCP 显式 `5.0s` 和默认 `60.0s` 用例通过。 |
| `A02` | daemon 启动和重启派生预算用例通过，重启默认 `45s`、上限 `55s`，低于 `RUNTIME=60s`。Git、Codex 配置命令与 ACP 共用基础设施常量的调用点测试通过。 |
| `A03` | Axios 以 `15_000ms` 为默认值，运行时和批处理采用 `60_000ms` 和 `120_000ms`。已核对首轮逐接口分档对应的产品文件内容，并通过全量前端门禁。 |
| `A04` | 首轮发现的旧 HTTP `65.0` 断言已移除。扫描中的 `10.0` 是基础设施运行时测试配置。前后端全量门禁通过。两处 `text_select` 改动逐文件 blob 与首轮一致。 |

| 目录 | 命令 | 结果 |
| --- | --- | --- |
| 根目录 | `uv run --locked --no-sync mypy src tests migrations` | 332 个源文件，无问题，退出 `0` |
| 根目录 | `uv run --locked --no-sync ruff check .` | `All checks passed!`，退出 `0` |
| 根目录 | `uv run --locked --no-sync ruff format --check .` | 645 个文件已格式化，退出 `0` |
| 根目录 | `uv run --locked --no-sync pytest` | `1082 passed in 15.42s`，退出 `0` |
| 根目录 | `uv run --locked --no-sync pytest tests/integration` | `19 passed in 4.94s`，退出 `0` |
| `web/` | `pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test` | 整链退出 `0`，Vitest 50 个文件、361 项通过 |
| 根目录 | `git diff --check`、`git status --short --untracked-files=all` | 空白检查退出 `0`，19 个已跟踪修改和 11 个未跟踪文件，索引无暂存改动 |

基线为 `6af78f0ccf55ac8de5d3844d7ca0c888bd5c5f5b`。`test_runtime_interfaces.py` 的 blob 为 `30ca3733ebbf0996f20bc0c67011c91bfc360ada`，与 `T01-02` 交付匹配。其余 21 个产品及测试文件的合并指纹与首轮一致，本轮 22 个文件的合并 SHA-256 为 `43af3896ecc1590226bd6c812c947ac17f38cff2c11a7af033b80aa4f70275f0`。用户的 `desktop.py` 与 `test_desktop.py` 分别保留首轮记录的 `bbff18a933c30b78898c02289a0d3f0b2320d758` 和 `e632e4203a45801018f076e47024b1d07acb3760`。本轮追加内容位于本文，验证范围内无待处理项。
