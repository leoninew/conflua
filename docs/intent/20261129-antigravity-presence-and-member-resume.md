# Intent / 意图：Antigravity 离线状态诚实化与成员会话恢复能力
最后修改时间: 2026-11-29 15:18:00

## Review status / 审查状态

Accepted（依据 2026-11-29 频道 `seq: 201`、`seq: 203`、`seq: 206`/`207` 及 `seq: 209` 用户拍板：合并为单个实现任务推进，未托管 Antigravity 使用 `offline`「离线」，仅针对单个成员提供恢复，在成员行 hover 时提供操作入口）。

## Background and goals / 背景与目标

### 背景与已核验事实

1. **现场复盘（2026-11-29 频道 `seq: 194` / `seq: 195`）**：
   - `14:36:29`（`06:36:29 UTC`）：`seq: 192` 投递给 `开发2`（Antigravity 会话 `c6e2073b-9598-433c-b4af-666a944d09a3`），`14:36:30` 成员列表正常切为 `busy`（忙碌）。
   - `14:39:23 – 14:39:29`：Conflua 开发服务器停止，托管 `开发2` 的 `agy acp --stdio` 子进程随之退出，导致该轮任务中断（`transcript` `step=952` `ERROR`）。
   - `14:43:10`：用户在外部 `agy` 终端手动恢复 `c6e2073b...` 继续开发（`transcript` `step=956`）。
   - `14:50:21`：Conflua 重新启动，新进程 `AcpRuntimeAdapter._workers` 为空；`14:50:27 – 14:51:33` 期间 `开发2` 仍在外部 `agy` 进程中执行任务，但 Conflua 成员列表将其显示为「空闲」（`available`）。
2. **本机 `agy acp --stdio` 实测证据（2026-11-29）**：
   - `session/list` 返回字段仅为 `{sessionId, cwd, title, updatedAt}`，**不含任何运行态（`runState`）字段**。
   - 实测在独立 `agy acp --stdio` 进程上对另一会话调用 `session/resume`，响应仅含 `{sessionId, models, modes, configOptions, _meta}`，且**不会**收到另一 `agy` 进程正在执行轮次的 `session/update` 通知。
   - `agy --help` 无公开会话运行态查询子命令；依据既有约束（`docs/intent/20261128-antigravity-cli-integration.md`），Conflua 不探测非公开内部 daemon 接口，也不用 `updatedAt` 做不可靠启发式猜测。
3. **现有代码根因定位**：
   - `src/conflua/infrastructure/acp/session.py:107-118`：`ManagedAcpSession` 仅凭当前进程内存 `self._pending_prompts` 判断 `"active"`/`"idle"`；且 `submit_prompt` 仅在 `became_idle` 时回调 `_on_activity_change`，未在 `became_active` 时对称触发。
   - `src/conflua/infrastructure/acp/adapter.py:247, 278, 411`：当 Antigravity 会话存在于 `session/list` 但不在当前进程 `self._workers` 中时，`list_sessions` / `find_session` / `inspect_sessions` 一律硬编码返回 `status="idle"`，映射为 `presence="available"`（「空闲」），造成服务重启后或外部终端运行时的**假空闲**误导。
   - `seq: 203` / `seq: 204` / `seq: 209` 闭环需求：当服务重启导致未托管 Antigravity 成员展示为 `offline`（「离线」）或 Codex 会话未加载展示为 `unknown`（「未知」）时，需要为单个成员提供显式**「恢复」操作**（成员行 hover 展示），按原会话信息将智能体重新拉起，无需先发试探消息。

### 核心目标

1. **消除 Antigravity 假空闲（使用 `offline` 离线语义）**：
   - 当 Antigravity 会话存在于 `session/list` 但当前 Conflua 进程尚未持有活跃 `ManagedAcpSession` worker 时，不再硬编码 `status="idle"`，而是返回 `status="offline"` → 映射为 `presence="offline"`（前端展示「离线」），活动文案明确说明未建立托管连接、可恢复或发消息自动接管。
   - 补齐 `ManagedAcpSession.submit_prompt` 在 `became_active`（空闲→忙碌）时的 `_on_activity_change` 对称回调。
2. **不破坏既有绑定与懒接管流程**：
   - `SessionStatus` 扩展 `offline` 属于 `usable=True`（磁盘会话存在且未归档），因此「添加成员 → 绑定已有 Antigravity 会话」仍可列出并绑定历史会话（候选状态展示为「离线」而非「空闲」）；
   - 已绑定成员处于 `offline` 状态时，仍可直接 `@` 投递消息（投递时自动 `_ensure_worker` 拉起托管连接并立刻切为 `busy`），且不会因页面自动拉取模型列表而静默拉起 worker（模型选择器维持仅对 `available` / `busy` 生效，恢复后立即就绪）。
3. **提供双运行时单成员显式「恢复会话」能力**：
   - 后端在 `SessionDriver` / `AgentRuntimeAdapter`、`RuntimeRouter`、`MemberService`、HTTP（`POST /api/channel/{channel_id}/member/{member_id}/resume`）、Client、CLI 与 MCP 对齐新增单成员会话恢复能力：
     - Antigravity：先核验会话在 `session/list` 中存在（绝不静默新建或复活不存在的 ID），再经 `_open_worker` 调用 ACP `session/resume` 拉起托管 worker；若 worker 已存活则幂等直接返回不打断运行中轮次；
     - Codex：检查线程状态，若已归档/异常/不存在则明确拒绝（绝不新建替代会话）；若已加载则补齐订阅并幂等返回；若未加载则调用 `thread/resume(excludeTurns=True)` 重新加载并订阅；
     - 落库时同步更新该会话在所有活跃频道绑定的 `presence`、`activity` 与 `model` 快照并推送事件。
   - 前端仅针对单个成员提供恢复能力，在左侧成员列表（`MemberPanel`）行 **hover / focus-within** 操作区对绑定了会话且状态为 `offline` 或 `unknown` 的成员展示「恢复」入口（与「删除」并列），恢复中防重入、失败弹 Toast 错误提示、成功后实时刷新频道元数据使成员切回在线状态。

## Non-goals / 非目标

- 不提供频道级批量恢复按钮（用户明确要求只针对单个成员恢复）。
- 不探测 Antigravity 非公开内部 Language Server 端口或读取私有内部文件，不用 `updatedAt` 启发式猜测忙碌状态。
- 不实现跨进程观测或接管用户外部手动打开的 `agy` 终端中正在执行的轮次（受 `agy acp` 公开协议边界限制）。
- 不在 Conflua 启动时自动批量拉起全部历史频道的所有闲置 Antigravity worker。
- 不修改 SQLite 数据库 Schema（复用现有 `presence IN ('available', 'busy', 'offline', 'unknown')`）。
- 不改动 `uvicorn --reload` 开发服务器热重载策略。
- 不触碰其他频道未跟踪的 `docs/*/20261129-member-session-terminal*` 文档。

## Scenarios / 场景

1. **Conflua 重启后查看成员列表**：重启后首次巡检，尚未建立托管 worker 的 Antigravity 成员显示为「离线」（`offline`），而非假「空闲」；活动说明提示当前未建立托管连接，可恢复或发消息自动接管。
2. **hover 点击单成员「恢复」**：鼠标悬浮（或键盘聚焦）到 `offline`（Antigravity）或 `unknown`（Codex 未加载）且已绑定会话的成员行，操作区展示「恢复」与「删除」；点击「恢复」后防重入禁用并调用恢复接口，拉起成功弹出成功提示，成员状态立即刷新为「空闲」（或 Codex 在跑时为「忙碌」）并同步模型快照。
3. **直接 `@` 离线 Antigravity 成员**：用户不点恢复、直接 `@开发2` 发消息，投递层自动 `_ensure_worker` 拉起托管连接并发送 `session/prompt`，成员立即转为「忙碌」直至轮次完成再回落「空闲」。
4. **恢复已归档或已失效会话**：底层会话不存在或 Codex 线程已归档时，点击恢复返回明确冲突/不存在错误提示，不静默新建空会话替换原绑定。
5. **幂等恢复在线/忙碌成员**：通过 API/CLI/MCP 对已经在线或正在忙碌的成员调用恢复，安全幂等返回当前成员与元数据，不中断运行中的轮次。
6. **绑定已有 Antigravity 会话**：在「添加成员 → 绑定已有会话」选择 Antigravity 运行时，历史未托管会话仍列在可用候选列表中，状态标签显示「离线」，可正常绑定。
7. **未绑定会话的成员**：未绑定 `sessionId` 的 Agent 成员悬浮时只展示「删除」，不展示「恢复」；直接调用恢复接口返回冲突错误 `member_resume_unsupported`。

## Acceptance criteria / 验收标准

- A01：**Antigravity `offline` 离线态与活跃回调对称性**：`SessionStatus` 扩展 `offline`（`usable=True`、`presence="offline"`）；当 Antigravity 会话在 `session/list` 中存在但不在当前进程 `_workers` 时，`list_sessions` / `find_session` / `inspect` / `inspect_sessions` 返回 `status="offline"` 与清晰活动说明，不再硬编码 `idle`；`ManagedAcpSession.submit_prompt` 在 `became_active` 与 `became_idle` 时均对称触发 `_on_activity_change`。
- A02：**绑定、投递与懒加载边界无回退**：添加成员「绑定已有 Antigravity 会话」继续可用且候选状态显示「离线」；处于 `offline` 的已绑定 Antigravity 成员支持直接 `@` 投递自动拉起并切为 `busy`，且打开频道不会因前端自动拉模型而静默拉起离线 worker。
- A03：**双运行时单成员恢复（后端与接口对齐）**：`AgentRuntimeAdapter` / `SessionDriver` / `RuntimeRouter` 新增 `resume_session(session_id, *, cwd=None)`；`MemberService.resume()` 严守短事务与锁外 RPC 边界并同步更新该会话在所有活跃频道的观测快照；HTTP（`POST /api/channel/{channel_id}/member/{member_id}/resume`）、Client、CLI（`conflua member resume <member_id>`）与 MCP（`member_resume`）完整对齐；已在线/忙碌幂等不打断，已归档/不存在明确报错不新建替代会话。
- A04：**Web 单成员 hover 恢复交互与文案对齐**：仅针对单个成员提供恢复，在 `MemberPanel` 行 hover / focus-within 操作区为已绑定会话的 `offline` / `unknown` 成员提供「恢复」入口（与「删除」并列，主色调样式、恢复中禁用防重入、成功/失败 Toast 提示并刷新元数据）；未绑定会话成员不显示「恢复」；中英文 i18n 键完整对齐。
- A05：**全仓质量门禁与独立终验**：后端 `mypy` / `ruff check` / `ruff format --check` / `pytest`、前端 `typecheck` / `lint` / `format` / `vitest` 全绿，`git diff --check` 通过；覆盖双运行时恢复、Antigravity 离线态与前端 hover 恢复交互回归测试及 Chromium 页面复验。

## Workload and decomposition / 工作量与拆分

- **工作量与复杂度**：中等偏紧。无 SQLite Schema 变更，前后端契约与修改文件高度收敛。
- **拆分依据**：依据用户 `seq: 209`「合并为单个任务推进实现」与 `seq: 201`「分发任务、完成验收」，将全部前后端实现合并为单一实现子任务 **`T01`**（由同一执行者端到端闭环，避免契约漂移），并设独立验收子任务 **`T02`** 承担全仓回归与浏览器页面终验：
  - **T01（前后端统一实现：Antigravity 离线态与双运行时单成员恢复）**：覆盖 `A01`、`A02`、`A03`、`A04` 及对应前后端单测。初始依赖：无。
  - **T02（独立回归测试与页面终验）**：覆盖 `A05` 与整体验收证据，产出 `docs/verification/20261129-antigravity-presence-and-member-resume.md`。初始依赖：`T01`。

## Questions and decisions / 问题与决策

- **已确认决策（2026-11-29 `seq: 209`）**：
  1. **合并推进与任务粒度**：将 Antigravity 未托管态诚实化与成员会话恢复能力合并为单一功能，实现阶段合并为单个任务（`T01`）推进，随后独立验收（`T02`）。
  2. **未托管状态标识**：未建立托管连接的 Antigravity 会话使用 **`offline`（「离线」）**，复用现有 SQLite `CHECK` 约束与样式，不新增枚举、不改 Schema。
  3. **恢复范围与交互入口**：**只针对单个成员**进行恢复（不做频道级批量恢复），在成员列表行 **hover** 时提供「恢复」操作入口（同时兼容键盘 `:focus-within` 可访问性）。
  4. **热重载边界**：本次不改动 `uvicorn --reload` 开发服务器热重载机制。
- **未决问题**：无。

## Risks / assumptions / 风险 / 假设

- **协议边界（已实测）**：在 `agy acp` 公开协议提供 `runState` 前，若用户对已建立托管连接的 Antigravity 会话在外部 `agy` 终端并发发消息，Conflua 仍无法观测外部终端发起的轮次（与既有非目标一致）。
- **静默拉起防范**：`AcpRuntimeAdapter.model_catalog()` 内部调用 `_ensure_worker()`，因此前端 `isModelEligibleMember` 必须保持仅对 `available | busy` 生效，避免页面加载时把 `offline` 成员静默拉起；点击「恢复」或发送消息后切回 `available`/`busy`，模型选择器随即就绪。
- **跨频道共享会话同步**：同一 `session_id` 若绑定在多个活跃频道，恢复一次后 `MemberService.resume()` 需同步刷新所有活跃绑定的观测状态与事件，避免 A 频道已恢复在线、B 频道仍滞留离线。

## User review notes / 用户审查记录

- 2026-11-29（`seq: 194`/`195`/`201`/`203`）：用户要求排查 `开发2` 假空闲并按 SpecFlow 推进意图、计划、任务派发与验收，同时提出服务重启后为空闲/未知会话增加恢复能力。
- 2026-11-29（`seq: 208` → `seq: 209`）：架构汇报现场 transcript 核查与 `agy acp` 跨进程实测结果，提交意图草案并确认边界；用户明确拍板「合并为单个任务推进实现，使用 offline 离线，只针对成员进行恢复，hover 时提供操作入口」。意图正式标记 `Accepted`，进入 Plan 与任务分发。
