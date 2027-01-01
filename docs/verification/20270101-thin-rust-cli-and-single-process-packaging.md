# Verification / 验证：thin-rust-cli-and-single-process-packaging

最后修改时间: 2027-01-01 02:51:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `ea346cc3`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-thin-rust-cli-and-single-process-packaging.md)（`A01`–`A04`、`D01`–`D03`）与 [计划文档](../plan/20270101-thin-rust-cli-and-single-process-packaging.md) 完成全部 32 个改动/删除文件与新增 `smoke.rs` 的逐文件审查、独立门禁实跑与真实产物核验。
- **实际差异范围**：
  - 极薄 `conflua-cli` 拆离：删除 `crates/conflua-cli/src/desktop_host.rs`、`crates/conflua-cli/tests/desktop_host_logging.rs` 与 `Commands::DesktopHost`；精简 `crates/conflua-cli/Cargo.toml`、`logging.rs`、`main.rs`；`client/{mod,members}.rs` 将 2 处测试 `axum` 桩替换为纯 `tokio::net::TcpListener` 最小 HTTP/1.1 桩；删除 `desktop/scripts/mock_sidecar.py`。
  - 单进程无头嵌入式冒烟与打包链适配：新增 `crates/conflua-desktop-runtime/src/smoke.rs`，`desktop/src/main.rs` 在 GUI 窗体与 `tauri_plugin_single_instance` 注册前拦截 `--smoke-embedded`（兼容 Windows PE subsystem 2 管道重定向且零干扰宿主机实例）；更新 `scripts/desktop_build.py`（macOS `validate_package` 对 `Contents/MacOS/conflua` 与 `Contents/Resources/backend/conflua-cli` 双二进制执行 `lipo -archs` + `otool -L` 零 OpenSSL 检查，并将 `smoke_tauri_sidecar` 替换为 `smoke_embedded_desktop`）、`tests/unit/packaging/test_desktop_build.py`（同步清理 3 处遗留占位文件 `alembic.ini` / `migrations/sqlite/env.py` / `conflua/logging.yaml`）、`.github/workflows/build-desktop.yml`、`Makefile` 与 `scripts/bench_rust_poc.py`。
  - 黑盒契约测试切至 `conflua-server`：`crates/conflua-server/src/main.rs` 新增可选 `CONFLUA_SERVER__READY_FILE` 原子写入与退出清理及单测；删除废弃的 `tests/contract/test_desktop_host_d02.py`，将 `tests/contract/{conftest,test_phase2_infra_tasks_parity,test_phase4_remote_peers_parity,test_remote_access_parity,test_upgrade_and_rollback}.py` 统一切换至 `conflua-server` + 薄 `conflua-cli`。
  - 文档收口：更新 `desktop/README.md`、`docs/guide/{macos-desktop,windows-desktop,releases}.md`、`README.md`、`README.en.md`（清理过期 sidecar / Dynaconf / `host/tray.py` / `mock_sidecar.py` 描述）。
- **关键红线核查（全部通过）**：
  - `cargo tree -p conflua-cli --locked` 零 `axum`、`conflua-http`、`conflua-runtimes`、`conflua-remote`、`conflua-desktop-host`、`conflua-desktop-runtime`（`tower-http` 仅由 `reqwest` 传递引入）；
  - `cargo tree -p conflua-desktop-runtime --locked` 零 Tauri / Wry / Tao / WebKit / Cocoa / GUI 依赖；
  - `desktop/scripts/mock_sidecar.py` 已删除且全仓零引用；
  - `.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml` YAML 合法；
  - 主仓库工作区洁净；`git diff --check` 零告警；T6 涉及的 9 份文档相对链接 0 断链、0 宿主机个人绝对路径泄露。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `cargo tree -p conflua-cli --locked` 彻底清除全部服务端依赖（含 dev-dependencies）；`conflua-cli` 拒绝 `desktop-host` 子命令；打包态 `conflua-cli` release 体积由 Phase I `21.53 MiB`（`22,578,848 B`）降至 **`11.67 MiB`**（`12,235,760 B`，缩减 `-45.8%`，因遵循 `D03` 保留 `conflua-storage` SQLite + PostgreSQL 离线 `migrate` 能力，实测略高于理想值 `≤ 10 MiB`，已如实记录）；全部 CLI、57 工具 stdio MCP、离线 `migrate`/`worktree`/`codex`/`agy` 与 Claude Hook 契约测试 100% 通过（`tests/contract` `94 passed`、`conflua-cli` `38+1 passed`）。 |
| A02 | 通过 | 真实产物 `dist/Conflua.app` 与 `dist/conflua-0.251.0-macos-arm64.zip`（417 项，含完整升级兼容布局）通过 `conflua_desktop_host::update::archive::validate_desktop_archive(DesktopPlatformTarget::macos_arm64())` 实测校验（且反向 `windows_x64()` 正确拦截防混装）、`shasum -a 256 -c`（`OK`）、`codesign --verify --deep --strict --verbose=2`（`valid on disk` + `satisfies its Designated Requirement`）、`lipo -archs`（双二进制均为 `arm64`）与 `otool -L`（双二进制零 `libssl`/`libcrypto`）；Windows 布局 `conflua/{conflua.exe,conflua-cli.exe,_internal/*}` 由打包单测与升级契约单测同步锁定。 |
| A03 | 通过 | 隔离 `HOME` / `USERPROFILE` 下独立实跑 `make desktop-smoke` 一次通过（`Packaged single-process Tauri desktop, thin CLI, and stdio MCP smoke checks passed (readyMs=25.92, rssMib=30.38)`），3 次独立 `--smoke-embedded` 探活中位数 `readyMs=25.39 ms`、单进程总 `rssMib=30.44 MiB`，并完成与 Phase I 基准的完整量化对照记录。 |
| A04 | 通过 | `make check`、`make test`（`pytest` `214 passed`、`web` Vitest `210 files / 1428 passed`、`cargo test --workspace --locked` `451 passed, 0 failed`）、`cargo build -p conflua-cli -p conflua-server --locked && pytest tests/contract -v`（`94 passed in 46.84s`）、CI YAML 校验与全部更新文档 0 断链 / 0 个人路径扫描全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `cargo tree -p conflua-cli --locked` & `cargo tree -p conflua-desktop-runtime --locked` | 通过：`conflua-cli` 零 `axum`/`conflua-http`/`conflua-runtimes`/`conflua-remote`/`conflua-desktop-host`/`conflua-desktop-runtime`；`conflua-desktop-runtime` 零 GUI/Tauri 依赖。 |
| `make check` | 通过（exit 0）：`mypy`（14 源文件）、`ruff check` / `ruff format --check`（980 文件）、`web` `vue-tsc` / `eslint` / `prettier --check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 通过（exit 0）：`pytest tests/unit/packaging scripts/test_agent.py`（214 passed in 5.03s）、`web` Vitest（210 files / 1428 passed）、`cargo test --workspace --locked`（全工作区 451 passed, 0 failed，含 `conflua-cli` 38+1、`conflua-desktop` 47、`conflua-desktop-runtime` 11、`conflua-server` 7）。 |
| `cargo build -p conflua-cli -p conflua-server --locked && uv run --locked --no-sync pytest tests/contract -v` | 通过（exit 0）：`94 passed in 46.84s`（服务端统一由 `conflua-server` 启动并经 `CONFLUA_SERVER__READY_FILE` 同步）。 |
| 真实产物校验（`shasum -a 256 -c`、`codesign --verify --deep --strict --verbose=2`、`lipo -archs`、`otool -L`、`validate_desktop_archive()`） | 全部通过：`.sha256` `OK`；`dist/Conflua.app` 签名有效且满足 DR；`Contents/MacOS/conflua` 与 `Contents/Resources/backend/conflua-cli` 均为 `arm64` 且零动态 OpenSSL 链接；`validate_desktop_archive(macos_arm64())` 返回 `Ok(())`，`validate_desktop_archive(windows_x64())` 正确拒绝混装。 |
| 隔离 `HOME` 下 `make desktop-smoke` 与 3 轮 `--smoke-embedded` 实测 | 全部通过：`make desktop-smoke` 输出 `readyMs=25.92, rssMib=30.38`；3 轮独立 `--smoke-embedded` 输出 `readyMs = 25.39 / 24.97 / 26.33 ms`（中位数 `25.39 ms`）、`rssMib = 30.44 / 30.44 / 30.48 MiB`（中位数 `30.44 MiB`），零干扰宿主机桌面实例。 |
| CI YAML 校验、主仓状态、`git diff --check`、文档断链与个人路径扫描 | 全部通过：`.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml` 合法；主仓洁净；`git diff --check` 零告警；9 份文档 0 断链、0 宿主机个人绝对路径泄露。 |
| Windows x64 真实打包 / NSIS / `--smoke-embedded` 与 macOS `amd64` / `.p12` 正式签名 | 未运行（环境限制）：当前为 macOS arm64 无证书环境，待三平台 CI 流水线补验。 |

## Benchmark comparison / Phase II 单进程 vs Phase I 终版实测对照表

采集环境：macOS `arm64` 本机（`dist/Conflua.app` 与 `dist/conflua-0.251.0-macos-arm64.zip` 真实 release 产物，隔离临时 `HOME`；Phase I 基线引自 [20261228-rust-parity-cutover.md](20261228-rust-parity-cutover.md)）：

| 指标 | 历史 Python Sidecar | Phase I Rust Sidecar 终版 | Phase II 单进程终版（本轮实测） | 变化说明 |
| --- | ---: | ---: | ---: | --- |
| 后端架构与进程数 | Tauri + Python sidecar（2 进程） | Tauri + Rust `conflua-cli` sidecar（2 进程） | **Tauri 2 单进程直嵌后端（1 进程）** + 离线/MCP 薄 CLI | 消除后端子进程、D02 JSON Lines、21 条 `/local/desktop/*` HTTP/SSE 与 Job Object |
| 打包态 `conflua-cli` 二进制体积 | N/A（PyInstaller 目录 ~94 MiB） | `21.53 MiB`（`22,578,848 B`） | **`11.67 MiB`**（`12,235,760 B`；未签名 `target/release/conflua-cli` `11.72 MiB`） | **-45.8%（-9.86 MiB）**；零服务端依赖，因 `D03` 保留 `conflua-storage`（`sqlx` SQLite + Postgres 离线 `migrate`） |
| 打包态 `Contents/MacOS/conflua` 体积 | ~17 MiB（仅外壳） | `17.42 MiB`（`18,271,152 B`，仅外壳） | **`38.44 MiB`**（`40,310,176 B`，外壳 + 完整嵌入式后端） | 吸收原 `conflua-cli` 服务端，单进程自包含 |
| `Conflua.app` 展开体积 | ~110+ MiB | `59.02 MiB` | **`70.82 MiB`**（`72,524 KiB`，含 `_internal/resources/web` `17.73 MiB`） | 较历史 Python 缩减 ~36%；较 Phase I 增 ~11.8 MiB（因 `D01`+`D03` 在单进程主程序与独立 `conflua-cli` 中共同保留 `conflua-storage`/`reqwest`/`rustls`） |
| macOS `arm64` 发布 `.zip` 体积 | ~42.00 MiB | `23.39 MiB`（`24,529,043 B`） | **`28.29 MiB`**（`29,664,911 B`） | 较历史 Python 缩减 ~32.6%，100% 保持存量客户端原地升级兼容 |
| 无头冷启就绪耗时（中位数） | `965.77 ms`（Python sidecar） | `23.50 ms`（仅 sidecar 子进程） | **`25.39 ms`**（`conflua --smoke-embedded` 3 轮：`24.97–26.33 ms`） | 单进程直接完成完整嵌入式后端就绪，与 Phase I 持平（较 Python 快 **38x**） |
| 空载 RSS（中位数） | `263.86 MiB`（仅 Python sidecar） | `16.94 MiB`（仅 sidecar，不含 Tauri 壳进程） | **`30.44 MiB`**（`--smoke-embedded` 3 轮：`30.44–30.48 MiB`） | 单进程后端+壳底座一体化，无双进程重复运行期开销 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**（`A01`–`A04` 与 `D01`–`D03` 全部满足，阶段二 Tauri 2 单进程原生融合达成完整闭环；本验收未修改业务/脚本/测试源码，未执行 `--restart` 或触碰宿主机应用，未执行 `git commit` / `git push`）。
- **低优先级观察项（非阻塞，记录供后续阶段参考）**：
  - `conflua-cli` 实测体积为 `11.67 MiB`（较 Phase I `21.53 MiB` 下降 `45.8%` 且已彻底清除全部服务端依赖），略高于意图文档理想区间 `≤ 10 MiB`，主要源于按 `D03` 保留的 `conflua-storage`（`sqlx` SQLite + PostgreSQL）；如后续仍需进一步压体积，可在 Flow 4.1 评估将 `sqlx`/数据库驱动瘦身或按需裁剪，同时不影响阶段二交付。
  - `docs/guide/tsid-primary-keys.md:21` 仍保留一句早期历史说明（提及 `conflua desktop-host` / Python sidecar），不属于本轮主改动清单，建议在 Flow 4.1 全仓文档终版收口时一并刷新。
  - Windows x64 真机打包/NSIS/`--smoke-embedded` 管道重定向及 macOS `amd64`/`.p12` 正式签名需在三平台 CI 中实跑复核。
