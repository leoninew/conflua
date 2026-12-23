# Task / 子任务 T01：updater-integration

最后修改时间: 2026-12-23 16:45:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-updater-migration.md)、[计划](../../plan/20261223-tauri-updater-migration.md)（修订 1，D01 / D02）；频道任务不适用。
- 交付目标与验收：Windows Tauri 版通过 updater 插件完成检查、下载（进度 / 取消）、安装与重启，签名不符时拒绝安装，安装前完成后端收尾（A01、A02、A05）。
- 可写范围与前置依赖：
  - 可写：`desktop/Cargo.toml`、`desktop/src/`（updater 与 process 插件注册、安装前收尾命令）、`desktop/capabilities/`（updater / process 权限）、`web/src/services/shell/tauriAdapter*.ts`、`web/package.json`（`@tauri-apps/plugin-updater`、`@tauri-apps/plugin-process`）、`web/tests/services/shell/`、`src/conflua/bootstrap/desktop/host/`（Tauri 模式下禁用 `desktop_update` 自动检查，避免双更新源）。
  - 不可写：`.github/workflows/`、`tauri.conf.json` 的打包与签名配置（归 T02）。
  - 前置：`tauri-desktop-shell` 验收；G01 确认。
- 实施步骤与检查入口：
  1. 注册 `tauri-plugin-updater` 与 `tauri-plugin-process`，capability 仅授予检查、下载安装与重启所需权限。
  2. Tauri 适配器的 `app_update_get_state` / `check` / `download` / `cancel` / `install` / `open_download` 映射到插件 API 与 `AppUpdateSnapshot`；下载进度以字节数换算百分比；取消通过中止下载实现。
  3. 安装前执行 `POST /local/desktop/shutdown` 并等待外壳确认 sidecar 退出（新增外壳命令或复用 `exit_app` 的收尾逻辑），然后调用安装。
  4. Tauri 模式下后端不再启动 `desktop_update` 定时检查，`/local/desktop/update/*` 返回“由外壳处理”的明确状态，防止两套更新同时运行。
  5. 测试：适配器状态映射、进度换算、取消与错误路径（含签名错误文案）；Rust 侧安装前收尾顺序单测。
  6. 检查：Rust / Python / Web 门禁；用本地签名的测试版本完成一次检查 → 下载 → 安装 → 重启。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `40a7a4d3`。
- 实际变更与偏差：
  - 外壳（T19）：`desktop/Cargo.toml`、`desktop/Cargo.lock`（接入 `tauri-plugin-updater ~2.14.1`、`tauri-plugin-process ~2.4.0`，锁 `rust-version = "1.90"`）、`desktop/build.rs`、`desktop/src/updater.rs`（`resolve_updater_mode` 与 `run_prepare_update_install`）、`desktop/src/capabilities.rs`（动态精确端口 15 条最小权限，零 `core:default` / 零 `process:allow-exit`）、`desktop/src/commands.rs`、`desktop/src/main.rs`（拆分 `shutdown_started` / `exit_requested` 避免安装前提前 `app.exit`）、`desktop/src/protocol.rs`、`desktop/src/sidecar.rs`（剥离 `CONFLUA_TAURI_UPDATER_MODE` 并传 `--updater-mode`）、`desktop/scripts/mock_sidecar.py`。
  - 前端（T20）：`web/package.json`、`web/pnpm-lock.yaml`（`@tauri-apps/plugin-updater@^2.14.1`、`@tauri-apps/plugin-process@^2.4.0`）、`web/src/services/shell/shellKind.ts`、`web/src/services/shell/tauriUpdater.ts`、`web/src/services/shell/tauriAdapter.ts`、`web/tests/services/shell/tauriUpdater.test.ts`、`web/tests/services/shell/tauriAdapter.test.ts`；`appUpdate.ts` 与更新 UI 零改动。
  - 后端防双源（T21）：`src/conflua/interfaces/cli.py`、`src/conflua/bootstrap/desktop/host/sidecar.py`、`src/conflua/bootstrap/desktop/host/desktop_api.py`（`--updater-mode tauri` 下返回 `managedByShell: true` 且零外联）及对应单测 `test_api.py`、`test_sidecar.py`。
- 检查结果：
  - Rust：`cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test --locked`（37 passed）；
  - Web：`lint` / `format` / `typecheck` / `vitest`（183 files / 1,180 passed）/ `vite build`（3,303 modules）全绿；
  - Python：`ruff` / `mypy` / `pytest tests/unit scripts/test_agent.py`（1,669 passed）全绿；
  - 打包版隔离实测（`dist/tauri/conflua/conflua.exe`）：默认 `updaterMode === "bridge"`；`CONFLUA_TAURI_UPDATER_MODE=tauri` 下动态 ACL 放行 `plugin:updater|check` / `plugin:resources|close` 并拒绝 `plugin:process|exit` / `plugin:window|title`；`prepare_update_install` 发送 `POST /local/desktop/shutdown` (`{"notifyOffline": true}`)、sidecar 退出（0 残留）且外壳存活不提前退出；打包版 `conflua-cli.exe --updater-mode tauri` 返回 `managedByShell: true` 且零外联。详见 [20261223-tauri-updater-migration.md](../../verification/20261223-tauri-updater-migration.md)。
- 风险与阻塞：本机无 `makensis` 且仓库尚未配置生产 `TAURI_SIGNING_PRIVATE_KEY`，基于真实签名 NSIS 安装包的端到端检查 → 下载 → 安装 → 重启与篡改包 minisign 拒装待 CI 产出签名制品后补验。
