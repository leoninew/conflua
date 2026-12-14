# 计划：接入 Antigravity CLI（agy）实现多运行时共存协作
最后修改时间: 2026-11-28 15:02:00

## 审查状态

Accepted（修订 3；`T00` 已提交 `65e6c9f`，`T01`–`T05` 已完成验收，新增 `T06` 纳入新建会话推理强度与统一选择缓存）。

## 意图依据

- 意图文档：[docs/intent/20261128-antigravity-cli-integration.md](../intent/20261128-antigravity-cli-integration.md)（已于 2026-11-28 接受并同步修订 3 审查要求）。
- 核心目标与约束：
  - 先通过前置插入项合并压缩全部历史迁移为单一 `0001_baseline`（不维护历史在线迁移，已有数据离线处理）；
  - Codex 与 Antigravity（`agy`）共存，仅添加成员时先选择 `codex` 或 `antigravity` 再加载对应模型/已有会话，其余日常协作无差异；
  - 接受 Agy 会话由 Conflua 托管运行（基于 `agy acp --stdio`），支持重启懒恢复；
  - 投递只管投递，不向用户暴露 `turn/steer` 或 ACP steering 等底层实现细节；
  - 设置页提供双 Agent 路径配置与权限配置（默认均全放行），同步扩展 `make install` 支持 `agy plugin` 安装；
  - 以合理抽象与复用组织实现，不允许 hack 与打补丁；覆盖意图验收 `A01`–`A09`。

## 技术设计与决策

### 1. 本机实测依据（Plan 阶段已验证完毕，无未知项）

1. **ACP 协议完整度**：`agy acp --stdio` 支持 `initialize`、`session/list(cwd)`、`session/new`、`session/load`、`session/resume`、`session/close`、`session/prompt`、`session/cancel`、`session/set_model`、`session/set_config_option`、图片块（`promptCapabilities.image = true`）、技能命令广播（`available_commands_update`）以及 `_meta.antigravity.systemPrompt.append`。
2. **无中断转向（等价于 `Alt+M` / Codex `turn/steer`）**：实测工具运行中并发发送第二条 `session/prompt` 时，运行中工具不被中断、正常跑完；前一条 `session/prompt` 立即返回 `end_turn` 交接响应权，Agent 合并处理两条指令。
   - **状态机不变量**：`ManagedAcpSession` 维护未决 `pending_prompt_ids: set[int]`；仅当集合归零才判定为 `idle`，杜绝因前一条 prompt 提前返回 `end_turn` 而误判空闲。
3. **无冲突的 MCP 身份注入**：实测 `agy acp` 显式传入 `mcpServers` 时不自动挂载全局插件 `conflua_conflua` MCP。所有托管 Agy 会话统一在 `open_worker` 路径经 `session/resume` 注入唯一 `conflua` MCP（携带 `CONFLUA_SESSION_ID` 与 `CONFLUA_URL`）及 `_meta.antigravity.systemPrompt.append`，彻底消除双份工具冲突，且无需依赖预装插件。

### 2. 核心架构原则与抽象设计（拒绝 Hack 与打补丁）

#### 2.1 单一基线持久化（消除历史包袱）
- **T00** 将 `0001`–`0007` 全部迁移压缩为单一 `0001_baseline`（`baseline_20261128`），直接包含 13 张正式表及 `sessions.runtime`（`codex` / `antigravity`）、`deliveries.submission_method`（`queue` / `steer` / `prompt`）；移除历史在线升级链与退役脚本，空库一步建齐。

#### 2.2 统一运行时适配器 + 可选外部队列能力分离（拒绝空壳方法与到处 `if/else`）
现有 `DeliveryDriver(QueueDriver)` 把 Codex 专有的外部队列方法强加给了所有运行时。多运行时下必须按职责正交拆清：

- **通用一等契约 `AgentRuntimeAdapter`（每个运行时必须实现）**：
  - `runtime: AgentRuntime` 属性标识自身运行时；
  - 会话：`list_sessions(working_path)`、`find_session(session_id)`、`connected_sessions(session_ids)`、`create_session(working_path, model)`、`close_session(session_id)`、`inspect(session_id)`、`inspect_sessions(session_ids, cancelled=...)`、`interrupt(session_id)`、`list_models()`、`model_catalog(session_id)`、`update_model(session_id, request)`；
  - 投递：`submit(session_id, client_message_id, request) -> QueueReceipt | SteerReceipt | DirectReceipt`；
  - 能力：`list_skills(workspace_path, force_reload=...)`、`list_mcp_servers(session_id)`；
  - 资源释放：`close() -> None`（Codex 为 no-op，Antigravity 关闭托管进程池）。
- **可选扩展协议 `ExternalQueueSupport`（仅具备外部队列的运行时实现，如 Codex）**：
  - `enqueue`、`delete`、`activation_candidate`、`activate`、`read_input_page`、`read_queue_page`。
  - `DeliveryService` 与 `QueueClearService` 通过 `DeliveryDriver.external_queue(session_id) -> ExternalQueueSupport | None` 按能力分发：
    - Codex 返回自身实现，保留完整 `queued` / `steer` / 队首激活 / `items/list` 核验 / 外部队列删除链路；
    - Antigravity 返回 `None`，`submit()` 返回 `DirectReceipt` 直接收敛 `received`，**零空壳队列方法、零 `NotImplementedError` 补丁、零无效历史轮询**。
- **单一 `RuntimeRouter`（集中注册表与组合门面，位于 `infrastructure/runtimes/router.py`）**：
  - 统一持有 `adapters: Mapping[AgentRuntime, AgentRuntimeAdapter]` 与唯一的 `SessionRuntimeResolver`（DB 短期查询 + 线程安全缓存 + `register(session_id, runtime)`）；
  - 向 `bootstrap/http.py` 同时提供 `SessionDriver`、`DeliveryDriver`、`CapabilityDriver` 三组端口，**一处维护路由与生命周期，未来新增第三运行时无需修改任何应用层代码**。

#### 2.3 Antigravity 托管会话三合一生命周期（消除多套初始化代码）
- `AntigravityRuntimeAdapter` 将会话分配与托管连接彻底解耦：
  - `allocate_session(cwd)`：通过轻量短连接执行 `session/new` → 拿到 `sessionId` → `session/close`；
  - `open_worker(session_id, cwd, *, model=None)`：所有托管会话的**唯一打开入口**，统一执行 `initialize` → `session/resume(sessionId, cwd, mcpServers=[conflua_mcp], _meta={systemPrompt.append})` → 应用权限模式（与可选模型）。
- **新建会话** = `allocate_session` + `open_worker`；**绑定已有会话** = `open_worker`；**重启懒恢复** = `open_worker`。三条路径完全复用同一套身份注入、系统提示词和权限初始化逻辑。
- **模块分层**（对齐 `backend-architecture.md`）：
  - `infrastructure/antigravity/errors.py`（协议与进程异常）
  - `infrastructure/antigravity/models.py`（Pydantic wire schema）
  - `infrastructure/antigravity/rpc.py`（业务无关 stdio JSON-RPC 2.0 客户端）
  - `infrastructure/antigravity/session.py`（单会话托管状态机 `ManagedAcpSession`，含 `pending_prompt_ids` steering 计数）
  - `infrastructure/antigravity/driver.py`（`AntigravityRuntimeAdapter`：worker 池、懒恢复、元数据查询与模型目录缓存）
  - `infrastructure/antigravity/dependencies.py`（工厂装配）

#### 2.4 结构化双 Agent 配置抽象（拒绝平铺字段与配置分裂）
- `Preferences` 新增结构化嵌套模型 `agents`：
  ```json
  {
    "language": "system",
    "resolvedLanguage": "zh-CN",
    "theme": "system",
    "agents": {
      "codex": { "path": "codex", "permission": "full-access" },
      "antigravity": { "path": "agy", "permission": "full-access" }
    }
  }
  ```
- 静态部署配置（`config/config.yaml` + `bootstrap/settings.py`）提供默认值与超时/并发参数；用户持久化覆盖保存在 `preferences.json`；
- 定义只读协议 `AgentRuntimeConfigProvider`（返回不可变 `CodexRuntimeConfig` / `AntigravityRuntimeConfig`），每个适配器自行将权限枚举映射为本协议参数，不跨层泄漏：
  - **Codex**：`full-access` → `(never, danger-full-access)`；`workspace-write` → `(on-request, workspace-write)`；`read-only` → `(on-request, read-only)`；
  - **Antigravity**：`full-access` → `--dangerously-skip-permissions`；`sandbox-auto` → `--sandbox` + `mode=auto`；`accept-edits` → `mode=accept-edits`；`plan` → `mode=plan`。

### 3. 对外接口契约（向后兼容）

- `GET /api/preferences` / `PATCH /api/preferences`：支持嵌套 `agents.codex` 与 `agents.antigravity` 的局部更新（`language`/`theme` 兼容不变）。
- `GET /api/session/models?runtime=codex|antigravity`（缺省 `codex`）
- `POST /api/session`：`CreateSessionRequest` 新增 `runtime: AgentRuntime = "codex"`
- `GET /api/session/{session_id}?runtime=...`（缺省经 `RuntimeRouter` 自动解析）
- `GET /api/room/{room_id}/channel/{channel_id}/session?runtime=codex|antigravity`（缺省 `codex`）
- `POST .../member/add`：`NewMemberSession` 与 `ExistingMemberSession` 新增 `runtime: AgentRuntime = "codex"`
- `POST .../member/{member_id}/bind`：`BindMember` 新增 `runtime: AgentRuntime = "codex"`
- 响应 `Session`、`SessionCandidate`、`CreatedSession`、`SessionSnapshot` 均透出 `runtime: AgentRuntime`。

## 实施步骤

1. **T00（前置插入项）**：合并压缩 `0001`–`0007` 为单一 `0001_baseline`（含 `sessions.runtime` 与 `deliveries.submission_method='prompt'`），清理退役迁移脚本，同步 ORM 与数据库测试。
2. **T01**（依赖 T00）：定义 `AgentRuntimeAdapter`、`ExternalQueueSupport`、`RuntimeRouter` 抽象与 DTO/端口签名；实现结构化 `Preferences.agents` 配置与 `AgentRuntimeConfigProvider`；重构 `CodexDriver` 动态读取配置。
3. **T02**（依赖 T01）：实现分层清晰的 `infrastructure/antigravity/`、贯通 `DeliveryService`（`DirectReceipt` + 可选 `ExternalQueueSupport` + `DeliveryImage`）、`MemberService` 与 `bootstrap/http.py` 多运行时装配与优雅关闭。
4. **T03**（依赖 T01，与 T02 代码零重叠，可独立推进）：对齐 HTTP / Client / CLI（统一环境会话解析含 `ANTIGRAVITY_CONVERSATION_ID`）/ MCP `runtime` 参数，更新 `SKILL.md` 及 `plugins/conflua/plugin.json` + `scripts/install_agy.py` + `Makefile`。
5. **T04**（依赖 T01、T03）：数据驱动实现 Web `RoomSetupDialog` 先选运行时再按需加载模型/会话、`AgentSettingsCard` 双 Agent 路径与权限配置卡片、文案泛化与前端单测。
6. **T05**（依赖 T02、T03、T04）：跨运行时集成检查、真实隔离 `agy ↔ agy` / `agy ↔ codex` 通信闭环演练与全仓 `make check` / `make test` 验收。

## 修改范围与共享写入约束

- **T00 独占**：`migrations/sqlite/*`、`scripts/migrate-schema-governance.py`（删除）、`migrations/README.md`、`src/conflua/infrastructure/persistence/migrations.py`、`src/conflua/infrastructure/persistence/schema/{models,mappers}.py`、`src/conflua/domain/rooms/models/{rooms,delivery}.py`、`tests/unit/infrastructure/test_sqlite_database.py`。
- **T01 独占**：`src/conflua/domain/rooms/delivery.py`、`src/conflua/application/dto/{members,delivery,preferences}.py`、`src/conflua/application/members/{ports,sessions}.py`、`src/conflua/application/delivery/ports.py`、`src/conflua/application/runtimes/`（新建端口与配置协议）、`src/conflua/application/preferences/*`、`src/conflua/infrastructure/persistence/repositories/members.py`、`src/conflua/infrastructure/preferences/*`、`src/conflua/infrastructure/runtimes/`（新建 `RuntimeRouter`）、`src/conflua/infrastructure/codex/{driver,dependencies}.py`、`src/conflua/bootstrap/{settings,preferences}.py`、`src/conflua/interfaces/http/preferences/routes.py`、`config/config.yaml`。
- **T02 独占**：`src/conflua/infrastructure/antigravity/*`（新建）、`src/conflua/application/delivery/service.py`、`src/conflua/application/messages/service.py`（如涉及外部队列能力探测）、`src/conflua/application/members/service.py`、`src/conflua/bootstrap/http.py`。
- **T03 独占**：`src/conflua/interfaces/http/{rooms,sessions}/routes.py`、`src/conflua/interfaces/{cli,client,mcp}.py`、`src/conflua/interfaces/cmds/{member,codex}.py`、`plugins/conflua/{plugin.json,mcp_config.json,skills/conflua/SKILL.md}`、`scripts/install_agy.py`（新建）、`Makefile`。
- **T04 独占**：`web/src/services/{preferencesApi,roomApi}.ts`、`web/src/stores/preferences.ts`、`web/src/domains/settings/*`、`web/src/domains/room/{RoomSetupDialog,RoomPage,MessageDetails,SessionLookup}.vue`、`web/src/i18n/{zh-CN,en}.ts` 及前端单测。
- **T05 职责**：集成验证、跨运行时演练与缺陷收敛修复。

## 子任务与协调

### 协调信息

- 方案修订：2（插入 `T00` 迁移合并压缩并重构多运行时抽象与配置结构）。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：当前主会话（`55f5ff7f-5509-4d3a-b3ac-bd50715525f3`）。
- 阶段授权：用户已于 2026-11-28 接受总计划修订 2 并授权主会话实施 `T00`（迁移合并压缩），完成后暂存待用户提交；`T01`–`T05` 待后续授权。

### 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T00 | [T00-squash-migrations.md](../task/20261128-antigravity-cli-integration/T00-squash-migrations.md) | 无 | 单一 `0001_baseline`（含多运行时列与约束）、移除历史迁移链与退役脚本、ORM 同步与数据库单测 | A01 |
| T01 | [T01-runtime-schema-and-settings.md](../task/20261128-antigravity-cli-integration/T01-runtime-schema-and-settings.md) | T00 accepted | `AgentRuntimeAdapter` / `ExternalQueueSupport` / `RuntimeRouter` 抽象、结构化 `Preferences.agents` 配置与 API、`CodexDriver` 动态配置重构及单测 | A01、A02（后端） |
| T02 | [T02-antigravity-acp-driver-and-routing.md](../task/20261128-antigravity-cli-integration/T02-antigravity-acp-driver-and-routing.md) | T01 accepted | 分层清晰的 `infrastructure/antigravity/`、`DeliveryService`/`MemberService` 能力驱动适配、`bootstrap/http.py` 装配与优雅关闭及单测 | A03、A04（托管侧）、A05（后端）、A06、A08（能力降级） |
| T03 | [T03-interfaces-skill-and-install.md](../task/20261128-antigravity-cli-integration/T03-interfaces-skill-and-install.md) | T01 accepted | HTTP/Client/CLI/MCP `runtime` 参数对齐、CLI 统一环境身份解析、Skill 与 `agy plugin` 安装同步及单测 | A04（CLI/Skill）、A07（接口）、A08（安装） |
| T04 | [T04-web-runtime-and-settings-ui.md](../task/20261128-antigravity-cli-integration/T04-web-runtime-and-settings-ui.md) | T01 accepted、T03 accepted | 添加成员先选运行时按需加载、数据驱动 `AgentSettingsCard`、文案泛化及前端单测 | A02（前端）、A07（Web） |
| T05 | [T05-integration-and-verification.md](../task/20261128-antigravity-cli-integration/T05-integration-and-verification.md) | T02、T03、T04 accepted | 跨运行时（`agy↔agy` / `agy↔codex` / `codex↔agy`）通信闭环演练、`make check` / `make test` 全绿与整体验收 | A05、A09、整体场景回归 |
| T06 | [T06-reasoning-effort-and-selection-cache.md](../task/20261128-antigravity-cli-integration/T06-reasoning-effort-and-selection-cache.md) | T02、T03、T04 accepted | 双运行时模型与推理强度分离下发（Codex `config.model_reasoning_effort`、Agy ACP `configOptions`）、Web 新建会话推理强度选择器及单一 `appCacheKey("member-new-session")` 选择缓存 | A10 |

### 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T00 | accepted | 主会话 | `T00-20261128-main-01` | 提交 `65e6c9f`；[T00](../task/20261128-antigravity-cli-integration/T00-squash-migrations.md) | 审查通过并已提交，单一基线与 ORM 一致 |
| T01 | accepted | 主会话 | `T01-20261128-main-01` | 基线 `65e6c9f`；工作区未提交 | 多运行时抽象、`RuntimeRouter`、结构化 `Preferences.agents` 与 `CodexDriver` 动态配置已验收 |
| T02 | accepted | 主会话 | `T02-20261128-main-01` | 基线 `65e6c9f`；工作区未提交 | `infrastructure/antigravity/` ACP 驱动、`DeliveryService`/`MemberService` 适配与 `bootstrap/http.py` 装配已验收 |
| T03 | accepted | 主会话 | `T03-20261128-main-01` | 基线 `65e6c9f`；工作区未提交 | HTTP/Client/CLI/MCP `runtime` 参数、`ANTIGRAVITY_CONVERSATION_ID` 身份识别、Skill 与 `scripts/install_agy.py` 已验收 |
| T04 | accepted | 主会话 | `T04-20261128-main-01` | 基线 `65e6c9f`；工作区未提交 | `AgentSettingsCard`、`RoomSetupDialog` 运行时切换按需加载、文案泛化与前端单测已验收 |
| T05 | accepted | 主会话 | `T05-20261128-main-01` | 基线 `65e6c9f`；[verification](../verification/20261128-antigravity-cli-integration.md) | 全仓门禁全绿、跨运行时集成测试与真实隔离 `agy↔agy` / `agy→codex` 演练通过 |
| T06 | accepted | 主会话 | `T06-20261128-main-01` | 基线 `65e6c9f`；[T06](../task/20261128-antigravity-cli-integration/T06-reasoning-effort-and-selection-cache.md) | 双运行时推理强度透传、Agy 模型分组、Web 推理强度选择器及单一 `member-new-session` 缓存已验收 |

### DAG 与集成

```mermaid
flowchart LR
    T00["T00 迁移合并压缩"] --> T01["T01 多运行时抽象与结构化配置"]
    T01 --> T02["T02 Agy ACP适配器与调度贯通"]
    T01 --> T03["T03 HTTP/CLI/MCP与插件安装"]
    T01 --> T04["T04 Web成员选择与设置页"]
    T03 --> T04
    T02 --> T05["T05 跨运行时集成与整体验收"]
    T03 --> T05
    T04 --> T05
```

- 合法执行顺序：先完成 **T00**（迁移合并压缩）→ **T01**（统一抽象与配置契约冻结）；之后 **T02** 与 **T03 → T04** 文件完全隔离，可按适度粒度独立推进；最后汇入 **T05** 集成与整体验收。

### 分配历史

| 时间 | ID | 分配编号 | 执行者 | 动作与依据 |
| --- | --- | --- | --- | --- |
| 2026-11-28 14:00:00 | — | — | 主会话 | 建档 Plan 修订 1 与 T01–T05 草案。 |
| 2026-11-28 14:10:00 | — | — | 主会话 | 按用户要求升级至 Plan 修订 2：插入 `T00` 迁移压缩，重构 `AgentRuntimeAdapter` / `ExternalQueueSupport` / `RuntimeRouter` 与结构化 `Preferences.agents` 抽象。 |
| 2026-11-28 14:12:00 | T00 | `T00-20261128-main-01` | 主会话 | 用户授权开始实现迁移合并压缩并暂存；基线 `9b1df5c`，主会话直接承接实施。 |
| 2026-11-28 14:16:00 | T00 | `T00-20261128-main-01` | 主会话 | 交付审查通过并标记 accepted，变更已暂存待用户提交。 |
| 2026-11-28 14:20:00 | T00 | `T00-20261128-main-01` | 主会话 | 用户授权提交 `T00`（`65e6c9f`），进入 `T01`–`T05` 实施。 |
| 2026-11-28 15:02:00 | T01–T05 | `T01..T05-20261128-main-01` | 主会话 | 按顺序完成 `T01`–`T05` 实施、全仓静态检查/单测/集成测试与隔离真实端到端演练，全部标记 accepted。 |
| 2026-11-28 17:40:00 | T06 | `T06-20261128-main-01` | 主会话 | 升级计划至修订 3，新增 `T06` 覆盖双运行时新建会话推理强度展示/下发及统一 `appCacheKey("member-new-session")` 选择缓存。 |

## 检查与验证安排

- **T00**：`uv run --locked alembic heads`、`uv run --locked alembic upgrade head --sql`、`uv run --locked mypy src tests migrations`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit`。
- **T01**：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked pytest tests/unit`（重点覆盖 `RuntimeRouter`、`AgentRuntimeConfigProvider`、`Preferences` 结构化校验、`CodexDriver` 权限映射）。
- **T02**：`uv run --locked mypy src tests`、`uv run --locked pytest tests/unit`（覆盖 `rpc.py`、`ManagedAcpSession` steering 引用计数、`AntigravityRuntimeAdapter` 三合一 `open_worker`、懒恢复、`DeliveryService` 能力探测）。
- **T03**：`uv run --locked mypy src tests`、`uv run --locked pytest tests/unit/interfaces`、`agy plugin validate plugins/conflua`。
- **T04**：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test`。
- **T05**：全仓 `make check`、`make test`、`uv run --locked mypy migrations`，以及隔离临时环境下的真实 `agy ↔ agy` 与 `agy ↔ codex` 通信演练与资源清理核验。

## 风险与恢复

- **单一基线切换影响**：现有本地开发库 `data/conflua.db` 若仍停留在旧 revision，启动时会按预期被 `check_database_revision` 拒绝；操作者离线备份/处理或重建空库即可，不会静默破坏旧库。
- **ACP steering 计数与进程退出**：`ManagedAcpSession` 在读线程 EOF/崩溃时清空 `pending_prompt_ids` 并置为未连接，下次操作自动经 `open_worker` 懒恢复；写入后断连返回 `SubmissionUnknownError` 不自动重发。
- **非交互受限权限**：ACP `session/request_permission` 在无法人工审批时显式拒绝，避免阻塞死锁；UI 明确提示边界。

## 用户审查记录

- 2026-11-28（修订 1）：提交初始 Plan 与 T01–T05 草案。
- 2026-11-28（修订 2）：按用户要求插入 `T00` 合并压缩全部历史迁移（不维护历史在线迁移），并以合理抽象与复用重构多运行时适配器、外部队列能力分离与结构化配置；待用户审查确认并授权进入 Implementation。
