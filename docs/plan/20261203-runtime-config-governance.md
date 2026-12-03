# Plan / 计划：runtime-config-governance

最后修改时间: 2026-12-03 20:26:30

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20261203-runtime-config-governance.md](file:///D:/SourceCodes/mywork/conflua/docs/intent/20261203-runtime-config-governance.md)（`Accepted`）
- 覆盖验收标准：`A01`–`A04`

## Technical decisions / 技术设计与决策

1. **不可变 Dataclass 配置层（`application/config.py`）**
   - 保持依赖方向合规（`application` 不依赖 `bootstrap` 与 `interfaces`），在 `src/conflua/application/config.py` 定义冻结 dataclass：`SessionConfig`、`LimitsConfig`、`TerminalConfig`、`DispatchConfig`、`GitConfig`、`PluginSyncConfig`、`DesktopConfig`、`LoggingConfig`、`AppConfig`。
   - `Settings.to_app_config()` 将启动期校验通过的 Pydantic `Settings` 映射为 `AppConfig`。

2. **FastAPI Dependencies 管理（`interfaces/http/dependencies.py`、`bootstrap/http.py`）**
   - `bootstrap/http.py` 在 `_configure_app` 中构建 `app_config = configured.to_app_config()` 并挂入 `app.state.config`。
   - `interfaces/http/dependencies.py` 提供 `get_app_config`（`AppConfigDependency`）、`get_limits_config`（`LimitsConfigDependency`）、`get_session_config`（`SessionConfigDependency`）、`get_logging_config`（`LoggingConfigDependency`）。
   - `interfaces/http/rooms/dependencies.py`、`members/dependencies.py`、`images/routes.py`、`app_info.py`、`middleware.py`、`exception_handlers.py` 优先经 FastAPI `Depends` 或 `app.state.config` 读取对应 dataclass 字段（无 `app.state.config` 的轻量测试回退到 `HttpDependencies` 或默认 `AppConfig()`）。

3. **分门别类接线与环境变量收口**
   - **数据库**：`storage.py` 将 `DatabaseSettings` 的 `connect_timeout`、`pool_recycle_seconds`、`sqlite_busy_timeout_ms`、`postgresql_lock_timeout_seconds` 传给 `dialect.py`、`database.py`、`dependencies.py`、`transaction.py`（保留默认参数兼容既有单测）。
   - **内容与附件限额**：移除 `CreateMessage.content` 写死 `max_length`，由 `MessageService(..., max_content_length=...)` 校验长度；`FileImageStore(..., max_bytes=...)` 与 `upload_image` 路由统一使用 `LimitsConfig.image_max_bytes`。
   - **终端**：`create_terminal_service` 传入 `TerminalConfig` 至 `SessionTerminalHub`、`SessionTerminalService`、`AcpAnsiFormatter`、`CodexTerminalBridge`。
   - **调度与观测**：`observation_cutoff(observed_at, checkpoint=...)` 支持注入 `DispatchConfig.observation_checkpoint_seconds`；`DeliveryService` 接收 `retry_base_seconds`/`retry_max_seconds`；`MemberPresenceRunner` 接收 `presence_interval_seconds`。
   - **Agent 缓存 TTL 与 `CLAUDE_CONFIG_DIR`**：`AntigravityRuntimeAdapter`、`GrokRuntimeAdapter`、`ClaudeRuntimeAdapter` 接收配置化的缓存 TTL；`bootstrap/config.py` 集中读取 `CLAUDE_CONFIG_DIR`（作为 `claude.config_dir` 默认兜底，优先度低于 `CONFLUA_CLAUDE__CONFIG_DIR`），`ClaudeRuntimeAdapter` 移除 `os.environ.get("CLAUDE_CONFIG_DIR")` 直接依赖注入 `Path`。
   - **Git / 插件同步 / 桌面生命周期**：`GitWorktrees(timeout_seconds=...)`、`start_plugin_sync(..., host_timeout=..., command_timeout=...)` 及 `bootstrap/desktop.py` 从 `Settings`/`AppConfig` 读取超时和端口回退跨度。

## Implementation steps / 实施步骤

1. 新增 `src/conflua/application/config.py`，并在 `src/conflua/bootstrap/settings.py` 补充 `claude.config_dir` 与 `to_app_config()`，同时更新 `src/conflua/bootstrap/config.py` 收口 `CLAUDE_CONFIG_DIR`。
2. 完成 FastAPI dependencies 改造：`src/conflua/interfaces/http/{dependencies.py,dto.py,app_info.py,middleware.py,exception_handlers.py,members/dependencies.py,rooms/dependencies.py,images/routes.py}` 与 `src/conflua/bootstrap/{dependencies.py,http.py}`。
3. 接线持久化、限额、终端、调度、Agent 缓存/Claude 目录、Git、插件同步与桌面生命周期模块。
4. 更新 `.env.example`，在 `tests/unit/bootstrap/test_config.py` 及相关测试中补充 dataclass 映射、FastAPI 依赖、限额及 `CLAUDE_CONFIG_DIR` 测试。
5. 运行 `mypy`、`ruff`、`pytest` 及 `check-config-validation` 复核，生成验证报告 `docs/verification/20261203-runtime-config-governance.md`。

## Tasks and coordination / 子任务与协调

小范围单线改造，在本计划直接记录实施与验证。

- 方案修订、权威协调根与主责：`r1` / `D:\SourceCodes\mywork\conflua` / 当前主会话
- 阶段授权：用户指令 `/conflua:specflow 记录并实施` 连续授权 Intent → Plan → Implementation → Verification。

## Checks and review / 检查与审查记录

- 门禁：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync mypy migrations`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest -q`、复检 `check-config-validation`。
