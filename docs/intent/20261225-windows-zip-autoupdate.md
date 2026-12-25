# Intent / 意图：windows-zip-autoupdate

最后修改时间: 2026-12-25 15:05:00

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
  4. **防占用与失败可见性加固（2026-12-25 实机问题复盘追加）**：实机升级 `0.238.2 → 0.239.2` 时暴露两项问题——① `conflua.exe` / `conflua-cli.exe` 启动与更新重启后 CWD 停留在安装目录，导致托管拉起的智能体（`codex`/`agy` 等）及 MCP 子进程全部继承 `<install_dir>` 工作目录句柄，配合 `SILENT_BREAKAWAY_OK` 极易锁死便携目录；② 外部更新脚本替换失败回滚重拉旧版后仅写 `updater.log`，前端重启后静默重新提示“发现新版本”，用户无法得知上次升级失败及目录被占用原因。本轮追加工作目录隔离与失败落盘/UI 反馈闭环。

## Scope / 范围

- **纳入本轮范围**：
  1. 后端 `src/conflua/bootstrap/desktop/host/update/`：`release.py`（恢复 Windows x64 目标 + Windows/macOS 双匹配）、`archive.py`（Windows Tauri ZIP 结构校验与安全解压）、`installer.py`（Windows 便携目录可写性与非 NSIS 判定、纯 Tauri PowerShell 外部替换脚本与启动器）、`__init__.py` 导出同步。
  2. 构建、发布脚本与 CI：`scripts/desktop_build.py`（Windows `make desktop-build` 产出 `conflua-<ver>-windows-x64-tauri.zip` + `.sha256` 与 `GITHUB_OUTPUT`）、`scripts/desktop_restart.py`、`Makefile` 帮助说明、`scripts/release.py`（13 项必填资产）、`.github/workflows/build-desktop.yml`（Windows ZIP 校验、Actions Artifact 上传与 Draft Release 11 项桌面资产汇总）、`.gitlab-ci.yml`（同步上传 Windows ZIP 与 `.sha256`）。
  3. 单元测试与本地验证：更新并补齐 `tests/unit/bootstrap/desktop/host/test_update.py`、`tests/unit/packaging/test_desktop_build.py`、`tests/unit/packaging/test_desktop_restart.py`、`tests/unit/packaging/test_release.py`；运行全仓 `make check`、`make test` 与本机 Windows 打包校验。
  4. 文档同步：`docs/guide/{windows-desktop,macos-desktop,releases}.md`、`desktop/README.md`、`help/content/{,en/}{getting-started/install,reference/settings-updates}.md`。
  5. **防占用与失败反馈追加范围**：`desktop/src/{sidecar.rs,main.rs}`（打包态将外壳与 sidecar 工作目录切离安装目录，开发态 `CONFLUA_DESKTOP_HOST_CMD` 保持原目录）、`src/conflua/bootstrap/desktop/host/sidecar.py`（冻结态启动二次兜底切离安装目录至 `active_user_root`）、`src/conflua/bootstrap/desktop/host/update/{installer,state,manager,__init__}.py`（更新重启不将 `-WorkingDirectory` 指向安装目录；替换失败写入 `last-update-error.json` 并在重启后暴露 `install_dir_locked` / `install_failed`，不被启动 2.5s 自动检查静默覆盖）、`web/src/components/AboutInfoContent.vue` 与 `web/src/i18n/{zh-CN,en}.ts`（展示目录占用与安装失败明确文案）。
- **不纳入本轮范围**：
  - 本轮不移除现有 Release 产物名中的 `-tauri` 后缀（留待下一阶段过渡完成后统一切换，已于 `1f6d2edc` 独立演进）；
  - 不为 `.zip` 新增 minisign `.zip.sig` 验签（保持与现行 macOS ZIP 一致的 `.sha256` + 布局校验口径）；
  - 不修改 `mobile/` Android 代码；
  - 不自行执行 `git commit` / `git push` / 远程发版。

## Acceptance criteria / 验收标准

- **A01（Windows 便携 ZIP 自动更新链路完整可用）**：`detect_desktop_target()` 正确识别 Windows x64 与 macOS `amd64`/`arm64`；`detect_install_capability()` 对可写的 Windows 便携 Tauri 目录（含 `conflua.exe` 与 `_internal/`、不含 `uninstall.exe`）返回 `can_apply_in_place=True`，对含 `uninstall.exe` 的 NSIS 安装目录、非冻结态或不可写目录拒绝原地覆盖；`validate_desktop_archive()` 与 `extract_desktop_archive()` 严格校验路径安全与纯 Tauri 布局（`conflua/conflua.exe`、`conflua/conflua-cli.exe`、`conflua/_internal/`），拒绝缺失文件或旧 PyWebView 布局；`build_windows_updater_script()` 与 `launch_external_updater()` 生成纯 Tauri PowerShell 脚本（无 PyWebView `conflua.com` / `_internal\conflua-cli.exe` 残留），等待双 PID 退出、支持跨盘暂存与失败回滚重启。
- **A02（Windows 与 macOS 双匹配策略就绪）**：`extract_desktop_release_candidate()` 与 `select_desktop_release_from_list()` 对 Windows x64 和 macOS `amd64`/`arm64` 均优先匹配无后缀 `conflua-<ver>-<system>-<arch>.zip`，缺失时回退匹配 `conflua-<ver>-<system>-<arch>-tauri.zip`，同步解析匹配项对应的 `.sha256` 文件与可信 GitHub URL，拒绝不可信域名及草稿/预发布版本。
- **A03（构建、发布与 CI 13 项资产契约一致）**：`scripts/desktop_build.py` 在 Windows 下产出 `dist/conflua/` 及 `dist/conflua-<ver>-windows-x64-tauri.zip` + `.sha256` 并输出完整 `GITHUB_OUTPUT`；`.github/workflows/build-desktop.yml` 校验并上传 Windows ZIP 制品，`release` job 汇总校验 11 项桌面资产；`scripts/release.py` `expected_release_asset_names()` 返回精确 13 项必填资产；`.gitlab-ci.yml` 同步发布 Windows ZIP 与 `.sha256`。
- **A04（全仓质量门禁与本地验证通过）**：`make check`（Python `mypy`/`ruff`、Web `typecheck`/`lint`/`format`、Rust `fmt`/`clippy -D warnings`）与 `make test`（Python `pytest` 零警告、Web `vitest`、Rust `cargo test --locked`）全部通过；本机 Windows 打包验证产物结构与 ZIP 归档通过。
- **A05（指南与中英帮助文档一致）**：`docs/guide/`、`desktop/README.md` 与 `help/content/` 中英文档准确反映 Windows 双制品（NSIS 安装包 + 便携 ZIP）、13 项必填 Release 资产与两种更新模式。
- **A06（进程工作目录与安装目录解耦）**：打包态下 Rust 外壳（`desktop/src/{main.rs,sidecar.rs}`）、冻结态 Python sidecar（`sidecar.py`）以及外部更新脚本重拉 `conflua.exe`（`installer.py`）均不再将当前工作目录停留在 `<install_dir>`（切换至用户主目录 / `~/.conflua` 等安装目录外的持久目录），避免托管智能体与 MCP 子进程继承安装目录句柄；开发态（`CONFLUA_DESKTOP_HOST_CMD` 或非冻结态）工作目录不受影响。
- **A07（外部替换失败落盘与重启后界面反馈）**：外部更新脚本在原子替换目录失败（`install_dir_locked`）或安装异常（`install_failed`）时将结构化错误写入 `~/.conflua/updates/last-update-error.json`，成功换入后清理该标记；旧版重拉启动后 `DesktopUpdateManager` 读取有效错误（目标版本仍高于当前版本）并呈现 `status="error"`，启动自动静默检查（`manual=False`）不覆盖该错误，用户点「检查更新」（`manual=True`）时清除标记并直接复用本地缓存包；Web「关于」面板中英文清晰提示目录占用或安装失败原因。

## Workload and decomposition / 工作量与拆分

- 本变更聚焦单一垂直链路（后端 `host/update/` + 打包/发布脚本 + CI + 文档，不涉及 Rust/Web/Mobile 业务修改），采用单一计划由当前会话连续完成实施与验证，无需拆分多子任务文档。

## Questions and decisions / 未决问题与决定

- **D01（命名与双匹配策略，已确认）**：本轮继续以 `conflua-<ver>-windows-x64-tauri.zip` + `.sha256` 发布（避开 `v0.237.1` PyWebView 对无后缀 `windows-x64.zip` 的旧布局校验冲突），同时在 Windows 与 macOS 客户端更新器上线双匹配（优先无后缀 `.zip`，回退 `-tauri.zip`）。
- **D02（校验口径，已确认）**：采用与现行 macOS ZIP 一致的 `.sha256` 强制校验 + ZIP 路径穿越与 Tauri 布局校验 + 双 PID 等待与 PowerShell 备份/回滚替换，不额外引入 `.zip.sig` minisign 验签。

## Risks and review / 风险与审查记录

- **风险**：
  - Windows 文件锁场景（杀软扫描、外部终端或残留进程持有 `_internal/` 句柄）可能导致 PowerShell `Move-Item` 失败；脚本已保留 25 次 × 400ms 重试、失败回滚旧目录并重新拉起旧 `conflua.exe` 的保护机制，同时在 `~/.conflua/logs/updater.log` 落盘诊断日志。
  - 若未来在仍有大量 `v0.237.1` PyWebView 活跃客户端时就移除 `-tauri` 后缀，旧客户端可能误命中无后缀 `.zip`；本轮保留 `-tauri` 产物名并先上线双匹配，将风险隔离到下一阶段由发版节奏控制。
- **用户确认与授权来源**：2026-12-25，用户在 Conflua 频道 `0SMRFKZGG0AC3` `seq:17` 指示优先补回 Windows ZIP 并支持自动升级，并于 `seq:19` 明确确认“按推荐项实施”（采纳 D01/D02 推荐方案并授权直接推进实施与验证）；2026-12-25 15:03，用户在同频道 `seq:51` 授权定位本历史 Flow 文档、更新任务并实施 `A06`/`A07`（CWD 隔离与失败落盘/UI 反馈）。
