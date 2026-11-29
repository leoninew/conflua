# Task / 子任务 T01：配置统一、会话改名核心、成员名规则与底部单行投递元数据
最后修改时间: 2026-11-29 21:32:46

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-session-name-and-delivery-metadata.md](../../intent/20261129-session-name-and-delivery-metadata.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-session-name-and-delivery-metadata.md`；任务 ID：`T01`；方案修订：`2`。

## Goal and acceptance / 目标与验收

- **（修订 2 更正，依据 `seq: 98`）**删除冗余的 `config/config.yaml`，全仓统一以 `config/conflua.yaml` 为唯一配置源（合入原 `config/config.yaml` 中的 `antigravity:` 配置段并新增 `session.name_max_length: 60`）；
- 实现成员名称禁空白校验、60 字符截断与投递引用格式化，将投递元数据移至正文底部单行 `<key:value>` 格式并更新托管系统提示词；
- 实现后端运行时会话改名能力（Codex `thread/name/set` + `preview` 清洗截断；Antigravity/ACP 明确只读不支持）、`can_rename` 暴露与 `MemberService` 改名/组合更新逻辑（事务外调外部 RPC + `MemberUpdatePartialError`）。
- 对应意图验收：`A01`、`A02`。
- 完成条件：后端 `mypy`、`ruff check`、`ruff format --check`、全量单测 `pytest` 与受影响集成测试全绿。

## Scope and files / 范围与文件

- **独占新增/修改/删除文件**：
  - 删除 `config/config.yaml`
  - 修改 `config/conflua.yaml`（补齐 `antigravity:` 配置段并新增 `session.name_max_length: 60`，保留 `static.directory: ./web/dist`）
  - 修改 `packaging/conflua.spec`、`scripts/binary.py`、`README.md`（删除/替换 `config/config.yaml` 引用，统一指向 `config/conflua.yaml`）
  - 修改 `Dockerfile`、`Dockerfile.cn`（在镜像 `ENV` 中增加 `CONFLUA_STATIC__DIRECTORY=./static`，保持 Docker 拷贝到 `./static` 的运行兼容）
  - 修改 `src/conflua/bootstrap/config.py`（默认配置路径改为 `root / "config" / "conflua.yaml"`）
  - 修改 `src/conflua/bootstrap/settings.py`（新增 `SessionSettings` 与 `Settings.session`）
  - （`src/conflua/bootstrap/paths.py`、`tests/unit/bootstrap/test_paths.py` 与 `help/content/reference/{macos,windows}.md` 已指向 `config/conflua.yaml`，无需修改）
  - 新增 `src/conflua/domain/rooms/names.py`（统一 `DEFAULT_NAME_MAX_LENGTH = 60`、`validate_member_name`、`truncate_name`、`format_member_reference`）
  - 修改 `src/conflua/domain/rooms/models/rooms.py`（`Session` 新增 `can_rename: bool = False` 或按运行时默认，保持兼容）
  - 修改 `src/conflua/application/dto/members.py`（`CreateMember`/`UpdateMember` 成员名禁空白；`UpdateMember` 新增可选 `session_name: str | None = None`；新增 `RenameSessionRequest`；`SessionInfo`/`SessionSnapshot`/`CreatedSession` 增加 `can_rename`）
  - 修改 `src/conflua/application/errors/members.py`（新增 `SessionRenameUnsupportedError`、`SessionRenameRejectedError`、`MemberUpdatePartialError`）
  - 修改 `src/conflua/application/members/ports.py`、`src/conflua/infrastructure/persistence/repositories/members.py`（新增 `MemberRepository.update_session_name` 与 SQLAlchemy 实现，仅更新缓存 `sessions.name` 且不改 `presence`，持久化 `Session` 排除派生 `can_rename`）
  - 修改 `src/conflua/application/members/sessions.py`（`SessionDriver` 新增 `rename_session`）
  - 修改 `src/conflua/application/runtimes/ports.py`（`AgentRuntimeAdapter` 新增 `rename_session`）
  - 修改 `src/conflua/application/members/service.py`（支持 `session_name_max_length: int = 60`，新增 `rename_session`，`update_member` 支持事务外组合更新 `session_name` 与 `MemberUpdatePartialError`，同步更新 `sessions.name` 缓存）
  - 修改 `src/conflua/application/delivery/service.py`（底部单行 `<正文>\n\nchannelId:... messageSeq:... sender:... recipient:... [referMessageSeq:...]`）
  - 修改 `src/conflua/infrastructure/codex/driver.py`、`src/conflua/infrastructure/codex/dependencies.py`（`session_name_max_length`、`rename_session` 调 `thread/name/set`、`_session` 清洗并截断 `preview`）
  - 修改 `src/conflua/infrastructure/acp/adapter.py`（`rename_session` 抛 `SessionRenameUnsupportedError`，快照 `can_rename=False`）
  - 修改 `src/conflua/infrastructure/runtimes/router.py`（透传 `rename_session`）
  - 修改 `src/conflua/infrastructure/runtimes/hosted.py`（更新 `CONFLUA_SYSTEM_PROMPT_APPEND` 底部元数据说明）
  - 更新受影响的既有测试与新增单测（`tests/unit/bootstrap/{test_config.py,test_development_reload.py,test_profiles.py}`、`tests/unit/packaging/test_binary.py`、`tests/unit/application/*`、`tests/unit/infrastructure/*`、`tests/integration/{test_tsid_primary_keys.py,test_multi_runtime_coexistence.py}`）
- **非目标**：严禁修改 `src/conflua/bootstrap/{dependencies.py,http.py}`、`src/conflua/interfaces/*`、`plugins/*`、`web/*` 或 `.env.dev`（分属 `T02`/`T03`）；严禁 `git commit`/`git push`。

## Inputs / 输入

- 无上游前置任务；以基线 `913bc58` 与总计划（修订 `2`）第 1–3 节冻结契约为准。

## Technical decisions / 局部技术设计

1. **统一 `config/conflua.yaml` 与全场景静态目录兼容**：
   - 删除 `config/config.yaml`；在 `config/conflua.yaml` 中保留 `static.directory: ./web/dist`（天然匹配开发模式、`bootstrap/paths.py` 与桌面打包 `resources/web/dist`），合入 `antigravity:` 段（`command: [agy, acp, --stdio]`、`rpc_timeout: 30`）并新增 `session: { name_max_length: 60 }`；
   - `bootstrap/config.py:30` 默认路径由 `root / "config" / "config.yaml"` 改为 `root / "config" / "conflua.yaml"`；
   - `Dockerfile` 与 `Dockerfile.cn` 在 `ENV` 中显式补充 `CONFLUA_STATIC__DIRECTORY=./static`（与 `COPY --from=web-build /web/dist ./static` 对齐），确保 Docker 运行零破坏；
   - 同步清理 `packaging/conflua.spec`、`scripts/binary.py`、`tests/unit/packaging/test_binary.py`、`tests/unit/bootstrap/{test_config,test_development_reload,test_profiles}.py` 与 `README.md` 中的 `config/config.yaml` 引用。
2. **成员名校验与引用格式化（`domain/rooms/names.py`）**：
   - `validate_member_name(value: str) -> str`：strip 后非空、不含任何 `str.isspace()` 空白字符；
   - `format_member_reference(name: str, member_id: str, *, max_length: int = 60) -> str`：防御性去空白 `"".join(name.split())`，超过 `max_length` 截断并加 `…`，返回 `f"{truncated}（{member_id}）"`。
3. **投递正文底部单行元数据（`application/delivery/service.py`）**：
   - `channelId:<ch> messageSeq:<seq> sender:<ref> recipient:<ref>`，存在回复引用时末尾加 ` referMessageSeq:<reply_seq>`；
   - `text = f"{content}\n\n{metadata_line}" if content else metadata_line`。
4. **Codex `preview` 清洗与 `rename_session`（`infrastructure/codex/driver.py`）**：
   - `rename_session(thread_id, name)`：校验 `name` 非空且长度 `<= self._session_name_max_length`，通过共享 daemon RPC 调 `thread/name/set({"threadId": thread_id, "name": normalized})`，随后 `thread/read` 返回最新 `SessionInfo`；
   - `_session()`：仅当 `thread.name` 为空回退 `thread.preview` 时，剥离新格式末尾元数据行（`\n\nchannelId:...` 或独立行 `channelId:... messageSeq:...`）与旧格式开头多行元数据块，取正文首行规范空白并按 `self._session_name_max_length` 截断加 `…`；若 `thread.name` 非空则尊重原名不截断覆盖。
5. **组合更新事务边界（`application/members/service.py`）**：
   - `update_member` 中：先校验 `request.session_name`（若提供则非空且 `<= self._session_name_max_length`）；仅在成员名或分组有变更时写 SQLite 短事务；事务外调用 `driver.rename_session(...)` 并在短写事务同步更新 `sessions.name`（注意核查 `repos.members.upsert_session` 或对应仓储方法）；若成员名/分组已落库且会话改名失败，抛 `MemberUpdatePartialError(changed, exc)`。

## Implementation outline / 实施安排

1. 删除 `config/config.yaml`，更新 `config/conflua.yaml`、`bootstrap/{config,settings}.py`、`packaging/conflua.spec`、`scripts/binary.py`、`Dockerfile`、`Dockerfile.cn`、`README.md` 及 `test_config.py`/`test_development_reload.py`/`test_profiles.py`/`test_binary.py`。
2. 新增 `domain/rooms/names.py`，更新 `models.py`、`dto/members.py`、`members/errors.py`、`members/sessions.py`。
3. 更新 `delivery/service.py` 与 `runtimes/hosted.py` 为底部单行元数据格式与新提示词。
4. 实现 `CodexDriver.rename_session` & `preview` 清洗、`AcpRuntimeAdapter.rename_session` 不支持、`RuntimeRouter.rename_session` 与 `MemberService.rename_session`/`update_member` 组合逻辑。
5. 补齐与对齐全部后端单测（含清理旧测试夹具中的含空格成员名），运行静态门禁与全量 `pytest`。

## Checks and risks / 检查与风险

- 检查命令（使用 `uv run --locked --no-sync ...`）：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest`
  - `uv run --locked --no-sync pytest tests/integration/test_tsid_primary_keys.py -m integration`
- 风险：确保 `MemberService` 新增的 `session_name_max_length` 与 `CodexDriver` 的 `session_name_max_length` 均有默认值 `60`，不破坏既有调用方（`T02` 将在 `bootstrap` 中透传配置值）。

## Handoff basis / 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `D:/SourceCodes/mywork/conflua/docs/plan/20261129-session-name-and-delivery-metadata.md`（方案修订 `2`，Accepted）；分配编号 `T01-20261129-snm-dev1-02`（取代被用户打断的 `01`）；执行者 `开发1（0SCG72W9W00XD）`；授权来源：频道 `0SCED2HR4037M` `seq: 94`、`seq: 98` 用户授权与配置更正；阶段范围：仅限 `T01` 独占文件，**严禁触碰 `bootstrap/{dependencies,http}.py`、`interfaces/*`、`plugins/*`、`web/*`、`.env.dev`，严禁 `git commit`/`git push`**。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `913bc58`（无前置任务，与 `T03` 纯前端并行）。
- 可写回报位置：本文 `D:/SourceCodes/mywork/conflua/docs/task/20261129-session-name-and-delivery-metadata/T01-config-session-rename-and-delivery-metadata.md` 的 `Reception and progress` 与 `Delivery and review` 章节（更新顶部最后修改时间）。
- 回报渠道：通过 Conflua `message_publish` 在频道 `0SCED2HR4037M` `@架构（0SCED688400KC）` 回报接收与交付摘要（交付时注明给 `T02` 用的确切签名与文件指纹）。

## Reception and progress / 接收与进展

- 接收：开发1 已接收分配 `T01-20261129-snm-dev1-02`，按 Accepted 修订 `2` 实施。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 21:15:08 | `T01-20261129-snm-dev1-02` / 开发1 | 接收修订 `2`，确认基线 `913bc58` 与独占范围 | 频道 `0SCED2HR4037M`，引用 `seq: 99` |
| 2026-11-29 21:32:46 | `T01-20261129-snm-dev1-02` / 开发1 | 实施、门禁与交接记录完成，提交架构审查 | 接收回报 `seq: 103`，路径对齐 `seq: 104`，仓储与集成夹具范围获 `seq: 106`、`seq: 113` 授权 |

## Delivery and review / 交付与审查

- 交付工作区 `D:/SourceCodes/mywork/conflua`，分配 `T01-20261129-snm-dev1-02`，方案修订 `2`，基线 `913bc58`。等待架构审查。
- 配置收敛到 `config/conflua.yaml`。桌面与源码默认 `./web/dist`，镜像显式覆盖为 `./static`。合入 Antigravity 默认命令与超时，增加可用环境变量覆盖的强类型会话名称上限配置。
- 新建和更新成员名在去除首尾空白后校验长度与内部空白。历史成员名仍可读取。投递引用去空白、保留前 60 个 Unicode 字符并追加省略号与完整 ID，供正文末尾单行元数据和托管提示词使用。
- Codex 确认归档状态后调用 `thread/name/set`，再通过 `thread/read` 核对名称。显式名称优先，回退 `preview` 时清理两代投递元数据。ACP 返回只读错误。应用服务先提交成员字段，再在事务外改名，短事务只刷新已存在的名称缓存并通知相关活动频道。组合更新部分成功保留已提交成员和错误原因。
- 实际路径为 `src/conflua/application/errors/members.py`、`src/conflua/domain/rooms/models/rooms.py` 和 `src/conflua/application/runtimes/ports.py`。仓储端口、SQLAlchemy 实现及双运行时集成夹具按 `seq: 106`、`seq: 113` 纳入范围。工作树保持基线，无提交与推送。
- 验收 `A01`、`A02` 的 T01 后端范围通过。T02 负责 bootstrap 传参、HTTP、CLI、MCP 和 Skill 装配。真实运行时端到端验证由 T04 执行。Codex 改名 RPC 与读回之间可能断连，此时返回 `codex_daemon_unavailable`，查询会话即可核对已生效名称。数据库缓存写入失败也可能发生在远端改名生效之后。

### 检查证据

| 命令 | 结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests migrations` | 319 个文件通过 |
| `uv run --locked --no-sync ruff check .` | 通过 |
| `uv run --locked --no-sync ruff format --check .` | 606 个文件通过 |
| `uv run --locked --no-sync pytest` | 默认收集，728 通过 |
| `uv run --locked --no-sync pytest tests/unit/application/test_session_rename.py tests/unit/application/test_delivery_actions.py tests/unit/infrastructure/codex/test_driver.py tests/unit/infrastructure/acp/test_acp_adapter.py tests/unit/infrastructure/runtimes/test_router.py tests/unit/bootstrap/test_config.py tests/unit/packaging/test_binary.py` | 160 通过 |
| `uv run --locked --no-sync pytest tests/integration/test_tsid_primary_keys.py tests/integration/test_multi_runtime_coexistence.py -m integration` | 2 通过 |
| `uv run --locked --no-sync pytest tests/integration -m integration` | 15 通过 |
| `git diff --check` | 通过 |

双运行时集成覆盖真实 SQLite 缓存改名，验证 Codex 名称更新与原先的 `presence`、模型保持一致，并验证 ACP 不支持改名。集成首轮发现 `Codex Worker` 和 `Agy Worker` 夹具触发新校验，修正为 `CodexWorker` 和 `AgyWorker` 后复验通过。

### T02 接口签名

- 配置取 `settings.session.name_max_length: int`，默认 `60`，范围 `1..500`。传入 `create_codex_driver(command: list[str], timeout: float, *, config_provider: Callable[[], CodexRuntimeConfig] | None = None, persistent: bool = False, on_activity_change: Callable[[str], None] | None = None, session_name_max_length: int = 60) -> CodexDriver` 和 `MemberService(scope: RepositoryScope[Repositories], guard: OperationGuard, driver: SessionDriver, *, channel_id: str | None = None, logger: logging.Logger | None = None, allowed_models_provider: Callable[[AgentRuntime], Sequence[str]] | None = None, session_name_max_length: int = 60)`。
- `conflua.application.dto.members.RenameSessionRequest` 接收 `name: str`。`MemberService.rename_session(self, session_id: str, name: str) -> SessionSnapshot` 校验名称并同步缓存。`SessionDriver`、`AgentRuntimeAdapter` 和 `RuntimeRouter` 的同名方法返回 `SessionInfo`。
- `MemberService.update_member(self, room_id: str, member_id: str, request: UpdateMember) -> ChangedMember`。`UpdateMember.session_name: str | None = None`，JSON 字段为 `sessionName`。`SessionInfo.can_rename` 由运行时派生，`Session`、`SessionSnapshot`、`CreatedSession` 支持 `canRename` 序列化。
- `conflua.application.errors.members` 导出 `SessionRenameUnsupportedError(message: str = "当前智能体运行时不支持修改会话名称")` 和 `SessionRenameRejectedError(message: str)`，对应 `session_rename_unsupported`、`session_rename_rejected`。`SessionNotFoundError` 继承 `RoomNotFoundError`，码为 `session_not_found`。`CodexUnavailableError` 继承 `SessionUnavailableError`，码为 `codex_daemon_unavailable`。超长名称为 `RoomInputError.code == "session_name_too_long"`，空名称使用 `unprocessable_entity`。
- `MemberUpdatePartialError(member: ChangedMember, cause: Exception)` 提供 `.member`、`.cause`、`.code == "member_update_partial"`、`.outcome == "partial"`。HTTP 部分失败响应从 `.member` 获取已提交成员，从已知业务 `.cause` 取码和公开消息。未知异常使用通用公开文案。

### 文件清单指纹

38 个实施文件按路径 ordinal 排序。每行使用 `git hash-object --no-filters -- <path>` 的结果或 `DELETED`，接一个 TAB 和仓库相对路径。指纹为 UTF-8 清单字节的 SHA-256，行尾统一 LF 并保留末尾 LF。过程文档、既有 `.env.dev` 改动和 T03 并行文件在清单之外。

`9061efad4419d45b1c04bcd9ec7e1d676ddd3e417a3eb6f01ac140f741c70beb`

```text
b17bee05a6c0332c13ffaf38b89f4b8ceaa0c3c1	Dockerfile
a4a8627b5b371e450bd4f1f0e5101d2e49f85c8f	Dockerfile.cn
feca506a92812da69509533b47fb92adf31076f2	README.md
DELETED	config/config.yaml
2b87ab0cbe1c2e6e47722e4c381c64d773a52a16	config/conflua.yaml
21c11001f671ed3ec4354367662484b9fb3ea916	packaging/conflua.spec
12531bbfc8b2c61ff93641643b220962e74e3601	scripts/binary.py
ac03a2bcaea5e58fd97057564b615d9a3502e339	src/conflua/application/delivery/service.py
0a673c2320613deb52ad26c0cdc8795588425779	src/conflua/application/dto/members.py
698a24fa8e42919e9541bdf32c8da06a7799c2ba	src/conflua/application/errors/members.py
a7db31f4120740bc16bb81894c90db26fb720d29	src/conflua/application/members/ports.py
92acf33fcb197238280991d9e070f614b59c665e	src/conflua/application/members/service.py
bc6a38e8f71e57ccc3e29745bb6270ff7b811a62	src/conflua/application/members/sessions.py
865ac1de112b6a349e78dff66d117aac283e3e00	src/conflua/application/runtimes/ports.py
110286c63196b16a05103b9eb2ee77137555ed1d	src/conflua/bootstrap/config.py
53f522809a3026a72746759d8d42941e9cdb11f1	src/conflua/bootstrap/settings.py
d54901a81ac645c7e6ac3460536c9d895fd20610	src/conflua/domain/rooms/models/rooms.py
7b9fe7855f6c7dcd84c1301a129569e03cc0d05b	src/conflua/domain/rooms/names.py
63d9847a4e708a6c82b1ca3a0b5aebb3341232c9	src/conflua/infrastructure/acp/adapter.py
098644c961dec0c8705c742c66ee593d7d88269a	src/conflua/infrastructure/codex/dependencies.py
340e2a23af02270dfd94d0478e4a4141f6836804	src/conflua/infrastructure/codex/driver.py
2434377a7a28ade3bbd83874e184248f8be20e97	src/conflua/infrastructure/persistence/repositories/members.py
68c6888a80f4177ea24cf81b63b603e99f2eab15	src/conflua/infrastructure/runtimes/hosted.py
3f7d4f18c56b47cf18efaa25a44ff4898ba4afef	src/conflua/infrastructure/runtimes/router.py
39bbb6ddadda51abf9018f941f7ce25091620eab	tests/integration/test_multi_runtime_coexistence.py
7d10c4fd84c1ab3ae3bba9c5ebaab81657a04207	tests/integration/test_tsid_primary_keys.py
13f3fb5894052010229662fa9ca31ec5b2078b8a	tests/unit/application/test_delivery_actions.py
2e2602f07f9db76709fff0c0bbb6db43a3c22236	tests/unit/application/test_member_binding.py
55b257169e7fb19f60ff83ef3002d1eba88c8085	tests/unit/application/test_session_rename.py
fddcf5f5d013023d6f2b706db398a2fbbbf806e8	tests/unit/bootstrap/test_config.py
1d7093554d29ccfe99c40fedb2ee0e51561eb16e	tests/unit/bootstrap/test_development_reload.py
13465cc51230fd5e6d145c08f49366af20f3ce71	tests/unit/bootstrap/test_profiles.py
a122a32023e413e3518b68ecd63cfac8222f6305	tests/unit/infrastructure/acp/test_acp_adapter.py
3f4f1ae41f5af295b831279deeead53d937e61e6	tests/unit/infrastructure/acp/test_hosted.py
54246e9c19346d26f9050967ecb2a69ca14a8aad	tests/unit/infrastructure/codex/test_driver.py
d747b6c8bbd01703c3930727690fa41268780d32	tests/unit/infrastructure/codex/test_processes.py
228f86e90309a6d4ac01bdf69b8e434fdf533204	tests/unit/infrastructure/runtimes/test_router.py
ae3f1e126e0caa82efc4e31a7a0fb443daed34d1	tests/unit/packaging/test_binary.py
```
