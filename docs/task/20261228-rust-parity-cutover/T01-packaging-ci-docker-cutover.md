# Task / 子任务 T01：packaging-ci-docker-cutover

最后修改时间: 2026-12-28 12:29:46

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-parity-cutover.md](../../intent/20261228-rust-parity-cutover.md)、[20261228-rust-parity-cutover.md](../../plan/20261228-rust-parity-cutover.md)（修订 1）。
- 交付目标与验收：
  1. **Rust 打包态资源与命令名对齐**：
     - `crates/conflua-cli/src/main.rs` 显式设置 `bin_name = "conflua"`（使打包态 `conflua-cli --help` 输出 `Usage: conflua` 通过 `smoke_cli`）；
     - `crates/conflua-cli/src/desktop_host.rs` 在未设 `CONFLUA_STATIC__DIRECTORY` 时优先探测 `<exe_dir>/_internal/resources/web/dist`（存在 `index.html` 时命中），其次回退 `<path_root>/web/dist`；同步将 `<exe_dir>/_internal/resources/assets` 透传给托盘渲染器（若支持）或补齐资源目录解析；
     - `crates/conflua-runtimes/src/plugin_sync.rs` 同步支持 `<exe_dir>/_internal/resources/plugins/conflua`（及上级 marketplace）打包态发现。
  2. **桌面打包与回退开关（默认 `rust`，保留 `python` 应急回退）**：
     - `scripts/desktop_build.py`：新增 `--sidecar {rust,python}` 与环境变量 `CONFLUA_DESKTOP_SIDECAR`（默认 `rust`）；`rust` 模式编译 `conflua-cli` 与 Tauri shell，平铺 `conflua-cli(.exe)` + `_internal/resources/{assets,config/conflua.yaml,web/dist,plugins/conflua,.claude-plugin,.agents}`（100% 满足存量 Python `validate_desktop_archive()` 对 `_internal/` 的要求）；`validate_package(..., sidecar=...)` 在 `rust` 模式跳过 PyInstaller 专属 `conflua/logging.yaml`/`alembic.ini`/`validate_pyz_hygiene`，并在 macOS 增加 `otool -L` 零 OpenSSL 校验；`build_tauri_bundle()` 同样支持 `sidecar=rust|python`；`python` 模式完整保留既有 PyInstaller 链路；
     - `scripts/desktop_restart.py` 与 `Makefile`：透传 `sidecar ?= rust`（`--sidecar`）至 `desktop`、`desktop-build`、`desktop-bundle`、`desktop-smoke`、`desktop-restart`。
  3. **CI 与无头容器镜像切换**：
     - `.github/workflows/build-desktop.yml`：将 `Swatinem/rust-cache@v2` 的 `workspaces` 修正为 `. -> target`，在 macOS job 增加对打包产物 `Conflua.app/Contents/Resources/backend/conflua-cli` 的 `otool -L` 零 OpenSSL 断言，保持 11 项 Release 资产契约不变；
     - `.gitlab-ci.yml`：补齐 `cargo --version` / `rustc --version` 检查并与默认 Rust `make desktop-build` / `desktop-smoke` / `desktop-bundle` 对齐；
     - `Dockerfile` 与 `Dockerfile.cn`：切换为多阶段 Rust `conflua-server` 构建，保持外部环境变量、`appuser`、端口与 `./static` 契约不变。
  4. **单测**：更新 `tests/unit/packaging/test_desktop_build.py` 与 `test_desktop_restart.py`，覆盖默认 `rust` sidecar 与 `python` 回退开关。
- 严格禁止触碰：`src/conflua/**`、`packaging/tauri/backend.spec`、`migrations/**`、`web/**`、`desktop/src/**`、`docs/guide/**`、`README*.md`、`tests/contract/**`、根 `Cargo.toml`/`Cargo.lock`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `fbca79b7`）。严格限定在 `T01` 可写范围，未触碰 `src/conflua/**`、`packaging/tauri/backend.spec`、`migrations/**`、`web/**`、`desktop/src/**`、根 `Cargo.toml`/`Cargo.lock`、`tests/contract/**`、`scripts/bench_rust_poc.py`、`docs/guide/**`、`README*.md`；未执行 `git commit` / `git push`。
- 实际变更与偏差：
  - `crates/conflua-cli/src/main.rs`：新增 `bin_name = "conflua"`；实测 `./target/debug/conflua-cli --help` 输出 `Usage: conflua [OPTIONS] [COMMAND]`。
  - `crates/conflua-cli/src/desktop_host.rs`：新增 `resolve_static_dir_with_exe`（显式 `CONFLUA_STATIC__DIRECTORY` → `<exe_dir>/_internal/resources/web/dist` → `<path_root>/web/dist`）与 `resolve_bundled_tray_icon_path`（注入 `DesktopHostService::builder().tray_icon_path(...)`）及单测。
  - `crates/conflua-runtimes/src/plugin_sync.rs`：新增 `resolve_bundled_resources_root`、`resolve_bundled_plugin_dir`、`resolve_bundled_marketplace_manifests`（优先 `<exe_dir>/_internal/resources`，回退 repo root）及单测。
  - `scripts/desktop_build.py`：新增 `resolve_desktop_sidecar`（`--sidecar` / `CONFLUA_DESKTOP_SIDECAR`，默认 `rust`）、`rust_sidecar_build_command`、`assemble_rust_sidecar`（平铺 `_internal/resources/{assets,config/conflua.yaml,web/dist,plugins/conflua,.claude-plugin,.agents}`）、`verify_macos_no_openssl_linkage`；`build_tauri_package` / `build_tauri_bundle` / `validate_package` / `main` 全面支持 `rust` 默认与 `python` 应急回退（`rust` 模式跳过 `alembic.ini`/`env.py`/`logging.yaml` 与 `validate_pyz_hygiene`，保留完整技能、marketplace、PE subsystem、`lipo`、`codesign` 与 macOS `otool -L` 零 OpenSSL 断言）。
  - `scripts/desktop_restart.py` & `Makefile`：透传 `sidecar ?= rust`（`--sidecar`）至 `desktop`、`desktop-build`、`desktop-bundle`、`desktop-smoke`、`desktop-restart`；`make desktop` 在默认 `rust` 模式先编译 `conflua-cli` 再注入 `CONFLUA_DESKTOP_HOST_CMD="target/debug/conflua-cli desktop-host --shell tauri"`，`sidecar=python` 保持原 `uv run conflua`。
  - `.github/workflows/build-desktop.yml`：两处 `Swatinem/rust-cache@v2` `workspaces` 改为 `. -> target`；在 macOS job 增加对 `dist/Conflua.app/Contents/Resources/backend/conflua-cli` 的 `otool -L` 零 OpenSSL 断言；11 项 Release 资产契约与签名检查不变。
  - `.gitlab-ci.yml`：补充 `rustc --version`、`cargo --version` 检查。
  - `Dockerfile` & `Dockerfile.cn`：切为多阶段 Rust `conflua-server` 构建（`rust:1.90-slim` → `debian:bookworm-slim` + `ca-certificates` + `git`，`Dockerfile.cn` 保留国内镜像源前缀），严格保留 `CONFLUA_SERVER__HOST=0.0.0.0`、`CONFLUA_SERVER__PORT=80`、`CONFLUA_STATIC__DIRECTORY=./static`、`appuser (10001)`、`EXPOSE 80`、`CMD ["/app/conflua-server"]`。
  - `tests/unit/packaging/test_desktop_{build,restart}.py`：将既有 PyInstaller 测试显式标为 `sidecar="python"`，并新增默认 `rust` sidecar 构建/平铺资源/`otool -L` 拒绝 OpenSSL 与 `desktop_restart` 透传 `sidecar` 的单测。
- 检查结果（全部 exit 0）：
  - `cargo fmt --all --check`：**PASS**
  - `cargo clippy --workspace --all-targets -- -D warnings`：**PASS**（零告警）
  - `cargo test --workspace --locked`：**PASS**（`174 passed; 0 failed; 0 ignored`：`conflua-cli` 21、`conflua` desktop 47、`conflua-desktop-host` 18+7、`conflua-domain` 18、`conflua-http` 2、`conflua-remote` 7、`conflua-runtimes` 32、`conflua-storage` 14+2、`conflua-workspace` 6）
  - `./target/debug/conflua-cli --help`：**PASS**（输出 `Usage: conflua [OPTIONS] [COMMAND]`）
  - `ruff format --check` / `ruff check` / `mypy`（`scripts/desktop_build.py`, `scripts/desktop_restart.py`, `tests/unit/packaging`）：**PASS**（`Success: no issues found in 8 source files`）
  - `uv run --locked --no-sync pytest tests/unit/packaging -v`：**145 passed in 3.20s**
  - CI YAML 校验（`.github/workflows/build-desktop.yml`, `.gitlab-ci.yml`）：**`YAML_OK`**
  - `make -n desktop desktop-build desktop-bundle desktop-smoke desktop-restart`（默认 `rust` 与 `sidecar=python`）：**PASS**
  - `git diff --check`：**PASS**
- 风险与阻塞：
  - 本轮未实际执行 `docker build` 或完整 `make desktop-build`（macOS `desktop-build` + `desktop-smoke` + `validate_desktop_archive()` 实包验证按计划由 `T03` 独立验收执行）。
  - Windows x64 CI 实跑与签名打包待对应环境触发。
