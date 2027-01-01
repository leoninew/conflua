# Plan / 计划：thin-rust-cli-and-single-process-packaging

最后修改时间: 2027-01-01 02:30:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-thin-rust-cli-and-single-process-packaging.md](../intent/20270101-thin-rust-cli-and-single-process-packaging.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T6`（`0SPX3VG440DSJ`）
- 验收标准映射：`A01`–`A04`、`D01`–`D03`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `ea346cc3`）

## Technical decisions / 技术设计与决策

1. **极薄 `conflua-cli` 拆离（`A01` / `D01` / `D03`）**：
   - 彻底删除 `crates/conflua-cli/src/desktop_host.rs`、`crates/conflua-cli/tests/desktop_host_logging.rs` 与 `Commands::DesktopHost`（同步清理 `crates/conflua-cli/src/logging.rs` 中仅服务于 `desktop-host` 的文件滚动日志代码，保留轻量 stderr 日志）；
   - 精简 `crates/conflua-cli/Cargo.toml`：彻底移除 `conflua-desktop-host`、`conflua-http`、`axum` 等服务端依赖（保留 `conflua-domain`、`conflua-storage` 专供离线 `migrate`、`reqwest`/`tokio-tungstenite`/`clap`/57 工具 stdio MCP/离线 `worktree`/`codex`/`agy`/`hook claude-session-start`）；
   - 将 `crates/conflua-cli/src/client/{mod,members}.rs` 中仅用于 `#[cfg(test)]` 的 2 处极小 `axum` mock HTTP 测试服务替换为纯 `tokio::net::TcpListener` 最小 HTTP/1.1 响应桩，确保 `cargo tree -p conflua-cli`（含 dev-dependencies）零 `axum`、`conflua-http`、`conflua-runtimes`、`conflua-remote`、`conflua-desktop-host`、`conflua-desktop-runtime`；
   - 删除已废弃的 `desktop/scripts/mock_sidecar.py`（原仅用于 D02 sidecar 模拟）并核对无残留引用。
2. **单进程打包无头冒烟入口与打包脚本/CI 适配（`A02` / `A03` / `D01` / `D02`）**：
   - 在 `desktop/src/main.rs` 顶部（早于 Tauri GUI 窗体创建与 `tauri_plugin_single_instance` 注册）支持隐藏参数 `--smoke-embedded`：
     - 仅在受控隔离 `HOME`/`USERPROFILE` 下执行无头嵌入式探活：创建 Tokio 运行时并调用 `start_embedded_desktop(DesktopRuntimeOptions { cli_port: Some(0), current_exe: Some(current_exe), tray_available: Some(true), ..Default::default() }, ...)`；
     - 实证检查：`GET /healthz == 200`、`GET /static/ == 200`（证实单进程主二进制正确解析 `_internal/resources/web/dist/index.html`）、`GET /local/desktop/shell == 404`、`service.render_tray_icon(false/true)` 返回有效 PNG、`conflua_runtimes::resolve_cli_executable(Some(&current_exe))` 指向包内真实 `conflua-cli`；
     - 输出单行 JSON（含 `status: "ok"`、`version`、`url`、`cliExecutable`、`readyMs`、`rssMib`），随后调用 `shutdown_blocking(false, Duration::from_secs(5))` 确认 `runtime.json` 清理、`desktop-exited` 落盘、`logs/conflua.log` 写入并退出 `0`；
     - 全程不创建 GUI 窗口、不触发 `tauri_plugin_single_instance`、零干扰宿主机桌面实例，兼容 macOS/Windows 本机与无头 CI。
   - 更新 `scripts/desktop_build.py`：
     - 保持 100% 升级兼容包布局（`D01`）：Windows `dist/conflua/{conflua.exe,conflua-cli.exe,_internal/resources/...}`；macOS `dist/Conflua.app/Contents/{MacOS/conflua,Info.plist,Resources/backend/{conflua-cli,_internal/resources/...}}`；
     - macOS `validate_package` 对**主程序 `Contents/MacOS/conflua` 与 `Contents/Resources/backend/conflua-cli` 双二进制**均执行 `lipo -archs` 与 `verify_macos_no_openssl_linkage`（零外部 OpenSSL 动态库）；
     - 将 `smoke_tauri_sidecar` 替换为 `smoke_embedded_desktop(executable, package.parent)`，在临时隔离 `HOME`/`USERPROFILE` 中执行 `<executable> --smoke-embedded` 并核验输出 JSON、`cliExecutable` 与日志文件；更新 `--build`/`--smoke` 文案与日志；
   - 更新 `tests/unit/packaging/test_desktop_build.py`（顺手清理 `create_package` 辅助函数中遗留的 `alembic.ini` / `migrations/sqlite/env.py` / `conflua/logging.yaml` 3 个无用占位文件）、`test_desktop_restart.py`、`.github/workflows/build-desktop.yml` 与 `.gitlab-ci.yml`。
3. **黑盒契约测试服务端切至 `conflua-server`（`A01` / `A04`）**：
   - 删除废弃的 `tests/contract/test_desktop_host_d02.py`；
   - 在 `crates/conflua-server/src/main.rs` 支持可选环境变量 `CONFLUA_SERVER__READY_FILE`（绑定端口成功后原子写入 `{"url":"http://127.0.0.1:<port>"}`，零端口竞态且不污染 stdout/stderr），并补单测；
   - 将 `tests/contract/conftest.py`（及 `test_upgrade_and_rollback.py`、`test_phase2_infra_tasks_parity.py`、`test_remote_access_parity.py`、`test_phase4_remote_peers_parity.py`）的测试服务端启动统一改为 `conflua-server`（显式 `CONFLUA_REMOTE_ACCESS__VISIBLE=true` 与 `CONFLUA_SERVER__READY_FILE`，通过 `SIGTERM`/优雅停止回收进程），确保全部 CLI/MCP/API/远程访问/升级回滚契约测试 100% 通过。
4. **真实打包、升级兼容性验证、量化基准与文档收敛（`A02`–`A04`）**：
   - 在隔离 `HOME` / `USERPROFILE` 下执行真实 `make desktop-build` 与 `make desktop-smoke`（严禁 `--restart` / `restart=1` / `scripts/desktop_restart.py`）；
   - 使用 `conflua_desktop_host::update::archive::validate_desktop_archive()` 验证真实产出的 `dist/conflua-<ver>-macos-arm64.zip`（同时保留 Windows 布局单测），并核验 `.sha256`、`codesign --verify --deep --strict`、`lipo -archs`、`otool -L`；
   - 采集并记录 Phase II 单进程版 vs Phase I Rust sidecar 版的 `conflua-cli` 体积、`Conflua.app`/ZIP 体积、`--smoke-embedded` 冷启耗时与 RSS 对照数据；
   - 更新 `desktop/README.md`（清理历史 sidecar / Dynaconf / `host/tray.py` / `mock_sidecar.py` 描述）、`docs/guide/macos-desktop.md`、`docs/guide/windows-desktop.md`、`docs/guide/releases.md`、`README.md`、`README.en.md`（零个人绝对路径、零断链）。

## Implementation steps / 实施步骤

1. 剥离 `crates/conflua-cli` 的 `desktop-host` 与服务端依赖（删除 `desktop_host.rs` / `desktop_host_logging.rs`、替换 2 处 `axum` 测试桩为 `TcpListener`、核验 `cargo tree -p conflua-cli`），删除 `desktop/scripts/mock_sidecar.py`；
2. 在 `crates/conflua-server` 增加可选 `CONFLUA_SERVER__READY_FILE`，在 `desktop/src/main.rs` 增加 `--smoke-embedded` 无头嵌入式冒烟模式，同步适配 `scripts/desktop_build.py`、打包单测、CI 配置与 `tests/contract/`；
3. 在隔离 `HOME` 下执行真实 `make desktop-build`、`make desktop-smoke`、升级归档校验与量化基线采集，更新桌面/发布/顶层 README 文档并跑通全仓门禁。

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行，隔离 `HOME`/`USERPROFILE` 且严禁 `--restart`）：
  - `cargo tree -p conflua-cli --locked`（确认零 `axum`/`conflua-http`/`conflua-runtimes`/`conflua-remote`/`conflua-desktop-host`/`conflua-desktop-runtime`）
  - `make check`
  - `make test`
  - `cargo build -p conflua-cli -p conflua-server --locked && uv run --locked --no-sync pytest tests/contract -v`
  - 隔离 `HOME` 下 `make desktop-build` 与 `make desktop-smoke`
  - 真实产物校验：`dist/conflua-<ver>-macos-arm64.zip` 通过 `validate_desktop_archive()` + `.sha256` + `codesign --verify --deep --strict` + `lipo -archs` + `otool -L`（双二进制零 OpenSSL）+ 记录体量/冷启/RSS 对比数据
  - 核对主仓洁净、`git diff --check` 零告警、文档 0 断链且 0 个人绝对路径。
