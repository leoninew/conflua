# Task / 子任务 T01：rust-workspace-and-poc

最后修改时间: 2026-12-28 10:42:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-backend-foundation-poc.md](../../intent/20261228-rust-backend-foundation-poc.md)、[20261228-rust-backend-foundation-poc.md](../../plan/20261228-rust-backend-foundation-poc.md)（修订 1）。
- 交付目标与验收：搭建根级 Cargo Workspace、`crates/conflua-domain`、`crates/conflua-storage`、`crates/conflua-cli`（PoC 四能力），接入 `Makefile` Rust workspace 质量门禁，满足 `A01`、`A03`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `Cargo.toml`、`Cargo.lock`
  - `desktop/Cargo.toml`（必要时移除重复 `desktop/Cargo.lock` 与重复 `[profile.release]`，严禁改动 `desktop/src/**` 业务逻辑）
  - `crates/conflua-domain/**`、`crates/conflua-storage/**`、`crates/conflua-cli/**`
  - `Makefile`（仅扩展 `check`/`test` 以覆盖全 workspace Rust 门禁，不破坏既有 target 与输出）
  - 本任务文档。
  - **严禁触碰**：`src/conflua/**`、`web/**`、`tests/**`、`scripts/**`、`migrations/**`、`packaging/**`。
- 实施步骤与检查入口：
  1. 建立根级 `Cargo.toml` workspace（`resolver = "2"`，`members = ["desktop", "crates/conflua-domain", "crates/conflua-storage", "crates/conflua-cli"]`），版本号与 `src/conflua/__init__.py`（`0.239.2`）及 `desktop/Cargo.toml` 保持一致；检查 `cargo tree -d` 避免 `tokio`/`rustls` 重复大版本。
  2. 实现 `crates/conflua-domain`：版本常量、标准 Error 信封模型、D02 sidecar 事件 DTO（`ready`/`error`/`stopped`）、配置路径基础类型。
  3. 实现 `crates/conflua-storage`：基于 `sqlx`（运行时查询，不启用 `macros`，`runtime-tokio` + `tls-rustls-ring` + `sqlite` + `postgres`）实现 SQLite WAL（`journal_mode=WAL`、`foreign_keys=ON`、`busy_timeout=5000`）与 PostgreSQL 连接抽象及 SQL-first 迁移器（内嵌或读取 `migrations/{sqlite,postgresql}/sql/` 4 个目录，按 Python Alembic 精确 revision ID 维护 `alembic_version` 表，支持建库、升级与幂等重跑，附 SQLite WAL 多任务并发写入单测）。
  4. 实现 `crates/conflua-cli`（二进制名 `conflua-cli`）：
     - `--version` / `-V`（输出与 Python `conflua --version` 一致，如 `conflua 0.239.2`）；
     - `migrate [-o json|text]`（遵循 `CONFLUA_PROFILE` / `CONFLUA_DATABASE__URL` / `~/.conflua/.env` 加载语义，输出 `{"backend": "...", "status": "..."}`，配置无效退出码 2、迁移失败退出码 5）；
     - `mcp`（轻量自研 JSON-RPC 2.0 stdio 分发器，支持 `initialize`、`notifications/initialized`、`tools/list`、`ping`，日志仅输出 `stderr`、`stdout` 严守纯 JSON-RPC）；
     - `desktop-host --shell tauri`（非法 `--shell` 返回非零退出码；启动 `axum` 绑定 `127.0.0.1:0` 或指定端口，输出单行 JSON Lines `{"event":"ready","url":...,"desktopToken":...,"activationToken":...}`，提供 `/healthz`、受四重守卫保护的 `/local/desktop/shell` 与 `/local/desktop/shutdown`，支持 stdin EOF 或 `/local/desktop/shutdown` 触发优雅退出并输出 `{"event":"stopped"}`）。
  5. 更新 `Makefile`：`check` 中 `cargo fmt --all --check` 与 `cargo clippy --workspace --all-targets -- -D warnings`，`test` 中 `cargo test --workspace --locked`。
  6. 必跑检查：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`、`cargo build --release -p conflua-cli --locked`、`git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `c0309a96`）；Toolchain：`rustc 1.98.1` / `cargo 1.98.1`（macOS arm64）。
- 实际变更与偏差：
  - 根级 `Cargo.toml` / `Cargo.lock`：`resolver = "2"`，统一版本号 `0.239.2`，根 `[profile.release]` 配置 `strip = "symbols"`、`lto = "thin"`，纳入 `desktop`、`crates/conflua-domain`、`crates/conflua-storage`、`crates/conflua-cli`。
  - `desktop/Cargo.toml`：移除重复 `[profile.release]`，保留字面 `version = "0.239.2"` 以兼容 `scripts/version_calc.py` 正则；删除重复 `desktop/Cargo.lock`；未改动 `desktop/src/**`。
  - `crates/conflua-domain`：实现 `APP_NAME` / `VERSION` / `cli_version_line()`（对齐 Python Click 输出 `conflua, version 0.239.2`）、`SuccessEnvelope` / `ErrorEnvelope` / `ErrorDetail`、`SidecarEvent` / `ReadyPayload` / `WindowGeometry` / `ErrorPayload` / `shell_messages`（`zh-CN` / `en`）、`AppPaths` 与路径解析。
  - `crates/conflua-storage`：`sqlx = "0.8"`（`default-features = false`，禁用 `macros`，启用 `runtime-tokio`、`tls-rustls-ring`、`sqlite`、`postgres`），SQLite 连接默认 `WAL` + `foreign_keys=ON` + `busy_timeout=5000`；实现 SQLAlchemy/标准 URL 归一化与密钥脱敏；通过 `include_str!` 内嵌 `migrations/{sqlite,postgresql}/sql/0001..0004/*.up.sql`，按真实 Alembic 4 步 revision ID 维护 `alembic_version`（列宽统一 `VARCHAR(255)`，SQLite head 为 `sqlite_channel_base_branch_20261215`，PostgreSQL head 为 `postgresql_channel_base_branch_20261215`），支持建库、增量升级、幂等重跑与未知 revision 报错，并附 16 并发任务 WAL 写入单测。
  - `crates/conflua-cli`（二进制名 `conflua-cli`，release 体积 `8.0M`）：
    - `--version` / `-V`：输出 `conflua, version 0.239.2`；
    - `migrate`：全局 `-o json|text` 同时支持前置与后置，按 `CONFLUA_PROFILE` / `CONFLUA_DATABASE__URL` / `~/.conflua/.env` 加载，成功输出 Python `ApiResult` 结构（`{"requestId":null,"data":{"backend":"sqlite","status":"migrated"}}`），坏配置退出码 `2`、迁移失败退出码 `5` 并在 `stderr` 输出错误信封；
    - `mcp`：轻量自研 JSON-RPC 2.0 stdio 分发器，支持 `initialize`、`notifications/initialized`、`ping`、`tools/list`（含 `member_catalog` 标准工具定义），日志仅写 `stderr`，`stdout` 零杂音；
    - `desktop-host --shell tauri`（可选 `--parent-pid` / `--updater-mode` / `--port`）：非法 `--shell` 返回退出码 `2`；监听 `127.0.0.1:<port>`（支持 `CONFLUA_SERVER__PORT=0`，未设时默认 `0`），`stdout` 输出紧凑单行 JSON Lines `{"event":"ready",...}`（含全部 12 键与 `window` 7 键），提供 `/healthz` 与受四重守卫（loopback IP + Host + Origin + `X-Conflua-Desktop-Token` 常量时间比对）保护的 `/local/desktop/shell` 和 `/local/desktop/shutdown`（违例统一返回 `403`），支持 HTTP shutdown、`stdin` EOF、parent watchdog 与 Ctrl-C 优雅退出并输出 `{"event":"stopped"}`。
  - `Makefile`：`check` 升级为 `cargo fmt --all $(CARGO_FMT_ARGS) && cargo clippy --workspace --all-targets -- -D warnings`，`test` 升级为 `cargo test --workspace --locked`。
  - 偏差说明：原计划文档曾简写 head revision 为 `0004_channel_base_branch`，实际以 `migrations/{sqlite,postgresql}/versions/*.py` 中的精确 revision ID（`sqlite_channel_base_branch_20261215` / `postgresql_channel_base_branch_20261215`）为准。
- 检查结果：
  - `cargo fmt --all --check`：通过（exit 0）。
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（exit 0）。
  - `cargo test --workspace --locked`：通过（exit 0；共 73 passed / 0 failed：`conflua-domain` 8、`conflua-storage` 11、`conflua-cli` 7、`conflua-desktop` 47）。
  - `cargo build --release -p conflua-cli --locked`：通过（exit 0，产物体积 `8.0M`）。
  - `git diff --check`：通过（exit 0）。
  - 黑盒契约套件 `CONFLUA_CONTRACT_CMD="$PWD/target/release/conflua-cli" CONFLUA_CONTRACT_POC=1 uv run --locked --no-sync pytest tests/contract -v`：7 passed in 0.79s（exit 0）。
  - `cargo tree -d` 观察：全 workspace 与 `conflua-cli` 中均**无** `tokio`、`rustls`、`ring`、`hyper`、`http`、`sqlx`、`axum`、`serde`、`url` 多版本冲突；`conflua-cli` 仅存在 3 组传递依赖多版本（`getrandom` 0.2.17/0.4.4、`hashbrown` 0.15.5/0.17.2、`webpki-roots` 0.26.11/1.0.12，后者来自 `sqlx-core 0.8.6`）。
- 风险与阻塞：
  - `scripts/version_calc.py` 仍引用旧路径 `desktop/Cargo.lock`（因 `scripts/**` 不在 `T01` 可写范围，未改动，建议后续阶段同步至根 `Cargo.lock`）。
  - PostgreSQL 在线迁移路径已通过编译与 URL/schema 单测，本机无 PG 实例实测留待后续环境验证；Windows x64 实机验证亦待 CI/Windows 补齐。
