# Plan / 计划：rust-parity-cutover

最后修改时间: 2026-12-28 12:28:00

## Review status / 审查状态

Accepted

## Intent and baseline / 意图与基线

- **关联意图**：[20261228-rust-parity-cutover.md](../intent/20261228-rust-parity-cutover.md)（`Accepted`）
- **阶段定位**：**Phase I 终局与 M1 分界线验收门（Stage 5）**。基线：`conflua/pure-rust` @ `fbca79b7`（Stage 0–4 全部独立验收通过并提交，全仓 172 条 Rust 单测、双端 25/25 黑盒契约全绿，含真实 Go `gate` 与桩进程四大 Agent）。
- **分界线纪律（D01）**：
  - 本阶段仅执行 100% 对等总验收与默认 sidecar/镜像/CI 平稳切流至 Rust，**保留 `src/conflua/`、`packaging/tauri/backend.spec` 及 `sidecar=python` 一键回退开关**；
  - 绝不越过 M1 分界线（不并入 Tauri 单进程、不删 Python 源码、不改外部 API/Schema）。

## Key architecture decisions (resolving Q01 & Q02) / 关键设计拍板

1. **Q01 存量客户端跨版本无感升级兼容（零过渡桥接版）**：
   - 经核查存量 Python 客户端 `src/conflua/bootstrap/desktop/host/update/archive.py::validate_desktop_archive()`，Windows ZIP 校验 `conflua/{conflua.exe,conflua-cli.exe}` + `conflua/_internal/*`，macOS ZIP 校验 `Conflua.app/Contents/{MacOS/conflua,Info.plist,Resources/backend/conflua-cli}` + `Resources/backend/_internal/*`；
   - **拍板**：Phase I 的 Rust sidecar 桌面包继续把前端与静态资源平铺到 `_internal/resources/`（Windows：`conflua/_internal/resources/`；macOS：`Conflua.app/Contents/Resources/backend/_internal/resources/`），包内不再包含 PyInstaller 的 Python 运行时与 wheels，仅保留 `web/dist`、`plugins/conflua`、marketplace 清单、`assets` 与 `config/conflua.yaml`。这样既让存量 Python 客户端 100% 校验通过无缝原地升级，又大幅缩减包体。
2. **Q02 静态资源与插件发现**：
   - `crates/conflua-cli/src/desktop_host.rs` 在未显式设置 `CONFLUA_STATIC__DIRECTORY` 时，优先探测 `<exe_dir>/_internal/resources/web/dist`（打包态），其次回退 `<path_root>/web/dist`（源码开发态）；同步将 `<exe_dir>/_internal/resources/assets` 传给托盘渲染器；
   - `crates/conflua-runtimes/src/plugin_sync.rs` 同步支持 `<exe_dir>/_internal/resources/plugins/conflua` 打包态插件与 marketplace 发现；
   - `crates/conflua-cli/src/main.rs` 显式声明 `bin_name = "conflua"`，保证打包后以 `conflua-cli --help` 运行仍输出 `Usage: conflua` 通过 `smoke_cli`。
3. **应急回退开关**：
   - `scripts/desktop_build.py`、`scripts/desktop_restart.py` 与 `Makefile` 统一支持 `sidecar ?= rust`（`--sidecar rust|python` / `CONFLUA_DESKTOP_SIDECAR`），默认 `rust`，传入 `sidecar=python` 一键回退 PyInstaller sidecar，且不改动既有 11 项桌面发布资产命名契约。
4. **无头容器镜像**：
   - `Dockerfile` 与 `Dockerfile.cn` 切换为多阶段 Rust `conflua-server` 构建（`rust:1.90-slim` → `debian:bookworm-slim` + `ca-certificates` + `git`），保持 `CONFLUA_SERVER__HOST=0.0.0.0`、`CONFLUA_SERVER__PORT=80`、`CONFLUA_STATIC__DIRECTORY=./static`、`appuser (10001)` 与 `EXPOSE 80` 契约完全不变。

## Task decomposition / 子任务拆解

| 子任务 | 负责人 | 可写范围 | 验收映射 |
| --- | --- | --- | --- |
| [T01-packaging-ci-docker-cutover.md](../task/20261228-rust-parity-cutover/T01-packaging-ci-docker-cutover.md) | `Rust开发-1` | `crates/conflua-cli/src/{main.rs,desktop_host.rs}`、`crates/conflua-runtimes/src/plugin_sync.rs`、`scripts/{desktop_build.py,desktop_restart.py}`、`Makefile`、`.github/workflows/build-desktop.yml`、`.gitlab-ci.yml`、`Dockerfile`、`Dockerfile.cn`、`tests/unit/packaging/test_desktop_{build,restart}.py` | `A02` / `A03` |
| [T02-upgrade-bench-and-docs.md](../task/20261228-rust-parity-cutover/T02-upgrade-bench-and-docs.md) | `Rust开发-2` | `tests/contract/test_upgrade_and_rollback.py`、`scripts/bench_rust_poc.py`、`docs/guide/{macos-desktop,windows-desktop,releases}.md`、`desktop/README.md`、`README.md`、`README.en.md` | `A01` / `A02` / `A04` |
| [T03-m1-parity-cutover-acceptance.md](../task/20261228-rust-parity-cutover/T03-m1-parity-cutover-acceptance.md) | `验收` | `docs/verification/20261228-rust-parity-cutover.md`、`docs/task/20261228-rust-parity-cutover/T03-m1-parity-cutover-acceptance.md`（只读审计代码） | `A01`–`A04` |

## Verification gates / 门禁与实测要求

1. `make check`、`cargo test --workspace --locked`、`uv run --locked --no-sync pytest tests/unit/packaging -v` 全绿；
2. 双端全量黑盒契约 `tests/contract`（含新增 `test_upgrade_and_rollback.py`）在 Python 与 Rust 端全部通过；
3. 本机 macOS arm64 真实执行 Rust sidecar `make desktop-build` 与隔离 `HOME` 下的 `make desktop-smoke`，并实测用存量 Python `validate_desktop_archive()` 校验真实产出的 `dist/conflua-0.239.2-macos-arm64.zip`、`codesign --verify --deep --strict`、`lipo -archs`、`otool -L` 零 OpenSSL；
4. 运行 `scripts/bench_rust_poc.py` 输出 Phase I 终版 Python vs Rust 基准对照数据并落盘验收报告（Windows x64 CI 实跑与 PG 在线实测如实列为环境受限待补验项）。
