# Intent / 意图：用户自定义界面显示名称与偏好存储路径拆分

最后修改时间: 2026-12-03 15:48:00

## Review status / 审查状态

Accepted。用户在频道 `0SDHS4XH8032M` 的消息 `seq:124` 授权实施本意图。

## Background and goals / 背景与目标

- 当前 Conflua 在每个频道固定创建一个 `kind="human"`、名称为「用户」的成员记录；前端部分组件通过 `t("member.you")` 显示为「用户」或 `User`，另一些组件（任务面板、任务详情、任务编辑弹窗、消息详情）则直接显示后端 `member.name`（「用户」）。
- 用户希望能在应用「设置」中为自己定义界面显示名称，同时保持后端与存储中的固定成员占位与消息指代不变（继续统一使用「用户」），仅在 Web 界面展示层替换为自定义名称，以避免数据库唯一索引冲突、历史消息重写及 Agent Skill/Prompt 兼容风险。
- 同时明确全局偏好文件 `preferences.json` 的存储路径按运行模式区分：**开发模式**存储到项目 `data/preferences.json`，**打包/桌面应用模式**存储到 `~/.conflua/preferences.json`，避免开发调试污染用户主目录配置。

## Scope / 范围

- **偏好存储路径拆分**：在 `create_preferences_service` 中按运行模式区分存储路径——开发模式（`settings.profile == "dev"` 且未显式指定 `user_root`）读写 `settings.data.directory / "preferences.json"`（默认 `data/preferences.json`）；打包/桌面模式（显式传入 `user_root` 或 `settings.profile == "app"`）及生产默认读写 `~/.conflua/preferences.json`。
- **全局偏好配置项扩展**：在 `Preferences` / `StoredPreferences` / `UpdatePreferences` 中新增 `userName`（前端与 HTTP JSON 字段名；Python 属性 `user_name`），支持通过 `GET/PATCH /api/preferences`、CLI `conflua preferences update --user-name` 及 MCP `preferences_update` 读写与清空（传空串恢复默认）。
- **Web 设置页面与前端展示统一替换**：
  - 在「设置」页面提供用户显示名称输入框、长度与控制字符校验、清空恢复默认及保存反馈。
  - 将房间界面内全部 `kind === "human"` 的成员展示入口（成员侧栏、消息作者、消息接收人标签、引用回复、消息详情发送人、任务列表负责人、任务详情负责人/创建人、任务编辑负责人下拉选项）统一收口到展示替换逻辑：配置非空时显示用户自定义名称，未配置/清空时回退当前语言的 `t("member.you")`（「用户」/`User`）。
- **不在本轮范围**：
  - 不修改 SQLite / PostgreSQL `members`、`messages`、`deliveries`、`tasks` 表结构，不新建数据库迁移，不改变 `fixed_user()` 写入的名称「用户」。
  - 不修改消息正文 Markdown 内容、投递元数据（`sender:用户（...）`）、`member_catalog`、`member_tree` 或后端接口返回的 `member.name`。
  - 不修改 `conflua` / `lead` / `specflow` Skill 或帮助文档中关于「用户」成员的指代约定。

## Acceptance criteria / 验收标准

- A01：开发模式（`CONFLUA_PROFILE=dev` / `make webapi`）读写项目 `data/preferences.json`；桌面/打包模式（`load_app_settings` / `desktop.py`）读写 `~/.conflua/preferences.json`，两者互不覆盖；旧版无 `userName` 字段的 `preferences.json` 可无损加载并默认 `userName == ""`。
- A02：`GET/PATCH /api/preferences`、`ConfluaClient`、CLI `conflua preferences update --user-name` 与 MCP `preferences_update` 均支持设置与清空（`""`）`userName`，校验去除首尾空白后长度不超过 80 且拒绝 `NUL`/换行等控制字符，不接受 `null`。
- A03：Web「设置」页支持查看、修改、清空并保存用户显示名称；保存后无需刷新页面，频道成员栏、消息时间线作者与接收人标签、引用回复头、消息详情发送人、任务列表/详情/编辑弹窗的负责人与创建人立即显示为新名称；清空恢复为「用户」（中文）/`User`（英文）。
- A04：后端业务库、`members` 记录、消息正文及 Agent 投递元数据继续保持「用户」占位不变；不因界面自定义名称导致 `@` 选择、消息发布或任务指派异常。
- A05：通过 `make check`（`mypy`、`ruff`、`vue-tsc`、`eslint`、`prettier`）与 `make test`（后端与前端单测，含新增双路径、偏好契约、展示替换与 i18n 回归用例）。

## Workload and decomposition / 工作量与拆分

按前后端独立写入边界与契约依赖拆分为 3 个子任务，并在当前频道 `0SDHS4XH8032M` 创建对应频道任务（`T1` 为根任务，`T2`、`T3`、`T4` 对应 `T01`、`T02`、`T03`）：

- **T01（频道 `T2`：后端偏好路径拆分与 `userName` 契约）**：完成开发/打包模式 `preferences.json` 路径切换、`userName` DTO/持久化/HTTP/CLI/MCP 透传与后端单测（对应 A01、A02、A04、A05）。
- **T02（频道 `T3`：Web 设置页与房间 UI 展示替换，前置依赖 T01）**：基于 T01 契约完成前端 API/Store、设置页输入与校验、房间 8 处展示入口统一收口、i18n 文案与前端单测（对应 A03、A04、A05）。
- **T03（频道 `T4`：全量集成验证与双模式核验，前置依赖 T01、T02）**：执行 `make check`、`make test` 及前后端构建，验证开发模式 `data/preferences.json` 与桌面模式 `~/.conflua/preferences.json` 行为与界面显示效果（对应 A01–A05）。

## Questions and decisions / 未决问题与决定

- **2026-12-03（用户 `seq:113`、`seq:116` 确认）**：
  - 采用「纯展示层替换 + 后端「用户」占位不变」方案，不处理历史/实时消息正文，不修改业务数据库 `members` 表。
  - 偏好文件存储按运行模式拆分：开发模式存 `data/preferences.json`，打包模式存 `~/.conflua/preferences.json`。

## Risks and review / 风险与审查记录

- **视觉重名提示**：由于后端仅校验不与 `"用户"` 重名，若某频道内已有 Agent 成员与用户自定义名称相同，界面上会显示同名（仅靠成员图标区分）；界面层保留该行为，并在设置页提示可随时清空恢复默认。
- **空白字符策略**：与 `validate_member_name`（禁止空格）不同，纯展示名不进入 `sender:name（id）` 投递元数据行，计划允许展示名内部包含普通空格（仅做首尾 `strip()` 并禁止 `NUL` 与 `\r`/`\n` 等控制字符），在总计划冻结并在 UI 校验保持一致。
