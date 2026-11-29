# Plan / 计划：配置统一、成员会话名称编辑、投递元数据后置与成员名称/引用截断统一
最后修改时间: 2026-11-29 22:50:00

## Review status / 审查状态

Accepted（方案修订 `2`：2026-11-29 依据频道 `seq: 98` 用户更正，统一改为**删除冗余 `config/config.yaml`、全仓使用 `config/conflua.yaml`**；确认工作区基线 `913bc58` 无脏改动后，重新派发第一波并行任务 `T01` 给 `开发1`、`T03` 给 `开发3`）。

## Intent basis / 意图依据

- 意图文档：[docs/intent/20261129-session-name-and-delivery-metadata.md](../intent/20261129-session-name-and-delivery-metadata.md)（Accepted）
- 核心验收：`A01`–`A04`
  - 删除冗余的 `config/config.yaml`，全仓统一使用 `config/conflua.yaml` 为唯一配置源（补齐 `antigravity:` 配置段并新增 `session.name_max_length`，默认 `50`）；
  - 后端实现 Codex `thread/name/set` 会话改名、Antigravity 只读不支持反馈、`Session.canRename` 暴露、Codex `preview` 清洗截断；
  - 成员名禁止空白字符、统一 60 字符过长截断、投递底部单行 `<key:value>` 元数据（`sender`/`recipient` 附带 `（<id>）`）与托管系统提示词更新；
  - CLI 原子命令 `conflua session rename`、MCP 现有 `member_update(..., session_name=...)` 扩展、`plugins/conflua/skills/conflua/SKILL.md` 同步与 Web 端 `MemberEditDialog.vue` 会话名称可编辑/只读控件。

## Technical decisions / 技术设计与决策

### 1. 配置目录清理与 `session.name_max_length` 配置化（`T01` + `T02` 装配）

- **统一方向（频道 `seq: 98` 更正定案）**：
  - 删除冗余的 `config/config.yaml`，保留并统一使用 `config/conflua.yaml` 为仓库唯一配置源；
  - `config/conflua.yaml` 保持 `static.directory: ./web/dist`（天然匹配开发模式、`bootstrap/paths.py` 与桌面打包 `resources/web/dist`，`paths.py` 无需特殊硬编码），并补齐原 `config/config.yaml` 中的 `antigravity:` 配置段（`command: [agy, acp, --stdio]`、`rpc_timeout: 30`）；
  - `src/conflua/bootstrap/config.py:30` 默认路径改为 `root / "config" / "conflua.yaml"`；
  - `Dockerfile` 与 `Dockerfile.cn` 均将构建产物拷贝到 `./static`，需在镜像 `ENV` 中显式补充 `CONFLUA_STATIC__DIRECTORY=./static` 以保持 Docker 运行兼容；
  - 同步清理 `packaging/conflua.spec`、`scripts/binary.py`、`tests/unit/packaging/test_binary.py`、`tests/unit/bootstrap/{test_config,test_development_reload,test_profiles}.py` 与 `README.md` 中对 `config/config.yaml` 的引用（`bootstrap/paths.py`、`test_paths.py` 与 `help/content/reference/{macos,windows}.md` 已指向 `config/conflua.yaml`，保持不变）。
- **会话名称与成员名称统一长度配置（依据 `seq: 126` 统一收口）**：
  - `config/conflua.yaml` 新增：
    ```yaml
    session:
      name_max_length: 40
    ```
  - `src/conflua/bootstrap/settings.py` 新增 `SessionSettings(name_max_length: int = Field(default=40, ge=1, le=500))`，挂到 `Settings.session`（默认 `SessionSettings()`），支持环境变量 `CONFLUA_SESSION__NAME_MAX_LENGTH` 覆盖与启动期集中校验；`DEFAULT_SESSION_NAME_MAX_LENGTH = 40` 与 `DEFAULT_NAME_MAX_LENGTH = 40` 共享单一配置源，同时透传到会话改名、Codex `preview`、投递成员引用（`DeliveryService`）、`GET /api/app` 及前端编辑弹窗与悬浮卡片；
  - 冻结的 HTTP 暴露契约：`GET /api/app`（`AppInfo`）返回：
    ```json
    {"version": "0.78.0", "sessionNameMaxLength": 40}
    ```
    前端启动时通过现有 `fetchAppInfo()` 即可拿到 `sessionNameMaxLength`（兜底默认 `40`）；通用单行 `MemberIdentity.vue` 保持布局宽度 CSS 省略。

### 2. 成员名称禁空白、60 字符截断与底部单行投递元数据（`T01`）

- **统一文本规则模块（`src/conflua/domain/rooms/names.py`）**：
  - `DEFAULT_NAME_MAX_LENGTH = 60`
  - `validate_member_name(value: str) -> str`：去首尾空白，非空且**禁止包含任何空白字符**（`any(ch.isspace() for ch in stripped)` 抛 `ValueError`），同时长度 `1..80`；
  - `truncate_name(value: str, max_length: int = DEFAULT_NAME_MAX_LENGTH) -> str`：去除首尾空白，超过 `max_length` 个 Unicode 字符时截取前 `max_length` 字符并拼接 `…`；
  - `format_member_reference(name: str, member_id: str, *, max_length: int = DEFAULT_NAME_MAX_LENGTH) -> str`：对历史老成员名防御性移除空白（`"".join(name.split())`），再按 `truncate_name(..., max_length)` 截断，最后拼接 `f"{truncated}（{member_id}）"`，保证括号与 ID 永不截断且不含空格。
- **投递底部单行元数据格式（`src/conflua/application/delivery/service.py`）**：
  - 严格采用 `<正文><空行><key-1:value-1><空格><key-2:value-2>...`：
    ```text
    <正文>

    channelId:<channel_id> messageSeq:<seq> sender:<ref> recipient:<ref>
    ```
    引用消息时在末尾追加 ` referMessageSeq:<reply_to_message_seq>`；若正文为空则仅输出元数据行；
  - 同步更新 `src/conflua/infrastructure/runtimes/hosted.py` 的 `CONFLUA_SYSTEM_PROMPT_APPEND`，说明元数据位于正文末尾空行之后、以空格分隔的 `key:value` 形式给出。
- **既有含空格测试夹具治理**：一并梳理 `tests/` 中构造 `CreateMember`/`UpdateMember` 时含空格的测试名称（如 `"Test agent"` → `"TestAgent"`、`"New member"` → `"NewMember"`），保证后端全量单测与集成测试通过。

### 3. 运行时会话改名与 Codex `preview` 清洗（`T01`）

- **已验证协议事实**：本机 `codex app-server` 实测确认，`thread/name/set({"threadId": tid, "name": new_name})` 对刚由 `thread/start` 创建的空线程与已落盘线程均直接返回 `{}`，随后 `thread/read` 立即返回新 `name`。
- **能力标识与接口**：
  - `Session`（`domain/rooms/models.py`）、`SessionInfo` / `SessionSnapshot` / `CreatedSession`（`application/dto/members.py`）：新增 `can_rename: bool`（JSON 序列化为 `canRename`；`codex` 默认 `True`，`antigravity` 为 `False`；零数据库变更，构造快照/DTO 时填充）。
  - `SessionDriver` / `AgentRuntimeAdapter` / `RuntimeRouter` 新增 `rename_session(self, session_id: str, name: str) -> SessionInfo`。
  - `CodexDriver`（`infrastructure/codex/driver.py`）：
    - 构造函数增加可选参数 `session_name_max_length: int = 60`；
    - 实现 `rename_session(thread_id, name)`：校验非空且不超过 `session_name_max_length` 后调用共享 daemon `thread/name/set({"threadId": thread_id, "name": normalized})`，再读取最新 `SessionInfo` 返回；若线程不存在/归档/连接断开分别抛 `SessionNotFoundError` / `SessionRenameRejectedError` / `CodexUnavailableError`；
    - `_session()` 读取 `preview` 回退逻辑：若 `thread.name` 非空直接尊重（strip）；若回退 `thread.preview`，自动剥离新格式末尾单行元数据（`channelId:... messageSeq:...`）及旧格式头部多行元数据（`channelId: ...`），取正文首行规范空白后按 `session_name_max_length` 截断加 `…`。
  - `AcpRuntimeAdapter`（`infrastructure/acp/adapter.py`）：`rename_session(...)` 直接抛出 `SessionRenameUnsupportedError("当前智能体运行时不支持修改会话名称")`。
- **应用层服务与事务边界（`application/members/service.py`）**：
  - `MemberService.__init__` 接受可选 `session_name_max_length: int = 60`；
  - `rename_session(session_id: str, name: str) -> SessionSnapshot`：校验 `name` 非空且长度 `<= session_name_max_length`（超限抛 `RoomInputError(..., code="session_name_too_long")`），在事务外调用 `driver.rename_session(session_id, normalized)`，成功后在短写事务中同步更新已入库 `sessions.name` 缓存并返回 `SessionSnapshot`；
  - `update_member(room_id: str, member_id: str, request: UpdateMember) -> ChangedMember`：
    - `UpdateMember` 新增可选 `session_name: str | None = None`（注意：不放进 SQLite 写事务内调 RPC！）；
    - 先校验若提供 `session_name` 则非空且长度 `<= session_name_max_length`；
    - 在短写事务内更新成员名称/分组（如有变更）并读出当前绑定 `session_id`；若仅改 `session_name` 且成员未绑定会话，抛 `SessionRenameUnsupportedError("该成员未绑定可修改名称的会话")`；
    - 事务提交后再在事务外调用 `driver.rename_session(session_id, normalized)` 并短事务同步刷新 `sessions.name` 与重读 `metadata`；若前面已修改了成员名/分组且会话改名失败，抛 `MemberUpdatePartialError(changed_member, exc)`（保留 `outcome="partial"` 语义，绝不吞错或回滚已落库成员）。

### 4. 冻结的 HTTP / CLI / MCP / Skill 契约（`T02` 与 `T03` 共享边界）

- **HTTP 端点**：
  1. `GET /api/app` → `{"version": "...", "sessionNameMaxLength": 60}`
  2. `PATCH /api/session/{session_id}`（Body：`{"name": "..."}`）→ `200 SessionSnapshot`（原子端点，供 CLI 使用）
  3. `PATCH /api/channel/{channel_id}/member/{member_id}`（Body：`{"name"?: "...", "groupId"?: "..." | null, "sessionName"?: "..."}`）→ `200 ChangedMember`（组合入口，供 Web 与 MCP 使用；部分失败返回 `409`，`error.code="member_update_partial"`，`error.outcome="partial"`，`error.details` 含 `member` 与 `sessionRenameError`）
- **新增结构化错误码**：
  - `session_rename_unsupported`（`400`）
  - `session_rename_rejected`（`409`）
  - `session_name_too_long`（`422` / `400`）
  - `member_update_partial`（`409`，`outcome="partial"`）
- **CLI（最小原子粒度）**：
  - `conflua session rename <SESSION_ID> --name <NAME>`（调用 `PATCH /api/session/{session_id}`）
- **MCP（复用现有 `member_update`，不新增独立 `session_rename` 工具）**：
  - `member_update(channel_id, member_id, name=None, group_id=None, clear_group=False, session_name=None)`
- **Skill（`plugins/conflua/skills/conflua/SKILL.md`）**：
  - 同步更新底部单行元数据投递说明、成员名禁空格规则、`member_update(..., session_name=...)` 与 CLI `conflua session rename`。

### 5. 前端改造契约（`T03`）

- **`AppInput.vue`**：支持透传 `readonly?: boolean`（只读态不展示清空按钮、保留可选中复制，样式区分只读语义）。
- **`MemberEditDialog.vue`**：
  - 当 `member?.sessionId` 非空时，展示「会话名称」表单控件（`<label for="edit-session-name">` + `<AppInput id="edit-session-name" v-model="sessionName" :maxlength="sessionNameMaxLength" :readonly="!canEditSessionName" ...>`），不展示下方多余的会话 ID 文本和常驻只读说明行；
  - `canEditSessionName` 判定：存在 `linkedSession` 且 `(linkedSession.canRename ?? linkedSession.runtime === "codex") === true`；不支持改名（Antigravity 等）时呈只读，并通过 `AppTooltip` 在文本框悬停 tip 展示 `forms.sessionNameReadonly`（「当前智能体不支持修改会话名称」）；
  - 仅当可编辑且用户实际修改了会话名称时在 `UpdateMember` 中传 `sessionName`，未修改则不传；校验会话名非空且 `<= sessionNameMaxLength`；
  - 成员名称表单校验（`MemberEditDialog.vue` 与 `RoomSetupDialog.vue`）均增加禁空白校验（`/\s/.test(trimmed)` → `validation.memberNameNoWhitespace`）。
- **成员名称 60 字符截断统一**：
  - `web/src/domains/room/memberDisplayName.ts` 导出 `MEMBER_NAME_DISPLAY_MAX_LENGTH = 60`、`truncateMemberName(name, maxLength = 60)`、`hasWhitespace(value)`；
  - `MemberTreeTooltip.vue` 复用 `truncateMemberName`；所有前端常规 UI 成员展示保持截断且**不附加 `（<id>）`**。
- **双语 i18n（`web/src/i18n/{zh-CN,en}.ts`）**：
  - `forms.sessionName`：「会话名称」 / 「Session name」
  - `forms.clearSessionName`：「清空会话名称」 / 「Clear session name」
  - `forms.sessionNameReadonly`：「当前智能体不支持修改会话名称」 / 「This agent does not support renaming sessions」
  - `validation.memberNameNoWhitespace`：「成员名称不能包含空格」 / 「Member name cannot contain spaces」
  - `validation.sessionName`：「请输入会话名称」 / 「Enter a session name」
  - `validation.sessionNameTooLong`：「会话名称不能超过 {max} 个字符」 / 「Session name cannot exceed {max} characters」
  - `errors.session_rename_unsupported`：「当前智能体运行时不支持修改会话名称。」 / 「This agent runtime does not support renaming sessions.」
  - `errors.session_rename_rejected`：「无法修改会话名称，请确认会话仍处于可用状态后重试。」 / 「Could not rename the session. Confirm it is available and try again.」
  - `errors.session_name_too_long`：「会话名称超过允许长度。」 / 「Session name exceeds the maximum length.」
  - `errors.member_update_partial`：「成员信息已保存，但会话名称未能更新。」 / 「Member changes were saved, but the session name could not be updated.」

## Implementation steps / 实施步骤

1. **T01（配置统一 + 后端运行时改名 + 成员名禁空白/60 字截断 + 投递底部单行元数据，无前置）**：删除 `config/config.yaml`，统一使用 `config/conflua.yaml`（合入 `antigravity:` 与 `session.name_max_length: 60`），更新 `bootstrap/{config,settings}.py`、`packaging/conflua.spec`、`scripts/binary.py`、`Dockerfile`/`Dockerfile.cn`、`README.md`，并落地成员名规则、底部单行投递、系统提示词、Codex `thread/name/set` + `preview` 清洗、ACP 不支持与 `MemberService` 逻辑及后端单测（`A01`、`A02`）。
2. **T02（HTTP / CLI / MCP / Skill 装配对齐，依赖 `T01 accepted`）**：装配 `session.name_max_length` 到 `bootstrap/{dependencies,http}.py` 与 `/api/app`，暴露 `PATCH /api/session/{session_id}`、更新 `PATCH /api/channel/{ch}/member/{m}` 错误映射、CLI `conflua session rename`、MCP `member_update(..., session_name=...)` 与 `plugins/conflua/skills/conflua/SKILL.md` 及接口单测（`A01`、`A04`）。
3. **T03（Web 端成员编辑会话名称控件 + 禁空白校验 + 60 字符截断，无前置，与 T01 并行）**：基于冻结 HTTP 契约落地 `AppInput` 只读支持、`appInfoApi`/`roomApi`、`memberDisplayName.ts`、`MemberEditDialog.vue`、`RoomSetupDialog.vue`、`RoomPage.vue`、`MemberTreeTooltip.vue`、双语 i18n 与前端单测（`A03`）。
4. **T04（全仓门禁、Skill/CLI/MCP 一致性核查与真实双运行时端到端验收，依赖 `T02`、`T03` accepted）**：跑全仓前后端门禁与隔离真实 Codex（改名+底部元数据）+ Antigravity（只读+底部元数据）实测，产出 `docs/verification/20261129-session-name-and-delivery-metadata.md`（`A04`）。

## Files to change / 修改范围

各并行子任务物理文件严格零重叠：

- **T01 独占（配置、后端核心与领域/运行时/投递单测）**：
  - 删除 `config/config.yaml`；修改 `config/conflua.yaml`（补齐 `antigravity:` 与 `session.name_max_length: 60`）、`packaging/conflua.spec`、`scripts/binary.py`、`Dockerfile`、`Dockerfile.cn`、`README.md`
  - 修改 `src/conflua/bootstrap/config.py`、`src/conflua/bootstrap/settings.py`
  - 新增 `src/conflua/domain/rooms/names.py`；修改 `src/conflua/domain/rooms/models/rooms.py`
  - 修改 `src/conflua/application/dto/members.py`、`src/conflua/application/errors/members.py`、`src/conflua/application/members/{ports.py,sessions.py,service.py}`、`src/conflua/application/runtimes/ports.py`、`src/conflua/application/delivery/service.py`
  - 修改 `src/conflua/infrastructure/persistence/repositories/members.py`、`src/conflua/infrastructure/codex/{driver.py,dependencies.py}`、`src/conflua/infrastructure/acp/adapter.py`、`src/conflua/infrastructure/runtimes/{router.py,hosted.py}`
  - 更新/新增 `tests/unit/bootstrap/{test_config.py,test_development_reload.py,test_profiles.py}`、`tests/unit/packaging/test_binary.py`、`tests/unit/application/*`、`tests/unit/infrastructure/*`、`tests/integration/{test_tsid_primary_keys.py,test_multi_runtime_coexistence.py}`（清理含空格夹具并补齐替身 `rename_session`）
- **T02 独占（bootstrap 装配、HTTP / CLI / MCP 接入层、Skill 与接口单测，等待 T01 accepted）**：
  - 修改 `src/conflua/bootstrap/dependencies.py`、`src/conflua/bootstrap/http.py`
  - 修改 `src/conflua/interfaces/http/{dto.py,app_info.py,exception_handlers.py}`、`src/conflua/interfaces/http/sessions/routes.py`、`src/conflua/interfaces/http/members/routes.py`
  - 修改 `src/conflua/interfaces/{client.py,mcp.py}`、`src/conflua/interfaces/cmds/{session.py,member.py}`
  - 修改 `plugins/conflua/skills/conflua/SKILL.md`
  - 更新/新增 `tests/unit/interfaces/*`
- **T03 独占（纯前端，与 T01 并行）**：
  - 修改 `web/src/components/AppInput.vue`
  - 修改 `web/src/services/{appInfoApi.ts,roomApi.ts}`
  - 修改 `web/src/domains/room/{memberDisplayName.ts,MemberTreeTooltip.vue,MemberEditDialog.vue,RoomSetupDialog.vue,RoomPage.vue,member-session.css}`
  - 修改 `web/src/i18n/{zh-CN,en}.ts`
  - 新增/更新 `web/tests/*`
- **T04 职责（只读验收与验收报告，等待 T02、T03 accepted）**：
  - 新增 `docs/verification/20261129-session-name-and-delivery-metadata.md`。
- **工作区基线约束**：基线提交 `913bc58`；所有执行者严禁修改 `.env.dev`，严禁擅自执行 `git commit` / `git push`。

## Tasks and coordination / 子任务与协调

### Coordination / 协调信息

- 方案修订：2（Accepted，依据频道 `seq: 88`、`seq: 89`、`seq: 91`、`seq: 92`、`seq: 94` 及 `seq: 98` 配置更正正式生效）。
- 权威协调根：`D:/SourceCodes/mywork/conflua`。
- 仲裁会话：`架构`（`0SCED688400KC`，频道 `0SCED2HR4037M`）。
- 工作基线：`913bc58`。
- 阶段授权：频道 `seq: 94`、`seq: 98` 用户授权由本频道成员协同推进实施与验收（`开发1` `0SCG72W9W00XD`、`开发2` `0SCG73QC001AT`、`开发3` `0SCG7650C00X0`、`测试` `0SCG764P400V8`）；**严禁擅自执行 `git commit`/`git push`，严禁修改 `.env.dev`**。

### Task definitions / 任务定义表

| ID | 任务文档 | 直接前置任务与要求 | 预期交付与验收 | 意图验收归属 |
| --- | --- | --- | --- | --- |
| T01 | [T01-config-session-rename-and-delivery-metadata.md](../task/20261129-session-name-and-delivery-metadata/T01-config-session-rename-and-delivery-metadata.md) | 无 | 删除 `config/config.yaml` 并统一 `config/conflua.yaml`（含 `antigravity:` 与 `session.name_max_length`）；成员名禁空白与 60 字截断/引用工具；投递底部单行元数据与系统提示词；Codex `thread/name/set` + `preview` 清洗、ACP 只读与 `MemberService` | A01、A02 |
| T02 | [T02-interfaces-cli-mcp-and-skill.md](../task/20261129-session-name-and-delivery-metadata/T02-interfaces-cli-mcp-and-skill.md) | T01 accepted | `bootstrap` 注入 `session.name_max_length`、`GET /api/app`、`PATCH /api/session/{session_id}`、`PATCH /api/channel/{ch}/member/{m}` 组合 `sessionName`、CLI `conflua session rename`、MCP `member_update(..., session_name=...)` 与 `SKILL.md` 同步及单测 | A01、A04 |
| T03 | [T03-web-session-name-and-member-validation.md](../task/20261129-session-name-and-delivery-metadata/T03-web-session-name-and-member-validation.md) | 无 | `MemberEditDialog.vue` 会话名称可编辑/只读控件、`AppInput` 只读态、成员名禁空白本地校验、60 字符统一截断、双语 i18n 与前端单测 | A03 |
| T04 | [T04-integration-and-verification.md](../task/20261129-session-name-and-delivery-metadata/T04-integration-and-verification.md) | T02、T03 accepted | 全仓前后端门禁、Skill/CLI/MCP 一致性核查、隔离真实 Codex/Antigravity 端到端验收与验证报告 | A04 |

### Execution registry / 执行登记表

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线 / 交付位置 | 仲裁结论 / 当前阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发1（`0SCG72W9W00XD`） | `T01-20261129-snm-dev1-02` | 基线 `913bc58`；[T01](../task/20261129-session-name-and-delivery-metadata/T01-config-session-rename-and-delivery-metadata.md)；指纹 `9061efad4419...` | 2026-11-29 21:36 架构独立审阅 38 文件 diff、确认零 `config.yaml` 残留并复跑 `mypy`(319)/`ruff`/`pytest`(728)/`integration`(15) 全绿，正式 accepted |
| T02 | accepted | 开发2（`0SCG73QC001AT`） | `T02-20261129-snm-dev2-01` | 基线 `913bc58` + T01 accepted；[T02](../task/20261129-session-name-and-delivery-metadata/T02-interfaces-cli-mcp-and-skill.md)；指纹 `b773b73d8793...` | 2026-11-29 21:55 架构独立审阅 16 文件 diff、按 `seq: 118` 统一收口默认会话名上限 `50` 并复跑后端全量门禁（740/15/Skill）与前端全量门禁（46/340/build）全绿，正式 accepted |
| T03 | accepted | 开发3（`0SCG7650C00X0`） / 开发2（`0SCG73QC001AT`） | `T03-20261129-snm-dev3-04` / `dev3-06` / `dev2-05` | 基线 `913bc58`；[T03](../task/20261129-session-name-and-delivery-metadata/T03-web-session-name-and-member-validation.md) | 2026-11-29 22:50 全部前端需求与交互优化（成员编辑会话名控件、Antigravity 已有会话方案 B、「刷新会话」上移、成员树恢复/打断加载态、悬浮卡片四项顺序与防闪动、抽屉关闭焦点残留修复、右面板详情重排、Vue Router 参数警告修复）均已独立审阅 diff 并通过前端全量门禁（48/347 + build），正式 accepted |
| T04 | accepted | 测试（`0SCG764P400V8`） | `T04-20261129-snm-qa-01` | 基线 `913bc58` + 默认 `40` 快照；[验收报告](../verification/20261129-session-name-and-delivery-metadata.md) | 2026-11-29 22:25 架构审阅验收报告并仲裁 `MemberIdentity.vue` 保持 CSS 布局省略；按 `seq: 126`/`133` 口径静态门禁、741 后端单测、340 前端测试、构建、Skill/CLI/MCP 与既有隔离双运行时观测全部归档，正式 accepted |

由主会话按协作契约更新执行状态；task 的方案 Accepted 不代表交付已接受。

### DAG and integration / DAG 与集成

```mermaid
flowchart LR
    T01["T01 配置统一、会话改名核心与底部元数据（开发1）"] --> T02["T02 HTTP/CLI/MCP/Skill 接入与装配（开发2）"]
    T02 --> T04["T04 全仓门禁与真实双运行时验收（测试）"]
    T03["T03 前端会话名称控件与禁空白截断（开发3）"] --> T04
```

- 第一波：`T01`（`开发1`，后端核心与配置）与 `T03`（`开发3`，纯前端）物理文件严格零重叠，完全并行；
- 第二波：`T01 accepted` 后派发 `T02`（`开发2`，HTTP/CLI/MCP/Skill 与 `bootstrap` 装配）；
- 第三波：`T02` 与 `T03` 全部 `accepted` 后派发 `T04`（`测试`）做全仓回归与隔离双运行时实测。

### Assignment history / 分配历史

| 时间 | ID | 分配编号 | 执行者 | 动作与依据 |
| --- | --- | --- | --- | --- |
| 2026-11-29 20:52:00 | — | — | 架构 | 依据 `seq: 88`、`seq: 89` 起草意图 Draft。 |
| 2026-11-29 20:57:30 | — | — | 架构 | 吸收 `seq: 91`、`seq: 92` 决策与本机 Codex `thread/name/set` 实测，意图转 Accepted。 |
| 2026-11-29 21:05:00 | T01 | `T01-20261129-snm-dev1-01` | 开发1（`0SCG72W9W00XD`） | 依据 `seq: 94` 补充配置目录清理与 `session.name_max_length` 配置化，总计划及 T01–T04 转 Accepted，正式派发第一波 T01（基线 `913bc58`）。 |
| 2026-11-29 21:05:00 | T03 | `T03-20261129-snm-dev3-01` | 开发3（`0SCG7650C00X0`） | 依据 `seq: 94` 正式派发第一波并行 T03（基线 `913bc58`，与 T01 文件零重叠）。 |
| 2026-11-29 21:11:00 | T01 | `T01-20261129-snm-dev1-02` | 开发1（`0SCG72W9W00XD`） | 用户于 `seq: 98` 打断前次会话并更正配置方向（删除 `config/config.yaml`，使用 `config/conflua.yaml`）；升级至方案修订 `2` 并重派 T01（确认工作区无残留改动）。 |
| 2026-11-29 21:11:00 | T03 | `T03-20261129-snm-dev3-02` | 开发3（`0SCG7650C00X0`） | 用户于 `seq: 98` 打断前次会话；升级至方案修订 `2` 并重派 T03（前端契约无变更，确认工作区无残留改动）。 |
| 2026-11-29 21:24:00 | T03 | `T03-20261129-snm-dev3-03` | 开发3（`0SCG7650C00X0`） | 依据用户 `seq: 108` 截图反馈派发界面微调（删底部说明行与会话 ID，改只读 `AppTooltip`），于 21:28 复验 accepted。 |
| 2026-11-29 21:36:30 | T02 | `T02-20261129-snm-dev2-01` | 开发2（`0SCG73QC001AT`） | `T01`（`T01-20261129-snm-dev1-02`，指纹 `9061efad4419d45b1c04bcd9ec7e1d676ddd3e417a3eb6f01ac140f741c70beb`）独立复验 accepted 后，正式派发第二波 `T02`。 |
| 2026-11-29 21:55:00 | T04 | `T04-20261129-snm-qa-01` | 测试（`0SCG764P400V8`） | `T02` 审阅通过并同步落地用户 `seq: 118` 要求的默认会话名称长度 `50`（成员名称截断维持 `60`），全仓前后端门禁复跑全绿，`T01`–`T03` 全部 accepted，正式派发第三波 `T04`。 |
| 2026-11-29 22:20:00 | T03 | `T03-20261129-snm-dev3-04` | 开发3（`0SCG7650C00X0`） | 依据用户 `seq: 129`/`seq: 134` 确认（方案 B），派发 Antigravity 添加成员「已有会话」可用/不可用分离展示改造（纯前端 `RoomSetupDialog.vue` + 辅助函数 + 双语 i18n + 单测，不破坏后端已绑定离线成员恢复与 `clear_room`）。 |

## Verification plan / 检查与验证安排

- **T01**：`uv run --locked --no-sync mypy src tests migrations`、`ruff check .`、`ruff format --check .`、`pytest`（含 `test_config.py`、`test_paths.py`、`test_development_reload.py`、`test_profiles.py`、`test_binary.py`、`test_delivery_actions.py`、`test_member_binding.py`、`test_driver.py`、`test_acp_adapter.py` 等）。
- **T02**：同上后端全量静态门禁 + 全量 `pytest` + `pytest tests/integration -m integration`。
- **T03**：`cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test && pnpm run build`。
- **T04**：全仓前后端门禁回归 + 隔离真实 Codex（改名与底部元数据）与 Antigravity（只读与底部元数据）端到端实测 + `SKILL.md` / CLI / MCP 一致性核查。

## Risks and recovery / 风险与恢复

- **风险 1（既有测试含空格成员名）**：`T01` 需同步更新 `tests/` 下既有含空格成员名测试夹具，避免破坏全量回归。
- **风险 2（组合更新部分失败）**：成员资料写 SQLite 短事务、会话改名走事务外外部 RPC，失败时明确返回 `member_update_partial`（`outcome="partial"`），前端展示清晰错误并刷新成员元数据以反映已保存的成员名/分组。
- **回滚安排**：零数据库迁移，全部配置/代码变更可按提交原子回滚。

## User review notes / 用户审查记录

- 2026-11-29（频道 `seq: 88`、`seq: 89`、`seq: 91`、`seq: 92`、`seq: 94`）：用户确认全部需求、将 `session.name_max_length` 纳入配置，并授权由本频道成员协同推进实施与验收；总计划与 `T01`–`T04` 方案正式转为 `Accepted`。
- 2026-11-29（频道 `seq: 98`）：用户打断首波执行会话并更正配置归口方向——**删除冗余的 `config/config.yaml`，全仓统一使用 `config/conflua.yaml`**；总计划与任务单升级至修订 `2` 并重派第一波并行任务。
- 2026-11-29（频道 `seq: 108`、`seq: 118`）：用户截图微调 `MemberEditDialog.vue`（删会话名下方说明行与会话 ID、只读态改 `AppTooltip` 提示“当前智能体不支持修改会话名称”），并将默认会话名称长度改为 `50`（成员名称截断保持 `60`）。
- 2026-11-29（频道 `seq: 120`、`seq: 122`、`seq: 126`、`seq: 133`）：用户指定悬浮卡片五项顺序（成员、智能体、会话、模型、推理强度）、将默认会话名与成员展示/投递引用截断统一调整为配置化 `40` 字符（由 `开发3` 完成并经 `T04` 核验），并确认取消后续集成测试与浏览器实测。
- 2026-11-29（频道 `seq: 128`、`seq: 129`、`seq: 134`、`seq: 138`）：用户确认 Antigravity 添加成员「已有会话」采用**方案 B**分离展示并要求将「刷新会话」按钮上移至 tab 右侧，已合并派发给 `开发3`（`T03-20261129-snm-dev3-04`）。
- 2026-11-29（频道 `seq: 141`、`seq: 144`）：用户采纳成员树「恢复中 / 打断中」联动加载态方案（常驻状态区 `AppSpinner` + 文案、悬停按钮 `AppSpinner` + 禁用防重入），并指定派发给空闲的 `开发2`（`T03-20261129-snm-dev2-05`）。
- 2026-11-29（频道 `seq: 142`、`seq: 147`、`seq: 148`、`seq: 151`、`seq: 155`、`seq: 160`）：用户陆续确认并验收多项前端细节优化——列表状态列防换行与 `ChannelBar.vue` Vue Router 无效 `roomId` 警告清理（`开发1`）、左面板悬浮卡片限定成员名触发+防闪动+四项顺序（智能体/会话/模型/推理强度）与关闭终端抽屉后悬停图标残留修复（`开发2`）、右面板成员详情智能体区字段重排为「会话/模型/推理强度/ID/终端」（`开发3`）。
