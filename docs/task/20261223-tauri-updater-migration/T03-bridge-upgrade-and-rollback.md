# Task / 子任务 T03：bridge-upgrade-and-rollback

最后修改时间: 2026-12-23 16:45:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[意图](../../intent/20261223-tauri-updater-migration.md)、[计划](../../plan/20261223-tauri-updater-migration.md)（修订 1，D04 / D05）；频道任务不适用。
- 交付目标与验收：便携 ZIP 版 Tauri 用户可经桥接版本升级到 NSIS 安装版；数据与配置保留；安装失败时旧版本可用；升级路径实测记录（A04、A05、A06）。
- 可写范围与前置依赖：
  - 可写：`src/conflua/bootstrap/desktop/host/update/`（Tauri 版识别安装包资产、下载校验、启动安装程序、旧目录提示标记）、`tests/unit/bootstrap/test_desktop_update.py`、`help/` 与 `docs/guide/windows-desktop.md` 的升级说明、`docs/verification/20261223-tauri-updater-migration.md`。
  - 不可写：`desktop/`、`.github/workflows/`、PyWebView 版更新行为。
  - 前置：T01、T02。
- 实施步骤与检查入口：
  1. 桥接逻辑：Tauri 便携版检测到新版本 Release 中存在 NSIS 安装包（命名在 T02 确定）时，下载并校验 SHA-256，执行安装前收尾后以半静默参数启动安装程序并退出；安装包缺失时退回现有 ZIP 流程。
  2. 旧目录处理：新安装版首次启动检测到旧便携目录标记时提示用户可手动删除，不自动删除任何用户目录。
  3. 回退：安装失败或用户取消时，旧便携版本仍可直接启动；提供打开 Release 页面的入口。
  4. 测试：资产选择优先级、校验失败拒绝、安装程序启动参数、无安装包时回退 ZIP。
  5. 端到端实测并记录：便携 ZIP 版 → 桥接版 → NSIS 安装版 → 下一版本（经 Tauri updater）；检查 `~/.conflua` 数据、偏好、窗口状态、远程访问配置与数据库；检查无残留 sidecar 进程。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-tauri`，分支 `conflua/tauri`，基线 `40a7a4d3`。
- 实际变更与偏差：
  - 后端桥接更新（T21）：`src/conflua/bootstrap/desktop/host/update/{bridge.py,__init__.py,manager.py,operations.py,release.py,state.py}`（便携 ZIP 优先选 `-tauri-setup.exe`、缺失回退 `-tauri.zip`、强制 `.sha256` 校验拒绝缺失/篡改、写入 `portable-migration.json` 且不自动删旧便携目录、双 PID 等待桥接安装脚本 `bridge-install-<ver>.ps1`），`tests/unit/bootstrap/desktop/host/test_update.py`。
  - 文档与验证（T22）：更新 `help/content/reference/settings-updates.md`、`help/content/en/reference/settings-updates.md`，撰写验证报告 [20261223-tauri-updater-migration.md](../../verification/20261223-tauri-updater-migration.md)；未改动 `desktop/`、`.github/workflows/`、PyWebView 更新逻辑与 `mobile/`。
- 检查结果：
  - `tests/unit/bootstrap/desktop/host/test_update.py` 及全量 Python 门禁（1,669 passed）通过，覆盖资产选择优先级、SHA-256 校验拒装、无 NSIS 回退 ZIP、双 PID 桥接脚本与迁移标记不删旧目录；
  - 重建 `dist/tauri/conflua/conflua.exe` 默认便携态实测 `updaterMode === "bridge"`，PyWebView `--smoke` 零回归通过。详见 [20261223-tauri-updater-migration.md](../../verification/20261223-tauri-updater-migration.md)。
- 风险与阻塞：待 CI 产出首个签名 NSIS 安装包与 `latest.json` 后，在隔离 `USERPROFILE` 下补跑「便携 ZIP → 桥接 → NSIS 安装版 → 下一版本（经 Tauri updater）」端到端实机升级并核验 `~/.conflua/` 数据完整与零残留 sidecar。
