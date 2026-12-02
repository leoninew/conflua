# 子任务 T02｜实现 Claude Code 托管驱动与后端接线

最后修改时间: 2026-12-02 14:03（Asia/Shanghai）

## 审查状态

方案修订 2 已接受。T02 实现已交付，待架构审查。

## 父任务与范围

- 总意图与权威总计划：[意图](../../intent/20261202-claude-code-integration.md)、[总计划](../../plan/20261202-claude-code-integration.md)（任务 `T02`，方案修订 2）。
- 交付与验收：完成独立 `infrastructure/claude/` 托管运行时及后端领域/配置/偏好（含 Claude 默认 `full-access` 与 Grok 默认 `full-access` 对齐）/路由/终端/插件同步接线与全套单元测试（归属 A01–A03）。
- 直接依赖：`T01` 已接受的协议契约（方案修订 2）。
- 可写文件范围（与 T03 物理隔离）：
  - 新建 `src/conflua/infrastructure/claude/{__init__,errors,protocol,sessions_store,session,driver,terminal}.py`
  - 修改 `src/conflua/domain/rooms/models/rooms.py`
  - 修改 `src/conflua/application/dto/preferences.py`、`src/conflua/application/runtimes/ports.py`、`src/conflua/application/preferences/service.py`、`src/conflua/application/members/service.py`、`src/conflua/application/errors/members.py`
  - 修改 `src/conflua/infrastructure/preferences/store.py`
  - 修改 `src/conflua/bootstrap/{settings,preferences,dependencies,http,plugin_sync}.py`
  - 新建 `tests/unit/infrastructure/claude/*`，并补齐 `tests/unit/bootstrap/test_plugin_sync.py`、`tests/unit/bootstrap/test_preferences.py` 等后端单测
- 技术方案与检查：
  1. 按 T01 契约实现 `ClaudeStreamClient`（锁外写 stdin + stdout 持续排空，带真实 stdio 子进程管道互锁回归用例）、`ClaudeSessionStore`（轻量扫描 JSONL，兼容 Windows 路径编码并跳过 `subagents/` 与 `isSidechain`）、`ManagedClaudeSession`（`initialize`、`mcp_toggle` 去重 `plugin:conflua:conflua`、`set_model`、`apply_flag_settings(effortLevel)`、`interrupt`）、`ClaudeRuntimeAdapter`（全量 16 方法、空会话 `--session-id` vs 已落盘 `--resume`、按 `(command, env)` 缓存模型、`check_claude_cli`/`check_claude_login` 恢复码）及 `ClaudeAnsiFormatter`。
  2. 抽象 `TerminalEventSupport` 协议接入 `create_terminal_service`；更新 `plugin_sync.py` 从 `config.claude_config()` 读取自定义 `path` 与 `HTTPS_PROXY`；将 `DEFAULT_CLAUDE_PERMISSION` 设为 `"full-access"`，并同步将 `DEFAULT_GROK_PERMISSION` 与 `GrokRuntimeConfig.permission` 默认值对齐为 `"full-access"`（更新对应偏好单测断言）。
  3. 检查：`uv run --locked mypy src tests`、`uv run --locked ruff check .`、`uv run --locked ruff format --check .` 及新增/受影响后端单测全绿。

## 交接与接收

- `架构` 在频道 `0SDD6VWA80059` 消息 `#10` 将 `T02-20261202-be-01` 分配给 `后端开发`。交付包含该消息指定的 CLI、MCP 和 HTTP 接口层。
- 工作区为 `D:/SourceCodes/mywork/conflua`，分支 `develop`，基线 `fcdf580`。本次交付为共享工作区改动。

## 进展与交付

- 新增 `src/conflua/infrastructure/claude/`。每个 worker 使用独立双向 NDJSON 子进程。控制请求按 ID 匹配，stdin 写入、stdout 读取和事件回调由独立线程处理。发送占位和活跃轮次均延后下一次投递，写入期间断线保留不确定结果。
- 空会话预分配 UUID4，根据磁盘转录文件选择 `--session-id` 或 `--resume`。会话发现按规范工作目录过滤，跳过旁支，解析标题与首条用户文本。worker 同时注入系统提示、动态 MCP 和进程身份，并停用重复的插件 MCP。模型、推理强度、打断、图片、能力目录及终端事件均接入现有运行时路由。
- 注册 Claude 三档权限、代理、路径与允许模型列表。Grok 的缺省权限对齐为 `full-access`，保留已保存的显式配置。插件同步读取 Claude 的配置并复用原生命令解析。HTTP 在 503 响应中返回通用错误和结构化恢复码，客户端按恢复码显示 CLI 或登录提示。
- 新增真实 Python 子进程双向管道回归，子进程在继续读取 1 MiB 请求前写出 1 MiB 事件，测试同时阻塞事件回调并验证控制响应仍可完成。协议替身覆盖空会话、已有转录重连、三种权限参数、MCP 去重、图片、模型与推理切换、打断、并发投递占位、断线以及两种未认证信号。
- 本机 Windows Claude CLI 额外完成一次临时工作目录的无用户轮次握手，解析到 10 个模型、48 个命令，`mcp_status` 返回动态 `conflua` MCP。真实频道回帖、模型下游行为与服务重启端到端验收归 T04。

### 检查实跑

共享 `.venv` 中的 `conflua.exe` 正被占用。通过 `UV_PROJECT_ENVIRONMENT` 选择独立临时环境，同一工作目录及 `uv.lock` 下四项检查结果如下。

| 命令 | 结果 |
| --- | --- |
| `uv run --locked ruff check .` | All checks passed |
| `uv run --locked ruff format --check .` | 686 files already formatted |
| `uv run --locked mypy src tests` | Success，324 个源文件 |
| `uv run --locked pytest tests/unit -q` | 737 passed in 20.37s |
