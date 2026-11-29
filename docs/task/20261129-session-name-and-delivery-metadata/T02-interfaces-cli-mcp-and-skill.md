# Task / 子任务 T02：HTTP、CLI、MCP 接入装配与 Conflua Skill 同步
最后修改时间: 2026-11-29 21:48:18

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-session-name-and-delivery-metadata.md](../../intent/20261129-session-name-and-delivery-metadata.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-session-name-and-delivery-metadata.md`；任务 ID：`T02`；方案修订：`2`。

## Goal and acceptance / 目标与验收

- 在 `bootstrap/{dependencies,http}.py` 完成 `settings.session.name_max_length` 向 `CodexDriver`、`HttpDependencies`、`MemberService` 与 `GET /api/app` 的透传装配；
- 新增原子 HTTP 端点 `PATCH /api/session/{session_id}` 与 CLI 原子命令 `conflua session rename <SESSION_ID> --name <NAME>`；
- 在现有 HTTP/MCP `member_update` 入口支持可选 `session_name`（含 `SessionRenameUnsupportedError`、`SessionRenameRejectedError`、`MemberUpdatePartialError` 错误映射）；
- 同步更新 `src/conflua/interfaces/mcp.py` 说明与 `plugins/conflua/skills/conflua/SKILL.md`（底部单行元数据说明、成员名禁空白规则、`member_update(..., session_name=...)` 与 CLI `conflua session rename`）。
- 对应意图验收：`A01`、`A04`。
- 完成条件：后端 `mypy`、`ruff check`、`ruff format --check`、全量 `pytest` 与 `pytest tests/integration -m integration` 全绿。

## Scope and files / 范围与文件

- **独占修改文件**：
  - `src/conflua/bootstrap/dependencies.py`、`src/conflua/bootstrap/http.py`
  - `src/conflua/interfaces/http/dto.py`、`src/conflua/interfaces/http/app_info.py`、`src/conflua/interfaces/http/exception_handlers.py`
  - `src/conflua/interfaces/http/sessions/routes.py`、`src/conflua/interfaces/http/members/routes.py`、`src/conflua/interfaces/http/members/dependencies.py`（如需注入 `session_name_max_length`）
  - `src/conflua/interfaces/client.py`、`src/conflua/interfaces/mcp.py`
  - `src/conflua/interfaces/cmds/session.py`、`src/conflua/interfaces/cmds/member.py`（核对是否需要变更；CLI 改会话名按最小原子粒度放在 `session rename`）
  - `plugins/conflua/skills/conflua/SKILL.md`
  - 更新/新增 `tests/unit/interfaces/*`（含 `test_app_info.py`、`test_sessions.py`、`test_cli_client.py`、`test_mcp_catalog.py`、`test_http_errors.py` 及新增会话改名接口单测）
- **非目标**：不修改 `T01` 核心文件、`web/*`（`T03` 范围）或 `.env.dev`；不在 MCP 新增独立 `session_rename` 工具；严禁 `git commit`/`git push`。

## Inputs / 输入

- 直接前置：`T01`（分配编号 `T01-20261129-snm-dev1-02`，方案修订 `2`，已于 2026-11-29 21:36 独立复验 `accepted`）。
- 上游清单 SHA-256 指纹：`9061efad4419d45b1c04bcd9ec7e1d676ddd3e417a3eb6f01ac140f741c70beb`（38 个实施文件详见 `T01` 的 `Delivery and review`）。
- 已落地的上游确切签名（直接使用，勿改动 `T01` 文件）：
  - `settings.session.name_max_length: int`（默认 `60`，范围 `1..500`）
  - `create_codex_driver(..., session_name_max_length: int = 60) -> CodexDriver`（`conflua.infrastructure.codex.dependencies`）
  - `MemberService(..., session_name_max_length: int = 60)`（`conflua.application.members.service`）
  - `RenameSessionRequest(name: str)`（`conflua.application.dto.members`）
  - `MemberService.rename_session(self, session_id: str, name: str) -> SessionSnapshot`
  - `MemberService.update_member(self, room_id: str, member_id: str, request: UpdateMember) -> ChangedMember`（`UpdateMember.session_name: str | None = None`，JSON 字段 `sessionName`）
  - 错误类型（`conflua.application.errors.members`）：
    - `SessionRenameUnsupportedError`（`code="session_rename_unsupported"`）→ HTTP `400`
    - `SessionRenameRejectedError`（`code="session_rename_rejected"`）→ HTTP `409`
    - `MemberUpdatePartialError(member: ChangedMember, cause: Exception)`（`.member`、`.cause`、`.code == "member_update_partial"`、`.outcome == "partial"`）→ HTTP `409`，`error.outcome="partial"`，`error.details` 返回 `member` 与 `sessionRenameError`（已知业务异常取其 `code` 与公开消息，未知异常使用通用公开文案，避免泄露内部异常）
    - 超长名称抛出 `RoomInputError(..., code="session_name_too_long")`；空名称使用 `unprocessable_entity`（核对现有 `RoomInputError` 错误处理确保 `code` 透传）
    - `SessionNotFoundError` 继承 `RoomNotFoundError`（`code="session_not_found"`）；`CodexUnavailableError` 继承 `SessionUnavailableError`（`code="codex_daemon_unavailable"`）

## Technical decisions / 局部技术设计

1. **`GET /api/app`**：`AppInfo` 新增 `session_name_max_length: int = 60`（序列化为 `sessionNameMaxLength`），由 `HttpDependencies.session_name_max_length` 注入。
2. **原子会话改名路由（`interfaces/http/sessions/routes.py`）**：
   - `@router.patch("/{session_id}")` 接收 `RenameSessionRequest`，调用 `service.rename_session(session_id, request.name)` 返回 `SessionSnapshot`。
3. **错误映射（`interfaces/http/exception_handlers.py`）**：
   - `SessionRenameUnsupportedError` → HTTP `400`（`code="session_rename_unsupported"`）；
   - `SessionRenameRejectedError` → HTTP `409`（`code="session_rename_rejected"`）；
   - `MemberUpdatePartialError` → HTTP `409`（`code="member_update_partial"`，`outcome="partial"`，返回已保存成员与失败详情）。
4. **CLI 与 MCP 分层**：
   - CLI：`conflua session rename <SESSION_ID> --name <NAME>`（`ConfluaClient.session_rename` 调用 `PATCH /api/session/{session_id}`）；
   - MCP：仅扩展现有 `member_update(channel_id, member_id, name=None, group_id=None, clear_group=False, session_name=None)`，将其加入 `ConfluaClient.member_update` 与 `strict_tools` 参数核验；同步更新 `create_mcp_server` 的 `instructions`、`member_update` docstring 及 `plugins/conflua/skills/conflua/SKILL.md`。

## Implementation outline / 实施安排

1. 在 `bootstrap/{dependencies,http}.py`、`interfaces/http/dto.py`、`app_info.py`、`members/dependencies.py` 完成 `session_name_max_length` 全链路透传。
2. 在 `interfaces/http/sessions/routes.py` 新增 `PATCH /api/session/{session_id}`，在 `exception_handlers.py` 注册新错误映射。
3. 在 `interfaces/client.py`、`cmds/session.py`、`mcp.py` 完成 `session rename` CLI、`member_update(..., session_name=...)` MCP 与说明同步。
4. 更新 `plugins/conflua/skills/conflua/SKILL.md`（底部单行元数据、禁空白规则、成员改会话名与 CLI 命令）。
5. 补齐并运行接口单测、后端全量单测、集成测试与静态门禁。

## Checks and risks / 检查与风险

- 检查命令（使用 `uv run --locked --no-sync ...`）：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest`
  - `uv run --locked --no-sync pytest tests/integration -m integration`
- 风险：保持 `create_app(...)` / `HttpDependencies` 默认值兼容既有单测（无需每个旧单测都显式传 `session_name_max_length`）。

## Handoff basis / 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `D:/SourceCodes/mywork/conflua/docs/plan/20261129-session-name-and-delivery-metadata.md`（方案修订 `2`，Accepted）；分配编号 `T02-20261129-snm-dev2-01`；执行者 `开发2（0SCG73QC001AT）`；授权来源：频道 `0SCED2HR4037M` `seq: 94`、`seq: 98` 用户授权；阶段范围：仅限 `T02` 独占文件（`bootstrap/{dependencies,http}.py`、`interfaces/*`、`plugins/conflua/skills/conflua/SKILL.md`、`tests/unit/interfaces/*`），**严禁触碰 `T01` 核心文件、`web/*`（`T03` 已 accepted）、`.env.dev`，严禁在 MCP 新增独立 `session_rename` 工具，严禁 `git commit`/`git push`**。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `913bc58` + 已验收的 `T01`（指纹 `9061efad4419d45b1c04bcd9ec7e1d676ddd3e417a3eb6f01ac140f741c70beb`）与 `T03`。
- 可写回报位置：本文 `D:/SourceCodes/mywork/conflua/docs/task/20261129-session-name-and-delivery-metadata/T02-interfaces-cli-mcp-and-skill.md` 的 `Reception and progress` 与 `Delivery and review` 章节（更新顶部最后修改时间）。
- 回报渠道：通过 Conflua `message_publish` 在频道 `0SCED2HR4037M` `@架构（0SCED688400KC）` 回报接收与交付摘要。

## Reception and progress / 接收与进展

- 开发2（`0SCG73QC001AT`）已接收 `T02-20261129-snm-dev2-01`（方案修订 `2`）。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 21:38:25 | `T02-20261129-snm-dev2-01` / 开发2 | 核对前置交付与分配，开始实施接入装配、项目 Skill 与接口单测。 | 频道 `seq: 116`，基线 `913bc58`，T01 的 38 文件清单复算 SHA-256 与验收记录一致，T03 已接受。 |
| 2026-11-29 21:48:18 | `T02-20261129-snm-dev2-01` / 开发2 | 完成接入并复验静态门禁、后端单测、集成测试和项目 Skill。 | 见交付记录。 |

## Delivery and review / 交付与审查

- `开发2` 已交付 `T02-20261129-snm-dev2-01`（修订 `2`），等待架构审查。
- `settings.session.name_max_length` 同步传给 `CodexDriver`、`HttpDependencies`、会话与成员服务及 `GET /api/app`。测试用非默认值验证两条改名路径均返回 `422/session_name_too_long`，且超长请求不会调用运行时。
- `PATCH /api/session/{session_id}` 返回 `SessionSnapshot`（含 `canRename`）。现有成员 PATCH 通过 `UpdateMember` 接收 `sessionName`。改名不支持与运行时拒绝分别映射 `400` 和 `409`。成员资料已保存时返回 `409/member_update_partial`，响应带 `outcome="partial"`、已保存成员和脱敏的 `details.sessionRenameError`。
- CLI 提供 `conflua session rename SESSION_ID --name NAME`。MCP 复用 `member_update`，现有工具清单保持 45 项。测试发现共享客户端会丢弃部分失败的 `details`，已补齐 `member_update_partial` 的字段透传，同时覆盖仅传 `session_name` 的调用。项目 Skill 同步正文后的单行投递元数据、成员名规则和改名入口，源文件通过 Skill 校验。
- 在基线 `913bc58` 上，T02 的 16 个产品与测试文件清单 SHA-256 为 `b773b73d8793208ef2a5abb2bfd607020f98e918f3f7de0a8dadb838c75a0467`。清单覆盖实际修改的 `bootstrap/{dependencies,http}.py`、`interfaces/`、项目 Skill 与 `tests/unit/interfaces/`。按路径 ordinal 排序，每行使用 `git hash-object --no-filters -- <path>` 的结果、一个 TAB 和仓库相对路径，再计算 UTF-8 清单的 SHA-256（含末尾 LF）。T01 的 38 文件复算指纹为 `9061efad4419d45b1c04bcd9ec7e1d676ddd3e417a3eb6f01ac140f741c70beb`，T03 为总计划登记的已接受交付。
- 真实双运行时和前端整体验收归属 T04。此次验证使用工作区代码和仓库现有测试环境。

| 仓库根目录检查命令 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests migrations` | 320 文件通过 |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 607 文件格式符合要求 |
| `uv run --locked --no-sync pytest` | 740 项通过，含 12 项新增接口用例 |
| `uv run --locked --no-sync pytest tests/integration -m integration` | 15 项通过 |
| `uv run --locked --no-sync python C:/Users/leon/.codex/skills/.system/skill-creator/scripts/quick_validate.py plugins/conflua/skills/conflua` | Skill 校验通过 |
| `git diff --check 913bc58` | 通过 |
