# Verification / 验证：rust-cli-and-mcp

最后修改时间: 2026-12-28 11:14:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与工作区**：`conflua-pure-rust`（分支 `conflua/pure-rust`，起始基线 `386e3ada`），验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），Rust 工具链 `rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`。按约束未改动代码，未执行 `git commit` / `git push`。
- **真实 Diff 与红线审计**：
  - `git diff 386e3ada --stat`：`7 files changed, 868 insertions(+), 349 deletions(-)`，改动集中在 `Cargo.toml`、`Cargo.lock`、`crates/conflua-cli/Cargo.toml`、`crates/conflua-cli/src/main.rs`、`crates/conflua-cli/src/mcp.rs`（移除旧 PoC 单文件）、`tests/contract/conftest.py`、`tests/contract/test_mcp_stdio.py`。
  - 新增文件严格限于 `crates/conflua-cli/src/{client,commands,local,mcp}/**`、`tests/contract/test_cli_parity.py` 及本阶段工程文档（`docs/plan/`、`docs/task/`、`docs/verification/`）。
  - **业务目录零改动核验**：`git status --porcelain -- src/conflua web desktop/src migrations packaging` 返回空，确认 Python 生产代码、Web 前端、Tauri Rust 业务逻辑、SQL 迁移文件与打包定义**零改动**。
  - **路径与凭据扫描**：全量扫描所有新增/修改文本文件，无私人绝对路径或密钥/凭据泄露。
- **关键逻辑抽查结果**：
  - **TLS 与依赖合规**（[`Cargo.toml`](../../Cargo.toml)）：`reqwest 0.13` 显式配置 `default-features = false, features = ["rustls-no-provider", "json", "multipart"]`，共享工作区 `rustls 0.23` (`ring`)，零 OpenSSL 与 `aws-lc-rs`。
  - **HTTP 客户端契约**（[`crates/conflua-cli/src/client/mod.rs`](../../crates/conflua-cli/src/client/mod.rs)）：`validate_base_url` 严格限制 `http`/`https` 并拒绝凭据/query/fragment（exit 2）；`redirect::Policy::none()` 禁止自动重定向；loopback URL 显式 `.no_proxy()` 防本机代理干扰；三档超时（15s/60s/120s + `CONFLUA_HTTP_TIMEOUT`）；loopback `ConnectionRefused` 检测 `~/.conflua/desktop.lock`（使用标准库 `File::try_lock`）输出与 Python 一致的中文提示；HTTP 错误映射精确对齐退出码 `2/3/4/5`、写操作 `outcome`（`rejected`/`unknown`）、`session_model_unavailable` recovery 翻译与 `member_update_partial` `details` 透传。
  - **离线与本地工具**（[`crates/conflua-cli/src/local/worktree.rs`](../../crates/conflua-cli/src/local/worktree.rs) 等）：复刻 Windows 保留名与 Git ref 命名校验、主仓根目录解析、同级路径推导、已存在目录/分支返回 exit 3，并实现 `codex` / `agy` 本地诊断及 `codex_queue_list` 供 MCP 复用。
  - **55 工具 stdio MCP**（[`crates/conflua-cli/src/mcp/mod.rs`](../../crates/conflua-cli/src/mcp/mod.rs)、[`dispatch.rs`](../../crates/conflua-cli/src/mcp/dispatch.rs)）：完整覆盖 21 个 `UNSCOPED_TOOLS` + 33 个 `channel_id` 作用域工具 + 1 个本地免会话工具 `codex_queue_list`（共计 55 工具）；`Commands::Mcp` 不把 `CODEX_THREAD_ID`/`ANTIGRAVITY_CONVERSATION_ID` 注入全局 `client.session_id`，而是在每次 `tools/call` 时按 `_meta.{threadId,conversationId,sessionId}` → `client.session_id` → `ANTIGRAVITY_CONVERSATION_ID` 解析；33 个严格/本地/任务工具校验未知参数返回 `-32602`；`stdout` 严守纯 JSON-RPC 单行响应，日志严格走 `stderr`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | **通过** | 完整 15 个可见顶层命令（`agy`/`channel`/`codex`/`delivery`/`image`/`mcp`/`member`/`message`/`migrate`/`preferences`/`queue`/`room`/`session`/`task`/`worktree`）与隐藏 `desktop-host` 全部就位；`tests/contract/test_cli_parity.py` 直连真实 Python FastAPI 服务端双端 100% 通过，覆盖 `--help` 命令集、前后置 `-o json`、`preferences`/`room`/`channel`/`member`/`task`/`queue`/`message` 完整 CRUD 与退出码 `2/3/4/5`；`conflua-cli` 含 24 项 Rust 单测（含 `Cli::command().debug_assert()` 与 mock HTTP 验证）。 |
| A02 | **通过** | **不设 `CONFLUA_CONTRACT_POC`** 运行双端全量 `tests/contract/`：Python CLI **13/13 passed**（`16.55s`），Rust CLI **13/13 passed**（`5.04s`）。此外独立执行了 Python vs Rust 实时 `initialize` + `tools/list` 全量深度 JSON 比对：`instructions` 完全一致、`capabilities` 完全一致、全部 **55 个工具的完整对象（`name`/`description`/`annotations`/`inputSchema`/`$defs`/`required`）深度差异数为 `0`**；端到端 `tools/call` 闭环、缺会话 `session_required`、`codex_queue_list` 免会话本地校验与 `stdout` 零杂音全部通过。 |
| A03 | **通过（macOS 实测；Windows/PG 在线待补验）** | SQLite 离线 `migrate -o json`（建库、16 表、`alembic_version=sqlite_channel_base_branch_20261215`、幂等重跑、坏 DSN 退出码 2/5）与离线 `worktree create`（真实临时 Git 仓库创建 `conflua/demo` 与冲突检测）双端黑盒测试均通过；`codex`/`agy` 覆盖参数校验、错误码退出路径与 `codex_queue_list` 缺失目录校验。PostgreSQL 在线迁移与 Windows 实机 `worktree`/`codex`/`agy` 联调因本机环境限制列为待补验项。 |
| A04 | **通过（macOS 实测全部大幅过线；Windows 待补验）** | macOS arm64 独立实测：全量 55 工具 + 完整 CLI + HTTP 客户端的 `target/release/conflua-cli` 单二进制体积 **`10.70 MiB`**（`11,216,736 bytes`），`otool -L` 仅链接 5 个 macOS 系统库（零 OpenSSL/外部动态库），`--version` 中位数 **`5.71 ms`**（`< 20 ms`），全量 55 工具 `mcp` stdio 握手 **`6.89 ms`**（`< 20 ms`），`desktop-host` 空载 RSS **`9.14 MiB`**。Windows x64 实机冷启、体积及 PE Console 子系统（subsystem = 3）核验列为待补验项。 |

## Benchmark & build evidence / 体积、依赖与冷启基准实测

### 1. Python CLI vs Rust CLI 独立对照实测（macOS arm64）

- 运行命令：`uv run --locked --no-sync python scripts/bench_rust_poc.py --rust-bin "$PWD/target/release/conflua-cli" --warmup 1 --runs 5`
- 环境：`Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），隔离 `/tmp` + 临时 `HOME`，1 次预热 + 5 次正式采样取中位数。

| 指标 | Python CLI（venv） | Rust CLI（全量 55 MCP + 16 命令） | 提升倍数（Py / Rust） | `A04` 门槛与判定 |
| --- | ---: | ---: | ---: | --- |
| 单二进制体积 | `N/A (venv)`（PyInstaller 基线 `~94 MiB`） | **`10.70 MiB`**（`11,216,736 bytes`） | 较 PyInstaller 降幅 `~88.6%` | 体积可控（**过线**） |
| `--version` 冷启（ms） | `176.59`（min `176.04`, max `178.41`） | **`5.71`**（min `5.60`, max `6.08`） | **`30.93x`** | `< 20 ms`（**大幅过线**） |
| 离线 `migrate -o json`（ms） | `557.17`（min `555.70`, max `560.70`） | **`10.75`**（min `10.38`, max `11.14`） | **`51.83x`** | 显著过线 |
| 全量 55 工具 `mcp` stdio 握手（ms） | `463.91`（min `459.12`, max `464.60`） | **`6.89`**（min `6.77`, max `7.32`） | **`67.33x`** | `< 20 ms`（**大幅过线**） |
| `desktop-host` D02 就绪（ms） | `1015.78`（min `975.01`, max `1058.68`） | **`8.84`**（min `8.54`, max `10.91`） | **`114.91x`** | 显著过线 |
| `desktop-host` 空载 RSS（MiB） | `248.41`（min `167.69`, max `258.67`） | **`9.14`**（min `9.11`, max `9.16`） | **`27.18x`** | 显著过线 |

### 2. 动态库审计与依赖树去重

| 检查项 | 实测结果 |
| --- | --- |
| `cargo build --release -p conflua-cli --locked` | 通过（热缓存 `0.37 s`，产物 `11,216,736 bytes` / `10.70 MiB`） |
| `otool -L target/release/conflua-cli` | 仅链接 5 个 macOS 系统库：`CoreFoundation`、`SystemConfiguration`、`Security`、`libiconv.2.dylib`、`libSystem.B.dylib`（**零 OpenSSL、零 libsqlite3/libpq、零外部动态库**） |
| `cargo tree -d -p conflua-cli --depth 0` | 仅 4 组轻量传递依赖多版本：`base64` (`0.22.1`/`0.23.1`)、`getrandom` (`0.2.17`/`0.4.4`)、`hashbrown` (`0.15.5`/`0.17.2`)、`webpki-roots` (`0.26.11`/`1.0.12`) |
| 全 workspace 重型 crate 去重检查 | **零** `tokio` / `rustls` / `ring` / `hyper` / `http` / `sqlx` / `axum` / `url` / `tower` / `reqwest` 版本冲突，且**零 `openssl` / `aws-lc`** |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | **通过**（exit 0，零输出） |
| `make check` | **通过**（exit 0：`mypy src tests` 546 文件、`mypy migrations` 10 文件、`mypy scripts/...` 6 文件、`ruff check .`、`ruff format --check .` 1409 文件、`web` `vue-tsc`/`eslint`/`prettier`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿） |
| `cargo test --workspace --locked` | **通过**（exit 0：**90 passed, 0 failed**：`conflua-cli` 24、`conflua-desktop` 47、`conflua-domain` 8、`conflua-storage` 11） |
| `uv run --locked --no-sync pytest tests/contract -v`（Python CLI，无 PoC 开关） | **通过**（exit 0：**13 passed in 16.55s**） |
| `CONFLUA_CONTRACT_CMD="$PWD/target/release/conflua-cli" uv run --locked --no-sync pytest tests/contract -v`（Rust CLI，无 PoC 开关） | **通过**（exit 0：**13 passed in 5.04s**） |
| Python vs Rust 全量 55 工具 `initialize` + `tools/list` 深度 JSON diff | **通过**（`instructions`、`capabilities` 及全部 55 工具完整定义 **0 diffs**） |
| `uv run --locked --no-sync python scripts/bench_rust_poc.py --rust-bin "$PWD/target/release/conflua-cli" --warmup 1 --runs 5` | **通过**（exit 0：`10.70 MiB`、`--version` `5.71 ms`、55 工具 `mcp` `6.89 ms`、RSS `9.14 MiB`） |
| Windows x64 实机编译、PE subsystem = 3、黑盒契约与基准 | **未运行（环境限制）**：本机为 macOS arm64，待推送分支后在 GitHub Actions Windows runner 或 Windows 主机补验 |
| PostgreSQL 在线迁移与活跃 Codex/Agy daemon 实机联调 | **未运行（环境限制）**：本机无运行中 PG 实例与独立测试 daemon，相关路径已完成编译与离线错误/参数单测，待对应环境补验 |

## Findings & Conclusion / 检出项与结论

- **P0（阻塞缺陷）**：无。
- **P1（高危缺陷）**：无。
- **P2（非阻塞工程建议，供后续阶段持续加固）**：
  1. **契约测试深度 Schema 防漂移加固**（[`tests/contract/test_mcp_stdio.py:113-117`](../../tests/contract/test_mcp_stdio.py)）：当前 `_normalize_tool_contract` 校验 4 个 `annotations` 布尔值、顶层 `properties` 键列表与 `required` 列表。因 [`crates/conflua-cli/src/mcp/catalog.json`](../../crates/conflua-cli/src/mcp/catalog.json) 为静态内嵌文件（本轮独立深度 diff 已证实与 Python 0 差异），建议后续将自动化断言升级为包含属性类型/枚举/嵌套 `$defs` 的深层 `inputSchema` 校验，防止后续修改 Python `mcp.py` 时产生隐性漂移。
  2. **其余 40 个 MCP 工具的端到端 `tools/call` 覆盖**：当前黑盒端到端闭环已实测 15 个高频核心读写工具，其余涉及成员迁移/图片上传/归档/群组管理/外部运行时的工具现由静态分发覆盖单测与 `ConfluaClient` mock HTTP 单测覆盖，可随 Stage 2–4 逐步扩充端到端回归用例。
- **验收结论**：**Accepted（通过，可收口提交 Stage 1 并推进 Stage 2）**。Stage 1 在 macOS arm64 全部核心验收项（`A01`–`A04`）均以优异指标独立复验通过，双端无 PoC 开关全量契约 13/13 绿灯且 55 MCP 工具完整 Schema 深度零差异；Windows x64 实机验证（含 PE subsystem = 3）与 PostgreSQL 在线实测已如实列入待补验清单。
