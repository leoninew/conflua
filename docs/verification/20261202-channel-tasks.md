# Verification / 验证：频道任务管理

最后修改时间: 2026-12-02 23:38:00

## Review status / 审查状态

Accepted。验收依据为 `develop@c62e34e` 加共享工作区改动。

## Scope and integration / 范围与集成

- [T01](../task/20261202-channel-tasks/T01-domain-and-web.md)交付领域、持久化、HTTP 和 Web。频道 `0SDHS4XH8032M` 的消息 `seq:12`、`seq:15`、`seq:16` 记录后端、测试与 Web 交付。
- [T02](../task/20261202-channel-tasks/T02-mcp-cli-and-skills.md)按已验收的 T01 HTTP 契约交付 Client、CLI、MCP 和 Skill。接口交付见频道 `seq:17`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | Task CRUD、频道内短号、父子与依赖关系、状态与指派。SQLite HTTP 临时探针覆盖七个操作与循环冲突。 |
| A02 | 通过 | 内存 SQLite 与 PostgreSQL 16.15 临时库验证旧版本升级、重复迁移、旧数据保留、主外键和 ORM 一致性。生命周期测试覆盖频道清空、归档和删除、房间删除、成员及分组移除。 |
| A03 | 通过 | Web 面板覆盖树形列表、状态和负责人筛选、指派、编辑、快捷改状态及确认清理。前端单测覆盖 API、状态管理和任务事件。 |
| A04 | 通过 | CLI 帮助确认六个子命令，MCP 注册确认五个工具及必填频道，Client 定向探针核对短号定位和请求体。 |
| A05 | 通过 | 三个 Skill 和帮助已更新，描述主责分配、执行状态、验收与消息投递的职责。插件包通过 `plugin check`。 |
| A06 | 通过 | Python 与 Web 类型检查、lint、格式和测试全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests`、`mypy migrations` | 337 个源码及测试文件、6 个迁移文件通过。 |
| `uv run --locked --no-sync ruff check .`、`ruff format --check .` | 通过。 |
| `uv run --locked --no-sync pytest -q` | 757 项通过。 |
| `corepack.cmd pnpm run typecheck`、`lint`、`format`、`test`（`web/`） | 全部通过。Vitest 共 55 个文件、408 项。 |
| `git diff --check` | 通过。 |
| PostgreSQL 16.15 临时容器 | 从 `postgresql_baseline_20261201` 升至 `postgresql_tasks_20261202`，复跑幂等。跨 Session 持久化、依赖顺序、隔离、软删除与序号续增通过。 |
| `uv run --no-project python scripts/refresh_plugin.py --dry-run` | Codex CLI 的插件查询超时。Grok 和 Antigravity 的刷新预检成功。 |

## Risks and conclusion / 风险与结论

- Windows 工作区逐项运行了 `make check` 和 `make test` 对应命令。页面交互验收依据为源码和 Web 单元测试。
- 部署 PostgreSQL 时先运行 `uv run --locked --extra postgres python -m conflua.migrate`。SQLite 启动也会执行增量迁移。安装更新后新开 Agent 会话以加载工具与 Skill。
