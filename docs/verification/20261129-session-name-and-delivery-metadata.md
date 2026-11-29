# Verification / 验证：会话名称与投递元数据
最后修改时间: 2026-11-29 22:17:31

## Review status / 审查状态

Accepted（2026-11-29 架构审阅并接受 `T04-20261129-snm-qa-01` 验收报告：已同步 `seq: 126` 默认 `40` 统一配置口径与 `seq: 133` 缩减验收范围至意图与总计划；仲裁 `MemberIdentity.vue` 维持单行 CSS 布局省略、`MemberTreeTooltip.vue` 与投递引用按配置 `40` 字符截断；后续 `seq: 134`/`seq: 138` 前端追加项由 `T03-20261129-snm-dev3-04` 独立门禁复验）。

## 验收依据与结论

`T04-20261129-snm-qa-01` 的静态检查、后端单测、前端单测和生产构建通过。用户在频道 `0SCED2HR4037M` `seq: 126` 将会话名、成员名展示和投递引用的默认长度统一为 `40`，三处共享 `session.name_max_length`。`seq: 133` 缩减验收范围，取消继续运行集成测试和浏览器实测。本报告提交架构审查，成员名称通用展示的配置覆盖仍需核对。[意图](../intent/20261129-session-name-and-delivery-metadata.md) · [总计划](../plan/20261129-session-name-and-delivery-metadata.md) · [T04](../task/20261129-session-name-and-delivery-metadata/T04-integration-and-verification.md)

## 子任务与契约核查

| 归属 | 结果 | 证据 |
| --- | --- | --- |
| `T01` · `A01`、`A02` | 后端静态与单测通过 | `config/config.yaml` 已删除。运行、打包、容器及使用文档均转用 `config/conflua.yaml`，仓库文档对旧路径的命中为方案变更记录。两份 Dockerfile 显式配置 `CONFLUA_STATIC__DIRECTORY=./static`。配置含 `antigravity:` 和 `session.name_max_length: 40`。后端将长度传给 Codex 改名及预览、HTTP 改名校验和投递引用。单测覆盖环境变量覆盖、非法值、成员名禁空白、投递普通与引用格式、运行时改名及部分失败。 |
| `T02` · `A01`、`A04` | Skill / CLI / MCP 静态与单测通过 | `test_mcp_catalog.py` 对照完整的 45 项工具名单，验证 `member_update` 新增可选 `session_name`，名单中无 `session_rename`。现有客户端把 `session_name` 转为 `sessionName`，CLI `conflua session rename --help` 显示必需的 `SESSION_ID` 与 `--name TEXT`。Skill 说明默认 `40`、CLI 命令、MCP 参数和元数据格式，校验器返回 `Skill is valid!`。 |
| `T03` · `A03` | 表单与悬浮卡片静态核查通过，通用成员名称展示待仲裁 | `MemberEditDialog.vue` 依据 `canRename` 与 `/api/app` 控制只读态和输入长度，只读提示使用 `AppTooltip`。模板中会话名下方只有条件校验错误，没有常驻说明或会话 ID。创建和编辑成员复用禁空白规则，改名测试覆盖只读和同名提交。成员树悬浮卡片根据服务返回的上限截断。 |
| `T04` · `A04` | 缩减范围内的自动化门禁通过，报告已提交审查 | 用户取消后续集成及浏览器实测。启动于范围变更前的运行时探针只取得下列部分观测。 |

### 通用成员名称展示待核对（`T03`）

按 `seq: 126` 的字面范围，成员名称展示均应使用配置截断。目前动态上限只从 `RoomPage.vue` 经 `MemberPanel.vue` 传到 `MemberTreeTooltip.vue`。`MemberIdentity.vue` 调用的 `memberDisplayName()` 原样返回 Agent 名称，成员树行、消息作者和终端标题等共用该组件，具体省略位置取决于布局宽度。

静态复现可选一个长度为 `65` 的成员名，并沿两条渲染链核对。悬浮卡片调用 `truncateMemberName(name, 40)`，得到前 40 字符加 `…`。通用组件调用 `memberDisplayName()`，返回全部 65 字符给模板。请架构确认 `seq: 126` 对通用展示面的覆盖范围，若包含则交 `T03` 统一配置并加单测。相关实现见 `web/src/domains/room/MemberIdentity.vue:14`、`web/src/domains/room/memberDisplayName.ts:27`、`web/src/domains/room/MemberTreeTooltip.vue:87`。

此前 `seq: 130` 按旧的 `50/60` 口径提出投递截断问题。核对 `seq: 126` 后更正该判断，共用配置并默认截取 40 字符符合用户最新决策。待由架构把总计划和意图中仍出现的 `50/60` 更新为已确认的新口径。

## 自动化门禁

基线 `913bc581e00989862ddcb028f53f8f052ff0a5ac`。默认 `40` 的工作区快照中，后端受检跟踪文件 diff 指纹为 `502e412cceaa325ea94c0c5062b7762d857837ca`，`web` 跟踪文件 diff 指纹为 `ce2bbef537cfedcf4842e802de9b2cb62be7278d`。两组门禁前后的跟踪 diff 与受检未跟踪源码、测试文件哈希一致。生产产物为 `index-D7GUwKnw.css` 与 `index-DiqC4GYa.js`。

| 目录 | 命令 | 结果 |
| --- | --- | --- |
| 仓库根 | `git diff --check`、`git diff --check HEAD` | 通过 |
| 仓库根 | `uv run --locked --no-sync mypy src tests migrations` | 320 个源文件通过 |
| 仓库根 | `uv run --locked --no-sync ruff check .` | 通过 |
| 仓库根 | `uv run --locked --no-sync ruff format --check .` | 607 个文件通过 |
| 仓库根 | `uv run --locked --no-sync pytest -q tests/unit` | 741 项通过 |
| 仓库根 | `uv run --locked --no-sync python C:/Users/leon/.codex/skills/.system/skill-creator/scripts/quick_validate.py plugins/conflua/skills/conflua` | 通过 |
| `web` | `pnpm run typecheck`、`pnpm run lint`、`pnpm run format` | 均通过 |
| `web` | `pnpm run test` | 46 个文件、340 项通过 |
| `web` | `pnpm run build` | 构建通过，Vite 提示产物分块超过 500 kB |
| 仓库根 | `uv run --locked --no-sync pytest tests/integration -m integration` | 原授权下的早期快照实际执行 15 项并通过。用户缩减范围后跳过当前快照的集成复跑。 |

## 隔离运行时既有观测

探针在收到 `seq: 133` 前启动，使用临时 SQLite、偏好和运行时数据目录，在系统分配的 `127.0.0.1:12336`（覆盖值）和 `127.0.0.1:6329`（默认值）挂载当时的 `web/dist`。该次探针结束后只执行静态检查、单测和生产构建。

- `GET /api/app` 断言环境变量 `CONFLUA_SESSION__NAME_MAX_LENGTH=37` 生效。按旧任务单尝试提交 50 字符时，Codex 原子改名 API 返回 `422/session_name_too_long` 和「会话名称不能超过 40 个字符」，与 `seq: 126` 对齐。真实 Codex 中，HTTP 成员改名和 CLI 原子会话改名均成功，经 `GET /api/session/{id}` 读回。含空格的成员创建和编辑均返回 `422/validation_error`。
- 真实 Antigravity 成员改名返回 `400/session_rename_unsupported`。托管 ACP `session/prompt` 的普通与引用消息均为正文、空行、底部单行元数据。接收人取前 40 个字符后追加 `…（<id>）`，引用追加 `referMessageSeq:2`。两轮终端 WebSocket 均收到以业务正文开头的 `› ` 摘要和真实模型响应。普通消息的探针摘录如下。

  ```text
  请仅回复 SnmQaAntigravityNormal，无需执行任何工具。

  channelId:0SCJFHKAM010A messageSeq:2 sender:用户（0SCJFHKAM010B） recipient:AntigravityAAAAAAAAAAAAAAAAAAAAAAAAAAAAA…（0SCJFKWYW0114）
  ```

- MCP stdio 已完成初始化并读到工具列表，探针误用 `inputSchema` 读取 SDK 对象属性，在调用 `member_update` 前中止。MCP 改名采用接口单测证据。Codex 投递因隔离目录缺少 Conflua Skill 被运行时前置校验拒绝。浏览器探针因 Playwright 所求 Chromium 版本未安装而在启动阶段终止，界面行为采用源码和单测证据。
- 探针 `finally` 收到两个临时会话的 `sessionClose.status=closed`，关闭 Uvicorn 和隔离 Codex daemon。daemon 报告 `stopped` 后探针按临时路径清理剩余子进程。复核演练端口、进程、运行时数据目录和探针脚本均已回收，正式偏好文件哈希一致。

## 待审查事项

提交 `T04` 文档交付。当前自动化门禁对应默认 `40` 的工作区快照，完整双运行时和浏览器链路缺少实测覆盖。架构需仲裁通用成员名称展示范围，并同步 `seq: 126` 与 `seq: 133` 到总计划。QA 的写入限于本报告与任务记录。
