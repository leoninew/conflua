# Intent / 意图：runtime-config-governance

最后修改时间: 2026-12-03 20:26:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- 经过前一轮数据库 DSN 收口与 Agent `command` 配置清理后，代码中仍有一批分散写死的运行期常量（内容/图片/终端限额、后台调度与重试周期、模型缓存 TTL、Git/插件同步/桌面窗体超时、数据库连接池与锁超时），且 `src/conflua/infrastructure/claude/driver.py` 直接读取 `os.environ.get("CLAUDE_CONFIG_DIR")` 绕过了集中配置（`check-config-validation` 检查项 `C2` FAIL）。
- 本轮目标：
  1. 将适合运维和部署调整的固化参数分门别类收敛到 `config/conflua.yaml` 与 `Settings`（保持与现有一致的默认值，避免破坏已有行为）。
  2. 将集中配置映射为不可变 `@dataclass(frozen=True)` 运行时配置对象（`AppConfig` 及其分类子结构），通过 FastAPI `app.state.config` 与 `Depends` 依赖注入统一管理并供给路由与服务。
  3. 消除业务基础设施代码直接读取 `CLAUDE_CONFIG_DIR` 的环境变量旁路，收口回单一配置加载入口 `bootstrap/config.py`。

## Scope / 范围

- 纳入范围：
  - `application/config.py`：定义分类冻结 dataclass（`SessionConfig`、`LimitsConfig`、`TerminalConfig`、`DispatchConfig`、`GitConfig`、`PluginSyncConfig`、`DesktopConfig`、`LoggingConfig`、`AppConfig`）。
  - `bootstrap/{settings.py,config.py,storage.py,dependencies.py,http.py,desktop.py,plugin_sync.py}` 与 `config/conflua.yaml`、`.env.example`：补齐分类配置模型、映射方法、环境变量映射（`CLAUDE_CONFIG_DIR`）和装配接线。
  - `interfaces/http/{dependencies.py,dto.py,app_info.py,middleware.py,exception_handlers.py,members/dependencies.py,rooms/dependencies.py,images/routes.py}`：通过 FastAPI `Depends` 管理并注入 `AppConfig` 及分类配置切片。
  - 领域/应用/基础设施组件参数注入（保持既有默认参数，不破坏单测构造）：`database.py`、`dialect.py`、`transaction.py`、`messages/service.py`、`dto/messages.py`、`images/files.py`、`images/service.py`、`terminal/hub.py`、`acp/{adapter,terminal}.py`、`codex/terminal.py`、`claude/driver.py`、`grok/driver.py`、`antigravity/{dependencies,driver}.py`、`dispatch/{dependencies,presence}.py`、`delivery/service.py`、`members/service.py`、`desktop/service.py`、`domain/rooms/members.py`、`git/worktrees.py`。
  - 对应单元测试与检查验证。
- 不纳入范围：
  - 不将与协议强耦合或内部不变量配置化（`CODEX_RESUME_MAX_TIMEOUT_SECONDS`、迁移 head、PG `public` schema 与写锁编号、TSID 正则、各 Agent 协议子命令参数）。
  - 不改变 CLI/MCP 客户端环境变量约定（`CONFLUA_URL`、`CONFLUA_HTTP_TIMEOUT`、`CODEX_THREAD_ID`、`ANTIGRAVITY_CONVERSATION_ID`）。
  - 不修改数据库 schema、迁移脚本和前端 `web/` 代码。

## Acceptance criteria / 验收标准

- A01：`config/conflua.yaml` 与 `Settings` 按类别完整覆盖数据库连接池/锁超时、消息/图片限额、终端缓冲/订阅限额、调度/重试/观测周期、Agent 缓存 TTL、Git/插件同步/桌面生命周期超时及 `claude.config_dir`，且默认值与原固化常量保持一致。
- A02：`Settings.to_app_config()` 将校验后的配置映射为冻结 `@dataclass` 对象 `AppConfig`，由 `bootstrap/http.py` 注入 `app.state.config` 并通过 `interfaces/http/dependencies.py` 的 FastAPI `Depends` 依赖提供给接口与服务（含消息长度、图片体积、会话名上限与日志配置）。
- A03：`src/conflua/infrastructure/claude/driver.py` 不再直接调用 `os.environ.get("CLAUDE_CONFIG_DIR")`；再次运行 `check-config-validation` 检查，`C2` 及全部适用项均通过。
- A04：所有受影响层面的默认值兼容性保持不变，新增覆盖 dataclass 映射、FastAPI 依赖注入、限额与 `CLAUDE_CONFIG_DIR` 收口的单元测试，全量 `mypy`、`ruff`、`pytest` 通过。

## Workload and decomposition / 工作量与拆分

- 涉及 `bootstrap`、`application`、`interfaces/http` 与基础设施构造参数注入，属于连贯的单主线配置收口重构，接口与测试均在同一仓库内直接协调，采用单一计划连续实施与验证，不拆分多子任务。

## Questions and decisions / 未决问题与决定

- 已确认决定：
  1. 按职责分门别类组织配置（`database`、`limits`、`terminal`、`dispatch`、各 Agent 节、`git`、`plugin_sync`、`desktop`）。
  2. 运行时配置映射为 `@dataclass(frozen=True)` 并经 FastAPI `Depends` 注入管理。
  3. 移除基础设施层对 `CLAUDE_CONFIG_DIR` 的直接读取，统一在 `bootstrap/config.py` 加载入口映射（同时兼容 `CONFLUA_CLAUDE__CONFIG_DIR`）。

## Risks and review / 风险与审查记录

- 风险与注意：
  - `CreateMessage.content` 去除写死的 `max_length=6000` 并迁移到 `MessageService` 校验后，需确保空消息/空白消息校验与 `RoomInputError`（HTTP 422）契约保持一致。
  - 个别接口层单元测试直接挂载路由而未走 `build_app()` 时，若未设置 `app.state.config`，`get_app_config` 应能安全回退到从 `HttpDependencies` 或默认 `AppConfig()` 读取，避免破坏已有轻量测试。
- 审查记录：用户连续授权 `/conflua:specflow 记录并实施`（`Accepted`）。
