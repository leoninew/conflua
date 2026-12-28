# Plan / 计划：rust-backend-foundation-poc

最后修改时间: 2026-12-28 10:33:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 总蓝图：[20261228-pure-rust-evolution-assessment.md](../design/20261228-pure-rust-evolution-assessment.md)
- 意图文档：[20261228-rust-backend-foundation-poc.md](../intent/20261228-rust-backend-foundation-poc.md)（`Accepted`，Phase I Stage 0）
- 覆盖验收标准：`A01`（Workspace 与门禁共存）、`A02`（黑盒契约双端通过）、`A03`（双数据库驱动选型实测闭环）、`A04`（量化基准与 Go/No-Go 结论）。

## Technical decisions / 技术设计与决策

1. **Cargo Workspace 组织（解 `Q03`）**：
   - 在仓库根建立统一 `Cargo.toml` workspace，纳入既有 `desktop` 及首批后端 crates：`crates/conflua-domain`、`crates/conflua-storage`、`crates/conflua-cli`（直接采用最终目标 crate 名，Stage 1 起无缝演进零抛弃）。
   - 统一使用根级 `Cargo.lock`（移除冗余 `desktop/Cargo.lock`），保持 `desktop/` 现有 `cargo fmt`、`cargo clippy --all-targets -- -D warnings`、`cargo test --locked` 全部兼容，并将全 workspace Rust 门禁纳入 `Makefile` `check` / `test`。
   - `Cargo.toml` workspace profile 开启 `strip = "symbols"`、`lto = "thin"`（与 `desktop/Cargo.toml` 一致，防止重复声明 warning）。
2. **双数据库访问层选型（解 `Q01`）**：
   - 采用 **`sqlx`（运行时查询，不启用编译期 `macros`，启用 `runtime-tokio`、`tls-rustls-ring`、`sqlite`、`postgres`）** + 显式 `DbBackend` / `DbPool` enum 分发，复用 `migrations/{sqlite,postgresql}/sql/0001..0004/*.up.sql`。
   - SQL-first 迁移器兼容既有 `alembic_version` 表（`version_num VARCHAR(32) NOT NULL PRIMARY KEY`），支持建库、增量升级、幂等重跑，且保持与 Python Alembic `0004_channel_base_branch` 完全一致的 revision ID。
   - SQLite 连接默认配置 `PRAGMA journal_mode = WAL`、`PRAGMA foreign_keys = ON`、`PRAGMA busy_timeout = 5000`，在 `T03` 执行多线程并发写入压测验证。
3. **stdio MCP 协议层选型（解 `Q02`）**：
   - 采用轻量自研 JSON-RPC 2.0 stdio 分发器（基于 `serde` + `serde_json` + `tokio::io`），保证零重依赖、协议字段 100% 可控、日志严格走 `stderr` 不污染 `stdout`。
4. **D02 `desktop-host` 与 `/local/desktop/*` 最小契约**：
   - `conflua-cli desktop-host --shell tauri` 支持与 Python 一致的启动参数、文件日志隔离（不污染 stdout）、`axum` 绑定 `127.0.0.1:0`（或指定端口）、输出紧凑单行 JSON Lines `{"event":"ready",...}`、响应 `stdin` EOF 或 `/local/desktop/shutdown` 优雅退出并输出 `{"event":"stopped"}`、非法 `--shell` 返回非零退出码；
   - 实现 `/local/desktop/shell` 与 `/local/desktop/shutdown` 的四重安全守卫（loopback 地址、Host 校验、Origin 校验、`X-Conflua-Desktop-Token` 校验）。
5. **跨语言黑盒契约测试与基准脚本**：
   - 新增独立 `tests/contract/`（不干扰现有 `tests/unit/`，默认通过环境变量 `CONFLUA_CONTRACT_BIN` 切换 Python 或 Rust 二进制），覆盖 `--version`、`migrate`（SQLite）、`mcp` stdio 握手、`desktop-host` D02 握手/退出及 `/local/desktop/*` 四重守卫；
   - 新增 `scripts/bench_rust_poc.py`，采集并对比 Python vs Rust PoC 的二进制体积、冷启中位数（`--version`、`migrate`、`mcp`）、空载 RSS 与 WAL 并发耗时。

## Implementation steps / 实施步骤

1. **`T01`（并行）**：搭建根级 Cargo Workspace + `conflua-domain` + `conflua-storage`（SQL-first 迁移器）+ `conflua-cli`（PoC 4 子命令 + 四重守卫）+ Rust 单测 + `Makefile` 门禁接入。
2. **`T02`（并行）**：编写 `tests/contract/` 黑盒契约套件（先对现有 Python 版全绿验证）与 `scripts/bench_rust_poc.py` 基准实测脚本。
3. **`T03`（合流独立验收）**：审查 `T01`+`T02` 真实 diff，双端实跑 `tests/contract/`（Python 与 Rust PoC）、`make check` / `make test`、`cargo tree -d`、release 编译与 `scripts/bench_rust_poc.py`，产出 `docs/verification/20261228-rust-backend-foundation-poc.md` 与 Go/No-Go 结论。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1，工作目录 `conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `c0309a96`），用户在频道 `0SNR3A7P40EW8` `seq: 11` 授权逐任务兑现与提交直至 Phase I 完成。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T2 | [T01-rust-workspace-and-poc.md](../task/20261228-rust-backend-foundation-poc/T01-rust-workspace-and-poc.md) | 无 | Cargo Workspace、`conflua-{domain,storage,cli}` PoC、Rust 单测与 `Makefile` 门禁（`A01`、`A03`） |
| T02 | T3 | [T02-blackbox-contract-and-bench.md](../task/20261228-rust-backend-foundation-poc/T02-blackbox-contract-and-bench.md) | 无 | `tests/contract/` 跨语言黑盒契约测试套件（Python 先绿）与 `scripts/bench_rust_poc.py`（`A02`、`A04`） |
| T03 | T4 | [T03-poc-acceptance-and-benchmark.md](../task/20261228-rust-backend-foundation-poc/T03-poc-acceptance-and-benchmark.md) | `T01`、`T02` | 双端对拍实测、全仓门禁、量化基准报告与 `docs/verification/20261228-rust-backend-foundation-poc.md` Go/No-Go 结论（`A01`–`A04`） |

- 集成顺序与责任：`T01` 与 `T02` 文件边界零重叠完全并行；两者完成后由主责核对真实 diff，再由 `T03` 独立运行全量门禁与双端对拍并落盘验证报告，通过后由主责按 `/conflua:commit` 创建 Stage 0 规范提交。

## Checks and review / 检查与审查记录

- 必跑门禁：`make check`、`make test`、`cargo test --workspace --locked`、`uv run --locked --no-sync pytest tests/contract`（Python 与 Rust PoC 双端）、`uv run --locked --no-sync python scripts/bench_rust_poc.py`、`git diff --check`。
- 剩余风险：本机为 macOS arm64，Windows x64 实机数据需在后续推送至 GitHub Actions CI 或 Windows 环境补齐，验证报告须如实区分本机实测项与待 Windows 补测项。
