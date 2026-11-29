# Intent / 意图：配置统一、成员会话名称编辑、投递元数据后置与成员名称/引用截断统一
最后修改时间: 2026-11-29 22:25:00

## Review status / 审查状态

Accepted（2026-11-29 频道 `seq: 88`、`seq: 89`、`seq: 91`、`seq: 92`、`seq: 94`、`seq: 98`、`seq: 108`、`seq: 120`、`seq: 122`、`seq: 126`、`seq: 129`、`seq: 133`、`seq: 134`、`seq: 138` 用户确认全部需求、统一使用 `config/conflua.yaml`、默认长度统一配置为 `40`、Antigravity 已有会话方案 B 与界面微调）。

## Background and goals / 背景与目标

### 背景

1. **会话名称不可管理且易被投递头污染**：当前 Codex 尚无自动概括短标题能力，未显式设置 `thread.name` 时仅回退整段首条用户消息 `thread.preview`；而 Conflua 当前在投递正文**开头**注入多行 `channelId:` / `messageSeq:` / `sender:` / `recipient:` 键值对，导致：
   - Codex 会话列表与编辑弹窗中的会话名长期以 `channelId: ...` 开头且冗长难读；
   - Antigravity 虽能自动概括短标题，但正文被置于元数据之后不利于模型首因推理；
   - 终端抽屉每轮开头的用户摘要行（`› ...`）也只能看到 `channelId: ...`；
   - 同时，用户目前无法在“编辑成员”界面或 MCP/CLI 中直接修改支持改名的底层运行时会话名称（本机已实测确认 Codex `app-server v2` 的 `thread/name/set` 即使对新建空线程也立即可用且即时落回 `thread/read`）。
2. **成员名称规则与成员引用截断需要统一**：为保证底部单行空格分隔的 `<key:value>` 投递元数据清晰无歧义，成员名称禁止包含空白字符；所有涉及成员名称处统一采用 **60 字符**过长截断策略，投递元数据中引用成员时在截断名称后附加 `（<id>）`，前端 UI 常规展示无需附加 ID。
3. **跨端契约分层同步与配置单一事实源**：
   - `config/` 目录目前并存 `config/conflua.yaml` 与冗余的 `config/config.yaml`；按用户确认（`seq: 98`）删除冗余的 `config/config.yaml`，全仓统一以 `config/conflua.yaml` 为唯一配置源（补齐 `antigravity:` 配置段），并将**统一默认长度上限（默认 `40`，依据 `seq: 126` 调整，覆盖会话名、成员名展示与投递引用截断）**纳入 `config/conflua.yaml` 与强类型 `Settings` 配置；
   - 遵循仓库既有「CLI 最小原子粒度，Web / MCP / Skill 复用现有更新入口并叠加字段」分层原则，同步更新托管系统提示词与 `plugins/conflua/skills/conflua/SKILL.md`。

### 目标

1. **成员编辑暴露会话名称控件（支持则可改、不支持则只读）**：
   - Web 端 `MemberEditDialog.vue` 对已绑定会话的成员展示「会话名称」表单控件并回显当前会话名；
   - 底层运行时支持改名（Codex：`thread/name/set`）且会话可用时允许编辑保存；不支持改名（Antigravity / ACP 等）时控件呈只读展示；
   - 后端补齐运行时会话改名能力与是否可改名判定：CLI 提供最小原子命令 `conflua session rename`（对应后端原子会话改名 HTTP 端点）；Web、MCP（现有 `member_update` 新增可选 `session_name` 字段）与 Conflua Skill 在现有更新入口上叠加该字段，不额外膨胀 MCP 工具面。
2. **投递元数据后置并改为紧凑单行键值格式**：
   - 将聊天室消息投递给智能体时的元数据从正文开头移至正文底部，格式严格采用：
     `<正文><空行><key-1:value-1><空格><key-2:value-2><空格>...<key-n:value-n>`
     具体为：
     ```text
     <正文>

     channelId:<channel_id> messageSeq:<seq> sender:<name>（<sender_id>） recipient:<name>（<recipient_id>）[ referMessageSeq:<reply_seq>]
     ```
   - 同步更新托管系统提示词（`CONFLUA_SYSTEM_PROMPT_APPEND`）与 `plugins/conflua/skills/conflua/SKILL.md` 的格式说明；
   - Codex `preview` 回退读取会话名时兼容清洗新/旧元信息并做合理截断（尊重显式设置的 `thread.name`）。
3. **成员名称禁止空白字符、统一 60 字符过长截断及投递成员引用带 ID**：
   - **成员名称不允许包含空格/空白字符**：后端新建与修改成员校验（DTO/领域规则）及前端成员创建/编辑表单本地校验均禁止空白字符并给出清晰双语错误提示（对历史库中可能已存在的含空格老成员名，在投递拼装时做防御性空白清理，避免破坏 `<key:value>` 单行空格分隔）；
   - **60 字符统一截断**：涉及成员名称的文本展示与引用处统一沿用 60 字符过长截断（超长截断至 60 字符并附 `…`）；
   - **引用带 ID 边界**：**仅在投递元数据**引用成员（`sender`、`recipient`）时在截断名称后附加 `（<id>）`（保证括号与 ID 始终完整不被截断）；**前端 UI 常规展示成员名称无需带 ID**。

## Non-goals / 非目标

- 不为 Antigravity（ACP）强行引入非 ACP 协议的私下改名通道（如绕开 ACP 直连内部 HTTP `ConversationService`）；ACP 层不支持改名时统一按只读处理并清晰反馈。
- 不在 MCP 额外新增冗余的独立 `session_rename` 工具（MCP 直接在现有 `member_update` 上增加可选 `session_name` 字段；CLI 保持最小原子粒度提供 `conflua session rename`）。
- 不在前端常规 UI（成员树、时间线、详情页、终端标题、hover 卡片等）的成员名称后附加 `（<id>）`。
- 不改变频道消息与成员数据库表结构（零数据库迁移），不修改消息发布（`message_publish`）路由语义。

## Scenarios / 场景

1. **编辑 Codex 成员并修改会话名称**：用户打开已绑定 Codex 会话的成员编辑弹窗，「会话名称」输入框可编辑并显示当前名称；修改后点击保存，先保存成员名称/分组（如有变更），再调用运行时 `thread/name/set` 更新会话名并刷新房间元数据。仅修改成员名/分组而未改会话名时不触发运行时改名 RPC。
2. **编辑 Antigravity 成员查看只读会话名称**：用户打开已绑定 Antigravity 会话的成员编辑弹窗，「会话名称」表单控件显示当前自动生成的会话标题但呈只读状态，不可编辑且不发送改名请求；成员名称与分组仍可正常修改保存。
3. **通过 MCP / CLI 修改会话名称与更新 Skill**：
   - MCP 调用方使用现有 `member_update(channel_id=CH, member_id=M, ..., session_name="...")` 修改绑定会话名称；对不支持改名的 Antigravity 成员或未绑定会话成员返回清晰结构化错误；
   - CLI 用户使用原子命令 `conflua session rename <SESSION_ID> --name "..."` 修改指定服务端会话名称；
   - `plugins/conflua/skills/conflua/SKILL.md` 同步反映新参数、CLI 命令、成员名禁空白规则与底部元数据格式。
4. **投递消息元数据后置**：用户或智能体在频道发送消息（含普通消息与引用回复消息），底层投递文本先给出正文，空一行后以单行空格分隔输出 `channelId:<id> messageSeq:<seq> sender:<name>（<id>） recipient:<name>（<id>）`（引用时追加 ` referMessageSeq:<seq>`）。智能体能直接从正文首部推断意图，终端抽屉每轮 `› ` 首行摘要也能直接展示业务正文。
5. **成员名禁空白校验与 60 字符截断**：创建或编辑成员输入含空格的名称时，前端即时本地报错、后端拒绝并返回结构化校验错误；成员名称超 60 字符时文本展示沿用 60 字符 + `…` 截断，投递元数据中先截断成员名至 60 字符（防御性清除历史老数据中的空白）再附加 `（<id>）`。
6. **部分失败与边界态**：组合更新成员资料与会话名称时，本地短事务与外部运行时 RPC 严格解耦；若成员名/分组已保存成功而 Codex 会话改名失败（如共享 daemon 不可用或会话已归档），清晰报告已保存结果与改名失败原因（`partial` / 明确错误提示），不拉长数据库事务。

## Acceptance criteria / 验收标准

- A01：**统一配置源、会话名称长度配置与后端运行时会话改名**：
  - 删除冗余的 `config/config.yaml`，全仓统一使用 `config/conflua.yaml`（补齐 `antigravity:` 配置段，同步 `bootstrap/config.py`、`packaging/conflua.spec`、`scripts/binary.py`、`Dockerfile`/`Dockerfile.cn`、`README.md` 与相关测试，确保开发、桌面打包与 Docker `./static` 均正常兼容）；
  - `config/conflua.yaml` 与 `bootstrap/settings.py` 新增 `session.name_max_length`（默认 `40`，支持 `CONFLUA_SESSION__NAME_MAX_LENGTH` 覆盖，启动时强类型校验），并作为后端改名校验、Codex `preview` 截断、投递成员引用截断与前端编辑框/悬浮卡片长度限制的单一事实源；
  - `CodexDriver` 支持通过 `thread/name/set` 修改会话名（已实测支持新建空线程与既有线程），回退读取 `thread.preview` 时剥离旧/新元信息并按 `session.name_max_length` 截断；`AcpRuntimeAdapter`（Antigravity）明确标记不支持改名并抛出结构化不支持错误；
  - 会话快照/契约明确暴露 `canRename`，支持 HTTP 原子会话改名与成员组合更新（事务外执行外部 RPC，部分失败语义清晰）；
  - 新建/修改成员名称严格禁止空白字符（后端 DTO/领域校验），并提供统一 60 字符成员名截断与投递引用格式化函数。
- A02：**投递元数据底部单行格式与系统提示词同步**：
  - `application/delivery/service.py` 按 `<正文>\n\nchannelId:<id> messageSeq:<seq> sender:<ref> recipient:<ref>[ referMessageSeq:<seq>]` 格式组装投递文本，`sender`/`recipient` 为 60 字符截断后成员名 + `（<id>）`（对历史含空格老成员名防御性清理空白）；
  - `CONFLUA_SYSTEM_PROMPT_APPEND` 同步更新为新的底部单行键值元数据格式说明；全部后端静态检查与单测（含受影响的既有测试对齐）通过。
- A03：**Web 端成员编辑会话名称控件、无空格校验与 60 字符截断**：
  - `MemberEditDialog.vue` 对已绑定会话成员展示「会话名称」表单控件并回显当前会话名：支持改名的运行时可编辑保存，不支持改名的运行时呈只读；
  - 成员创建/编辑表单本地校验禁止空白字符，补齐中英双语 i18n；前端涉及成员名称处沿用过长截断（60 字符 / 布局省略）且常规 UI 不附加 `（<id>）`；前端门禁、Vitest 与生产构建全绿。
- A04：**CLI / MCP / Skill 全链路对齐与整体验证**：
  - CLI 新增最小原子命令 `conflua session rename`；MCP 在现有 `member_update` 扩展可选 `session_name` 字段；`plugins/conflua/skills/conflua/SKILL.md` 同步更新全部规则与命令；
  - 全仓前后端门禁、单测/集成测试及隔离环境实测（含真实 Codex 会话改名、Antigravity 只读态验证、底部元数据投递验证）全绿，产出验收报告。

## Workload and decomposition / 工作量与拆分

- **工作量与复杂度**：中小规模，横跨后端运行时/投递、HTTP/MCP/CLI/Skill 与 Web 前端三层；零数据库迁移、零新增第三方依赖，Codex `thread/name/set` 能力已通过本机实测确认，技术风险低。
- **是否拆分**：建议拆分为 **4 个清晰子任务**（Plan 阶段定稿精确 DAG、接口契约与文件独占清单）：

| 候选 ID | 主要结果与范围 | 初始依赖 | 验收归属 |
| --- | --- | --- | --- |
| T01 | 后端运行时会话改名（Codex `thread/name/set` + ACP 不支持 + `preview` 清洗）、成员名禁空白与 60 字符截断/引用工具、投递底部单行元数据格式、系统提示词更新及后端单测 | 无 | A01、A02 |
| T02 | 服务端原子会话改名 HTTP 端点 + `member_update` 组合 `session_name`、CLI `conflua session rename`、MCP `member_update(..., session_name=...)` 与 `plugins/conflua/skills/conflua/SKILL.md` 同步及接口单测 | T01 | A01、A04 |
| T03 | Web 端 `MemberEditDialog.vue` 会话名称可编辑/只读表单控件、成员名禁空白本地校验与双语 i18n、成员名称 60 字符截断核对及前端单测 | T01（冻结契约后可与 T02 并行） | A03 |
| T04 | 全仓前后端门禁回归、Skill/MCP/CLI 一致性核查与隔离真实 Codex（改名+投递格式）+ Antigravity（只读+投递格式）端到端验收 | T02、T03 | A04 |

## Questions and decisions / 问题与决策

### 已确认决策

1. **成员名称截断与引用范围（频道 `seq: 91`、`seq: 92`）**：统一采用 **60 字符**截断；**仅在投递元数据**中引用成员时附带括号和 ID（`<截断名称>（<id>）`），前端 UI 常规展示成员名称无需带 ID。
2. **底部单行元数据与成员名禁空白（频道 `seq: 88`、`seq: 91`、`seq: 92`）**：投递正文底部采用 `<正文><空行><key-1:value-1><空格><key-2:value-2>...` 紧凑单行格式；**成员名称禁止包含空格/空白字符**（前后端统一校验，历史含空格老成员名在投递时做防御性处理）。
3. **CLI / MCP / Web / Skill 分层（频道 `seq: 89`、`seq: 91`、`seq: 92`）**：CLI 保持最小原子粒度（提供 `conflua session rename`）；Web、MCP、Skill 在现有更新成员入口上添加 `session_name` 字段即可，不额外膨胀 MCP 工具数。

### 待确认问题

- 无未决意图问题；意图已完整确认并转为 `Accepted`。

## Risks / assumptions / 风险 / 假设

- **已验证事实（Codex 空线程改名）**：本机 `codex app-server` 探针实测确认，刚通过 `thread/start` 创建的空线程调用 `thread/name/set` 返回 `{}` 成功，且紧接着 `thread/read` 即可读到更新后的 `name`。
- **风险 1（既有单测中包含带空格成员名）**：已检出至少 2 处既有测试夹具使用了含空格成员名（如 `"Test agent"`、`"New member"`），实施时需一并梳理并更新受影响单测夹具，同时确认不影响现有数据库历史记录的读取。
- **风险 2（成员资料与会话改名跨系统部分失败）**：成员资料写 SQLite 短事务，会话改名调 Codex daemon 外部 RPC；Plan 阶段需冻结清晰的事务外调用与 `partial` 错误返回契约。
- **风险 3（已安装本机插件 Skill 副本同步）**：更新仓库内 `plugins/conflua/skills/conflua/SKILL.md` 时需注意与本机已安装插件/打包资源的一致性（按仓库既有 `test_binary.py` / skill 校验门禁核对）。

## User review notes / 用户审查记录

- 2026-11-29（频道 `seq: 88`、`seq: 89`）：用户发起新意图，提出成员编辑暴露会话名称（不支持则只读）、投递元数据后置单行键值格式、成员名称过长截断及引用成员附带括号 ID，并强调同步更新 Skill 与 MCP。
- 2026-11-29（频道 `seq: 91`、`seq: 92`）：用户逐项确认 3 项细节（60 字符截断且仅投递元数据带 ID、`<key:value>` 单行空格分隔且成员名禁止空格、CLI 最小粒度而 Web/MCP/Skill 复用现有更新入口加字段）；意图正式转为 `Accepted`。
- 2026-11-29（频道 `seq: 94`、`seq: 98`）：用户确认将长度限制放入配置并更正配置目录归口方向——**删除冗余的 `config/config.yaml`，全仓统一使用 `config/conflua.yaml`**。
- 2026-11-29（频道 `seq: 118`、`seq: 120`、`seq: 122`、`seq: 126`、`seq: 129`、`seq: 133`、`seq: 134`、`seq: 138`）：用户依次调整成员树悬浮卡片五项顺序（成员、智能体、会话、模型、推理强度）、将默认会话名与成员展示/投递引用截断统一收口为配置化 `40` 字符、取消继续运行集成测试与浏览器实测、确认 Antigravity 已有会话采用方案 B 分离展示，并要求将添加成员弹窗中的「刷新会话」按钮上移至 tab 右侧。
