# Intent / 意图：default-direct-room-and-mcp-tasks

最后修改时间: 2027-01-02 00:40:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景与痛点**：
  - 当前 Conflua 的消息输入与会话交互完全依附于用户手动创建的「项目（Room / 绑定代码工作目录）→ 频道（Channel）→ 成员（Member）」链路。在首次启动或未创建/打开任何项目时，用户只看到空白的“暂无项目 + 创建项目”页面，无法直接与本地已配置的智能体对话。
  - 同时，Conflua 现有 MCP 工具中 `room_*`、`channel_*`、`member_*`、`session_*`、`message_list/get`、`preferences_*` 已支持跨项目/跨频道调用，但任务接口（`task_list` / `task_get` / `task_create` / `task_update` / `task_delete`）仍强制校验调用者会话必须加入目标频道（`404 session_not_joined`），导致全局对话助手无法直接帮助用户跨项目巡检与管理任务。
- **目标**：
  - 作为「脱离项目/频道直接对话 + 全局管家助手」系列变更的 **第 1 个独立意图（基础设施与能力底座）**：
    1. 为 `Room` 引入统一的系统/模式标记属性（`roomKind: "project" | "direct"`），由后端启动时幂等初始化唯一内置默认直聊项目并绑定 `<user_root>/chats`（桌面默认 `~/.conflua/chats/`）；
    2. 在领域层、HTTP API、CLI、MCP 与前端全链路强制保护内置默认直聊项目（不可删除、锁定目录、禁止创建 Git Worktree 频道、项目列表置顶且不可折叠、名称按界面语言本地化）；
    3. 开放 `task_list / task_get / task_create / task_update / task_delete` 的跨项目/跨频道管理调用权限（与 `channel_*`、`member_*` 管理接口语义对齐，补齐 Conflua MCP 全量能力）；
    4. 本意图交付后可**独立验收并独立提交**，不影响既有普通项目与频道的任何功能。

## Scope / 范围

- **纳入本轮范围**：
  1. **领域模型与双库正向迁移（`0010_room_kind_and_direct_chat`，SQLite + PostgreSQL 对称）**：
     - `rooms` 表新增 `room_kind TEXT NOT NULL DEFAULT 'project'`（约束枚举 `'project' | 'direct'`）及确保系统中最多存在 1 个活跃 `'direct'` 项目的唯一保护（存量项目全部默认 `'project'`）；
     - `conflua_domain::models::Room` 新增 `room_kind: RoomKind`（序列化字段 `roomKind`），并提供派生判定方法（如 `is_direct()` / `is_system()`），用于统一驱动后端保护策略与前端 UI 行为。
  2. **内置默认直聊项目启动幂等初始化**：
     - 在 `AppPaths` 中规范化默认对话目录 `chats_dir = user_root.join("chats")`（桌面与默认配置即 `~/.conflua/chats/`）；
     - 服务端启动初始化阶段自动创建 `chats_dir` 目录（`create_dir_all`），并幂等确保内置默认直聊项目及其默认活跃频道存在；
     - **老用户平滑升级**：若存量库中恰好已存在绑定到同一规范化 `chats_dir` 路径的普通项目，安全兼容处理（认领或避免路径唯一冲突，不阻断启动）；
     - 内置默认项目的 `repository_key` 恒为 `None`，避免跨设备项目穿梭将其误判为同名 Git 仓库。
  3. **内置默认直聊项目全链路保护（HTTP / CLI / MCP）**：
     - `room_delete`（含 HTTP、CLI、MCP）拒绝删除 `room_kind == "direct"` 项目，返回明确冲突错误码（如 `409 system_room_protected`）；
     - `room_update` 禁止修改 `room_kind == "direct"` 项目的 `workspace_path`（返回明确错误码），确保目录始终锁定在 `<user_root>/chats`；
     - `channel_create` 拒绝在 `room_kind == "direct"` 项目下创建 `use_worktree = true` 频道（返回明确错误码，如 `409 worktree_not_supported`）；
     - `channel_archive` / `channel_delete` 继续遵守既有默认频道保护规则，不破坏默认项目的保底默认频道。
  4. **跨项目任务管理开放（HTTP / CLI / MCP / Skill）**：
     - 放宽 `crates/conflua-http/src/routes/tasks.rs` 中 `list_tasks`、`get_task`、`get_task_by_seq`、`create_task`、`update_task`、`delete_task` 及批量清空接口的调用者会话校验：允许未加入目标频道的合法已注册会话跨项目/跨频道管理任务（对齐 `channel_*` / `member_*` 管理类接口）；
     - 保留完整安全边界：目标归档频道仍只读拒写（`409 channel_archived`），非法/格式错误会话 ID 仍校验，任务层级/前置依赖无环校验不变；
     - 解决外键约束：`create_task` 写入 `created_by_member_id` 时，仅当调用者会话在目标频道存在成员记录才使用该 `member_id`；跨频道/跨项目调用时安全回退为目标频道固定人类成员（满足 `FOREIGN KEY(room_id, channel_id, created_by_member_id) REFERENCES members(room_id, channel_id, id)`）；
     - 同步更新 `crates/conflua-cli/src/mcp/catalog.json`、`plugins/conflua/skills/conflua/SKILL.md` 与 `plugins/conflua/skills/lead/SKILL.md`，声明任务管理接口支持跨频道/跨项目调用。
  5. **前端基础感知与护栏（`web/`）**：
     - `web/src/services/roomApi.ts` 为 `Room` 增加 `roomKind?: "project" | "direct"`（缺省按 `"project"` 处理，保持向后兼容）；
     - 桌面项目栏（`RoomSwitcher.vue`）、项目总览弹窗（`RoomOverviewDialog.vue`）及移动端项目选择器（`MobileRoomPicker.vue`）识别内置默认项目：
       - 固定置顶第一位（不参与普通项目折叠，不可移入折叠区）；
       - 展示按语言本地化的系统名称（中文「对话」/ 英文 `Chats`）及区分代码项目的对话图标；
       - 菜单隐藏「删除」与「折叠」项，编辑弹窗锁定工作目录不可改；
       - 在该项目下打开「新建频道」弹窗（`ChannelCreateDialog.vue`）自动隐藏/禁用 Git Worktree 选项。
- **明确不纳入本轮范围（留待后续意图独立交付）**：
  - 不在本意图改造直聊消息发送链路、原生流式回复或去掉 `message_publish`（见意图 2：`20270102-direct-chat-runtime-pipeline`）；
  - 不在本意图隐藏成员面板/任务页签或改造 `RoomComposer` 的 Agent+模型联动选择器（见意图 3：`20270102-direct-chat-workspace-ui`）；
  - 不在本意图新增普通项目右上角「管家/助手」抽屉（见意图 4：`20270102-global-assistant-drawer`）；
  - 不回改已冻结的 Python `src/` 服务端代码。

## Acceptance criteria / 验收标准

- **A01（双库 0010 迁移与存量兼容）**：SQLite 与 PostgreSQL 均支持空库初始化与从 `0009` 无损增量升级至 `0010`；存量项目全部默认 `room_kind = 'project'`，外键及索引完整无损。
- **A02（内置默认项目幂等初始化）**：首次启动及重复重启服务时，自动创建 `<user_root>/chats`（默认 `~/.conflua/chats/`）并保证存在唯一 `roomKind = "direct"` 项目及其默认活跃频道，`repositoryKey` 为空；存量库若已存在同路径项目可平滑升级不报错。
- **A03（系统项目硬保护）**：通过 HTTP API、CLI 或 MCP 尝试删除内置默认项目返回 `409 system_room_protected`；尝试修改其 `workspacePath` 被拒绝；尝试在其下创建 `use_worktree = true` 频道返回明确错误。
- **A04（跨项目任务管理全链路打通）**：携带其他项目或内置默认项目活跃 `X-Conflua-Session-Id` 的请求，通过 HTTP / CLI / MCP 均可正常对任意活跃普通项目频道执行 `task_list`、`task_get`、`task_create`、`task_update`、`task_delete`；跨项目 `task_create` 正确满足 `created_by_member_id` 外键约束；对归档频道写任务仍返回 `409 channel_archived`。
- **A05（前端项目列表护栏与本地化）**：桌面端与移动端项目列表中，内置默认项目固定置顶显示为「对话 / Chats」并配专属图标，不提供删除与折叠入口，新建频道隐藏 Worktree 选项，编辑弹窗锁定工作目录；所有普通代码项目功能零回归。
- **A06（Skill / MCP 文档同步）**：`crates/conflua-cli/src/mcp/catalog.json`、`plugins/conflua/skills/conflua/SKILL.md` 与 `plugins/conflua/skills/lead/SKILL.md` 准确反映跨项目任务管理权限与系统默认直聊项目保护规则。
- **A07（质量门禁与独立提交）**：全仓 `make check`、`make test` 与 `git diff --check` 全部通过，验收闭环后独立提交本意图变更。

## Workload and decomposition / 工作量与拆分

- 本意图是整个直聊与全局管家系列的 **第 1 阶段（前置基础）**，后续 3 个意图按顺序在其上构建：
  1. **本意图**（`20270102-default-direct-room-and-mcp-tasks`）：内置默认直聊项目底座、系统标记保护与跨项目任务 MCP 开放；
  2. `20270102-direct-chat-runtime-pipeline`：直聊原生回复引擎（无需 `message_publish`、四端流式直出与轮次落库、懒创建与无障碍切换 Agent）；
  3. `20270102-direct-chat-workspace-ui`：内置「对话 / Chats」项目极简直聊工作台 UI 与可复用直聊组件；
  4. `20270102-global-assistant-drawer`：其他项目右上角「管家 / 助手」抽屉与当前项目上下文轻感知。
- 本意图内部按零冲突文件边界拆为 **5 个子任务（`T01`–`T05`）**，详见总计划 `docs/plan/20270102-default-direct-room-and-mcp-tasks.md`：
  - `T01`（频道 `T19`）：领域模型、双库 `0010` 迁移与两启动入口幂等初始化；
  - `T02`（频道 `T24`，依赖 `T01`）：HTTP 默认项目强保护与跨项目任务管理开放；
  - `T03`（频道 `T28`，依赖 `T02`，与 `T04` 并行）：CLI/MCP 契约与 `conflua`/`lead` Skill 同步；
  - `T04`（频道 `T29`，依赖 `T02`，与 `T03` 并行）：Web 前端默认项目置顶本地化与禁删/锁目录/隐 Worktree 护栏；
  - `T05`（频道 `T33`，依赖 `T03`、`T04`）：独立 diff 审查、全仓门禁验收与独立提交。

## Questions and decisions / 未决问题与决定

全部关键口径已在频道 `0SQ6VNN8406ZX`（`0101`）与用户确认：

- **D01（内置默认项目路径与不可删除，`seq: 5`）**：默认设置一个不可删除的项目，绑定 `<user_root>/chats`（桌面默认 `~/.conflua/chats/`），且具备 Conflua MCP 的所有能力。
- **D02（系统标记属性驱动行为与 UI，`seq: 7`）**：在项目模型上增加系统/直聊标记属性（`roomKind: "direct"`），统一控制后端保护与前端展示，名称按语言本地化为「对话 / Chats」（`seq: 9`）。
- **D03（开放跨项目任务增删改查，`seq: 11`）**：将 `task_list / task_get / task_create / task_update / task_delete` 统一开放为跨项目/跨频道管理能力，使默认项目/管家助手具备完整的 Conflua MCP 管理能力。
- **D04（按多意图拆分，逐个验收与提交，`seq: 11`）**：将整套能力拆分为 4 个边界清晰的意图，确保每个意图独立验收并通过质量门禁后独立提交。

## Risks and review / 风险与审查记录

- **风险**：
  1. **存量库路径冲突**：老用户可能曾手动创建指向 `~/.conflua/chats` 的普通项目；启动初始化必须先按 `room_kind = 'direct'` 查找，再按规范化 `workspace_path` 检查并平滑处理，避免唯一索引冲突导致启动失败。
  2. **既有任务单测断言 `session_not_joined`**：`crates/conflua-http/src/routes/tasks.rs` 存在旧单测断言未加入会话调任务接口返回 `404 session_not_joined`（如 `P0-2` 测试），放开跨项目任务管理时须同步更新对应测试为跨项目合法会话允许访问、归档频道拒写与非法会话 ID 校验。
  3. **多设备（LAN / Gate）与远端旧版前端兼容**：前端对缺省 `roomKind` 须默认视为 `"project"`，确保跨版本连接旧主机时不崩。
- **授权来源**：频道 `0SQ6VNN8406ZX` `seq: 5`、`seq: 7`、`seq: 9`、`seq: 11`（用户拍板内置默认项目绑定 `~/.conflua/chats/`、加标记属性、开放任务管理并拆分多个意图逐个验收与提交）。
