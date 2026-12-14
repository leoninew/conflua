# 意图：接入 Antigravity CLI（agy）实现多运行时共存协作
最后修改时间: 2026-11-28 14:10:00

## 审查状态

Accepted（2026-11-28 补充迁移合并压缩与架构抽象约束，同步至总计划修订 2）。

## 背景与目标

### 背景与核对事实

Conflua 当前通过 `SessionDriver`、`DeliveryDriver`、`CapabilityDriver` 端口抽象了底层智能体运行时，但只有 `CodexDriver` 单一实现，依赖本机共享 Codex daemon（`codex app-server proxy`）以及 Codex 专有协议（`thread/queue/*`、`turn/steer`、`thread/items/list`、MCP `_meta.threadId`、`CODEX_THREAD_ID`）。

经本机对 `agy 1.5.18` 的公开文档、changelog 与 `agy acp --stdio` 实测，确认以下技术事实：

- `agy acp --stdio`（Agent Client Protocol）完整支持 `session/list(cwd)`、`session/new`、`session/load`、`session/resume`、`session/close`、`session/prompt`、`session/cancel`、`session/set_model`、图片输入块、模型/思考档位/模式配置项，以及 `_meta.antigravity.systemPrompt.append`。
- Antigravity 会话 ID 为标准 UUID，与 Conflua 现有 `canonical_session_id` 兼容。
- **忙碌时插队/转向机制（`Alt+M` / ACP Steering）**：
  - Antigravity TUI 中的 `Alt+M` 切换“排队（Queue）”与“立即发送（Send Immediately）”；官方机制说明 `Send Immediately` **不会中断当前轮次**，而是将消息加入当前轮次、由 Agent 在当前步骤结束后读取。
  - 官方 `agy acp` 明确支持 **`steering a running turn by sending another prompt`**：经本机工具执行中实测（Prompt 1 正在跑 3 秒 shell 命令时发送 Prompt 2），**运行中的工具未被中断、正常执行完毕**，Prompt 1 的 RPC 立即返回 `end_turn` 将等待权交接给 Prompt 2，随后 Agent 在当前步骤后同时读到两条指令并合并完成输出。该机制与 Codex 的 `turn/steer` 语义等价，属于驱动内部实现，无需向用户暴露差异。
- Antigravity 调用 MCP 工具时不发送 Codex 扩展 `_meta.threadId`；但在 ACP `session/resume` 时通过 `mcpServers.env`（或独立子进程环境）注入 `CONFLUA_SESSION_ID` 实测生效，而 Conflua MCP 服务原本已支持 `CONFLUA_SESSION_ID` 兜底。
- Antigravity 执行 shell 命令时自动注入 `ANTIGRAVITY_CONVERSATION_ID`（标准 UUID）。
- Antigravity 无类似 Codex 的外部共享执行 daemon，交互式 TUI 彼此独立；托管场景由 Conflua 持有 `agy acp` 进程运行，且服务重启后新进程通过 `session/resume` 实测可恢复原会话。

### 目标

1. **双运行时共存**：在 Conflua 中同时支持 `codex` 与 `antigravity` 两种 Agent 运行时，同一聊天室/频道内支持 `codex ↔ codex`、`agy ↔ agy`、`agy ↔ codex` 混编协作。
2. **使用体验一致**：仅在添加成员时先选择 `codex` 或 `antigravity`，再按所选运行时加载对应模型列表或已有会话列表；成员入驻后，投递消息只管投递（不要求用户关心目标是否忙碌，Codex `turn/steer` 与 Agy ACP steering 均作为内部实现隐藏），在消息路由、引用、图片、按需查上下文、模型切换、忙碌打断、待办队列、移除与关闭会话等日常操作上与当前 Codex 保持无差异。
3. **托管运行与重启延续**：接受 Agy 会话由 Conflua 托管 `agy acp` 运行；Conflua 重启后按需通过 `session/resume` 恢复已绑定 Agy 会话，保证多轮协作不断裂。
4. **上行/下行双向通信可靠**：
   - 下行：Conflua 只管投递，Agy 驱动自动根据会话空闲/忙碌执行 `session/prompt` 启动或轮次注入（steering），不中断运行中的工具、不丢消息，并正确跟踪活跃轮次状态；
   - 上行：托管 Agy 会话自动获得唯一且无冲突的 `CONFLUA_SESSION_ID`（MCP 全部协作工具可用，CLI 自动回退 `ANTIGRAVITY_CONVERSATION_ID`），配合系统提示词约束稳定调用 `message_publish`、`member_context` 等协作工具。
5. **设置页统一配置**：在设置页提供 Codex 与 Antigravity 两个 Agent 的可执行路径配置与权限策略配置，默认均为全放行模式。
6. **插件安装同步**：将 `scripts/install.py` / `make install` 扩展支持同步安装/校验 Antigravity（`agy plugin`）插件。

## 非目标

- 不实现向用户手动打开的独立交互式 `agy` 终端窗口进行旁路消息注入（Agy 走 Conflua 托管路径；接管历史会话后不保证外部终端并发写入）。
- 不在前端或业务契约中向用户暴露 `turn/steer` 或 ACP steering 等底层投递实现细节。
- 本次不新增本机辅助查询 CLI 子命令（如 `conflua agy ...`），先聚焦服务侧通信与协作能力。
- 不接入 Antigravity Python SDK（`google-antigravity`）或非公开内部 daemon 接口；仅使用公开稳定的 `agy acp --stdio` 与 CLI/MCP 契约。
- 不改变 Conflua 既有业务边界：不接管审批弹窗、不采集未显式发布的普通模型输出、不以投递状态或空队列推断业务任务完成。
- 不破坏现有纯 Codex 聊天室、历史数据库记录和既有 Codex 成员行为。

## 场景

1. **按运行时添加成员（新建 / 绑定已有）**：操作者在频道点击添加成员，先选择运行时（`Codex` 或 `Antigravity`）；选择后弹窗再按该运行时加载对应模型列表（新建）或该目录的已有会话列表（绑定已有）。同一频道可同时包含 Codex 与 Agy 成员。
2. **`agy ↔ agy` 协作**：Agy 成员 A 收到派发的任务后完成工作，通过 Conflua MCP `message_publish` `@Agy 成员 B` 交付产物；B 收到投递后处理并回复 A 或人类成员“用户”。
3. **`agy ↔ codex` 跨运行时协作**：Codex 成员通过 `message_publish` `@Agy 成员`，Conflua 自动路由至 Agy 驱动；Agy 成员处理后通过 `message_publish` `@Codex 成员`（带 `reply_to_message_seq`）回复，Codex 成员按原有机制接收并继续处理。
4. **目标忙碌时的连续投递与打断**：向忙碌中的 Agy 成员再次发送消息，Conflua 直接投递；Agy 驱动通过 ACP steering 将新消息无中断注入当前轮次（或在需要排队时由本地队列承接），不破坏正在执行的工具，并保持成员忙碌状态直至最新轮次真正结束。用户点击“打断”时通过 `session/cancel` 中断当前轮次。
5. **动态切模型与关闭清理**：用户在聊天栏模型选择器中切换 Agy 成员模型（`session/set_model`），后续轮次生效；移除 Agy 成员时默认关闭托管会话（`session/close`）并保留对话历史，若该会话仍绑定其他频道则阻止误关闭。
6. **Conflua 重启恢复**：Conflua 服务重启后，已绑定的 Agy 成员仍保留在频道中；当有新消息投递或状态/模型操作触发时，Conflua 通过 `session/resume` 透明恢复原 `sessionId` 继续对话。
7. **设置页配置路径与权限**：用户在设置页自定义 `codex` / `agy` 可执行路径及权限档位（默认均为全放行）；保存后对新的调用与新创建的会话生效。

## 验收标准

- A01：**基线迁移压缩与多运行时数据模型**：将全部历史 SQLite 迁移合并压缩为单一 `0001_baseline` 基线，直接定义当前正式表及 `sessions.runtime`（`codex` / `antigravity`）、`deliveries.submission_method`（`queue` / `steer` / `prompt`）；代码中不维护历史版本在线升级路径（既有数据离线处理）。
- A02：**设置页双 Agent 配置**：后端以结构化配置持久化并暴露 Codex 与 Antigravity 的可执行路径及权限策略配置（默认均为全放行），提供以下权限档位：
  - Codex：`full-access`（默认：`approvalPolicy=never` + `sandbox=danger-full-access`）、`workspace-write`（`approvalPolicy=on-request` + `sandbox=workspace-write`）、`read-only`（`approvalPolicy=on-request` + `sandbox=read-only`）；
  - Antigravity：`full-access`（默认：`--dangerously-skip-permissions`）、`sandbox-auto`（`--sandbox` + `auto`）、`accept-edits`（`accept-edits`）、`plan`（`plan`）；
  Web 设置页提供对应配置卡片与边界提示；Codex 与 Agy 驱动均动态读取该配置而非硬编码参数。
- A03：**托管 Agy 会话生命周期**：`AntigravityAcpDriver` 基于 `agy acp --stdio` 实现会话列表（`session/list`）、创建（`session/new`）、模型目录读取、动态切模型（`session/set_model`）、活跃状态观测、轮次打断（`session/cancel`）、会话关闭（`session/close`）与跨重启懒恢复（`session/resume`）。
- A04：**无冲突的身份注入与上行能力**：托管 Agy 会话自动获得唯一且可用的 `CONFLUA_SESSION_ID`（不与本机已装全局 `conflua` 插件 MCP 产生双份工具冲突），`conflua` CLI 自动回退读取 `ANTIGRAVITY_CONVERSATION_ID`；配合 `systemPrompt.append` 协作约束，Agy 成员可稳定调用 Conflua MCP/CLI 执行 `member_catalog`、`member_context`、`message_publish` 等操作。
- A05：**`agy ↔ agy` 与 `agy ↔ codex` 通信闭环**：同一频道内 `agy → agy`、`agy → codex`、`codex → agy` 消息（含 `@成员`、`@分组`、引用、图片）均可准确路由、可靠投递与双向回复；投递不要求用户关心会话是否忙碌，Agy 忙碌时通过 ACP steering 无中断注入当前轮次并准确维护成员忙碌状态直至最新轮次完成。
- A06：**统一组合驱动与投递状态机**：通过多运行时组合驱动按 `session.runtime` 自动分发 `SessionDriver` / `DeliveryDriver` / `CapabilityDriver`；Agy 的投递确认路径正确收敛为既有投递状态（对用户不暴露底层 `steer` 细节），待办队列查看与删除行为保持一致。
- A07：**按运行时渐进加载的接口与 UI**：HTTP / CLI / MCP 在创建会话、添加成员、拉取模型和候选会话时支持显式 `runtime` 参数（接口缺省向后兼容 `codex`）；Web 添加成员弹窗要求先选 `Codex` 或 `Antigravity`，再按所选运行时加载模型与已有会话；其余日常操作界面与交互保持一致，通用文案去除多余的纯 Codex 限定。
- A08：**能力引用优雅降级与插件安装**：Agy 成员支持从 ACP `available_commands_update` 映射基础 Skill 能力并在投递时转为可用提示文本，MCP 引用优雅降级不阻塞发送；`scripts/install.py` 与 `make install` 同步支持 `agy plugin` 安装检查与应用。
- A09：**工程质量门禁**：后端 `make check`（mypy strict / ruff）与 `make test`、前端 typecheck / lint / format / unit tests 全部通过；具备针对 `AntigravityAcpDriver`（含 steering 活跃轮次交接计数）、组合驱动、配置存储及混编路由的单元测试。
- A10：**新建会话推理强度与统一选择缓存**：Codex 与 Antigravity 均在模型目录中分离基础模型与 `defaultReasoningEffort` / `supportedReasoningEfforts`（消除 Antigravity 27 项平铺变体），并在新建会话接口及 Web 添加成员「新建会话」界面展示和下发推理强度；用户的运行时、模型与推理强度选择作为单一结构化缓存项持久化并沿用既有 `appCacheKey`（`conflua:app:<resource>`）设计。

## 工作量与拆分

### 工作量与复杂度评估

- **工作量**：中高。涉及存储迁移、配置扩展、全新的常驻 ACP 协议客户端与进程生命周期管理、多运行时组合路由、投递状态机适配、CLI/MCP/HTTP 契约扩展、插件安装同步及 Web 设置页/添加成员弹窗改造。
- **核心复杂度与风险**：
  1. `agy acp` 属于 Conflua 托管的长连接子进程模型，需妥善处理并发 steering 的 RPC 响应交接计数（前一条 `session/prompt` 提前返回 `end_turn` 不能误判为空闲）、子进程崩溃/重启懒恢复、优雅关闭及资源清理；
  2. 托管会话的 MCP 身份注入需避免与用户本机已安装的 `conflua` 插件 MCP 重名冲突；
  3. Codex 与 Agy 共存时不能引入任何对现有 Codex 行为的回归。

### 拆分原则与候选子任务

按职责边界拆分为 **6 个适度粒度的候选 task**（新增前置插入项 `T00` 先完成迁移合并压缩，并强约束合理抽象与复用、不允许 hack 与打补丁）；计划阶段明确各 task 边界后，对于彼此高度独立的任务，以适度粒度独立推进实施：

- **T00（前置插入项）：SQLite 迁移合并压缩为单一基线**
  - 范围：将 `0001`–`0007` 全部历史迁移合并压缩为单一 `0001_baseline`，直接纳入多运行时所需列与约束（`sessions.runtime`、`deliveries.submission_method` 含 `prompt`），移除历史在线升级链与退役离线脚本，同步更新 ORM 与数据库单测。
  - 输入：当前 ORM schema 与 `migrations/sqlite/`。
  - 输出：干净的单一基线迁移与通过的数据库初始化/约束测试。
  - 初始依赖：无。
  - 验收归属：A01。
- **T01：统一多运行时抽象契约、双 Agent 结构化配置与 Codex 适配器重构**
  - 范围：定义清晰的 `AgentRuntimeAdapter`、可选 `ExternalQueueSupport` 与单一 `RuntimeRouter` 抽象，扩展领域/DTO/端口契约；新增结构化 `Preferences.agents`（路径 + 权限）持久化与 API 及 `AgentRuntimeConfigProvider`；重构 `CodexDriver` 动态读取配置。
  - 输入：T00 的单一基线 schema 与 ORM 映射。
  - 输出：无接口污染的多运行时抽象底座、双 Agent 配置契约与动态配置 Codex 适配器。
  - 初始依赖：T00。
  - 验收归属：A01、A02（后端部分）。
- **T02：Antigravity ACP 托管驱动与多运行时路由调度**
  - 范围：`infrastructure/antigravity/`（ACP 进程托管池、JSON-RPC 2.0 通信、身份注入与防 MCP 冲突、`systemPrompt.append` 约束、空闲启动与忙碌 steering 投递及活跃轮次引用计数、`session/cancel`、`session/set_model`、`session/list`/`new`/`resume`/`close`、重启懒恢复、Skill 映射）+ `Composite*Driver` 路由 + `DeliveryService` / `MemberService` 适配 + CLI `ANTIGRAVITY_CONVERSATION_ID` 回退。
  - 输入：T01 的运行时字段与动态配置契约。
  - 输出：完整的 `AntigravityAcpDriver`、多运行时组合驱动及核心单测。
  - 初始依赖：T01。
  - 验收归属：A03、A04、A05（后端链路）、A06、A08（能力降级部分）。
- **T03：HTTP / CLI / MCP 接口对齐、Skill 与插件安装同步**
  - 范围：HTTP `session` / `member` 路由按 `runtime` 分发模型与已有会话、CLI / MCP 工具参数对齐与错误语义统一、协作 `SKILL.md` 更新、`scripts/install.py` 与 `make install` 增加 `agy plugin` 支持。
  - 输入：T01 的 DTO 契约（HTTP 契约固定后可与 T02 解耦推进）。
  - 输出：对外一致的多运行时 HTTP / CLI / MCP / Skill / 安装链路与单测。
  - 初始依赖：T01。
  - 验收归属：A07（接口部分）、A04（CLI/Skill 侧）、A08（安装部分）。
- **T04：Web UI（添加成员先选运行时 + 设置页双 Agent 配置 + 文案泛化）**
  - 范围：`RoomSetupDialog` 添加成员先选择 `Codex` / `Antigravity`，再按所选运行时加载模型和已有会话；`SettingsPage` 新增双 Agent 路径与权限配置卡片；泛化硬编码的 Codex 文案。
  - 输入：T01（设置 API）与 T03（成员/会话 API 契约）。
  - 输出：前后端一致的 UI 交互与前端单测。
  - 初始依赖：T01、T03。
  - 验收归属：A02（前端部分）、A07（Web 部分）。
- **T05：跨运行时集成验证与整体验收**
  - 范围：贯通 T01–T04，验证 `agy ↔ agy`、`agy ↔ codex`、`codex ↔ agy` 通信闭环、忙碌 steering 与打断、模型切换、重启懒恢复、设置生效及全仓 `make check` / `make test`。
  - 输入：T01–T04 全部交付。
  - 输出：验证记录与验收证据。
  - 初始依赖：T02、T03、T04。
  - 验收归属：A05、A09 及整体场景回归。

## 问题与决策

### 已确认决策

1. **共存与交互边界**：Codex 与 Antigravity 共存；添加成员时先选择 `codex` 或 `antigravity`，模型列表与已有会话列表均按所选运行时按需加载；其他日常协作使用保持无差异。
2. **托管与统一投递**：接受 Agy 会话由 Conflua 托管运行（`agy acp --stdio`）；投递只管投递，不要求用户关心会话是否忙碌，Codex `turn/steer` 与 Agy ACP steering 均作为内部实现处理，不向用户暴露。
3. **默认权限与设置页配置**：在设置页提供 Codex 与 Antigravity 两个 Agent 的路径配置与权限配置，默认均为全放行（`full-access`），并采纳简化权限档位（Codex：`full-access` / `workspace-write` / `read-only`；Agy：`full-access` / `sandbox-auto` / `accept-edits` / `plan`）。
4. **外围范围**：`scripts/install.py` / `make install` 同步支持 `agy plugin` 安装纳入本次范围；本机辅助查询子命令 `conflua agy ...` 暂缓。
5. **实施粒度**：计划阶段保留清晰 task 拆分，任务高度独立时以适度粒度推进实施。

### 待确认问题

- 无未决意图问题（上述 4 项已全部获得用户确认，且 `Alt+M` / ACP steering 机制已通过官方 changelog 与本机工具执行中实测验证）。

## 风险与假设

- **风险 1（ACP steering 的 RPC 交接计数）**：忙碌时发送新 `session/prompt` 注入当前轮次，旧 `session/prompt` 会立刻返回 `end_turn`；若驱动层仅凭任意一次返回就置为空闲，会导致状态提前回落或打断判断失准。缓解：驱动层为每个会话维护活跃 prompt 引用计数 / 最新 `prompt_id`，仅当所有未决 `session/prompt` 均返回后才转为 `idle`。
- **风险 2（全局插件 MCP 与托管 MCP 冲突）**：若本机 `agy` 已安装含 `mcp_config.json` 的 `conflua` 插件，同时 ACP 又注入 `conflua` MCP，模型可能看到双份工具。缓解：在 Plan 阶段实测确认隔离/透传方案（如每会话独立进程环境透传 `CONFLUA_SESSION_ID`，避免双份注册）。
- **风险 3（Agy 托管进程资源占用）**：多 Agy 成员同时常驻时需控制内存开销；Plan 阶段评估每会话独立 ACP 进程与空闲回收/按需懒恢复策略。
- **风险 4（设置变更与受限权限边界）**：修改 Agent 路径或权限配置后，已运行的托管 Agy 会话不热变更启动参数；选择需要人工审批的受限档位在非交互托管下可能导致工具被拒或阻塞，UI 需明确提示。
- **假设**：目标机器已预先安装并完成 `agy` 登录认证（Conflua 不负责 `agy` 交互式 OAuth 登录）。

## 用户审查记录

- 2026-11-28（第 1 轮）：用户明确共存、仅添加成员选择运行时、接受托管、默认放行、设置页配置双 Agent 路径与权限，并要求按 SpecFlow 记录意图、独立任务以适度粒度推进。
- 2026-11-28（第 2 轮）：用户确认 4 项边界——投递不暴露忙碌/steer 差异并要求核查反重力 `Alt+M` 插队机制；添加成员先选 `codex` / `antigravity` 再按所选加载模型与已有会话；采纳设置页权限档位与安装脚本范围。随后已核查官方 changelog 并实测验证 `agy acp` 原生支持忙碌时发送 `session/prompt` 无中断注入当前轮次（与 `Alt+M` / Codex `turn/steer` 等价），同步更新意图文档。
- 2026-11-28（第 3 轮）：用户接受意图并提出两项 Plan 修订要求：（1）前置插入数据迁移合并压缩任务，将所有迁移压缩为单一基线，不考虑历史数据在线迁移（已有数据离线处理）；（2）以合理架构思路审视实现，合理抽象和复用，不允许 hack 与打补丁。已同步更新意图并升级总计划至修订 2。
- 2026-11-28（第 4 轮）：用户要求将 Antigravity 与 Codex 的添加成员「新建会话」界面均展示并下发推理强度，将用户选择作为单一缓存部分沿用既有缓存 key 设计，并纳入当前任务文档。已追加验收 `A10` 并升级总计划至修订 3（新增 `T06`）。
