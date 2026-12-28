# Verification / 验证：rust-parity-cutover

最后修改时间: 2026-12-28 12:41:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **基线与工作区**：`conflua-pure-rust`（分支 `conflua/pure-rust`，起始基线 `fbca79b7`），验收环境 `Darwin arm64`（`macOS-26.5.2-arm64-arm-64bit`），Rust 工具链 `rustc 1.98.1` / `cargo 1.98.1`，Python `3.12.10`。按约束未修改任何业务/脚本/CI/测试代码，未执行 `git commit` / `git push`。
- **真实 Diff 与 M1 分界线红线审计（通过）**：
  - `git diff fbca79b7 --stat` 共 19 个已跟踪修改文件（`+713/-96`）及 3 处新增交付（[`docs/plan/20261228-rust-parity-cutover.md`](../plan/20261228-rust-parity-cutover.md)、[`docs/task/20261228-rust-parity-cutover/`](../task/20261228-rust-parity-cutover/)、[`tests/contract/test_upgrade_and_rollback.py`](../../tests/contract/test_upgrade_and_rollback.py)）。
  - 红线校验 `git status --porcelain -- src/conflua packaging/tauri/backend.spec migrations web desktop/src gate` 返回空，严守 Phase I 不越过 M1 分界线（`D01`）：Python 生产代码、PyInstaller 规格、SQL 迁移、Web 前端、Tauri 壳源码与 Go `gate` 均**零改动**，完整保留 Python sidecar 一键回退逃生舱。
  - 全量文本扫描 0 真实私人绝对路径、0 私钥/口令泄露（仅 `tests/unit/packaging/test_desktop_build.py` 既有用例含虚构 `example` Keychain 路径样例）；全部 10 份修改/新增文档 Markdown 相对链接检查 **0 断链**。
- **关键切流实现独立审计摘要（全部通过）**：
  - **桌面打包与回退双路径（[`scripts/desktop_build.py`](../../scripts/desktop_build.py)、[`scripts/desktop_restart.py`](../../scripts/desktop_restart.py)、[`Makefile`](../../Makefile)）**：`resolve_desktop_sidecar` 默认 `rust`、支持 `--sidecar python` / `CONFLUA_DESKTOP_SIDECAR=python` / `make ... sidecar=python` 一键回退；`assemble_rust_sidecar` 将静态资源平铺至 `_internal/resources/{assets,config/conflua.yaml,web/dist,plugins/conflua,.claude-plugin,.agents}`（`Q01`/`Q02` 闭环），零 Python 运行时与 wheel 残留；macOS 侧执行 `verify_macos_no_openssl_linkage` 守卫与 `codesign --verify --deep --strict`；`make -n desktop desktop-build desktop-bundle desktop-smoke desktop-restart` 分别验证默认 `rust` 与 `sidecar=python` 展开均准确。
  - **打包态资源与帮助定位（[`crates/conflua-cli/src/main.rs`](../../crates/conflua-cli/src/main.rs)、[`crates/conflua-cli/src/desktop_host.rs`](../../crates/conflua-cli/src/desktop_host.rs)、[`crates/conflua-runtimes/src/plugin_sync.rs`](../../crates/conflua-runtimes/src/plugin_sync.rs)）**：`bin_name = "conflua"` 保持 `--help` 输出 `Usage: conflua` 与 `smoke_cli` 契约一致；`desktop_host` 与 `plugin_sync` 优先解析 `<exe_dir>/_internal/resources/...` 并保留开发态源码目录回退。
  - **CI 与无头服务端容器（[`.github/workflows/build-desktop.yml`](../../.github/workflows/build-desktop.yml)、[`.gitlab-ci.yml`](../../.gitlab-ci.yml)、[`Dockerfile`](../../Dockerfile)、[`Dockerfile.cn`](../../Dockerfile.cn)）**：两份 CI YAML 语法校验全绿，桌面默认 `sidecar=rust` 且支持 `workflow_dispatch` 手动选 `rust`/`python`；无头镜像采用 `node:22` + `rust:1.90-slim` + `debian:bookworm-slim` 多阶段构建，通过 `desktop/Cargo.toml` stub 解析 workspace 且不编译 GUI 依赖，以非 root `appuser` 启动 `/app/conflua-server`。
- **非阻塞 P2 观察项（2 项，不影响 M1 放行）**：
  1. [`scripts/desktop_build.py`](../../scripts/desktop_build.py) 中 `assemble_macos_tauri_app` 文档字符串与 `--build` CLI 帮助文案仍沿用旧表述（提及 Python sidecar / PyInstaller），可在 Phase II 清债阶段一并更新。
  2. [`scripts/bench_rust_poc.py`](../../scripts/bench_rust_poc.py) 输出表头仍显示 `Rust PoC`，属展示文案项。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（100% 能力与契约对等） | **通过（macOS arm64 全量实测；Windows x64 / 在线 PG 待补验）** | 全量 30 条黑盒契约测试（零 ignore）在 Python 端（`30 passed in 39.52s`）与 Rust → Rust 端（`30 passed in 21.10s`）双端 100% 全绿，完整覆盖 CLI/55 MCP、114 HTTP/WS/SSE、数据直开、远程访问与真实 Go `gate` 隧道、四大 Agent 桩进程与并发 `seq`、以及升级回退契约；Rust workspace 全量 174 项单测与 145 项打包单测全通过。 |
| A02（跨版本无感升级与回退） | **通过（macOS 实包 + 双端数据回退实测；Windows 实机 / `.p12` TCC 延续待补验）** | ① 实测调用存量 Python `conflua.bootstrap.desktop.host.update.archive.validate_desktop_archive()` 校验真实产出的 `dist/conflua-0.239.2-macos-arm64.zip`（`24,529,043 bytes`），返回通过（`LEGACY_VALIDATE_DESKTOP_ARCHIVE_OK`）；② `tests/contract/test_upgrade_and_rollback.py` 5 条用例验证 Windows/macOS ZIP 结构、防路径穿越/跨平台混用拒绝，以及真实 `Python → Rust → Python` 同目录无损升级回退（`conflua.db`、`remote_access.db`、`device.json`、`preferences.json`、消息、任务 DAG 与 `alembic_version` 均零漂移）。 |
| A03（三平台签名打包与冒烟） | **通过（macOS arm64 实包与隔离冒烟全绿；Windows x64 / macOS `amd64` / `.p12` CI 签名待补验）** | 本机实跑 `make desktop-build` 与隔离临时 `HOME` 下 `make desktop-smoke` 一次通过，真实产出 `dist/Conflua.app`、`dist/conflua-0.239.2-macos-arm64.zip` 及 `.sha256`；`shasum -a 256 -c`、`codesign --verify --deep --strict --verbose=2`、`lipo -archs`（双 `arm64`）、`otool -L`（零 OpenSSL/外部动态库）与 `_internal/` 零 Python 运行时核验全部通过。 |
| A04（量化收益与文档同步） | **通过** | 终版基准脚本在隔离环境实测所有核心指标大幅优于基线（见下方对照表），桌面 macOS ZIP 包体由历史 Python 版 `~42 MiB` 降至 **`23.39 MiB`**（`-44.3%`），`desktop-host` 空载 RSS 降低 **`15.58x`**，冷启提速 **`26x–60x`**；`README.md`/`README.en.md`/`desktop/README.md`/`docs/guide/{macos-desktop,windows-desktop,releases}.md` 同步完成且 0 断链、0 路径泄露。 |

## Check results & build evidence / 检查结果与构建证据

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `git diff --check` | **通过**（exit 0） |
| `make check` | **通过**（exit 0：`mypy` 550+10+6、`ruff check`/`format` 1436、`vue-tsc`/`eslint`/`prettier`、`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿） |
| `cargo test --workspace --locked` | **通过**（exit 0：**174 passed, 0 failed, 0 ignored**：`conflua-cli` 21、`conflua` 47、`conflua-desktop-host` 18+7、`conflua-domain` 18、`conflua-http` 2、`conflua-remote` 7、`conflua-runtimes` 32、`conflua-storage` 14+2、`conflua-workspace` 6） |
| `uv run --locked --no-sync pytest tests/unit/packaging -v` | **通过**（**145 passed in 2.87s**） |
| YAML 校验 & `make -n` 双模式展开检查 | **通过**（`.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml` 合法；默认 `rust` 与 `sidecar=python` 目标命令均符合预期） |
| Python 端全量 `uv run --locked --no-sync pytest tests/contract -v` | **通过**（**30 passed in 39.52s**，0 failed，0 skipped） |
| Rust → Rust 端全量 `tests/contract -v` | **通过**（**30 passed in 21.10s**，0 failed，0 skipped） |
| `make desktop-build` & 隔离 `HOME` 下 `make desktop-smoke` | **通过**（`Packaged Tauri CLI, stdio MCP, and sidecar handshake smoke checks passed`；未污染宿主机 `~/.conflua` 与钥匙串） |
| `cargo build --release -p conflua-server --locked` | **通过**（`conflua-server` = **`19.17 MiB`** / `20,105,056 bytes`；`conflua-cli` = **`21.53 MiB`** / `22,578,848 bytes`；`conflua` = **`17.42 MiB`** / `18,271,152 bytes`） |
| `shasum -a 256 -c` / `codesign --verify --deep --strict --verbose=2` / `lipo -archs` | **通过**（SHA-256 `OK`；`Conflua.app` valid on disk & satisfies DR；`conflua` 与 `conflua-cli` 均为 `arm64`） |
| `otool -L`（`Conflua.app/.../conflua-cli` & `conflua-server`）& `cargo tree` | **通过**（仅链接 5 个 macOS 系统库，零 OpenSSL/外部动态库；依赖树零 `openssl`/`aws-lc`；`_internal/` 下 `libpython*`/`.dist-info`/`.pyc` 数量为 **0**） |
| 存量 Python `validate_desktop_archive()` 实测真实 ZIP | **通过**（`dist/conflua-0.239.2-macos-arm64.zip` 通过存量更新器校验） |
| Windows x64 CI 打包/NSIS/ZIP 冒烟、macOS `amd64` 与 `.p12` Developer ID 签名及 TCC 延续 | **未运行（环境限制）**：本机为 macOS arm64 且无正式 `.p12`/Windows 证书，待推送 CI 实跑补验 |
| 真实 `docker build`（`Dockerfile` / `Dockerfile.cn`）、`help/` VitePress 构建与在线 PostgreSQL 联调 | **未运行（环境限制）**：待目标 CI/容器/在线 PG 环境补验 |

## Phase I Final Benchmark / Phase I 终版实测基准对照表

执行命令：`uv run --locked --no-sync python scripts/bench_rust_poc.py --rust-bin "$PWD/target/release/conflua-cli" --macos-app "$PWD/dist/Conflua.app" --archive "$PWD/dist/conflua-0.239.2-macos-arm64.zip" --warmup 1 --runs 5`（隔离 `/tmp` 与临时 `HOME`，`Darwin arm64` / `macOS-26.5.2`，5 轮中位数）：

| 指标 | Python（venv / 历史 PyInstaller） | Phase I Rust 终版 | 收益比 / 变化 |
| --- | ---: | ---: | ---: |
| `conflua-cli` 二进制体积 | N/A (venv) | **21.53 MiB**（`22,578,848 B`） | 单二进制无运行时 |
| `conflua-server` 二进制体积 | N/A (venv) | **19.17 MiB**（`20,105,056 B`） | 单二进制无运行时 |
| `--version` 冷启 (ms) | 177.20 | **6.68** | **26.53x 提速** |
| 离线 `migrate -o json` (ms) | 557.10 | **11.90** | **46.82x 提速** |
| 全量 55 工具 `mcp` stdio 握手 (ms) | 465.41 | **7.70** | **60.44x 提速** |
| `desktop-host` 就绪耗时 (ms) | 965.77 | **23.50** | **41.10x 提速** |
| `desktop-host` 空载 RSS (MiB) | 263.86 | **16.94** | **15.58x 降低（-93.6%）** |
| `Conflua.app` 展开体积 (MiB) | ~110+（其中 Python sidecar ~94） | **59.02**（其中 `backend/` **40.34**） | sidecar 缩减 ~57% |
| macOS arm64 发布 `.zip` (MiB) | ~42.00（历史 Python sidecar 基线） | **23.39**（`24,529,043 B`） | **缩减 ~44.3%** |

## Conclusion / 结论

- **验收结论**：**Accepted（Go — M1 分界线本机 macOS arm64 终局总验收通过，可正式收口 Stage 5 并进入后续 CI 跨平台复核与 Phase I 发布）**。
- **核心依据**：零 P0/P1 阻塞缺陷；严守 M1 分界线红线（`src/conflua/**` 等历史核心零改动，Python sidecar 回退逃生舱完备）；全仓门禁、`174` 项 Rust 单测、`145` 项打包单测及双端 `30/30` 全量黑盒契约测试 100% 绿灯；本机真实打包的 `Conflua.app` 与 `conflua-0.239.2-macos-arm64.zip` 一次通过隔离冒烟、签名/架构/零 OpenSSL 核验及存量 Python 更新器校验；性能与包体收益全面兑现。Windows x64 CI、macOS `amd64`/`.p12` 实机签名、容器构建与在线 PostgreSQL 联调已如实列为环境受限待补验项。
