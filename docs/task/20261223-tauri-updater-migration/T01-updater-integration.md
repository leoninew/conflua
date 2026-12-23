# Task / 子任务 T01：updater-integration

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Draft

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

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线待记录。
- 实际变更与偏差：待实施。
- 检查结果：待实施。
- 风险与阻塞：待实施。
