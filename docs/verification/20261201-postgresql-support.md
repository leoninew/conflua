# 验证 · PostgreSQL 持久化支持
最后修改时间: 2026-12-01 19:50:00

## 审查状态

Accepted（实现与自动化验证通过；资源留存及验证边界见末节）。

## 意图与计划对齐

依据[意图](../intent/20261201-postgresql-support.md)、[总计划修订 3](../plan/20261201-postgresql-support.md)及频道 `seq: 3`、`seq: 5` 的实施授权，完成单实例服务端 PostgreSQL 支持。SQLite 继续默认使用原配置、原目录布局及启动迁移。MySQL 延后，SQLite 业务数据搬迁、多实例共享数据库及桌面包内置 PG 驱动均属于后续范围。

权威工作区为当前频道 worktree，交付基于 `1dd909c` 的共享未提交 diff。T01–T04 均已接受。T01 配置与引擎、T02 SQL-first 迁移与仓储、T03 请求切面与后台短事务已集成至 T04 服务入口；各 task 留存分阶段证据。

## 实际变更与偏差

| 层次 | 实际变更与目的 |
| --- | --- |
| 启动与配置 | 类型化后端和秘密 DSN；本地路径独立于数据库路径；`bootstrap/storage.py` 组合 SQLite/PG 的迁移与运行引擎。 |
| 持久化 | 独立 PostgreSQL Alembic 链，UTC 时间、稳定插入顺序、字面子串搜索、作用域及部分唯一约束；仓储共用 SQLAlchemy。 |
| 事务 | 现有请求事务和后台短事务打开会话时统一应用方言策略。PG 写事务用事务级 advisory lock，独立读事务用只读 `REPEATABLE READ`。外部 RPC 位于短事务之间。 |
| 交付 | 两套 Dockerfile 安装可选驱动。新增 wheel 的迁移资源打包及确定的包内定位，避免非 editable 安装依赖运行目录碰巧包含迁移文件。 |
| 维护 | README、迁移指南、架构说明及 SpecFlow 记录；保留配置和路径单测，并将两个原有启动替身更新为新装配入口。 |

修改范围符合四项任务。验证中发现原启动入口替身已过时，更新后 1095 项单测全部通过。两条链都有 `0001_baseline.py`，mypy 默认模块推断冲突；使用显式包基路径后两条迁移均检查通过。未增加业务端口或调整 HTTP/CLI/MCP 契约。

## 验收证据

| 标准 | 结果与证据 |
| --- | --- |
| A01 配置与启动 | PG16.14、18.6 的真实同步连接、重连、关闭、public 搜索路径及启动选项通过；无 TLS 的容器拒绝 `sslmode=require`；缺驱动、认证失败、重复私密查询参数及低于 PostgreSQL 16 的服务端版本给出脱敏/可诊断错误。配置、旧 SQLite 锁路径、桌面路径与启动装配由单测回归。 |
| A02 迁移与约束 | PG 专用空库重复迁移为唯一 head `postgresql_baseline_20261201`；真实主外键、作用域和部分唯一约束通过。空库启动和错误 revision 均拒绝，并提供迁移指引。SQLite head 仍为 `relax_session_runtime_20261129`。 |
| A03 查询与事务 | T02 真库查询往返通过。T03 用不同 backend PID 和 `pg_blocking_pids` 确认第二写者等待后，验证发号、幂等、事件分页、读快照、HTTP 409 回滚、唯一投递认领、回执回滚、RPC 等待期间其他写入及锁超时后的连接复用。详见 T02、T03。 |
| A04 交付与恢复 | 两服务端镜像完成真实构建及 PG/SQLite 启动检查。PG18 完成数据库归档和配套图片/worktree 文件恢复，按序号回读原消息、图片字节一致、worktree 的绝对路径及 Git HEAD 一致。 |

PG测试 在频道 `seq: 16` 独立验证 `postgres:16` 实报 16.14：空库拒绝启动、迁移命令两次退出 0、唯一 revision、完整 ASGI lifespan 下建房/建成员/绑定/发布均 201、seq 为 1，重启后 GET 200 且 ID 和正文一致。撤掉 PG 配置后从临时 SQLite 路径重跑通过。首次替身 cwd 与房间目录不一致触发 409，修正替身后通过；未修改产品代码规避校验。

## 命令与结果

后端使用已按锁文件安装的独立环境 `%TEMP%/conflua-pg-t01-20261201-01`。真库探针均从标准输入执行。

| 命令或入口 | 结果 |
| --- | --- |
| `python -m pytest -q` | 1104 passed。 |
| `python -m pytest -m integration tests/integration -q` | 19 passed（原有 SQLite 集成测试）。 |
| `ruff check .` / `ruff format --check .` | 全部通过，659 个文件已格式化。 |
| `mypy src tests` / `mypy migrations` | 333 / 5 个文件通过。 |
| `uv lock --check` / `git diff --check` | 通过。 |
| `corepack pnpm install --frozen-lockfile` 后运行 `typecheck`、`lint`、`format`、`test` | 前三项通过；50 个测试文件、361 项测试通过。 |
| `uv build --wheel` | 构建成功，归档内包含两套迁移脚本及 SQL；无编译缓存文件。 |
| `docker build -t conflua-pg-eval:20261201 -f Dockerfile .` | 成功。 |
| `docker build -t conflua-pg-eval-cn:20261201 -f Dockerfile.cn .` | 成功。 |
| 两镜像默认用户：`python -m conflua.migrate`、`build_app()`、导入 psycopg 和定位配置 | 在独立 PG16 容器和网络中通过。配置路径来自已安装包的 `migration_resources`，两个镜像的默认 SQLite 空库启动也通过。 |
| `dbtalk postgres dump` / `restore`，指定 `DBTALK_DSN_WANGM_POSTGRES` 及本次库名 | PG18 备份和恢复通过；HTTP 图片消息、图片字节、频道 worktree 和 Git HEAD 核对通过。 |

## 资源与验证边界

- 本功能未新增集成测试文件或持久真库夹具；原有 SQLite 集成测试保留。仓库内未保存真库探针脚本、DSN 或归档。
- 所有本轮一次性 PG 容器和镜像探针网络已移除；开发/验证镜像保留在本机。恢复探针通过 `TemporaryDirectory` 清理配套文件和归档；较早的一份临时 `.dump` 已移除。
- 指定 DSN 上的 `conflua_pg_support_20261201_5d2f` 与 `conflua_pg_restore_20261201_5d2f` 仍保留。已分别检查普通客户端连接为 0。用户授权了新建临时库测试；dbtalk-postgres skill 对删库另要求明确目标及删除授权，本轮未追加删除操作，也未终止其他连接。
- PG测试 报告其仓库外探针目录的递归清理被执行策略拒绝，两只 PG16 测试容器均已移除。
- Agent 使用受控替身，未连接真实 Codex/Antigravity 执行业务；默认服务镜像需要另外提供可用的 Agent CLI、登录凭据和工作区。桌面路径及生命周期有单测回归，本轮未重新构建桌面发行包或人工运行 GUI。
- 支持声明对应实际验证的 PostgreSQL 16.14 和 18.6，引擎启动要求 PostgreSQL 16 及以上版本。PostgreSQL 原生 `TEXT` 列拒绝 `NUL`（`\x00`）字节（见 `migrations/README.md`）。写事务仍全库串行，长写请求会增加等待；沿用现有短事务边界。恢复流程要求配套恢复本地文件并保持工作区绝对路径。

实现、自动化检查和真库验收通过，可供审查。工作区未暂存、未提交；部署者按迁移指南先迁移再启动。
