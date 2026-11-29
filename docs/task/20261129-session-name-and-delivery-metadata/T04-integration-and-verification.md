# Task / 子任务 T04：全仓门禁、契约一致性核查与双运行时端到端验收
最后修改时间: 2026-11-29 22:17:31

## Review status / 审查状态

Accepted

局部方案在父任务的 Plan 阶段完成；方案 Accepted 不表示交付已接受。

## Parent and authority / 父任务与权威记录

- 总意图：[docs/intent/20261129-session-name-and-delivery-metadata.md](../../intent/20261129-session-name-and-delivery-metadata.md)。
- 权威总计划：`D:/SourceCodes/mywork/conflua/docs/plan/20261129-session-name-and-delivery-metadata.md`；任务 ID：`T04`；方案修订：`2`。

## Goal and acceptance / 目标与验收

- 对 `T01`–`T03` 合并后的完整实现执行全仓前后端质量门禁、单元与集成测试，核查 `config/` 唯一配置源、CLI/MCP/Skill 契约一致性，并在隔离环境下对真实 Codex 与 Antigravity 完成端到端实测验收，产出 `docs/verification/20261129-session-name-and-delivery-metadata.md`。
- 对应意图验收：`A04`（并逐项复核 `A01`–`A03`）。
- 完成条件：全部自动化门禁、前端生产构建与真实双运行时端到端实测通过，临时会话/进程/端口/目录零残留，验收报告完整归档。

## Scope and files / 范围与文件

- **交付文件**：新增 `docs/verification/20261129-session-name-and-delivery-metadata.md`。
- **范围**：只读核对代码与 diff、执行门禁与隔离演练；如发现实现偏差，记录复现步骤与证据回报仲裁会话安排返修复验。

## Inputs / 输入

- 直接前置：`T01`（`T01-20261129-snm-dev1-02`）、`T02`（`T02-20261129-snm-dev2-01`）、`T03`（`T03-20261129-snm-dev3-03`）全部 `accepted`；且架构已同步落地用户 `seq: 118` 要求的默认会话名称长度 `50`（独立常量 `DEFAULT_SESSION_NAME_MAX_LENGTH = 50`，成员名称截断维持 `60`）并全量通过前后端门禁。
- 核心核查要点：
  - `config/config.yaml` 已删除，全仓统一使用 `config/conflua.yaml`（含 `antigravity:` 与 `session.name_max_length: 50`），`Dockerfile`/`Dockerfile.cn` 显式设置了 `CONFLUA_STATIC__DIRECTORY=./static`；
  - `MemberEditDialog.vue` 已按用户 `seq: 108` 去掉会话名称下方的说明行与会话 ID 文本，只读态通过 `AppTooltip` 展示“当前智能体不支持修改会话名称”；
  - MCP 维持 45 个工具（仅扩展 `member_update(..., session_name=...)`，无独立 `session_rename` 工具），CLI 新增 `conflua session rename <SESSION_ID> --name <NAME>`，`plugins/conflua/skills/conflua/SKILL.md` 已同步更新。

## Technical decisions / 局部技术设计

- 隔离端到端演练必须在临时目录、临时 SQLite 库与随机本地端口拉起独立 Conflua 服务（挂载 `web/dist`），绝不干扰当前运行中的开发服务器与用户正式数据库/偏好；所有临时会话与目录在 `finally` 块中彻底清理并核实零残留。

## Implementation outline / 实施安排

用户在 `seq: 126` 将会话名、成员名展示与投递引用统一为默认 `40` 字符，三处共享配置。`seq: 133` 取消后续集成测试和浏览器实测。以下保留原分配清单，实际证据见交付记录。

1. 核对 `T01`–`T03` 全部交付、冗余 `config/config.yaml` 已删除且全仓统一使用 `config/conflua.yaml`（无残留 `config/config.yaml` 引用）、`git diff --check`。
2. 运行后端全量门禁：
   - `uv run --locked --no-sync mypy src tests migrations`
   - `uv run --locked --no-sync ruff check .`
   - `uv run --locked --no-sync ruff format --check .`
   - `uv run --locked --no-sync pytest`
   - `uv run --locked --no-sync pytest tests/integration -m integration`
3. 运行前端全量门禁与生产构建：
   - `cd web && pnpm run typecheck && pnpm run lint && pnpm run format && pnpm run test && pnpm run build`
4. 隔离真实双运行时与浏览器端到端实测：
   - **配置单一源与长度配置**：验证 `GET /api/app` 返回 `sessionNameMaxLength: 50` 且可通过 `CONFLUA_SESSION__NAME_MAX_LENGTH` 覆盖生效（成员名称截断保持 `60` 字符）；
   - **Codex 成员会话改名**：通过 Web 编辑成员弹窗、MCP `member_update(..., session_name=...)` 与 CLI `conflua session rename` 验证可成功修改真实 Codex 会话名称并即时回显；未修改会话名时不触发多余改名；超长名称被前后端拦截；
   - **Antigravity 成员只读态**：Web 编辑成员弹窗中会话名称控件呈只读且不可编辑；通过接口尝试改名返回 `session_rename_unsupported`；
   - **成员名禁空白与底部单行元数据**：验证创建/编辑含空格成员名被前后端拦截；发普通消息与引用消息给真实 Codex/Antigravity，核实实际投递文本为 `<正文>\n\nchannelId:... messageSeq:... sender:<截断名>（<id>） recipient:<截断名>（<id>）[ referMessageSeq:...]`，且终端抽屉首行 `› ` 直接显示业务正文；
   - **Skill / MCP / CLI 一致性**：核对 `plugins/conflua/skills/conflua/SKILL.md` 与实际 MCP/CLI 工具参数完全一致。
5. 编写 `docs/verification/20261129-session-name-and-delivery-metadata.md` 并回报验收结论。

## Checks and risks / 检查与风险

- 全部自动化门禁见实施安排第 2、3 步；所有演练临时会话、进程、端口与目录必须在 `finally` 中彻底回收确认。

## Handoff basis / 交接依据

- 协议入口：`C:/Users/leon/.gemini/config/plugins/specflow/skills/specflow/SKILL.md` 与 `references/task-coordination.md`。
- 分配与授权：总计划 `D:/SourceCodes/mywork/conflua/docs/plan/20261129-session-name-and-delivery-metadata.md`（方案修订 `2`，Accepted）；分配编号 `T04-20261129-snm-qa-01`；执行者 `测试（0SCG764P400V8）`；授权来源：频道 `0SCED2HR4037M` `seq: 94`、`seq: 98`、`seq: 108`、`seq: 118` 用户授权与确认；阶段范围：只读核对全仓代码与 diff、执行全量门禁与隔离双运行时实测、产出验收报告 `docs/verification/20261129-session-name-and-delivery-metadata.md`；**严禁修改任何产品代码或 `.env.dev`，严禁干扰运行中的开发服务器与正式数据库/偏好，严禁 `git commit`/`git push`**。
- 工作区与基线：`D:/SourceCodes/mywork/conflua`，基线提交 `913bc58` + 已全部 `accepted` 的 `T01`/`T02`/`T03` 及 `seq: 118` 默认会话名上限 `50` 调整。
- 可写回报位置：新增 `D:/SourceCodes/mywork/conflua/docs/verification/20261129-session-name-and-delivery-metadata.md`，并更新本文 `T04-integration-and-verification.md` 的 `Reception and progress` 与 `Delivery and review` 章节（更新顶部最后修改时间）。
- 回报渠道：通过 Conflua `message_publish` 在频道 `0SCED2HR4037M` `@架构（0SCED688400KC）` 回报接收与验收结论。

## Reception and progress / 接收与进展

- 接收：测试（`0SCG764P400V8`）依据频道 `0SCED2HR4037M` `seq: 123` 接收 `T04-20261129-snm-qa-01`。已核对修订 `2`、基线 `913bc58` 和总计划中 `T01`–`T03` 的 `accepted` 记录。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 21:56:31 | `T04-20261129-snm-qa-01` / 测试 | 接收全仓门禁、契约核查和隔离双运行时演练。 | 总计划执行登记；频道 `seq: 123` |
| 2026-11-29 22:17:31 | `T04-20261129-snm-qa-01` / 测试 | 依据 `seq: 126` 核对默认 `40` 的工作区并更正投递截断判断。依据 `seq: 133` 收口静态审查、单测和构建，归档已有运行时观测和清理结果。 | [验收报告](../../verification/20261129-session-name-and-delivery-metadata.md) |

## Delivery and review / 交付与审查

- 交付见 [验收报告](../../verification/20261129-session-name-and-delivery-metadata.md)，待架构审查。
- QA 写入验收报告与本任务记录。`seq: 126` 的默认 `40` 配置和 `seq: 133` 的缩减范围适用于本次收口。
- 核对 `T01`–`T03` 交付与 CLI / MCP / Skill 契约。配置、后端投递引用和成员树悬浮卡片已接入默认 `40`。通用成员名称展示依赖布局省略，交架构仲裁覆盖范围。
- 版本为基线 `913bc58` 上的默认 `40` 工作区，后端跟踪 diff 指纹 `502e412cceaa325ea94c0c5062b7762d857837ca`、前端跟踪 diff 指纹 `ce2bbef537cfedcf4842e802de9b2cb62be7278d`。
- 最新静态门禁、741 项后端单测、340 项前端测试、Skill 校验、前端生产构建和 `git diff --check` 通过。原授权下较早快照曾执行 15 项集成测试，均通过。
- 隔离演练的已观测结果及 MCP、Codex 投递和 Chromium 未覆盖原因见报告。临时会话、进程、端口和目录已回收。
