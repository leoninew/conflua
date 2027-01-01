# Task / 子任务 T04：docs-convergence-and-final-acceptance

最后修改时间: 2027-01-01 04:20:00

## Review status / 审查状态

Accepted

## Parent plan / 所属总计划

- 总计划：[20270101-rust-core-architecture-debt-cleanup.md](../../plan/20270101-rust-core-architecture-debt-cleanup.md)（`Accepted`）
- 直接前置依赖：`T03`
- 验收标准映射：`A03`、`A04`

## Goal and file boundaries / 目标与文件边界

将全仓活跃的架构、开发指南与用户安装文档收敛为 **100% 纯 Rust 核心业务 + Tauri 2 单进程原生架构** 唯一真源口径（历史 `docs/archive/`、`docs/intent/` 与早期 `docs/plan/`/`docs/verification/` 保持原样不回改），并执行全栈终局质量门禁、黑盒契约测试与隔离 `HOME` 桌面打包冒烟验收。

- **允许修改范围**：
  - `docs/design/backend-architecture.md`
  - `docs/design/20270101-rust-tauri-phase2-roadmap.md`
  - `docs/guide/tsid-primary-keys.md`
  - `docs/guide/macos-signing-release.md`
  - `help/content/getting-started/install.md`
  - `help/content/en/getting-started/install.md`
  - `README.md`、`README.en.md`、`desktop/README.md`（若发现细微表述或断链则一并修齐）
- **绝对安全红线**：
  - 严禁运行 `restart=1`、`--restart` 或 `scripts/desktop_restart.py`，严禁覆盖或终止系统已安装的 `/Applications/Conflua.app`；
  - 执行 `make desktop-build` 与 `make desktop-smoke` 时**必须使用独立临时隔离目录覆盖 `HOME` 与 `USERPROFILE`**；
  - 文档中严禁泄露宿主机个人绝对路径或敏感凭据；所有 Markdown 相对链接必须逐条核验 0 断链；
  - 不编造任何未实测的性能数据或命令输出。

## Documentation convergence checklist / 文档收敛清单

1. **`docs/design/backend-architecture.md`**（按当前代码实景重写）：
   - 替换已退役的 Python `src/conflua/` + SQLAlchemy + FastAPI + Alembic 描述；
   - 准确刻画当前 12 个 Rust crate（`conflua-domain`、`conflua-protocol`、`conflua-storage`、`conflua-workspace`、`conflua-desktop-host`、`conflua-desktop-runtime`、`conflua-remote`、`conflua-runtimes`、`conflua-http`、`conflua-gate`、`conflua-server`、`conflua-cli`）+ `desktop/`（`conflua-desktop`）的目录结构、单向无环分层依赖、核心调用链、事务/锁边界（SQLite `BEGIN IMMEDIATE` + WAL / PostgreSQL advisory lock + SQL-first 迁移）、Tauri 2 单进程控制面 IPC 与极薄 CLI/MCP 边界、纯 Rust Gate 中继服务以及实际测试/运行入口（`make check`、`make test`、`make webapi`、`make desktop`、`make gate-test`、`make gate-build`、`pytest tests/contract`）；
   - 同步反映 `T01`–`T03` 拆解后的目录模块结构（含 `conflua-domain::desktop_shell` 取代 `sidecar.rs`）。
2. **`docs/guide/tsid-primary-keys.md`**：
   - 将过期的 `tsidpy==1.1.5`、Uvicorn、`Python sidecar`（`conflua desktop-host`）表述更新为当前 Rust `conflua-domain::tsid`、`conflua-server`（`make webapi`）与单进程 Tauri 2 桌面端；
   - 保留 SQLite 主键冲突分析与历史压力测试表格（明确注明为历史评估基准样本），保留多进程共享库时的 `CONFLUA_DATABASE__TSID_NODE`（`0..1023`）配置建议。
3. **`docs/guide/macos-signing-release.md`**：
   - 第 75 行过期的 `src/conflua/bootstrap/config.py`（`_CLIENT_ENVIRONMENT_VARIABLES`）更新为当前 Rust 配置加载口径（`crates/conflua-domain/src/config.rs` / `load_config`）。
4. **`help/content/getting-started/install.md` 与 `help/content/en/getting-started/install.md`**：
   - 更新第 14 行 Windows x64 说明，移除过期的 “Python sidecar”，改为与当前实现一致的“单进程内置 Rust 后端” / “single-process embedded Rust backend”。
5. **`docs/design/20270101-rust-tauri-phase2-roadmap.md`**：
   - 增补“Phase II 完工状态与核心实测成果”章节，如实记录 4 阶段 / 10 个 Flow 完工状态及关键实测指标（Python/Go 业务源码清零、单进程冷启/RSS、极薄 CLI 体积、Rust Gate 体积与压测指标、10 处巨型 Rust 文件拆解前后行数对照）。
6. **链接与口径巡检**：
   - 检查 `README.md`、`README.en.md`、`desktop/README.md`、`docs/guide/` 与 `help/content/`，确认零残留过期 `Python sidecar` / `src/conflua/` / `Go Gate` / `alembic` 口径，全部相对链接有效，无个人路径泄露。

## Final full-stack acceptance commands / 全栈终局验证命令

全部在 `conflua-rust-phase2` worktree 根目录执行：

```bash
make check
make test
make gate-test
make gate-build && otool -L build/gate && ./build/gate --help
cargo build -p conflua-cli -p conflua-server -p conflua-gate --locked
uv run --locked --no-sync pytest tests/contract -v
TMP_HOME="$(mktemp -d)"
HOME="$TMP_HOME" USERPROFILE="$TMP_HOME" make desktop-build
HOME="$TMP_HOME" USERPROFILE="$TMP_HOME" make desktop-smoke
rm -rf "$TMP_HOME"
git diff --check
```

## Implementation record / 实施记录

### 1. 已更新文档清单

- [docs/design/backend-architecture.md](../../design/backend-architecture.md)：按当前代码实景完整重写，准确反映 12 个 Rust crate + `desktop/`（Tauri 2 单进程）、`T01`–`T03` 拆解后的目录模块（含 `conflua-domain::desktop_shell`）、事务/锁边界、Tauri 2 原生控制面 IPC、极薄 CLI/MCP、纯 Rust Gate 及实际开发/验证入口。
- [docs/guide/tsid-primary-keys.md](../../guide/tsid-primary-keys.md)：更新为 Rust `conflua-domain::tsid`、`conflua-server`（`make webapi`）与 Tauri 2 单进程桌面端表述，明确标注 SQLite 历史并发基准样本并保留多进程 `CONFLUA_DATABASE__TSID_NODE` 配置建议。
- [docs/guide/macos-signing-release.md](../../guide/macos-signing-release.md)：将第 75 行过期的 `src/conflua/bootstrap/config.py`（`_CLIENT_ENVIRONMENT_VARIABLES`）修正为当前 Rust `crates/conflua-domain/src/config.rs` / `load_config` 与多进程/单进程配置加载口径。
- [help/content/getting-started/install.md](../../../help/content/getting-started/install.md) 与 [help/content/en/getting-started/install.md](../../../help/content/en/getting-started/install.md)：将 Windows x64 安装包说明更新为单进程内置 Rust 后端（single-process embedded Rust backend），并同步源码开发运行说明（`make install`、`make webapi`）。
- [help/content/multi-device/multi-pc.md](../../../help/content/multi-device/multi-pc.md)、[help/content/en/multi-device/multi-pc.md](../../../help/content/en/multi-device/multi-pc.md)、[help/content/reference/troubleshooting.md](../../../help/content/reference/troubleshooting.md)、[help/content/en/reference/troubleshooting.md](../../../help/content/en/reference/troubleshooting.md)、[help/content/reference/cli.md](../../../help/content/reference/cli.md) 与 [help/content/en/reference/cli.md](../../../help/content/en/reference/cli.md)：清理残留的 `python -m conflua.server` 与 `uv run --locked conflua` 口径，统一更新为 `conflua-server` 与 `cargo run --locked -p conflua-cli -- ...` / `make install`。
- [docs/design/20270101-rust-tauri-phase2-roadmap.md](../../design/20270101-rust-tauri-phase2-roadmap.md)：增补第 5 节《Phase II 完工状态与核心实测成果》，记录 4 阶段 10 个 Flow 的交付闭环与实测指标对比。

### 2. 链接、口径与敏感信息巡检

- **Markdown 相对链接检查**：覆盖 `README.md`、`README.en.md`、`desktop/README.md`、`docs/design/{backend-architecture,20270101-rust-tauri-phase2-roadmap}.md`、`docs/guide/**/*.md`、`help/content/**/*.md` 与 `docs/task/20270101-rust-core-architecture-debt-cleanup/T01–T04.md`，结果 **0 断链**。
- **过期口径巡检**：活跃文档（`README*.md`、`desktop/README.md`、`docs/design/backend-architecture.md`、`docs/guide/`、`help/content/`）中 `Python sidecar` / `src/conflua/` / `Go Gate` / `pyinstaller` / `uvicorn` / `fastapi` / `sqlalchemy` / `tsidpy` / `backend.spec` / `conflua.server` / `conflua desktop-host` **0 残留**（`backend-architecture.md` 仅在迁移兼容章节提及数据库版本号表名 `alembic_version`）。
- **宿主机个人路径检查**：全部修改与新增文件中 **0 处**个人绝对路径泄露。

### 3. 全栈终局验证命令实测结果

全部在独立 worktree 根目录执行（桌面打包与冒烟全程使用 `mktemp -d` 隔离 `HOME` 与 `USERPROFILE`，未触碰宿主已安装桌面应用，未执行 `--restart`）：

| 验证项 | 执行命令 | 实测结果 |
| --- | --- | --- |
| 静态质量门禁 | `make check` | **通过**：`mypy` 14 源文件 0 错误、`ruff check` / `ruff format --check`（995 文件）通过、`web`（`vue-tsc` / `eslint` / `prettier`）通过、`cargo fmt --all --check` 与 `cargo clippy --workspace --all-targets --locked -- -D warnings` 零告警 |
| 全栈单元测试 | `make test` | **通过**：Python `214 passed`（`5.16s`）、Web Vitest `210` 文件 / `1,428 passed`、Rust workspace `502 passed, 0 failed`（36 个测试二进制） |
| 协议与中继网关单测 | `make gate-test` | **通过**：`cargo test -p conflua-protocol -p conflua-gate --locked` 共 `52 passed, 0 failed`（12 个测试二进制） |
| 纯 Rust Gate 发布构建与链接检查 | `make gate-build && otool -L build/gate && ./build/gate --help` | **通过**：`build/gate` 体积 `7.01 MiB`（`7,353,584` bytes）；`otool -L` 仅依赖系统 `CoreFoundation`、`libiconv.2.dylib`、`libSystem.B.dylib`（**零外部 OpenSSL**）；`--help` 输出 `serve` / `instance <add\|list\|rotate\|revoke>` |
| 全量黑盒契约测试 | `cargo build -p conflua-cli -p conflua-server -p conflua-gate --locked && uv run --locked --no-sync pytest tests/contract -v` | **通过**：`94 passed, 0 failed`（`48.16s`） |
| 隔离 `HOME` 单进程桌面打包与冒烟 | `TMP_HOME="$(mktemp -d)"` + `HOME="$TMP_HOME" USERPROFILE="$TMP_HOME" make desktop-build && make desktop-smoke` | **通过**：产出 `dist/conflua-0.251.0-macos-arm64.zip`（`28.58 MiB` / `29,966,752` bytes）、`dist/Conflua.app`（`71 MiB`，主二进制 `39.06 MiB`）、极薄 `target/release/conflua-cli`（`11.72 MiB` / `12,289,056` bytes）；单进程桌面 + 薄 CLI + stdio MCP 冒烟全过（**`readyMs=32.08`、`rssMib=30.48`**） |
| 工作区格式与安全校验 | `git diff --check` 与主仓状态检查 | **通过**：`git diff --check` 零告警；主仓零改动；临时目录已清理 |
