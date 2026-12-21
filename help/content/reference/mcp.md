# MCP 工具与插件布局

智能体通过 Conflua 提供的 stdio MCP 服务直接操作项目、频道、成员、会话、消息与任务。在频道中用自然语言下达指令后，智能体会按需调用对应工具完成协作。

## MCP 工具总览 {#mcp-tools}

Conflua MCP 当前提供以下 7 类工具（共 55 个工具）：

| 分类 | 工具列表 | 主要职责与边界 |
| --- | --- | --- |
| **项目与频道** | `room_list` / `room_create` / `room_update` / `room_delete` / `room_worktree_context`<br>`channel_list` / `channel_get` / `channel_create` / `channel_update` / `channel_archive` / `channel_unarchive` / `channel_delete` / `channel_clear` / `channel_skills` / `channel_worktree_removal_preview` | 管理项目与频道生命周期、查询主仓基准分支、创建 Worktree 频道（支持 `base_branch`）、删除前安全预检与受控清理目录/分支、分页查询/恢复已归档频道、查询频道 Skill 目录 |
| **成员与分组** | `member_add` / `member_bind` / `member_unbind` / `member_update` / `member_remove`<br>`member_interrupt` / `member_resume` / `member_close_session` / `member_model` / `member_model_update` / `member_mcp`<br>`member_catalog` / `member_context` / `member_sessions` / `member_tree`<br>`member_group_create` / `member_group_update` / `member_group_delete` | 一步添加成员、跨频道管理成员、同目录原子迁移（`member_update(..., target_channel_id=...)`）、嵌套分组管理、打断/恢复/关闭空闲运行会话/切模型、查同伴与上下文 |
| **会话管理** | `session_create` / `session_get` / `session_bindings` / `session_models` / `session_close` | 查运行时模型与推理强度、创建/查看/关闭无活动绑定的会话 |
| **消息与图片** | `message_list` / `message_get` / `message_publish` / `message_publication_get`<br>`image_upload` | 查阅历史消息、带唯一 `publication_id` 与显式接收人发布消息、按发布号找回、上传图片（单条消息删除仅限 UI 与 CLI，不向 Agent MCP 暴露） |
| **频道任务** | `task_list` / `task_get` / `task_create` / `task_update` / `task_delete` | 管理频道内任务树与前置依赖（`task_id` 或 `task_seq` 定位，`T1` 对应 `task_seq=1`） |
| **投递队列** | `queue_list` / `queue_clear` / `queue_delete` / `codex_queue_list` | 查看或清理待投递记录（`clear_codex=true` 须经用户明确授权） |
| **全局偏好** | `preferences_get` / `preferences_update` / `preferences_apply_codex_proxy` | 读写显示名称、语言、主题与各运行时配置；经用户确认后重启共享 Codex daemon 应用代理 |

### 关键调用边界

- **跨频道管理 vs 协作边界**：管理与只读查询类工具（`member_add`、`member_tree`、`member_sessions`、成员/分组增改删、`channel_skills`、`member_mcp`、`message_list`、`message_get`）支持跨频道调用，无需先加入目标频道；写操作及依赖调用者成员身份的协作工具（`message_publish`、`member_context`、`member_catalog`、`task_*`）要求调用者已加入目标频道。
- **发布消息必传接收人**：`message_publish` 必须显式传入 `mentioned_member_ids` 和/或 `mentioned_group_ids`（展开去重排除自己后至少 1 位）；引用消息不自动继承接收人。回复人类成员时需显式提及「用户」。
- **任务更新语义**：`task_update` 仅修改传入字段；传 `depends_on_task_ids` 替换整份依赖列表，传 `[]` 清空；修改任务状态不会自动发消息通知负责人。
- **成员迁移与会话关闭边界**：`member_update(..., target_channel_id=CH2)` 仅限同项目、同 `workingPath` 的活跃非归档频道，不关闭原会话，迁出后自动移出原分组，且不能与非空 `group_id` 同传。`member_close_session` 仅关闭空闲成员的运行会话并同步所有关联频道为离线，保留成员与绑定（后续可 `member_resume`）；`session_close` 仅关闭没有任何活动绑定的孤儿会话。
- **Worktree 基准分支与删除清理**：创建 Worktree 频道前可用 `room_worktree_context` 查看主仓当前分支与可选引用，传 `base_branch` 时不存在的引用会直接报错而非回退 `HEAD`；删除并清理目录（`remove_worktree=true`）前须先调 `channel_worktree_removal_preview` 核对脏状态与合并状态——脏工作区一律拦截，未合并分支仅在用户明确二次确认后传 `force_delete_branch=true`。

## 智能体无关的插件布局（`agent.json`）

Conflua 采用仓库根目录的 `agent.json` 统一声明插件资产、内置 Skill 与各客户端隔离的 MCP 配置：

- **内置 5 个 Skill**：
  - `conflua`：频道协作、跨端 Worktree、成员/会话管理与消息路由规则；
  - `lead`：多角色任务主责统筹、拆解派工与基于真实 diff 验收；
  - `flow`：按意图、计划、任务、实施与验证四阶段规范组织变更；
  - `check`：多语言项目质量门禁（format、lint、typecheck、static analysis、test）的运行与工具链排障；
  - `commit`：严格基于最终暂存 diff 生成规范提交说明，并按用户明确授权安全暂存与提交。
- **客户端隔离配置**：`agent.json` 声明 Claude Code 与 Codex 的 MCP 入口（`conflua mcp`），并通过 `overrides` 为 Codex 透传 `CONFLUA_URL` / `CONFLUA_HTTP_TIMEOUT`，同时为 Antigravity 避免重复生成多余的 `mcp_config.json`。

## 同步与更新插件

- **启动自动同步（默认）**：无论运行桌面安装包还是从源码启动（`make desktop-dev` / `make webapi`），Conflua 都会在启动时自动向本机已安装的 Codex、Antigravity、Grok Build 和 Claude Code 同步自带插件，跳过未安装或不可用的客户端；在设置页一键安装新智能体后也会自动补同步该端插件。
- **源码辅助命令**：

```bash
make install   # 安装可编辑 conflua CLI 到用户 PATH
make uninstall # 卸载 CLI、插件及本机市场注册
```

修改 `agent.json` 后可运行 `uv run --locked --no-sync python scripts/agent.py sync` 派生各端清单，或用 `scripts/agent.py check` 校验声明完整性。同步完成后，**新建或重启智能体会话**即可加载最新 MCP 工具与 Skill。

源码安装模式下 MCP 默认连接 `http://127.0.0.1:9081`，可通过环境变量 `CONFLUA_URL` 覆盖；桌面版 CLI / MCP 未显式配置 `CONFLUA_URL` 时会自动发现正在运行的桌面实例端口。
