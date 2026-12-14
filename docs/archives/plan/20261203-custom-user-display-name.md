# Plan / 计划：用户自定义界面显示名称与偏好存储路径拆分

最后修改时间: 2026-12-03 15:48:00

## Review status / 审查状态

Accepted。用户在频道 `0SDHS4XH8032M` 的消息 `seq:124` 授权实施。共享工作区基线为 `develop@5c6280c`。

## Intent basis / 意图依据

- [意图](../intent/20261203-custom-user-display-name.md) A01–A05；频道 `0SDHS4XH8032M` 用户消息 `seq:113`、`seq:116`。

## Technical decisions / 技术设计与决策

1. **偏好文件路径策略（`src/conflua/bootstrap/preferences.py`）**：
   - 当前 `create_preferences_service(settings, *, user_root=None)` 无条件使用 `(user_root or user_data_root()) / "preferences.json"`，导致开发模式（`CONFLUA_PROFILE=dev`）也会写入 `~/.conflua/preferences.json`。
   - 调整为显式解析函数 `resolve_preferences_path(settings: Settings, *, user_root: Path | None = None) -> Path`：
     - 若传入 `user_root`（如 `desktop.py:446, 628` 传入 `active_user_root`）或 `settings.profile == "app"`：返回 `(user_root or user_data_root()) / "preferences.json"`（即 `~/.conflua/preferences.json`）。
     - 若 `settings.profile == "dev"`：返回 `settings.data.directory / "preferences.json"`（与 `http.py:171` 的 `LocalStoragePaths.resolve(configured.data.directory)` 一致，默认 `./data/preferences.json`，`/data/` 已在 `.gitignore` 忽略）。
     - 其他 profile（如未指定 `CONFLUA_PROFILE` 时的 `"prod"` 服务模式）：沿用 `user_data_root() / "preferences.json"`，保持向后兼容。
2. **偏好字段与契约（`userName` / `user_name`）**：
   - 默认常量 `DEFAULT_USER_NAME = ""`，`USER_NAME_MAX_LENGTH = 80`。
   - 校验规则 `_validate_user_name(value: str) -> str`：去除首尾空白（`strip()`）；禁止 `NUL`（`\x00`）与 `\r`/`\n` 等控制字符（`ord(ch) < 32`）；长度 `0..80` 字符；空串 `""` 表示清空并恢复界面默认显示。
   - `StoredPreferences`：`user_name: _UserName | None = Field(default=None, alias="userName")`；若更新传入 `""`，落盘时可存为 `""` 或移除该字段（建议显式过滤或存为 `""` 后 `resolve` 返回 `""`，若与 `HTTPS_PROXY` 对齐：传入 `""` 在 `StoredPreferences` 置为 `None` 并从 JSON 移除，或保留 `""`，两者 `_resolve` 结果均为 `""`；推荐在 `FilePreferencesStore.update` 中当 `user_name == ""` 时将 `StoredPreferences.user_name` 置 `None`，保持 JSON 整洁且与既有 `exclude_none=True` 一致）。
   - `UpdatePreferences`：`user_name: _UserName | None = Field(default=None, alias="userName")`，沿用 `config.populate_by_name = True` 与 `require_update` 校验（传入 `null` 报错，至少传一项有效字段）。
   - `Preferences`：`user_name: str = Field(default="", alias="userName")`，序列化固定输出 `"userName"` 字段。
   - `PreferencesService.update(..., user_name: str | None = None)`、`PATCH /api/preferences`、`ConfluaClient.preferences_update(..., user_name: str | None = None)`、`conflua preferences update --user-name`、`MCP preferences_update` 同步透传（注意 `mcp.py` 委托 `ConfluaClient.preferences_update`，会自动暴露参数；需同步更新 `mcp.py` 工具说明文字）。
3. **前端偏好 Store 与设置页（`web/`）**：
   - `web/src/services/preferencesApi.ts`：`Preferences` 与 `PreferencesUpdate` 增加 `userName?: string`。
   - `web/src/stores/preferences.ts`：新增 `userName = ref("")`；`apply` 同步更新；`saveUserName(name: string)` 调用 `saveUpdate({ userName: trimmed })`，超时/网络错误重查时核对 `(confirmed.userName ?? "") === (update.userName ?? "")`。
   - `web/src/domains/settings/`：在 `SettingsPage.vue` 首个分区引入或扩展基础设置卡片（在 `LanguageSettingsCard.vue` 同卡或新增 `UserProfileSettingsCard.vue` / 合并为通用设置区块，建议将「显示名称」放到现有首个卡片或独立卡片并在左侧索引列出，避免把字段隐藏在语言卡片下引起困惑；若新增 `UserDisplaySettingsCard.vue` 并挂到左侧导航「用户显示」或放入「通用」卡片，布局清晰且不打断现有 `LanguageSettingsCard` 样式）。采用 `AppInput`（`maxlength="80"` + 清空按钮）+ 保存按钮，表单校验与后端规则一致（去除首尾空白后长度 `<= 80`，清空直接提交 `""` 恢复默认）。
4. **前端房间 UI 展示收口（统一全部 8 处展示入口）**：
   - `web/src/domains/room/memberDisplayName.ts`：新增或扩展 helper `humanDisplayName(configuredUserName: string | undefined, fallbackLabel: string): string`（`configuredUserName?.trim() || fallbackLabel`），保持 `memberDisplayName(member, fallback, humanLabel)` 纯函数签名及单测契约清晰。
   - 收口当前 4 处已调用 `memberDisplayName` 的组件，将传入的 `humanLabel` 从写死的 `t("member.you")` 改为 `preferences.userName.trim() || t("member.you")`（或统一包装 composable/helper）：
     - `web/src/domains/room/MemberIdentity.vue:14`
     - `web/src/domains/room/MemberPanel.vue:29, 143`
     - `web/src/domains/room/MessageTimeline.vue:292`
     - `web/src/domains/room/RoomComposer.vue:12`
   - 补齐目前绕过 `memberDisplayName`、直接读 `member.name` 的 4 处组件：
     - `web/src/domains/room/MessageDetails.vue:414-422`（`sender` 计算属性优先展示 `memberDisplayName`）
     - `web/src/domains/room/TaskPanel.vue:205-207, 229-231`（`memberNames` 映射改为使用 `memberDisplayName`）
     - `web/src/domains/room/TaskDetails.vue:147-149`（`memberName(memberId)` 使用 `memberDisplayName`）
     - `web/src/domains/room/TaskEditDialog.vue:186-199`（`assigneeOptions` 中的标签使用 `memberDisplayName`）
   - 严格维持不变：消息正文（`MessageTimeline.vue`）、回复/复制 Markdown、发送路由（`composerRecipients.ts`）、后端请求参数均保持原样，不做字符串替换。

## Implementation steps / 实施步骤

1. **T01（后端偏好路径与 `userName` 接口）**：改造 `bootstrap/preferences.py` 路径解析、DTO/Store/Service/HTTP/Client/CLI/MCP 契约，并更新/新增后端单测。
2. **T02（Web 设置页与房间 UI 展示替换）**：在 T01 契约就绪后，更新 `preferencesApi.ts`、`stores/preferences.ts`、设置页 UI、房间 8 处展示点及 i18n 文案与前端单测。
3. **T03（全量验证与双模式核验）**：在 T01、T02 交付合流后运行 `make check`、`make test`、生产构建及开发/桌面模式偏好路径核验，形成 `docs/verification/20261203-custom-user-display-name.md`。

## Tasks and coordination / 子任务与协调

- 实施主责为架构（`0SDHS619M00GS`）。审查起草方案，开发和测试共用 `D:/SourceCodes/mywork/conflua`。
- 用户通过 `seq:116` 授权记录和拆分，通过 `seq:124` 授权实施。
- 频道任务登记（频道 `0SDHS4XH8032M`）：根任务 `T1`（`0SDRYBVP00077`），子任务对应 `T2`（T01）、`T3`（T02）、`T4`（T03）。

| ID | 频道任务 | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`0SDRYBXCW01DR`） | [T01 后端偏好路径区分与 userName 契约](../task/20261203-custom-user-display-name/T01-preferences-storage-and-api.md) | 无；派发时登记工作基线 | 偏好路径拆分、`userName` DTO/Store/Service/HTTP/CLI/MCP 及后端单测；A01、A02、A04、A05 |
| T02 | `T3`（`0SDRYBYYW01DG`） | [T02 Web 设置页与房间 UI 展示替换](../task/20261203-custom-user-display-name/T02-web-settings-and-display.md) | T01 已验收的 `/api/preferences` `userName` 契约 | `preferencesApi`/`stores/preferences`、设置页输入框、8 处房间展示统一、i18n 与前端单测；A03、A04、A05 |
| T03 | `T4`（`0SDRYC0HG00ZG`） | [T03 双模式偏好路径与全量回归验收](../task/20261203-custom-user-display-name/T03-integration-verification.md) | T01、T02 已验收交付 | `make check`、`make test`、双模式路径与界面展示验证记录；A01–A05 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | 已验收 | 后端开发 | `seq:125` | `seq:133–134` | 两种模式下独立保存偏好，HTTP、Client、CLI 和 MCP 均可设置及清空显示名 |
| T02 | 已验收 | 前端开发 | `seq:126` | `seq:142` | Chrome 与 Edge 验证保存、清空、即时展示与指派 ID |
| T03 | 已验收 | 测试 | `seq:127` | `seq:143` | Python 767 项、Web 429 项通过，Windows x64 包内 CLI 和 MCP 冒烟通过 |

- 集成顺序与责任：T01 与 T02 写入目录分别隔离在 `src/`+`tests/` 与 `web/`，无文件写冲突；T02 需基于 T01 冻结的 `userName` 字段与校验规则实现；T03 在 T01、T02 完成后做集成与全量验收。
- 协作记录见频道 `seq:125` 至 `seq:128`。

## Checks and review / 检查与审查记录

2026-12-03，架构在 `develop@5a6bb30` 的共享工作区完成集成验收。[验证记录](../verification/20261203-custom-user-display-name.md)

- 门禁入口：`make check`（`mypy src tests`、`mypy migrations`、`ruff check .`、`ruff format --check .`、`web typecheck/lint/format`）与 `make test`（`pytest` + `vitest run`）。
- 测试边界：遵循 `tests/README.md`，重点覆盖 `resolve_preferences_path` 双模式路径、`userName` 校验/清空/旧文件兼容、CLI `--user-name` 透传，以及前端 `preferences` store、`memberDisplayName` 和 `i18n` 单测。
- 回滚安排：本变更不修改数据库 Schema 与业务表数据；如需回滚，撤销代码变更并删除本地 `data/preferences.json` 中新增的 `userName` 键即可（旧版本 `StoredPreferences` 对未知字段为 `extra="forbid"`，回滚旧版前需先移除文件中已写入的 `userName` 键或清空测试文件）。
