# Verification / 验证：runtime-config-governance

最后修改时间: 2026-12-03 20:38:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- 对照 [20261203-runtime-config-governance.md](file:///D:/SourceCodes/mywork/conflua/docs/intent/20261203-runtime-config-governance.md) 与 [20261203-runtime-config-governance.md](file:///D:/SourceCodes/mywork/conflua/docs/plan/20261203-runtime-config-governance.md) 核对本轮实施：
  - 分类配置模型与模板：`config/conflua.yaml`、`.env.example`、`src/conflua/bootstrap/{settings.py,config.py}`。
  - 冻结 dataclass 与 FastAPI 依赖：`src/conflua/application/config.py`、`src/conflua/interfaces/http/{dependencies.py,dto.py,app_info.py,middleware.py,exception_handlers.py,members/dependencies.py,rooms/dependencies.py,images/routes.py}`、`src/conflua/bootstrap/{dependencies.py,http.py}`。
  - 参数接线与环境收口：`storage.py`、`dialect.py`、`transaction.py`、`database.py`、`persistence/dependencies.py`、`dto/messages.py`、`messages/service.py`、`images/files.py`、`terminal/hub.py`、`acp/{adapter,terminal}.py`、`codex/terminal.py`、`antigravity/{dependencies,driver}.py`、`grok/driver.py`、`claude/driver.py`、`domain/rooms/members.py`、`members/service.py`、`delivery/service.py`、`desktop/service.py`、`dispatch/dependencies.py`、`git/worktrees.py`、`bootstrap/{plugin_sync,desktop}.py`。
  - 测试：`tests/unit/bootstrap/{test_config,test_storage,test_desktop,test_plugin_sync}.py`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `config/conflua.yaml` 与 `Settings` 已按 `database`、`limits`、`terminal`、`dispatch`、`codex`/`antigravity`/`grok`/`claude`、`git`、`plugin_sync`、`desktop` 分门别类定义并保持与原固化常量一致的默认值。 |
| A02 | 通过 | `application/config.py` 定义冻结 dataclass `AppConfig` 及分类子结构；`Settings.to_app_config()` 在 `bootstrap/http.py` 注入 `app.state.config`；`interfaces/http/dependencies.py` 提供 `AppConfigDependency`、`LimitsConfigDependency`、`SessionConfigDependency`、`LoggingConfigDependency`，`test_fastapi_dependencies_expose_app_config_slices` 与 `test_settings_maps_to_frozen_app_config_and_claude_config_dir` 通过。 |
| A03 | 通过 | `src/conflua/infrastructure/claude/driver.py` 已移除 `os.environ.get("CLAUDE_CONFIG_DIR")`，改由 `bootstrap/config.py` 统一映射至 `claude.config_dir`；`rg -n "os\.environ\|os\.getenv" src/conflua` 复检业务基础设施层无配置旁路读取（`check-config-validation` 阻塞项 `C2` 归零）。 |
| A04 | 通过 | 全量 `mypy`、`ruff` 与 `pytest`（768 passed）通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync ruff check .` | 通过（All checks passed） |
| `uv run --locked --no-sync ruff format --check .` | 通过（742 files already formatted） |
| `uv run --locked --no-sync mypy src tests` | 通过（337 个源文件无问题） |
| `uv run --locked --no-sync mypy migrations` | 通过（8 个源文件无问题） |
| `uv run --locked --no-sync pytest -q` | 通过（768 passed，5.31s） |
| `rg -n "os\.environ\|os\.getenv" src/conflua` | 通过（仅加载器 `bootstrap/config.py`、子进程环境继承、locale 检测及 CLI/MCP 宿主会话 ID） |
| 前端 `web` 测试与 `make binary` | 未运行（本轮未修改 `web/` 与 `packaging/`） |

## Risks and conclusion / 风险与结论

- 既有无 `app.state.config` 的轻量 FastAPI 单元测试路由可通过 `get_app_config` 安全回退至 `HttpDependencies` 或默认 `AppConfig()`。
- **结论**：变更已按 SpecFlow 完成实施与验证，`check-config-validation` 原 `C2` 阻塞项已修复。
