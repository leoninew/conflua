# Intent / 意图：windows-zip-autoupdate

最后修改时间: 2026-12-25 09:35:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状**：
  - `pure-tauri-release`（`a2ba5412`）收敛为纯 Tauri 2 后，Windows x64 Release 仅发布签名 NSIS 安装包（`conflua-<ver>-windows-x64-tauri-setup.exe` + `.sha256` + `.sig` + `latest.json` + `.sha256`），取消了 Windows 便携 ZIP 制品，并在 `src/conflua/bootstrap/desktop/host/update/` 中移除了 Windows 平台目标识别、目录可写校验、ZIP 结构校验与 PowerShell 原地替换脚本。
  - Tauri 2 Rust 外壳（`desktop/src/updater.rs`）与前端路由（`web/src/services/shell/shellKind.ts`）仍完整保留按 `uninstall.exe` + `pubkey` 自动分流的机制：NSIS 安装版走 `updaterMode="tauri"`（`tauri-plugin-updater`），便携解压目录自动走 `updaterMode="bridge"`（后端 `DesktopUpdateManager`），且 `sidecar.py` 已传入外壳 `shell_pid`。
  - 现有 macOS 端 `release.py` 仅匹配 `-tauri.zip`，若后续版本直接移除 `-tauri` 后缀会导致存量 macOS 自动更新断链；同时 `v0.237.1` 及更早的 PyWebView 客户端仍按无后缀 `windows-x64.zip` 匹配旧目录结构。
- **目标**：
  1. **补回 Windows x64 便携 ZIP 制品**：恢复 `conflua-<ver>-windows-x64-tauri.zip` 与 `.sha256` 的本地构建、CI 校验与 GitHub/GitLab Release 发布，Release 必填资产由 11 项更新为 13 项，与现有 `-tauri` 体系一致，不与 `v0.237.1` PyWebView 占用的无后缀 `windows-x64.zip` 冲突。
  2. **支持 Windows 便携 ZIP 自动原地升级**：在后端 `host/update/` 恢复纯 Tauri 布局的 Windows x64 `bridge` 更新链路（强制 `.sha256` 校验 + ZIP 路径安全与 Tauri 目录布局校验 + 双 PID 退出等待 + PowerShell 备份/跨盘暂存/原子替换与失败回滚，并直接复用已有的 HTTP Range 断点续传下载），与 NSIS 安装版的 `updaterMode="tauri"` 互不干扰。
  3. **为后续移除 `-tauri` 后缀做好过渡铺垫**：在 `release.py` 中统一为 Windows ZIP 与 macOS（`amd64`/`arm64`）ZIP 启用**双匹配**——优先匹配无后缀 `conflua-<ver>-<system>-<arch>.zip`，缺失时回退匹配 `conflua-<ver>-<system>-<arch>-tauri.zip`，使下个阶段彻底移除 `-tauri` 后缀时可零断链升级。

## Scope / 范围

- **纳入本轮范围**：
  1. 后端 `src/conflua/bootstrap/desktop/host/update/`：`release.py`（恢复 Windows x64 目标 + Windows/macOS 双匹配）、`archive.py`（Windows Tauri ZIP 结构校验与安全解压）、`installer.py`（Windows 便携目录可写性与非 NSIS 判定、纯 Tauri PowerShell 外部替换脚本与启动器）、`__init__.py` 导出同步。
  2. 构建、发布脚本与 CI：`scripts/desktop_build.py`（Windows `make desktop-build` 产出 `conflua-<ver>-windows-x64-tauri.zip` + `.sha256` 与 `GITHUB_OUTPUT`）、`scripts/desktop_restart.py`、`Makefile` 帮助说明、`scripts/release.py`（13 项必填资产）、`.github/workflows/build-desktop.yml`（Windows ZIP 校验、Actions Artifact 上传与 Draft Release 11 项桌面资产汇总）、`.gitlab-ci.yml`（同步上传 Windows ZIP 与 `.sha256`）。
  3. 单元测试与本地验证：更新并补齐 `tests/unit/bootstrap/desktop/host/test_update.py`、`tests/unit/packaging/test_desktop_build.py`、`tests/unit/packaging/test_desktop_restart.py`、`tests/unit/packaging/test_release.py`；运行全仓 `make check`、`make test` 与本机 Windows 打包校验。
  4. 文档同步：`docs/guide/{windows-desktop,macos-desktop,releases}.md`、`desktop/README.md`、`help/content/{,en/}{getting-started/install,reference/settings-updates}.md`。
- **不纳入本轮范围**：
  - 本轮不移除现有 Release 产物名中的 `-tauri` 后缀（留待下一阶段过渡完成后统一切换）；
  - 不为 `.zip` 新增 minisign `.zip.sig` 验签（保持与现行 macOS ZIP 一致的 `.sha256` + 布局校验口径）；
  - 不修改 `desktop/` Rust 壳代码（`updater.rs` 已按 `uninstall.exe` 正确分流）、`web/` 前端代码或 `mobile/` Android 代码；
  - 不自行执行 `git commit` / `git push` / 远程发版。

## Acceptance criteria / 验收标准

- **A01（Windows 便携 ZIP 自动更新链路完整可用）**：`detect_desktop_target()` 正确识别 Windows x64 与 macOS `amd64`/`arm64`；`detect_install_capability()` 对可写的 Windows 便携 Tauri 目录（含 `conflua.exe` 与 `_internal/`、不含 `uninstall.exe`）返回 `can_apply_in_place=True`，对含 `uninstall.exe` 的 NSIS 安装目录、非冻结态或不可写目录拒绝原地覆盖；`validate_desktop_archive()` 与 `extract_desktop_archive()` 严格校验路径安全与纯 Tauri 布局（`conflua/conflua.exe`、`conflua/conflua-cli.exe`、`conflua/_internal/`），拒绝缺失文件或旧 PyWebView 布局；`build_windows_updater_script()` 与 `launch_external_updater()` 生成纯 Tauri PowerShell 脚本（无 PyWebView `conflua.com` / `_internal\conflua-cli.exe` 残留），等待双 PID 退出、支持跨盘暂存与失败回滚重启。
- **A02（Windows 与 macOS 双匹配策略就绪）**：`extract_desktop_release_candidate()` 与 `select_desktop_release_from_list()` 对 Windows x64 和 macOS `amd64`/`arm64` 均优先匹配无后缀 `conflua-<ver>-<system>-<arch>.zip`，缺失时回退匹配 `conflua-<ver>-<system>-<arch>-tauri.zip`，同步解析匹配项对应的 `.sha256` 文件与可信 GitHub URL，拒绝不可信域名及草稿/预发布版本。
- **A03（构建、发布与 CI 13 项资产契约一致）**：`scripts/desktop_build.py` 在 Windows 下产出 `dist/conflua/` 及 `dist/conflua-<ver>-windows-x64-tauri.zip` + `.sha256` 并输出完整 `GITHUB_OUTPUT`；`.github/workflows/build-desktop.yml` 校验并上传 Windows ZIP 制品，`release` job 汇总校验 11 项桌面资产；`scripts/release.py` `expected_release_asset_names()` 返回精确 13 项必填资产；`.gitlab-ci.yml` 同步发布 Windows ZIP 与 `.sha256`。
- **A04（全仓质量门禁与本地验证通过）**：`make check`（Python `mypy`/`ruff`、Web `typecheck`/`lint`/`format`、Rust `fmt`/`clippy -D warnings`）与 `make test`（Python `pytest` 零警告、Web `vitest`、Rust `cargo test --locked`）全部通过；本机 Windows 打包验证产物结构与 ZIP 归档通过。
- **A05（指南与中英帮助文档一致）**：`docs/guide/`、`desktop/README.md` 与 `help/content/` 中英文档准确反映 Windows 双制品（NSIS 安装包 + 便携 ZIP）、13 项必填 Release 资产与两种更新模式。

## Workload and decomposition / 工作量与拆分

- 本变更聚焦单一垂直链路（后端 `host/update/` + 打包/发布脚本 + CI + 文档，不涉及 Rust/Web/Mobile 业务修改），采用单一计划由当前会话连续完成实施与验证，无需拆分多子任务文档。

## Questions and decisions / 未决问题与决定

- **D01（命名与双匹配策略，已确认）**：本轮继续以 `conflua-<ver>-windows-x64-tauri.zip` + `.sha256` 发布（避开 `v0.237.1` PyWebView 对无后缀 `windows-x64.zip` 的旧布局校验冲突），同时在 Windows 与 macOS 客户端更新器上线双匹配（优先无后缀 `.zip`，回退 `-tauri.zip`）。
- **D02（校验口径，已确认）**：采用与现行 macOS ZIP 一致的 `.sha256` 强制校验 + ZIP 路径穿越与 Tauri 布局校验 + 双 PID 等待与 PowerShell 备份/回滚替换，不额外引入 `.zip.sig` minisign 验签。

## Risks and review / 风险与审查记录

- **风险**：
  - Windows 文件锁场景（杀软扫描、外部终端或残留进程持有 `_internal/` 句柄）可能导致 PowerShell `Move-Item` 失败；脚本已保留 25 次 × 400ms 重试、失败回滚旧目录并重新拉起旧 `conflua.exe` 的保护机制，同时在 `~/.conflua/logs/updater.log` 落盘诊断日志。
  - 若未来在仍有大量 `v0.237.1` PyWebView 活跃客户端时就移除 `-tauri` 后缀，旧客户端可能误命中无后缀 `.zip`；本轮保留 `-tauri` 产物名并先上线双匹配，将风险隔离到下一阶段由发版节奏控制。
- **用户确认与授权来源**：2026-12-25，用户在 Conflua 频道 `0SMRFKZGG0AC3` `seq:17` 指示优先补回 Windows ZIP 并支持自动升级，并于 `seq:19` 明确确认“按推荐项实施”（采纳 D01/D02 推荐方案并授权直接推进实施与验证）。
