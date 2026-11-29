# 意图：多运行时扩展路线拆分与基础架构优化（任务 1：基本功）
最后修改时间: 2026-11-29 10:03:00

## 审查状态

Accepted（2026-11-29 频道 `seq: 57` 用户审查通过并授权进入实施：架构负责审查、验收、协作；开发1、开发2领取并实施子任务；测试负责验收验证）。

## 背景与目标

### 背景与三任务总体拆分

Conflua 在 `v0.78.0` 已完成从单一 Codex 到 Codex + Antigravity 的双运行时共存，建立了 `AgentRuntimeAdapter`、`ExternalQueueSupport`、`RuntimeRouter` 与结构化 `Preferences.agents` 底座。现需继续评估并推进 **Grok Build CLI（`grok`）** 与 **Claude Code CLI（`claude`）** 接入。

经代码审视与本机实测，将整体工作拆分为 **3 个独立里程碑任务**，按“先打牢基础、再增量接入”顺序推进：

| 里程碑 | 名称 | 状态 | 核心范围与前置依赖 |
| --- | --- | --- | --- |
| **任务 1（本次）** | **多运行时基础架构优化（基本功）** | **Accepted / 实施中** | 抽离公共托管辅助与 ACP 协议底座、解除数据库 `sessions.runtime` 硬编码枚举约束、收口后端回调注册与前端 Runtime 二元分支；对外行为与现有双运行时完全等价。 |
| **任务 2（后续）** | **Grok Build CLI 接入** | **暂不实施** | 依赖任务 1 完成 + 本机 `grok login` 后 4 项 ACP 实测（并发 `session/prompt`、`mcp_merge` 同名去重、`resume` 下 `_meta.rules`、Shell 环境变量）；基于公共 ACP 底座增量实现 `GrokDialect`、配置/接口/插件 manifest 与 Web 增项。 |
| **任务 3（后续）** | **Claude Code CLI 接入** | **暂不实施** | 依赖任务 1 完成 + 本机安装认证 `claude` CLI 后 `stream-json` 实测；基于公共托管辅助实现独立 `infrastructure/claude/`（双向 `stream-json`、`control_request`、JSONL 会话扫描、预分配 UUID 空会话与忙碌投递策略）及全链路增项。 |

### 任务 1 目标

在不改变任何用户可见功能与对外契约的前提下，消除当前代码库中阻碍接入第 3、第 4 个智能体运行时的 4 处结构性瓶颈：

1. **公共托管能力与 ACP 协议栈下沉**：将 `infrastructure/antigravity/` 中协议通用的 JSON-RPC stdio 传输、ACP 错误类型、通用数据模型、托管会话状态机与 Worker 池抽离至公共层（`infrastructure/runtimes/hosted.py` 与 `infrastructure/acp/`），并通过 `AcpDialect` 隔离 Antigravity 专有方言，使未来 Grok 接入可零复制复用全部 ACP 核心链路。
2. **解除 SQLite `sessions.runtime` 硬编码枚举迁移瓶颈**：将 `sessions.runtime` 的 `CHECK(runtime IN ('codex', 'antigravity'))` 通过在线平滑迁移放宽为非空校验 `CHECK(length(trim(runtime)) > 0)`，运行时集合合法性统一收口由应用层强类型 `AgentRuntime` 与 `RuntimeRouter` 守门，避免后续每新增一个运行时都重建 SQLite 表。
3. **后端运行时回调注册统一收口**：在 `RuntimeRouter` 统一承接活跃状态回调广播，消除 `bootstrap/http.py` 中按具体驱动逐个手写绑定回调的样板逻辑。
4. **前端 Runtime 元数据注册表化**：收口 `AgentSettingsCard.vue`、`SettingsPage.vue`、`RoomSetupDialog.vue`、`memberSessionName.ts` 中散落的 `runtime === "codex" ? ... : ...` 二元三目判断，建立单一前端 Runtime 注册表驱动渲染与校验。

## 非目标

- **不实施**任务 2（Grok Build 接入）与任务 3（Claude Code 接入），不新增 `grok`/`claude` 枚举值、配置项、驱动代码、插件 manifest 或前端选项。
- **不改变**现有 HTTP / CLI / MCP 对外接口契约与 `preferences.json` 结构。
- **不破坏**已有 `data/conflua.db` 数据（提供从 `baseline_20261128` 无损在线升级迁移）及 Codex / Antigravity 既有全部协作行为。
- **不引入**过度抽象（例如不对尚无第二个消费者的 Codex 外部队列或未实测的 Claude `stream-json` 提前抽象通用基类）。

## 场景

1. **现有数据库平滑升级**：已运行在 `baseline_20261128` 的 `data/conflua.db` 在服务启动或执行 `python -m conflua.migrate` 时无损升级到新版本，既有房间、频道、成员、会话与消息数据完整保留。
2. **Antigravity 全生命周期无回归**：基于抽离后的公共 ACP 底座与 `AntigravityDialect`，Antigravity 会话的列表、新建、绑定、模型与推理强度读取/切换、忙碌 steering 投递、打断、重启懒恢复、关闭以及 `conflua agy` 本机辅助命令与重构前行为完全一致。
3. **Codex 与双运行时混编无回归**：Codex 独立运行及 `codex ↔ antigravity` 跨运行时协作、活跃状态刷新与优雅关闭全部保持原有行为。
4. **前端设置页与添加成员弹窗无回归**：设置页双 Agent 分区、添加成员运行时选择与按需加载模型/已有会话、成员图标与名称解析改由 Runtime 注册表驱动，交互与展示无变化。

## 验收标准

- A01：**数据库平滑迁移与 ORM 一致性**：新增 Alembic 迁移 `0002_relax_session_runtime`（支持空库初始化与从 `baseline_20261128` 无损升级），将 `sessions.runtime` 约束放宽为 `CHECK(length(trim(runtime)) > 0)`，保留全部外键与数据；`SessionRecord` ORM 与 `migrations.py`（`MIGRATION_HEAD`、`UPGRADEABLE_REVISIONS`）同步更新，且有针对空库与升级路径的数据库单测。
- A02：**公共托管与 ACP 基础层抽离**：新增 `infrastructure/runtimes/hosted.py`（`CONFLUA_SYSTEM_PROMPT_APPEND`、`resolve_conflua_mcp_command`、`build_conflua_mcp_server`）与 `infrastructure/acp/`（`errors.py`、`rpc.py`、`models.py`、`dialect.py`、`session.py`、`adapter.py`），协议层零硬编码 `"Antigravity"` 字符串；公共 ACP 层具备独立单元测试（RPC 传输、steering 计数、中断、懒恢复、权限拒绝）。
- A03：**Antigravity 方言化精简与兼容**：`infrastructure/antigravity/` 收敛为纯 Antigravity 方言（`AntigravityDialect`、平铺模型分组与 `agy models` 解析、权限参数映射、`dependencies.py` 装配），`AntigravityRuntimeAdapter` 与 `interfaces/agy_local.py` 保持完整可用，既有 Antigravity 驱动与接口测试全部通过。
- A04：**后端 `RuntimeRouter` 回调统一广播**：`RuntimeRouter` 新增 `set_activity_callback` 统一分发给已注册适配器，`bootstrap/http.py` 不再逐个引用具体驱动实例手动绑定回调，具备对应单测。
- A05：**前端 Runtime 注册表化**：新增集中式 Runtime 元数据注册表，重构 `SettingsPage.vue`、`AgentSettingsCard.vue`、`RoomSetupDialog.vue`、`memberSessionName.ts`，消除运行时二元三目硬编码；前端 typecheck、lint、format 与单测全部通过。
- A06：**全仓质量门禁与零回归**：后端 `make check`（mypy strict / ruff）与 `make test`（含 `mypy migrations`、单元与集成测试）、前端质量检查全部通过。

## 工作量与拆分

### 工作量与复杂度评估

- **工作量**：中等。属于结构清晰的纯架构重构，无外部协议未知项，验证完全可本地自动化闭环。
- **核心风险**：
  1. SQLite 重建 `sessions` 表时需妥善处理外键引用（`members(room_id, session_id)` 引用 `sessions(room_id, id)`），必须在事务内正确切换 `foreign_keys` 并在重建后做 `PRAGMA foreign_key_check`；
  2. 抽离 `AcpDialect` 时需精确划分协议通用逻辑与 Antigravity 特殊逻辑（如平铺模型 variant 归一化、无 `configOptions` 时的 `session/set_model` 兜底），避免破坏推理强度与模型切换行为。

### 任务 1 候选子任务拆分

按文件职责正交拆分为 **4 个子任务**（`T01`、`T02`、`T03` 物理文件零重叠，可并行实施，最后汇入 `T04` 集成验收）：

- **T01：SQLite `sessions.runtime` 约束放宽与平滑迁移**（验收归属：A01）
- **T02：抽离公共托管辅助与 ACP 协议底座 + Antigravity 方言化重构**（验收归属：A02、A03）
- **T03：后端 `RuntimeRouter` 回调收口与前端 Runtime 元数据注册表化**（验收归属：A04、A05）
- **T04：全仓集成回归与质量门禁验收**（依赖 T01–T03，验收归属：A06）

## 问题与决策

### 已确认决策

1. **三任务路线与优先级**：整体拆分为任务 1（多运行时基础架构优化）、任务 2（Grok Build 接入）、任务 3（Claude Code 接入）；先实施任务 1 打牢基本功，任务 2、3 暂不实施。
2. **协作分工（频道 `seq: 57`）**：`架构` 负责审查、验收、协作与总计划维护；`开发1`、`开发2` 领取并实施 `T01`–`T03`；`测试` 负责 `T04` 独立验收验证。

### 待确认问题

- 无未决意图问题。

## 风险 / 假设

- **假设 1**：当前本地开发与生产库处于 `baseline_20261128` 基线，采用增量迁移 `0002` 保障平滑升级，不再重复压缩基线。
- **假设 2**：未来 Grok 接入将直接基于 `infrastructure/acp/` 的 `AcpDialect` 扩展；Claude Code 接入将复用 `infrastructure/runtimes/hosted.py` 与前端 Runtime 注册表，并独立实现 `stream-json` 传输层。

## 用户审查记录

- 2026-11-29（第 1 轮，频道 `seq: 50`）：用户指示将评估内容拆分为 3 个任务，优先实现任务 1（架构优化基本功），任务 2（Grok 接入）与任务 3（Claude Code 接入）暂不实施。
- 2026-11-29（第 2 轮，频道 `seq: 57`）：用户批准任务 1 范围并明确分工——架构负责审查、验收、协作；开发1、开发2负责领取实施任务；测试负责验收。意图与总计划同步转为 Accepted。
