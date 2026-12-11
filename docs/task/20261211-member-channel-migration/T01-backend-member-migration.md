# Task / 子任务 T01：backend-member-migration

最后修改时间: 2026-12-11 14:21:00

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：`docs/intent/20261211-member-channel-migration.md`、`docs/plan/20261211-member-channel-migration.md`（`T01`，方案修订 `rev1`）
- 交付与验收：完成后端成员跨频道迁移 API、单事务数据持久化、校验、CLI/MCP 扩展与单测，满足验收标准 `A03`、`A04`、`A07`。
- 工作范围与直接依赖：
  - 可写文件（仅限后端与文档/测试，禁止修改 `web/`）：
    - `src/conflua/application/dto/members.py`
    - `src/conflua/application/members/service.py`
    - `src/conflua/interfaces/client.py`
    - `src/conflua/interfaces/cmds/member.py`
    - `src/conflua/interfaces/mcp.py`
    - `plugins/conflua/skills/conflua/SKILL.md`
    - `tests/` 下对应单元测试文件（如 `tests/unit/application/members/`、`tests/unit/interfaces/` 等）
    - 本文档 `## Handoff and reception` 接收记录与 `## Progress and submission` 章节
  - 直接前置依赖：无（基于 `cc4bc1a` 与总计划锁定契约直接并行实施）。
- 技术方案与检查：
  1. `UpdateMember` 新增 `target_channel_id: NulFreeText | None = Field(default=None, min_length=1, max_length=128)`（校验去空白后非空），`ChangedMember` 新增 `channel_id: str | None = None`。
  2. `MemberService.update_member`：
     - 若 `request.target_channel_id is not None and request.target_channel_id != source_channel_id` 触发跨频道迁移：
       - 若 `"group_id" in request.model_fields_set and request.group_id is not None`：抛 `RoomInputError("迁移成员时不能指定分组，迁移后将自动移出原分组", code="member_migrate_group_forbidden")`；
       - 单写事务内加载源频道 `source_state`（`active_only=True`）与目标频道 `target_state`（`active_only=True`，校验同 `room_id` 且非归档）；
       - 用 `repos.channels.working_path` + `normalize_workspace_identity` 校验源、目标频道工作目录一致，不一致抛 `RoomConflictError("目标频道工作目录与当前频道不一致，无法迁移", code="channel_directory_mismatch")`；
       - 校验 `editable_member(source_state, member_id)`；
       - 按最终名称 `next_name = request.name if request.name is not None else source_member.name` 校验 `validate_member(target_state, next_name)`（检查目标频道所有未删除成员，不论分组/会话/在线状态；冲突错误码 `member_name_conflict`，文案提示目标频道已有同名成员）；
       - 若 `source_member.session_id is not None`，检查目标频道未删除成员中无 `same_session_id(item.session_id, source_member.session_id)`，冲突抛 `RoomConflictError("目标频道中已有绑定同一会话的成员", code="member_session_conflict")`；
       - 单事务内执行：源频道 `retire_member(source_state, member_id, now)`（绝不关闭会话）+ 目标频道新增 `Member`（新 `new_tsid()`、`group_id=None`、继承原 `session_id` / `presence` / `activity` / `activity_source` / `observed_at`）+ 分别 `save_room_state` 写源、目标两频道与事件；
       - 返回 `ChangedMember(**migrated.model_dump(), channel_id=target_state.channel_id, metadata=build_metadata(repos, room_id, source_state.channel_id))`；未迁移时同样填充 `channel_id=state.channel_id`。
       - 若同时传了 `session_name`，事务后执行 `rename_session`，失败抛 `MemberUpdatePartialError(changed, exc)`，成功则刷新 `changed.metadata`。
  3. `ConfluaClient.member_update` 新增 `target_channel_id: str | None = None`（与非空 `group_id` 互斥，传 `targetChannelId`）；CLI `conflua member update` 新增 `--target-channel-id`；核验 MCP `member_update` 参数校验（`strict_tools`）并更新 `plugins/conflua/skills/conflua/SKILL.md`。
  4. 检查命令：
     - `.\.venv\Scripts\pytest.exe tests/unit`（至少先跑成员/HTTP/CLI/MCP 相关测试，确保无回归）
     - `.\.venv\Scripts\mypy.exe src tests`
     - `.\.venv\Scripts\ruff.exe check .`
     - `.\.venv\Scripts\ruff.exe format --check .`

## Handoff and reception / 交接与接收

- 分配与授权：分配编号 `A01-T01-r1`，执行者 `后端开发（0SGAMJSPM02DP）`，主责 `产品（0SG9BHGN401ES）`，授权依据：频道 `0SG9BE9AC00K9` `#9`、`#11`、`#12`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，基线 `cc4bc1a`。
- 回报位置与渠道：写入本文档 `## Handoff and reception` 与 `## Progress and submission`，并通过 Conflua `message_publish` 在频道 `0SG9BE9AC00K9` `@产品` 回报（引用派发消息）。
- 接收记录：2026-12-11 14:12，由 `后端开发（0SGAMJSPM02DP）` 接收分配 `A01-T01-r1`（基线 `cc4bc1a`），已将频道任务 `T2`（`0SGAMR57C01XM`）置为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部后端开发、单测与静态检查，无阻塞。
- 交付：
  - `src/conflua/application/dto/members.py`：`UpdateMember` 新增 `target_channel_id`（JSON `targetChannelId`，去首尾空白且拒绝空串），`ChangedMember` 新增可选 `channel_id`（JSON `channelId`）。
  - `src/conflua/application/members/service.py`：`MemberService.update_member` 实现同聊天室同目录活跃频道单事务原子迁移（`_migrate_member`）：拒绝迁移时非空 `group_id`（`member_migrate_group_forbidden`）、校验同聊天室活跃非归档目标频道（`channel_not_found` / `channel_archived` / `channel_unavailable`）、`normalize_workspace_identity` 目录一致（`channel_directory_mismatch`）、可编辑源成员（`human_member_edit_forbidden`）、目标频道全量未删除成员无同名冲突（`member_name_conflict`）与无同 `session_id` 绑定（`member_session_conflict`）；单事务内源频道 `retire_member`（不关闭会话）+ 目标频道创建新成员（`group_id=None`，继承 `session_id`/`presence`/`activity`/`activity_source`/`observed_at`）+ 双频道 `save_room_state` 写事件；返回目标成员（`channel_id=target_channel_id`）及源频道最新 `metadata`（未迁移时也填充 `channel_id=source_channel_id`）；支持同步修改 Codex `session_name`（失败走 `MemberUpdatePartialError`）。
  - `src/conflua/interfaces/client.py`：`ConfluaClient.member_update` 新增 `target_channel_id: str | None = None`（校验非空白且与非空 `group_id` 互斥，传 `targetChannelId`）。
  - `src/conflua/interfaces/cmds/member.py`：`conflua member update` 新增 `--target-channel-id` 选项。
  - `src/conflua/interfaces/mcp.py`：复用 `ConfluaClient.member_update` 签名与 `strict_tools` 自动暴露并校验 `target_channel_id`（已通过单测核验，无需额外改文件）。
  - `plugins/conflua/skills/conflua/SKILL.md`：同步补充 MCP `member_update(..., target_channel_id=...)` 与 CLI `--target-channel-id` 及 `member_update_partial` 迁移说明。
  - `tests/unit/application/test_member_migration.py` 与 `tests/unit/interfaces/test_member_migration_interfaces.py`：新增 22 个覆盖全场景（真实 SQLite 单事务/外键/双频道事件/HTTP 契约/Client/CLI/MCP）的单元测试。
- 版本和证据：基线 `cc4bc1a`（工作区 `D:/SourceCodes/mywork/conflua`，仅修改后端/测试/skill/本任务文档，未触碰 `web/`）。
- 检查和验收：
  - `.\.venv\Scripts\pytest.exe tests/unit`：1002 passed（含新增 22 个单测，复跑定向 22 passed）
  - `.\.venv\Scripts\mypy.exe src tests`：Success: no issues found in 402 source files
  - `.\.venv\Scripts\ruff.exe check .`：All checks passed!
  - `.\.venv\Scripts\ruff.exe format --check .`：903 files already formatted
- 风险与未完成项：
  - 契约状态码说明：`RoomInputError`（`member_migrate_group_forbidden`、`human_member_edit_forbidden`）经现有 `room_exception_handler` 映射为 HTTP `422`（与仓库已有 `human_member_edit_forbidden` 行为一致，前端按 `code` 识别即可）。无其他未完成项。
