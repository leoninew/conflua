# Intent / 意图：external-session-inbox-delivery

最后修改时间: 2026-12-30 22:48:30

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

### 背景与问题
在多 Agent 协作中，常见一类高频场景：**用户直接在外部终端 / IDE 中与一个交互式主责 Agent（如 Antigravity CLI、Claude Code、Codex TUI 或 Grok Build）对话，由该外部会话以普通成员身份加入 Conflua 频道，拉起并统筹多个 Conflua 托管子 Agent（Worker）并行执行任务。**

当前 Conflua 将全部 `kind="agent"` 成员统一视为 **Conflua 托管进程（Managed / Push）**，导致该场景存在三个结构性问题：
1. **双进程碰撞风险**：外部终端里正在运行的会话并不在 Conflua 托管子进程池中，因此 Conflua 将其标记为 `offline`。一旦任意 Worker 完工后按正常协作语义 `@主责`，`DeliveryRunner` 会触发对应适配器（`AcpRuntimeAdapter` / `ClaudeRuntimeAdapter` / `CodexAdapter`）另起第二个子进程去 `session/resume` 同一个会话 ID，直接与外部交互终端抢占同一份会话状态与本地文件锁，导致上下文分叉、状态损坏或消息丢失。
2. **被迫借道 `@用户` 破坏协作语义**：为规避碰撞，主责只能靠 Prompt 约定要求所有 Worker 完工后「定向 `@用户`，不要 `@主责`」。这会把面向主责的中间过程汇报全刷给人类成员，制造无效未读红点与桌面通知，也极其脆弱——只要任一 Worker 习惯性回复发送者即立刻撞车。
3. **主责缺少事件驱动唤醒**：由于 Worker 不能 `@主责`，外部主责无法被事件驱动通知，只能靠人工定时轮询 `task list` / `message list` 查看进度，既浪费轮次又增加收口延迟。

### 目标
将 **「成员身份（Identity）」「进程所有权（Hosting Ownership）」「投递方式（Delivery Mode）」** 解耦：
1. 外部终端 / IDE 中的 Agent 能够以真实成员身份加入频道，Worker 按正常语义 `@主责` 汇报进度，无需再借道 `@用户`。
2. Conflua 明确识别/声明 **外部非托管会话（`external` / `pull`）**，对其投递只落库收件箱并推送频道事件流，**严禁自动 `spawn` 或 `session/resume` 第二个进程**。
3. 为外部会话提供统一的收件箱拉取与长连接阻塞等待能力（如 `conflua inbox wait` / `pull` / `ack`），使支持后台异步命令唤醒的宿主能够实现**零轮询、事件驱动自动唤醒**；对原生具备共享本地服务协议的运行时（如 Codex 共享 daemon）优先走同源共享投递。

## Four-runtime applicability assessment / 多端 Agent 适用性评估

基于当前仓库运行时实现（`crates/conflua-runtimes/src/{codex,acp,claude}/`、`crates/conflua-cli/src/mcp/`），对 **Antigravity、Grok Build、Claude Code、Codex** 四端逐项评估如下：

| 评估维度 | Antigravity (`agy`) | Claude Code (`claude`) | Codex (`codex`) | Grok Build (`grok`) |
| --- | --- | --- | --- | --- |
| **外部终端运行时，Conflua 盲推（`spawn + resume`）是否撞车** | **必撞车**：`AcpRuntimeAdapter` 会另起独立 `agy --acp` 进程并发写同一 conversation | **必撞车**：`ClaudeRuntimeAdapter` 会另起 `claude --input-format stream-json --resume` 进程并发追加写 `~/.claude/projects/.../<sid>.jsonl` | **视模式而定**：Python 共享 daemon WS 模式且外部 TUI 同连该 daemon 时**不撞车**；但独立 `codex` 实例或当前 Rust 独立 `stdio://` 子进程模式下**仍会撞车/失同步** | **必撞车**：`AcpRuntimeAdapter` 会另起独立 `grok --acp` 进程，且 Grok 单会话串行（`allow_busy_prompt = false`）更易锁死/冲突 |
| **外部终端能否自动识别自身 `session_id`** | **开箱即用**：MCP `_meta.conversationId` 与环境变量 `ANTIGRAVITY_CONVERSATION_ID` 自动透传 | **需轻量补齐**：外部终端默认不导出 `CONFLUA_SESSION_ID`，但可通过 Conflua 插件的 `SessionStart` Hook 将 `session_id` 写入 `CLAUDE_ENV_FILE`（映射为 `CONFLUA_SESSION_ID`）实现自动发现 | **MCP 原生支持**：MCP `_meta.threadId` 自动携带；Shell 命令侧依赖 `CODEX_THREAD_ID` / `CONFLUA_SESSION_ID`（需验证外部 TUI 是否默认注入） | **受限**：外部交互式 `grok` CLI 默认不自动注入 `CONFLUA_SESSION_ID` / `_meta.sessionId`，需启动包装注入或由调用方显式指定 |
| **外部终端是否支持「后台阻塞命令结束自动唤醒」（`conflua inbox wait`）** | **极佳（原生支持）**：`run_command` 后台任务退出时通过 `<SYSTEM_MESSAGE>` 自动唤醒新一轮，零轮询、不打断当前对话 | **极佳（原生支持）**：`Bash` 支持 `run_in_background: true`，后台命令退出后自动唤醒 Claude（且可结合 Hook 联动） | **中等（偏向共享 daemon）**：外部 CLI 工具调用默认同步等待输出（部分版本支持后台会话轮询）；但 Codex 原生更适合通过共享 daemon 排队投递 | **较弱（偏同步等待）**：外部 CLI 工具调用以同步阻塞为主且有命令超时上限，缺乏原生后台任务完成自动唤醒，需短超时长轮询或人工拉取 |
| **是否存在原生“共享本地服务注入”协议** | 存在本地 Conversations HTTP API，但并发注入易打断用户当前交互轮次，不如 `inbox wait` 柔和可控 | 无公开共享 daemon 注入协议 | **有（原生最优）**：`codex app-server daemon` WS 支持 `thread/queue/add`，可在不打断当前轮次的前提下排队投递 | 无公开共享 daemon 注入协议 |
| **综合适用结论** | **完全适用（首选模式）**：`external/pull` + 后台 `conflua inbox wait` | **完全适用（需补 Hook）**：`external/pull` + `SessionStart` 导出 `CONFLUA_SESSION_ID` + 后台 `conflua inbox wait` | **分层适用**：共享 daemon 连接时走原生 `push`（Rust 需补齐共享 daemon 客户端）；独立实例或 stdio 模式走 `external/pull` 防碰撞兜底 | **仅防碰撞层完全适用，自动唤醒层适用度弱**：`external/pull` 可杜绝撞车并支持 `inbox pull` 手动/短轮询查收；但作为“外部终端异步主责”体验不如 Agy/Claude，建议 Grok 优先仍以 `managed` Worker 形态运行 |

### 评估核心结论
1. **防碰撞层（`external` / `pull` 投递保护）对全部 4 端 100% 适用且必须统一实现**：无论外部终端跑的是 Antigravity、Claude、Codex 还是 Grok，只要声明或识别为非 Conflua 托管会话，就绝不能触发二次 `spawn + resume`。
2. **唤醒层按宿主能力分层适配，共享同一套服务端收件箱契约**：
   - **第一梯队（原生异步后台唤醒）**：Antigravity、Claude Code（补齐 `SessionStart` Hook 导出 `CONFLUA_SESSION_ID`）直接通过后台 `conflua inbox wait` 实现事件驱动零轮询唤醒。
   - **第一梯队（原生共享 daemon）**：Codex 在共享 daemon WS 模式下走原生队列投递；非共享/独立实例自动降级为 `external/pull` 防碰撞。
   - **受限兼容**：Grok 受益于防碰撞保护与手动/短超时 `conflua inbox pull/wait`，但外部终端主责自动化体验受限于其 CLI 自身缺乏会话环境变量注入与异步后台任务唤醒机制。

## Scope / 范围

### 本轮纳入范围（供后续 Plan 细化）
1. **成员/会话投递模式建模（服务端 + 存储 + HTTP/MCP/CLI 契约）**：
   - 为频道成员绑定引入显式投递/托管模式（如 `deliveryMode: "push" | "pull"` 或 `hostingMode: "managed" | "external"`，默认保持现有 `managed` / `push` 完全向后兼容）。
   - 支持在 `member_add(kind="existing")`、`member_bind` 或专门的附着/切换接口中声明外部非托管模式；对 `external` 成员，前端/接口状态展示明确区分于“异常离线”（例如展示「外部会话 / 待拉取」）。
2. **`DeliveryRunner` 防碰撞守卫与收件箱状态**：
   - 当消息 `@` 了 `external` / `pull` 成员时，落库投递记录为待拉取态（或跳过后台 `DeliveryRunner` 自动拉起子进程），**绝不调用任何 runtime adapter 的 `spawn` / `session/resume` / `deliver`**，同时正常发出 `message` / `delivery` 频道事件。
   - 明确收件箱确认语义（`pull` / `ack` 后投递状态流转及与现有 `queue_list`、`message_get` 的边界）。
3. **统一收件箱接口与 CLI/MCP 能力（`conflua inbox`）**：
   - 服务端提供按成员/会话维度拉取未读/未确认投递的 API（并复用既有 `WS /api/channel/{id}/event/stream` 或独立等待端点）。
   - CLI 提供 `conflua inbox pull`、`conflua inbox wait [--channel-id CH] [--timeout N] [--watch-tasks]`、`conflua inbox ack`，支持单次触发即退出（适配 Antigravity / Claude Code 后台任务唤醒模型）与 JSON 输出。
4. **跨端身份与协作配套**：
   - 为 Claude Code 插件补充 `SessionStart` Hook 方案，将当前会话 ID 导出至 `CONFLUA_SESSION_ID`，打通外部终端自动身份识别。
   - 在 `lead` / `conflua` Skill 文档中更新外部主责协作范式：用 `external/pull` + 后台 `conflua inbox wait` 替代“借道 `@用户` + 定时器轮询”。
   - 明确 Codex 共享 daemon WS 在 Rust 侧的演进衔接（独立子任务或后续计划，不阻塞 `external/pull` 主体落地）。

### 明确不纳入范围
- 不改变既有 `managed`（`member_add(kind="new")`）托管 Worker 的自动 `spawn/resume/deliver` 主链路与队列语义。
- 不依赖修改第三方闭源 CLI（Antigravity / Grok / Claude / Codex）内部源码；仅基于各 CLI 已公开的 MCP、Hook、环境变量或共享 daemon 协议对接。
- 暂不引入强入侵式的 Antigravity 本地 HTTP 强行插话注入（避免打断用户与外部终端的实时交互）。
- 本阶段（Intent）仅产出并评审意图与四端适用性评估，**尚未进入实现与改码**；Python 参照端与 Rust 实现端的契约同步策略将在 Plan 阶段明确（先确认是否同步改 Python + Rust 或仅作为 Pure-Rust 演进特性）。

## Acceptance criteria / 验收标准

- **A01（防双进程碰撞红线）**：当任意运行时（Antigravity / Claude / Codex / Grok）的外部会话以 `external` / `pull` 模式加入频道并被其他成员 `@` 时，消息正常落库且生成收件记录，但 Conflua 服务端**零次调用**对应 runtime 的 `spawn` / `session/resume` / `deliver`，不会启动重复子进程。
- **A02（正常语义回报不刷屏用户）**：在外部主责 + 多 Worker 协作场景中，Worker 完工后直接 `@主责` 回报，人类成员 `用户` 不再作为代理接收人被无故 `@`，同时人类仍可在频道时间线完整查看协作消息。
- **A03（事件驱动自动唤醒）**：外部会话调用 `conflua inbox wait --channel-id <CH>` 在后台挂起时，一旦有新消息 `@该成员`（或可选订阅的任务终态变更），命令在秒级内退出并输出结构化待处理条目（JSON），在 Antigravity 与 Claude Code 外部终端中均能实测触发自动唤醒且无需定时轮询。
- **A04（幂等拉取与确认）**：`conflua inbox pull` / `ack` 支持断线重连与幂等确认，避免同一条回报被重复消费或因等待超时丢失未读回报；已归档频道与未加入频道（`X-Conflua-Session-Id` 越权）仍严格执行既有权限与只读守卫。
- **A05（向后兼容既有托管模式）**：所有未显式声明 `external` 的既有成员与 `member_add(kind="new")` 托管成员保持 100% 原有 `push` 投递、队列、终端流与在线态行为，既有契约测试与单测零回归。
- **A06（Claude 身份自动识别）**：在外部终端启动 Claude Code（启用 Conflua 插件）时，无需手工复制粘贴 `session_id` 即可识别自身成员身份并完成 `inbox pull/wait` 与 `message_publish`。
- **A07（四端边界透明可观测）**：Web UI 与 `member_tree` / `session` 接口清晰区分 `managed` 与 `external` 成员状态，并在文档/CLI 帮助中明确四端（Agy / Claude / Codex / Grok）的推荐模式与已知能力边界。

## Workload and decomposition / 工作量与拆分

本需求跨 **领域/存储模型、HTTP/WS 契约、后台投递调度器、CLI/MCP 与前端展示、插件 Hook / Skill 规范**，预计属中等跨模块变更，建议在 Plan 阶段拆分为 4 个低耦合子任务并行/流水推进：

1. **T01（领域、存储与投递调度防碰撞）**：新增成员/绑定托管模式字段与迁移、收件箱状态与 `DeliveryRunner` 跳过逻辑、收件箱查询/确认存储原语。
2. **T02（HTTP API、事件流与 CLI `conflua inbox`）**：新增收件箱拉取/确认接口（及可选 `wait` 过滤）、CLI `inbox pull/wait/ack` 与 MCP 工具/参数对齐、双端契约测试。
3. **T03（Web UI 状态展示与加入交互）**：连接/成员面板支持展示 `external` 外部会话态（区别于异常离线）、在「添加已有会话」中允许显式以“外部会话（不托管进程）”方式接入。
4. **T04（多端配套：Claude Hook、Skill 范式与 Codex 衔接说明）**：补齐 Claude `SessionStart` 环境变量 Hook、更新 `conflua` / `lead` Skill 协作指令、沉淀四端实测验收记录。

## Questions and decisions / 未决问题与决定

以下 3 项关键口径已于 2026-12-30 22:47 获用户全部确认：

1. **Q1 — 代码落点与双端演进策略**：**已采用选项 A（仅在 Rust 分支修改）**
   - 仅在 `conflua/pure-rust` 分支（Rust 服务端/CLI/MCP、Web 前端、插件 Hook 与 Skill）设计与实现，不再往已冻结的 Python `develop` 端回灌新 Schema 迁移。
   - 注：Rust 迁移版本推进后，仅 Rust 端测试校验新版本，且保持对旧版 `0005` 数据库的平滑正向升级。
2. **Q2 — `external` 模式判定方式**：**已采用选项 A（显式声明 + 运行时防呆）**
   - 在 `member_add(kind="existing")`、`member_bind`、`member_update`（及 CLI `--hosting-mode external`）支持显式声明 `hostingMode: "managed" | "external"`（默认 `"managed"` 保持向后兼容）。
   - 同时引入进程内 `ExternalSessionTracker`：当某 `session_id` 近期主动调用过 Conflua API/MCP（携带 `X-Conflua-Session-Id`）且不在托管池中时，`DeliveryRunner` 与 `member_resume` 执行防呆拦截，绝不盲目 `spawn/resume` 撞车。
3. **Q3 — `inbox wait` 唤醒触发源**：**已采用选项 A（消息 + 可选任务终态）**
   - `conflua inbox wait` 默认监听 `@自己` 的未确认收件箱消息，同时提供 `--watch-tasks`（及可选 `--task-id` 过滤），监听名下或指定任务进入终态（`done` / `blocked`）触发一次唤醒。

## Risks and review / 风险与审查记录

- **风险 1（外部会话退出后的“僵尸 `external` 成员”）**：若外部终端被用户直接关闭，成员仍标记为 `external` 时，其他成员 `@` 它的消息会一直留在收件箱无人消费。缓解：支持用户在 UI / CLI 一键切换回 `managed`（触发接管恢复）或移除成员，并记录最近活跃心跳时间（`lastSeenAt`）供前端提示“外部会话长时间未活跃”。
- **风险 2（后台 `inbox wait` 断线重连与竞态漏消息）**：如果 Worker 在主责刚退出上一轮、尚未挂起下一轮 `inbox wait` 的空窗期发来消息，纯实时 WS 会漏收。缓解：`inbox wait` 必须采用 **“先拉未确认存量收件箱，有则立刻返回；无则从已知 `eventId` 游标订阅 WS”** 的两段式算法，保证零漏消息。
- **风险 3（Grok 与 Codex 独立实例的体验落差）**：Grok 外部 CLI 缺乏自动会话 ID 注入与异步后台唤醒，Codex 独立实例缺乏后台任务唤醒；需在文档与 UI 中明确标注四端能力矩阵，避免用户误以为 Grok 外部终端也能像 Antigravity / Claude 那样全自动唤醒。
- **风险 4（Codex 共享 daemon 与 `external` 模式语义边界）**：Python 版 Codex 已支持共享 daemon 同源投递，未来 Rust 版补齐 Codex 共享 daemon WS 后，连入同一 daemon 的外部 `codex` TUI 无需切 `pull` 即可直接 `push` 排队；方案设计需确保 `hostingMode` 可按实际连接能力平滑切换。
- **审查与授权记录**：
  - 2026-12-30 22:44：用户在终端会话发起 `/conflua:flow` 记录本任务并评估对 Grok、Claude、Codex、Antigravity 的适用性，生成 Intent 初稿。
  - 2026-12-30 22:47：用户确认 Q1（仅在 Rust 分支修改）、Q2（显式声明 + 运行时防呆）、Q3（消息 + 可选 `--watch-tasks` 终态唤醒），Intent 状态更新为 `Accepted`，进入 **Plan** 阶段（对应总计划 `docs/plan/20261230-external-session-inbox-delivery.md`）。
