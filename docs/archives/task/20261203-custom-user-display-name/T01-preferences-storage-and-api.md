# Task / 子任务 T01：preferences-storage-and-api

最后修改时间: 2026-12-03 15:48:00

## Review status / 审查状态

Accepted，频道 `seq:134`。

## Parent and scope / 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261203-custom-user-display-name.md)、[总计划](../../plan/20261203-custom-user-display-name.md)（T01，频道任务 `T2` / `0SDRYBXCW01DR`）。
- 交付与验收：交付开发/打包模式 `preferences.json` 路径拆分与 `userName` 全链路后端配置契约，对应意图 A01、A02、A04、A05。
- 工作范围与直接依赖：
  - 可写文件：`src/conflua/bootstrap/preferences.py`、`src/conflua/application/dto/preferences.py`、`src/conflua/application/preferences/ports.py`、`src/conflua/application/preferences/service.py`、`src/conflua/infrastructure/preferences/store.py`、`src/conflua/interfaces/http/preferences/routes.py`、`src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/preferences.py`、`src/conflua/interfaces/mcp.py`、`tests/unit/bootstrap/test_preferences.py`、`tests/unit/interfaces/test_preferences.py`。
  - 禁止修改：`web/` 目录、房间/成员/消息/任务数据库表及迁移文件、`plugins/` 与 `help/`。
  - 直接依赖：无。
- 技术方案与检查：
  1. 在 `src/conflua/bootstrap/preferences.py` 新增路径解析逻辑：显式传入 `user_root` 或 `settings.profile == "app"` 时使用 `(user_root or user_data_root()) / "preferences.json"`（`~/.conflua/preferences.json`）；`settings.profile == "dev"` 时使用 `settings.data.directory / "preferences.json"`（默认 `data/preferences.json`）；其余保持 `user_data_root() / "preferences.json"`。
  2. 在 `Preferences` / `StoredPreferences` / `UpdatePreferences` 增加 `user_name`（alias `"userName"`，默认 `""`）：strip 后长度 `0..80`，禁止 `NUL` 与 `ord(ch) < 32` 控制字符；更新传 `""` 时清空持久化键（恢复默认），省略保持原值，传 `null` 报错。
  3. 同步更新 `FilePreferencesStore`、`PreferencesService`、`PATCH /api/preferences`、`ConfluaClient.preferences_update`、`conflua preferences update --user-name` 及 `mcp.py` 指令说明。
  4. 更新 `tests/unit/bootstrap/test_preferences.py`（注意同步更新既有 `model_dump(by_alias=True)` 字典断言，补充双模式路径与 `userName` 用例）和 `tests/unit/interfaces/test_preferences.py`；运行 `mypy`、`ruff` 与 `pytest tests/unit/bootstrap/test_preferences.py tests/unit/interfaces/test_preferences.py`。

## Handoff and reception / 交接与接收

- 分配与授权：频道 `0SDHS4XH8032M` 消息 `seq:125` 派发后端开发（`0SDHTZFTC03YY`），任务 `T2`。
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua`，`develop@5c6280c`，共享工作区。
- 回报位置与渠道：写入本文件「Progress and submission」章节，引用派发消息定向回报架构。
- 架构已核对后端 diff，并通过隔离的 HTTP 路由验证设置、清空、错误输入和桌面路径隔离。

## Progress and submission / 进展与交付

- 交付状态：已验收。
- 交付：dev 按配置的 data 目录保存偏好；app/显式 user_root 保持用户目录。贯通 `userName` 读取、更新、清空、校验和旧文件兼容，CLI 增加 `--user-name`，MCP 暴露 `user_name`。
- 版本和证据：`develop@5c6280c` 及共享工作区当前未提交 diff；保留省略、空串清空、null 拒绝，先校验原始 C0 控制字符，再 trim 并按 Unicode 码点限制 80。
- 检查和验收：定向 pytest 31 项、全量 pytest 767 项通过；`mypy src` 加两个定向测试文件通过；相关 Ruff lint 和 format 通过；CLI 选项、MCP schema、HTTP DTO alias 及 null/控制字符/长度边界已核验。
- 集成检查：修正迁移测试中两处表引用后，`mypy src tests` 的 337 个文件及迁移测试均通过。
