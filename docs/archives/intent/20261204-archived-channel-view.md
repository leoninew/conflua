# Intent / 意图：已归档频道查看、恢复与删除

最后修改时间: 2026-12-04 20:02:00

## Review status / 审查状态

Accepted。依据频道 `0SE4YNGTW00HP` 用户消息 `seq:1`、`seq:3`、`seq:4` 确认产品方案与范围。

## Background and goals / 背景与目标

- 当前 Conflua 已将频道「归档（`status='archived'`）」与「软删（`is_deleted=1`）」在数据层分离，但前后端列表查询与路由均只展示活跃频道，导致频道归档后彻底失去查看入口；同时后端除频道编辑与消息投递外，其余频道级写接口尚未统一拦截已归档频道，`DELETE /channel/{id}` 对已归档频道亦为空操作。
- 本次变更补齐已归档频道的完整生命周期闭环：
  1. **只读查看**：在聊天室侧栏提供已归档频道查看入口，直接复用现有聊天室与任务（含 DAG）三栏工作区进行只读浏览，不展示已删除频道。
  2. **只读保护**：收口后端全量频道写接口与前端交互边界，保证已归档频道不可被误写入，且不因原 worktree 目录缺失而阻断历史浏览。
  3. **轻量化删除与恢复**：支持删除已归档频道（复用与删除活跃频道一致的软删能力与 UI 确认）以及恢复已归档频道为活跃频道；其中 **worktree 目录已缺失的归档频道不可恢复**。

## Scope / 范围

- **纳入范围**：
  - **后端列表与快照**：
    - `GET /api/room/{room_id}/channel` 新增可选 `status` 筛选（`active | archived | all`，默认 `active` 保持向后兼容），归档频道按 `archived_at DESC, id DESC` 排序。
    - `ChannelSnapshot` 补充 `status` 与 `archived_at`。
    - CLI（`channel list`、`channel unarchive`）、MCP（`channel_list`、`channel_unarchive`）、`ConfluaClient` 与 Conflua Skill 文档同步更新。
  - **后端归档只读守卫**：
    - 统一领域守卫拒绝向已归档频道发起写操作（发消息、增删改清任务、成员与分组增删改/绑定/解绑/恢复/中断/模型变更、清屏、队列删除/清空、图片上传、终端创建）。
    - 保证全部历史读接口（频道详情、快照、元数据、消息、任务、成员树、活动汇总）不校验 `working_path` 目录存在性，即使原 worktree 目录被移除仍可正常只读查看。
  - **后端归档删除与恢复**：
    - 修正 `ChannelService.delete()`，使删除已归档频道与删除活跃频道执行一致的软删逻辑（移除对 `archived` 的静默空返回，并记录房间事件）。
    - 新增 `POST /api/channel/{channel_id}/unarchive`（可选请求体 `name`，支持改名恢复以避开活跃频道重名冲突）：校验非默认/存在性、活跃频道重名冲突（`channel_name_conflict`）；**若为 `worktree` 频道且工作目录不存在则拒绝恢复（`channel_directory_missing`）**；恢复后置 `status='active'`、`archived_at=None`，不自动复活旧 Agent 会话。
  - **前端查看入口、只读工作区与操作**：
    - 左侧 `ChannelBar.vue` 底部新增默认折叠的「已归档 (N)」分区（仅当前房间存在归档频道时显示，按 `archivedAt` 倒序，浏览归档频道时自动展开并高亮，归档较多时内置轻量关键字过滤）。
    - 复用现有 `RoomWorkbench`、`RoomPage`、`MessageTimeline`、`TaskPanel`（含 `TaskDagView`）、`TaskDetails`、`MessageDetails`、`MemberPanel`，通过 `readonly` 契约切换为只读态：隐藏输入栏替换为只读横幅（显示归档时间、返回活跃频道、恢复入口），隐藏所有写按钮与队列操作，停掉归档态事件流（SSE/轮询）、技能扫描、消息队列轮询与未读红点推进。
    - 浏览归档频道支持 URL 直达与刷新保留，但**不写入**房间的最近活跃频道记忆（`remember`），再次进入聊天室仍回到最近活跃或默认频道。
    - 归档频道支持「恢复」（支持冲突改名与 worktree 缺失错误提示）及复用 `RoomDeleteDialog` 的「删除」操作；补齐中英文 i18n 与单元测试。
- **不在本轮范围**：
  - 跨聊天室全局归档搜索页或归档内容导出（如 Markdown/PDF 导出）。
  - 自动重建已删除的 Git worktree 或恢复频道时批量自动拉起历史 Agent 会话。
  - 展示或恢复已软删的频道。

## Acceptance criteria / 验收标准

- A01：**查询与入口**：`GET /api/room/{room_id}/channel` 默认仅返回活跃频道，传 `status=archived` / `status=all` 可返回归档频道（按 `archived_at DESC, id DESC` 排序）且绝不返回已删除频道；前端左侧 `ChannelBar` 在有归档频道时展示默认折叠的「已归档 (N)」分区，点击可进入对应 `/channel/:channelId` 浏览且不影响房间默认活跃频道记忆。
- A02：**工作区只读复用**：进入已归档频道后，完整复用聊天时间线（翻页、搜索、引用跳转、按成员筛选、消息详情）、任务列表与 DAG 视图（筛选、展开、依赖跳转、任务详情、源消息跳转）以及成员历史树；所有写操作入口隐藏/禁用，底部显示只读横幅；不建立实时事件流、技能目录扫描或消息队列轮询。
- A03：**后端只读边界与 worktree 容错**：向已归档频道发起任意写接口（消息、任务、成员/分组、清屏、队列、图片、终端）均被后端拒绝并返回明确错误码；即使归档的 `worktree` 频道目录已从磁盘移除，仍可正常只读查看其历史消息与任务。
- A04：**归档频道删除**：支持通过与删除活跃频道相同的后端接口与前端 `RoomDeleteDialog` 删除已归档频道；删除后变为软删状态，不再出现在任何活跃或归档列表中，若当前正在查看该归档频道则平滑回退至活跃频道。
- A05：**归档频道恢复与 worktree 约束**：支持通过 Web UI、HTTP、CLI 与 MCP 恢复已归档频道；恢复后重新进入活跃频道列表且旧会话不自动拉起；活跃重名时报错并支持改名恢复；**当 `workspace_kind == 'worktree'` 且工作目录缺失时，后端拒绝恢复（`channel_directory_missing`）并在前端给出明确提示**。
- A06：**多端契约与质量门禁**：CLI、MCP、Conflua Skill 文档与中英文 i18n 完整同步；后端（`ruff`、`mypy`、`pytest`）与前端（`typecheck`、`lint`、`format`、`test`、`build`）以及 `git diff --check` 全部通过。

## Workload and decomposition / 工作量与拆分

本变更横跨后端（领域/仓储/服务/HTTP/CLI/MCP/Skill）与前端（Store/路由/导航/工作区多组件只读复用/恢复与删除交互），按前后端契约边界与验证收口拆分为 3 个子任务，并在频道 `0SE4YNGTW00HP` 登记任务（父任务 `T1`，子任务 `T2`–`T4`）：

- **T01（频道任务 `T2`：后端归档频道查询、恢复、删除与只读守卫）**：先落后端领域规则、查询接口、恢复/删除能力、全量只读守卫及 CLI/MCP/Skill 与后端测试（对应 A01、A03、A04、A05、A06）。
- **T02（频道任务 `T3`：前端归档频道入口、只读工作区复用与恢复/删除）**：依赖 T01 契约，落前端 Store、路由、`ChannelBar` 归档折叠区、工作区只读复用、恢复与删除弹窗及 i18n/单测（对应 A01–A06）。
- **T03（频道任务 `T4`：联调验证、代码核对与验证文档收口）**：依赖 T01、T02，执行全量门禁、端到端契约核对并产出验证记录（对应 A01–A06）。

## Questions and decisions / 未决问题与决定

- **2026-12-04（频道 `0SE4YNGTW00HP` 用户确认）**：
  - `seq:1`：不展示被删除频道合理；已归档频道需有查看入口与 UI，并优先复用现有任务与聊天室界面。
  - `seq:3`：采纳分析并按 SpecFlow 记录任务；将「删除已归档频道」（复用现有删除频道逻辑）与「恢复已归档频道」一并纳入本轮范围。
  - `seq:4`：明确 **worktree 目录缺失的归档频道不可恢复**（但只读查看不受目录缺失阻断）。

## Risks and review / 风险与审查记录

- **写入口遗漏风险**：后端频道写入口分散在 `messages`、`tasks`、`members`、`rooms`、`queues`、`images`、`terminal` 多个应用服务中，实施时需逐一对照 HTTP 写路由清单核验并补齐单测。
- **worktree 并发与目录状态**：恢复 `worktree` 频道时在锁内校验目录存在性；若目录已被外部删除或移动，拒绝恢复并保留归档态，不做自动 `git worktree add`。
- **现有错误码兼容性**：`validate_channel_editable` 与 `archive_channel` 既有错误码需核对既有单测与前端 i18n 映射，避免破坏原有断言。
