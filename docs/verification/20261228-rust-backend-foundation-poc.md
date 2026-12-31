# Verification / 验证：rust-backend-foundation-poc

最后修改时间: 2026-12-28 10:53:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与工作区**：`conflua-pure-rust`（分支 `conflua/pure-rust`，起始基线 `c0309a96`），验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），Rust 工具链 `rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`。按约束未执行 `git commit` / `git push`。
- **真实 Diff 与红线审计**：
  - `git diff c0309a96 --stat`：`9 files changed, 111 insertions(+), 5845 deletions(-)`（含移除冗余 `desktop/Cargo.lock` 5,801 行），修改文件严格限于 `.gitignore`、`Makefile`、`desktop/Cargo.toml`、`desktop/Cargo.lock`（删除）、`scripts/desktop_build.py`、`scripts/release.py`、`scripts/version_calc.py`、`tests/unit/packaging/test_release.py`、`tests/unit/packaging/test_version_calc.py`。
  - 新增文件严格限于 `Cargo.toml`、`Cargo.lock`、`crates/conflua-{domain,storage,cli}/**`、`tests/contract/**`、`scripts/bench_rust_poc.py` 及本阶段工程文档（`docs/plan/`、`docs/task/`、`docs/verification/`）。
  - **业务目录零改动核验**：`git status --porcelain -- src/conflua web desktop/src migrations packaging` 返回空，确认 Python 生产代码、Web 前端、Tauri Rust 业务逻辑、SQL 迁移文件与打包资产定义**零改动**。
  - **路径与凭据扫描**：全量扫描所有新增/修改文本文件，无私人绝对路径（如本机用户主目录）与密钥/凭据泄露（仅 `crates/conflua-domain/src/config.rs:90` 含单测虚构样例路径 `/home/u/.conflua`）。
  - **Alembic revision ID 逐字对齐**：核验 `crates/conflua-storage/src/migrations.rs` 与 `migrations/{sqlite,postgresql}/versions/0001..0004*.py` 全部 8 组 `revision`/`down_revision` 100% 逐字一致（SQLite head：`sqlite_channel_base_branch_20261215`；PostgreSQL head：`postgresql_channel_base_branch_20261215`）。
- **子任务交付合流核验**：
  - **`T01`（频道 `T2`，Cargo Workspace 与 Rust PoC）**：根级 `Cargo.toml` / `Cargo.lock` 纳入 `desktop` 与 `crates/conflua-{domain,storage,cli}`；`conflua-storage` 采用 `sqlx 0.8` 运行时查询（禁用编译期 `macros`）；`conflua-cli` 交付 `--version`、`migrate`、`mcp`、`desktop-host --shell tauri` 及 `/local/desktop/*` 四重安全守卫（loopback IP + Host + Origin + `X-Conflua-Desktop-Token` 常量时间比对）；`Makefile` 门禁已切换为全 workspace。
  - **`T02`（频道 `T3`，跨语言黑盒契约与基准脚本）**：`tests/contract/`（7 条用例，支持 `CONFLUA_CONTRACT_CMD` 与 `CONFLUA_CONTRACT_POC=1`）与 `scripts/bench_rust_poc.py` 全部在隔离 `/tmp` + 临时 `HOME` 运行，零污染工作区。
  - **主责根级集成胶水**：`.gitignore` 忽略 `/target/`；`scripts/desktop_build.py` 兼容 workspace 根 `target/release` 与旧 `desktop/target/release`；`scripts/version_calc.py` 与 `scripts/release.py` 同步更新根 `Cargo.toml` / `Cargo.lock` 及全部 workspace crate 版本，`tests/unit/packaging` 144/144 通过。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | **通过** | 根级 Cargo Workspace 与 `desktop/` 协同构建零冲突；`make check`（含 `mypy`、`ruff check/format`、`web typecheck/lint/format`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`）与 `git diff --check` **全绿**；`cargo test --workspace --locked` **73/73 通过**（`conflua-desktop` 47、`conflua-storage` 11、`conflua-domain` 8、`conflua-cli` 7）；`tests/unit/packaging` **144/144 通过**。既有 `make test` 中检出 2 条基线 `c0309a96` 既有无关失败（详见下表，对应目录本轮零改动）。 |
| A02 | **通过** | 语言无关黑盒契约套件 `tests/contract/` 双端独立实跑 **100% 全绿**：Python 后端 **7/7 passed**（`27.52s`，含 55 个 MCP 工具断言），Rust PoC（`CONFLUA_CONTRACT_CMD=$PWD/target/release/conflua-cli CONFLUA_CONTRACT_POC=1`）**7/7 passed**（`2.79s`）。覆盖 `--version`、`migrate -o json` 首次建库/16 表/`alembic_version`/幂等重跑/坏 DSN 错误信封与退出码、`mcp` stdio JSON-RPC 握手与 stdout 纯净、`desktop-host` 非法 `--shell` 拒绝、D02 `ready` 全字段、`/local/desktop/shell` 守卫、HTTP shutdown 与 stdin EOF 双退出路径及 token 日志防泄露。 |
| A03 | **通过（PG 在线待补测）** | **拍板采用 `sqlx 0.8`（运行时查询，禁用 `macros`，启用 `runtime-tokio` + `tls-rustls-ring` + `sqlite` + `postgres`）**：① SQLite bundled 零外部动态库依赖，`otool -L target/release/conflua-cli` 仅链接 4 个 macOS 系统库（`CoreFoundation`、`SystemConfiguration`、`libiconv.2.dylib`、`libSystem.B.dylib`），零 OpenSSL/libsqlite3/libpq 动态依赖；② WAL 模式、`foreign_keys=ON`、`busy_timeout=5000` 及 16 并发任务 × 25 写入（400 行）WAL 压测 `0.17s` 100% 成功；③ 旧库 `alembic_version`（从 `0001_baseline` 增量升级至 `sqlite_channel_base_branch_20261215`、幂等重跑、未知 revision 报错）全部通过单测；④ `cargo tree -d` 验证全 workspace **零** `tokio`/`rustls`/`ring`/`hyper`/`http`/`sqlx`/`axum`/`url`/`tower`/`reqwest` 多版本冲突。PostgreSQL 已完成编译、SQL 分割器（含 `$tag$` 美元引号）、URL 归一化/密钥脱敏与 schema 校验单测，在线 PG 实例迁移留待后续 PG 环境补测。 |
| A04 | **通过（macOS 实测全部大幅过线；Windows 待补测）** | macOS arm64 独立实测结果全面超越参考过线门槛（详表见下文）：Rust PoC release 二进制 `7.95 MiB`（`8,340,400 bytes`），`--version` `6.64 ms`（`< 30 ms`）、`mcp` stdio 握手 `6.46 ms`（`< 30 ms`）、`desktop-host` 空载 RSS `7.95 MiB`（`< 30 MiB`），对比当前 PyInstaller 解压 `~94 MiB` 单侧瘦身 `~91.5%`（预计桌面整包降幅远超 `>= 50%`）；开发态增量编译 `1.21 s`，发布态带 `lto = "thin"` 增量重编 `40.64 s`。Windows x64 实机数据因本机环境限制列为待补测项。 |

## Benchmark & build evidence / 量化基准与编译实测

### 1. Python vs Rust PoC 独立对照实测（macOS arm64）

- 运行命令：`uv run --locked --no-sync python scripts/bench_rust_poc.py --rust-bin "$PWD/target/release/conflua-cli" --warmup 1 --runs 5`
- 环境：`Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），隔离 `/tmp` + 临时 `HOME`，1 次预热 + 5 次正式采样取中位数。

| 指标 | Python（venv） | Rust PoC（`conflua-cli`） | 提升倍数（Py / Rust） | `A04` 门槛与判定 |
| --- | ---: | ---: | ---: | --- |
| 二进制体积 | `N/A (venv)`（PyInstaller 基线解压 `~94 MiB`） | **`7.95 MiB`**（`8,340,400 bytes`） | 较 PyInstaller 降幅 `~91.5%` | 预计整包降幅 `>= 50%`（**大幅过线**） |
| `--version` 冷启中位数（ms） | `557.43`（min `532.50`, max `763.91`） | **`6.64`**（min `6.16`, max `7.10`） | **`83.95x`** | `< 30 ms`（**过线**） |
| 离线 `migrate -o json`（ms） | `1744.09`（min `1040.57`, max `3858.85`） | **`13.40`**（min `12.32`, max `14.86`） | **`130.16x`** | 显著过线 |
| `mcp` stdio 握手（ms） | `949.13`（min `601.36`, max `2355.46`） | **`6.46`**（min `6.13`, max `6.79`） | **`146.92x`** | `< 30 ms`（**过线**） |
| `desktop-host` D02 就绪（ms） | `1054.57`（min `1037.77`, max `1265.28`） | **`8.41`**（min `6.98`, max `10.93`） | **`125.39x`** | 显著过线 |
| `desktop-host` 空载 RSS（MiB） | `248.88`（min `162.05`, max `344.20`） | **`7.95`**（min `7.94`, max `8.02`） | **`31.31x`** | `< 30 MiB`（**过线**） |

### 2. 编译耗时、依赖树去重与动态库审计

| 检查项 | 实测结果 |
| --- | --- |
| `cargo build --release -p conflua-cli --locked`（热缓存校验） | `0.60 s`（real `0.65 s`），产物 `target/release/conflua-cli` = `8,340,400 bytes`（`7.95 MiB`） |
| `cargo build --release -p conflua-cli --locked`（`touch main.rs` 增量重编，含 `lto = "thin"` + `strip = "symbols"`） | `40.64 s`（real `40.73 s`） |
| `cargo build -p conflua-cli --locked`（`dev` profile，`touch main.rs` 增量重编） | **`1.21 s`**（real `1.24 s`） |
| `otool -L target/release/conflua-cli` | 仅链接 `CoreFoundation`、`SystemConfiguration`、`libiconv.2.dylib`、`libSystem.B.dylib`（**零外部动态库依赖**） |
| `cargo tree -p conflua-cli -d` | 仅 3 组轻量传递依赖多版本：`getrandom` (`0.2.17`/`0.4.4`，`0.4.4` 仅来自 dev-dep `tempfile`)、`hashbrown` (`0.15.5`/`0.17.2`，均来自 `sqlx-core 0.8.6`)、`webpki-roots` (`0.26.11`/`1.0.12`，来自 `sqlx-core 0.8.6`) |
| `cargo tree -d`（全 workspace 核心大依赖扫描） | **零** `tokio` / `rustls` / `ring` / `hyper` / `http` / `sqlx` / `axum` / `url` / `tower` / `reqwest` 版本冲突（`serde 1.0.230` 仅因 `build-dependencies` 与常规依赖特征集分开出现同版本条目） |
| SQLite WAL 16×25 并发写入压测（`sqlite_wal_multi_task_concurrent_writes_succeed`） | `0.17 s` 通过，400/400 行写入成功零锁超时 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | **通过**（exit 0，零输出） |
| `make check` | **通过**（exit 0：`mypy src tests` 545 文件、`mypy migrations` 10 文件、`mypy scripts/...` 6 文件、`ruff check .`、`ruff format --check .` 1402 文件、`web` `vue-tsc`/`eslint`/`prettier`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全部通过） |
| `make test` → Python `uv run --locked --no-sync pytest tests/unit scripts/test_agent.py` | **1696 passed, 2 skipped, 1 failed**（exit 1）。唯一失败为基线 `c0309a96` 既有无关用例 `tests/unit/bootstrap/desktop/host/test_shell_actions.py:466`（在 macOS 上模拟 `sys.platform="win32"`），`src/conflua/**` 与 `tests/unit/bootstrap/**` 零改动；本次触及的 `tests/unit/packaging` **144/144 passed**（`3.50s`） |
| `make test` → Web `cd web && corepack pnpm run test` | **194/195 files passed（1275/1276 tests passed）**。唯一失败为基线 `c0309a96` 既有无关用例 `web/tests/domains/workspace/mobileWorkspaceViewer.test.ts:350`（`expected 18 to be 20`），`web/**` 零改动 |
| `make test` → Rust `cargo test --workspace --locked` | **通过**（exit 0：**73 passed, 0 failed**：`conflua-desktop` 47、`conflua-storage` 11、`conflua-domain` 8、`conflua-cli` 7） |
| `uv run --locked --no-sync pytest tests/contract -v`（Python 后端） | **通过**（exit 0：**7 passed in 27.52s**） |
| `CONFLUA_CONTRACT_CMD="$PWD/target/release/conflua-cli" CONFLUA_CONTRACT_POC=1 uv run --locked --no-sync pytest tests/contract -v`（Rust PoC） | **通过**（exit 0：**7 passed in 2.79s**） |
| Windows x64 实机编译、黑盒契约与基准 | **未运行（环境限制）**：本机为 macOS arm64，待推送至 GitHub Actions Windows runner 或 Windows 主机补验 |
| PostgreSQL 在线迁移实测 | **未运行（环境限制）**：本机无运行中的 PostgreSQL 实例，静态编译、SQL 拆分与 URL/schema 单测已通过，在线实测待 PG 环境补验 |

## Findings / 审查检出项

- **P0（阻塞缺陷）**：无。
- **P1（高危缺陷）**：无。
- **P2（非阻塞工程改进项，建议在提交前或 Stage 1 顺手修复）**：
  1. **硬编码版本号单测漂移风险**（[`crates/conflua-domain/src/lib.rs:20`](../../crates/conflua-domain/src/lib.rs)）：`assert_eq!(VERSION, "0.239.2");` 硬编码了具体版本号字面量。后续使用 `scripts/version_calc.py` 升版时会同步更新 `Cargo.toml` / `desktop/Cargo.toml` / `Cargo.lock`，但不会修改该单测字面量，将直接导致 `cargo test` 失败。建议改为校验 `VERSION` 非空且符合 SemVer 三段格式（`tests/contract/conftest.py` 已正确改为动态读取 `conflua.__version__`）。
  2. **Windows `parent-pid` watchdog 占位实现**（[`crates/conflua-cli/src/desktop_host.rs:301-304`](../../crates/conflua-cli/src/desktop_host.rs)）：`#[cfg(not(unix))] fn is_process_alive(_pid: u32) -> bool { true }` 在非 Unix 平台为 stub。Stage 0 PoC 下 Windows 仍可通过 `stdin` EOF 与 `/local/desktop/shutdown` 正常退出，但 Stage 5 桌面切流前须补齐 Win32 进程存活检测（`OpenProcess` / `GetExitCodeProcess`）。

## Go/No-Go 结论与技术拍板

- **Stage 0 结论**：**Go（有条件通过，可正式进入 Stage 1 与 Stage 2）**。
  - 现有技术栈选型（根级 Cargo Workspace + `sqlx 0.8` 无宏运行时查询 + 自研轻量 JSON-RPC 2.0 stdio MCP + `axum` D02 宿主）在 macOS arm64 上全部核心指标远超预设过线门槛（体积 `7.95 MiB`、冷启 `6.46–8.41 ms`、空载 RSS `7.95 MiB`、dev 增量编译 `1.21 s`、核心大依赖零版本重复、黑盒契约双端 7/7 100% 对齐），无任何 P0/P1 阻断问题。
- **已定型技术决议（解 `Q01`–`Q03`）**：
  - **`Q01`（双数据库访问层）**：正式定型 **`sqlx 0.8`（运行时查询、禁用 `macros`、bundled SQLite + Postgres、`tls-rustls-ring`）**，放弃 `rusqlite + tokio-postgres` 双驱动拼装方案。
  - **`Q02`（stdio MCP 协议层）**：正式定型 **轻量自研 JSON-RPC 2.0 stdio 分发器**（零额外 SDK 依赖、协议精确可控、stdout 零杂音）。
  - **`Q03`（Workspace 根目录组织）**：正式定型 **仓库根 `Cargo.toml` + `Cargo.lock` 统管 `desktop` 与 `crates/*`**，并通过 `scripts/desktop_build.py`、`scripts/version_calc.py`、`scripts/release.py` 兼容既有打包与发版链。
- **进入下一阶段前的剩余风险与待补验清单**：
  1. **Windows x64 CI/实机补验**：首次推送分支后在 Windows runner 补跑 `cargo build --release --locked`、`cargo test --workspace --locked`、`tests/contract`（Rust PoC）与 `scripts/bench_rust_poc.py`，并核验 `sqlite:///C:/...` 路径解析。
  2. **PostgreSQL 在线迁移补验**：在 Stage 2 启动前（或 CI Postgres service container）针对真实 PG 实例实跑 `conflua-cli migrate`（空库初始化、从旧 Alembic `varchar(32)` 库增量升级至 `postgresql_channel_base_branch_20261215`、幂等重跑）。
  3. **上述 2 项 P2 改进**：建议在 Stage 0 提交前顺手修复 `crates/conflua-domain/src/lib.rs:20` 的硬编码版本断言，将 Windows `is_process_alive` 排入 Stage 5 切流前清单。
