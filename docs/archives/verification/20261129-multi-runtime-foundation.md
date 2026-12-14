# 验证记录：多运行时基础架构优化（任务 1）
最后修改时间: 2026-11-29 11:25:30

## 审查状态

Accepted（2026-11-29 11:25 架构仲裁审查通过：`A01`–`A06` 全部满足，`T01`–`T04` 全部登记为 `accepted`，任务 1 正式收口）。

## 验收范围与交付基线

- 按已接受的意图和总计划修订 1 验收任务 1。验收基线为 `c47a099` 加 Windows 共享工作区中已接受的 `T01`–`T03` 差异，含迁移、ACP 模块与前端注册表等新增文件。依据见[意图](../intent/20261129-multi-runtime-foundation.md)与[总计划](../plan/20261129-multi-runtime-foundation.md)。
- 本次核对 SQLite 迁移、ACP 共用层和 Antigravity 兼容性、回调广播、前端注册表及全仓门禁。后续运行时接入和 Draft `docs/intent/20261129-agent-allowed-models.md` 均在本次范围之外。

| 任务 | 有效分配编号 | 交付与集成 |
| --- | --- | --- |
| T01 | `T01-20261129-dev1-01` | 在同一工作区复验 SQLite 迁移、ORM 与数据完整性。见 [T01](../task/20261129-multi-runtime-foundation/T01-relax-session-runtime-migration.md)。 |
| T02 | `T02-20261129-dev2-01` | 在同一工作区复验公共托管辅助、ACP 和 Antigravity 方言。见 [T02](../task/20261129-multi-runtime-foundation/T02-acp-foundation-and-antigravity-dialect.md)。 |
| T03 | `T03-20261129-dev1-01` | 在同一工作区复验 `RuntimeRouter` 回调与 Web 注册表。见 [T03](../task/20261129-multi-runtime-foundation/T03-router-callback-and-web-runtime-registry.md)。 |
| T04 | `T04-20261129-qa-01` | 以三项已接受差异合并后的工作区执行整体验收。见 [T04](../task/20261129-multi-runtime-foundation/T04-integration-and-verification.md)。 |

## 验收对照

| 验收项 | 结果 | 证据 |
| --- | --- | --- |
| `A01` | 通过 | `alembic heads` 返回唯一迁移头 `relax_session_runtime_20261129`。SQL 与 `SessionRecord` 使用同一 `CHECK(length(trim(runtime)) > 0)`，`MIGRATION_HEAD` 和 `UPGRADEABLE_REVISIONS` 与迁移链一致。`test_sqlite_database.py` 验证空库初始化、从含成员和投递记录的 `baseline_20261128` 升级、六张表逐行保持、外键仍生效、非法外键回滚，以及拒绝空字符串和纯空格并接受自定义运行时。 |
| `A02` | 通过 | `hosted.py` 提供公共 MCP 命令、配置和提示词辅助。六个 ACP 模块及 `hosted.py` 对 `antigravity` 的不区分大小写扫描无匹配。ACP 单测覆盖 stdio RPC、steering 计数、中断和非交互权限拒绝。另用 `test_acp_adapter.py` 提供的 stub 方言与模拟 RPC 构造 `AcpRuntimeAdapter`，首次向已知会话投递时先调用 `session/resume` 再调用 `session/prompt`，无 `session/new`，返回 `DirectReceipt`。 |
| `A03` | 通过 | Antigravity 层保留方言、模型分组、`agy models` 解析、权限映射及装配。旧 `rpc.py`、`session.py`、`errors.py` 已删除，源码与测试未发现旧模块导入。驱动与接口测试覆盖 `thought_level`、模型发现、懒恢复及 `conflua agy models`、`conflua agy session list/get`。`test_multi_runtime_coexistence.py` 使用测试替身运行 Codex 与 Antigravity，覆盖同频道成员和基于 SQLite 的 HTTP 投递路由。 |
| `A04` | 通过 | `bootstrap/http.py` 通过 `RuntimeRouter.set_activity_callback` 统一绑定活跃刷新。`test_router.py` 验证支持回调的适配器均可设置和清除回调，也覆盖仅实现基本能力的适配器。 |
| `A05` | 通过 | 四个目标文件均从注册表取运行时元数据，未发现针对 Codex/Antigravity 的二元比较分支。`runtimeRegistry.test.ts` 验证运行时与权限顺序、双语文案及 ID 识别。`memberSessionName.test.ts` 覆盖成员图标与运行时回退。Web 门禁全部通过。 |
| `A06` | 通过 | 后端类型、Lint、格式和迁移头检查通过，611 项单元测试与 15 项集成测试通过。前端类型、Lint、格式检查和 292 项单元测试通过。 |

## 实际执行的门禁

| 目录 | 命令 | 结果 |
| --- | --- | --- |
| 仓库根 | `uv run --locked --no-sync alembic heads` | 通过，唯一 head 为 `relax_session_runtime_20261129` |
| 仓库根 | `uv run --locked --no-sync mypy src tests migrations` | 通过，strict 检查 296 个文件 |
| 仓库根 | `uv run --locked --no-sync ruff check .` | 通过 |
| 仓库根 | `uv run --locked --no-sync ruff format --check .` | 通过，554 个文件已符合格式 |
| 仓库根 | `uv run --locked --no-sync pytest` | 通过，611 项单元测试 |
| 仓库根 | `uv run --locked --no-sync pytest tests/integration` | 通过，15 项集成测试 |
| `web` | `pnpm run typecheck` | 通过 |
| `web` | `pnpm run lint` | 通过 |
| `web` | `pnpm run format` | 通过，脚本调用 `prettier --check .` |
| `web` | `pnpm run test` | 通过，41 个文件、292 项测试 |
| 仓库根 | `git diff --check` | 通过 |

`make check` 与 `make test` 的检查由表中的对应子命令执行。Python 命令按派发要求使用 `--no-sync`，避免重同步被运行中 `conflua.exe` 占用的虚拟环境。`pyproject.toml` 的 `testpaths` 只包含 `tests/unit`，因此单独运行 `tests/integration`。前端实际格式脚本为 `format`。

## 方案差异与验证边界

- `T01` 的实际迁移使用同一事务中的 `defer_foreign_keys`，重建后以 `pragma_foreign_key_check` 零违规断言结束。该实现已在总计划的 `T01` 接受记录中登记，本次复验确认数据保留、外键完整性和失败回滚。
- T04 的交付文件为本记录及任务文档的接收与交付章节。本次验证未发现需返工的缺陷。运行时交互证据来自自动化测试和 stub 复验，本次未运行真实 `agy` 或 Codex 服务的端到端演练。
