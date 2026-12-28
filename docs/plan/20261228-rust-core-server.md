# Plan / 计划：rust-core-server

最后修改时间: 2026-12-28 11:18:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 总蓝图：[20261228-pure-rust-evolution-assessment.md](../design/20261228-pure-rust-evolution-assessment.md)
- 意图文档：[20261228-rust-core-server.md](../intent/20261228-rust-core-server.md)（`Accepted`，Phase I Stage 2）
- 起始基线：`conflua/pure-rust @ 2bac52f1`（Stage 1 已验收提交）
- 覆盖验收标准：`A01`（旧库直开与双库一致性）、`A02`（核心 HTTP/SSE 与前端联调通过）、`A03`（桌面 D02 与 `/local/desktop/*` 契约通过）、`A04`（路径与安全红线）。

## Technical decisions / 技术设计与决策

1. **Workspace 预先定型（防并行锁文件撞车）**：
   - 在 Stage 2 启动前由主责统一注册 4 个新 crate：`crates/conflua-workspace`、`crates/conflua-desktop-host`、`crates/conflua-http`、`crates/conflua-server`，并预置全部共享依赖（复用 `Cargo.lock` 既有 `chrono`、`image`、`zip`、`tower-http`、`tokio-stream`、`sha2`、`regex`、`mime_guess` 等，确保零 OpenSSL 与核心大版本零重复）。
2. **领域与双库持久化层（`conflua-domain` + `conflua-storage`）**：
   - 100% 复刻 16 张表（`rooms`、`channels`、`sessions`、`member_groups`、`members`、`messages`、`message_mentions`、`message_group_mentions`、`message_recipients`、`deliveries`、`room_events`、`member_context_queries`、`member_context_messages`、`tasks`、`task_dependencies`、`alembic_version`）的 SQLite + PostgreSQL 双库仓储，直开存量真实 `conflua.db`；
   - 实现标准 13 字符 Crockford Base32 TSID 生成器（对齐 `tsidpy` + `CONFLUA_DATABASE__TSID_NODE`）、乐观锁/唯一约束冲突错误映射、消息高级筛选（`member_id`/`keyword`/`before_seq`/`after_seq`/时间范围等，精确对齐 `repositories/messages.py`）、任务 DAG 环检测、本地 `preferences.json`/`ui_order.json` 兼容未知旧字段读写，以及本地图片存储（用 `image` crate 校验格式与尺寸）与 Markdown 第三方 HTTPS 图片重写策略。
3. **只读文件工作台（`conflua-workspace`）**：
   - 100% 复刻 `application/workspace_files/` + `infrastructure/workspace_files/`：路径归一化、目录逃逸与符号链接越界拦截、二进制/超大文件截断保护、Git worktree 发现、Git status/branch/diff/log 只读查询。
4. **桌面宿主控制面与更新器（`conflua-desktop-host`）**：
   - 100% 复刻 `bootstrap/desktop/host/` 核心组件：`window_state.json` 读写与边界校验、单实例锁与 `runtime.json`/exit 标记、`tray` 动态角标 `image` PNG 渲染、`shell_actions`（系统打开目录/文件/编辑器等安全操作）、`exit_flow` 与 `update/`（GitHub Release 检查、SHA-256 校验、断点续传下载、Windows ZIP 原子替换与 macOS `.app` 原地替换、`portable-migration.json` 读写消除）。
5. **核心 HTTP/SSE 服务与无头/桌面双入口（`conflua-http` + `conflua-server` + `conflua-cli desktop-host`）**：
   - 基于 `axum` + `tower-http` 完整复刻核心协作 REST/SSE 路由（`rooms`、`channels`、`members`、`member_groups`、`sessions`、`messages`、`tasks`、`queue`、`deliveries`、`images`、`preferences`、`ui_order`、`workspace_files`、健康检查、静态 `web/dist` 托管与 SPA fallback）；
   - 精确复刻统一错误信封、HTTP 状态码、`X-Request-Id` 中间件与 `/local/desktop/*` 21 条路由四重守卫；
   - 通过清晰端口 trait（`RemoteAccessPort`、`RuntimeAdapterPort`）留出 Stage 3（`conflua-remote`）与 Stage 4（`conflua-runtimes`）接缝，保证未挂载外部运行时也能完整运行协作核心与黑盒对拍；
   - 交付无头 `conflua-server` 二进制，并将 `conflua-cli desktop-host --shell tauri` 升级对接真实 `conflua-http` 完整核心应用。

## Implementation steps / 实施步骤

1. **第 1 波（3 路完全零冲突并行）**：
   - **`T01`（`Rust开发-1`）**：`crates/conflua-domain` + `crates/conflua-storage` 全套领域模型、TSID、16 表双库仓储、消息高级检索、偏好/UI 排序/图片存储与单测。
   - **`T02`（`Rust开发-2`）**：`crates/conflua-workspace` 只读文件工作台 + Git 查询 + 路径逃逸安全单测，以及 `tests/contract/test_core_server_parity.py` 核心服务端跨语言黑盒对拍套件（先对 Python 服务端全绿）。
   - **`T03`（`Rust开发-3`）**：`crates/conflua-desktop-host` 桌面宿主组件（窗口状态、单实例锁、托盘角标 `image` 渲染、本地目录/壳动作、更新器含 Windows ZIP 原子替换与 macOS `.app` 原地替换、单测）。
2. **第 2 波（合流装配，依赖 `T01`–`T03`）**：
   - **`T04`（`Rust开发-1` 主导，`Rust开发-2` 协助路由/对拍修平）**：实现 `crates/conflua-http` 全部核心 REST/SSE 与 `/local/desktop/*` 路由、`crates/conflua-server` 无头服务入口、升级 `crates/conflua-cli/src/desktop_host.rs` 对接真实核心应用，并跑通全部 `tests/contract/`（含 `test_core_server_parity.py` 与既有 CLI/MCP/D02 用例直连 Rust 服务端 100% 全绿！）。
3. **第 3 波（独立验收，依赖 `T01`–`T04`）**：
   - **`T05`（`验收`）**：真实 diff 审计、全仓门禁、旧库直开实测、Python vs Rust 核心服务端双端全量黑盒对拍与 `docs/verification/20261228-rust-core-server.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1，工作目录 `conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `2bac52f1`），用户在频道 `0SNR3A7P40EW8` `seq: 11` 授权逐任务兑现与提交直至 Phase I 完成。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T11 | [T01-domain-and-dual-db-storage.md](../task/20261228-rust-core-server/T01-domain-and-dual-db-storage.md) | 无 | `conflua-domain` + `conflua-storage` 完整领域模型、TSID、16 表双库仓储、消息检索、偏好/UI 排序/图片存储（`A01`） |
| T02 | T12 | [T02-workspace-files-and-server-contracts.md](../task/20261228-rust-core-server/T02-workspace-files-and-server-contracts.md) | 无 | `conflua-workspace` 只读工作台与路径安全 + `tests/contract/test_core_server_parity.py`（先对 Python 绿）（`A02`、`A04`） |
| T03 | T13 | [T03-desktop-host-runtime-and-updater.md](../task/20261228-rust-core-server/T03-desktop-host-runtime-and-updater.md) | 无 | `conflua-desktop-host` 窗口/托盘/单实例/壳动作/Windows ZIP & macOS `.app` 更新器（`A03`） |
| T04 | T14 | [T04-http-sse-server-and-desktop-wiring.md](../task/20261228-rust-core-server/T04-http-sse-server-and-desktop-wiring.md) | `T01`、`T02`、`T03` | `conflua-http` 全核心 REST/SSE + `/local/desktop/*`、`conflua-server` 与 `conflua-cli desktop-host` 装配并跑通双端契约（`A01`–`A04`） |
| T05 | T15 | [T05-core-server-acceptance.md](../task/20261228-rust-core-server/T05-core-server-acceptance.md) | `T01`–`T04` | 独立 diff 审查、全仓门禁、旧库直开实测、双端对拍与验证报告（`A01`–`A04`） |

- 集成顺序与责任：`T01`、`T02`、`T03` 文件边界严格互不重叠，3 路同时全速推进；合流后由 `T04` 完成 HTTP/SSE 与双入口装配并过全量契约；最后由 `T05` 独立验收并由主责按 `/conflua:commit` 提交 Stage 2。

## Checks and review / 检查与审查记录

- 必跑门禁：`make check`、`cargo test --workspace --locked`、`cargo build --release -p conflua-server -p conflua-cli --locked`、双端 `pytest tests/contract -v`（覆盖 Python 服务 + Rust 服务）、`git diff --check`。
