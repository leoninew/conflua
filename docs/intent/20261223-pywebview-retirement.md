# Intent / 意图：pywebview-retirement

最后修改时间: 2026-12-23 14:31:51

## Review status / 审查状态

Draft

## Background and goals / 背景与目标

- **现状**：
  - [tauri-desktop-shell](20261223-tauri-desktop-shell.md) 已在 Windows x64 交付 Tauri 版本，与 PyWebView 版本**并行发布**（D04）。两种外壳共用 `~/.conflua` 数据目录与 `desktop.lock` 单实例锁；Windows 上 Tauri 版的 WebView2 数据目录与 PyWebView 共用 `~/.conflua/webview`。
  - `desktop_update` 按外壳版本**严格隔离**资产：PyWebView 版只匹配 `conflua-<ver>-<platform>.zip`，Tauri 版只匹配 `conflua-<ver>-<platform>-tauri.zip`。因此**存量 PyWebView 用户永远不会被自动迁移到 Tauri 版**。
  - macOS 目前只有 PyWebView 版，Tauri 版取决于 [macos-tauri-signing](20261223-macos-tauri-signing.md)；Tauri updater 迁移见 [tauri-updater-migration](20261223-tauri-updater-migration.md)。
  - 当前 PyWebView 专属资产：
    - Python：`src/conflua/bootstrap/desktop/pywebview/`（`app.py`、`bridge.py`、`events.py`、`launch.py`、`tray.py`、`window.py`），`pyproject.toml` 的 `desktop = ["pywebview==6.2.1"]` 可选依赖（含 pythonnet 间接依赖），`src/conflua/desktop.py` GUI 入口。
    - 打包：`packaging/pywebview/`（`conflua.spec`、`conflua_com.cs` 控制台中转、`pyi_rth_shared_pyz.py`），`scripts/desktop_build.py` 的 `--edition pywebview`（默认值）分支，`scripts/desktop_restart.py` 的 PyWebView 进程识别。
    - 构建入口：`Makefile` 的 `desktop-dev` / `desktop-build` / `desktop-smoke` / `desktop-restart`，`build-desktop.yml` 中 Windows 与 macOS 双架构的 PyWebView 任务与 Release 资产。
    - 前端：`web/src/services/shell/pywebviewAdapter.ts` 及 `shellKind()` 中的 `window.pywebview` 判定。
    - 测试与文档：PyWebView 相关单测、`help/` 下载说明、`docs/guide/windows-desktop.md` 与 `docs/guide/macos-desktop.md`。
- **问题**：长期并行维护两套外壳会使每个桌面功能都要实现与验收两遍，PyWebView + pythonnet 的脆弱性持续存在，发布资产与 CI 时长翻倍。
- **目标**：在满足退役门槛后，**平滑地把存量 PyWebView 用户迁移到 Tauri 版**，随后从代码库、构建流水线与文档中移除 PyWebView 外壳，桌面端只保留 Tauri 一种外壳。

## Scope / 范围

- **纳入范围**：
  1. **退役门槛与时间线**：明确启动退役的前置条件（见 Q01）、预告期与最后一个 PyWebView 版本号，在 Release 说明与应用内公告中提前告知。
  2. **跨外壳桥接版本**：发布最后一个 PyWebView 版本，其 `desktop_update` 在检测到新版本时改为下载对应平台的 **Tauri 制品**（届时的分发形态：便携 ZIP 或 Tauri updater 安装包），完成校验、收尾与替换 / 安装，升级后用户直接进入 Tauri 版。
  3. **用户数据连续性**：迁移后 `~/.conflua` 数据、偏好、窗口状态、远程访问配置、数据库与本地 WebView 存储（Windows 共用 `~/.conflua/webview`；macOS 若无法共用需给出迁移或可接受的降级方案）保持可用；用户快捷方式与 CLI 入口可用。
  4. **代码与依赖移除**：删除 `bootstrap/desktop/pywebview/`、`packaging/pywebview/`、`pywebview` 可选依赖、`desktop_build.py` 与 `desktop_restart.py` 中的 PyWebView 分支、`pywebviewAdapter.ts` 与 `window.pywebview` 判定，以及对应测试；`src/conflua/desktop.py` 改为仅保留 CLI 语义或按 Q03 处理。
  5. **构建入口与 CI 收敛**：移除 PyWebView 的 Makefile 目标与 CI 任务，按 Q02 决定 `desktop-tauri-*` 是否回收为 `desktop-*`；Release 资产只保留 Tauri 制品。
  6. **文档**：`help/`、`docs/guide/` 移除 PyWebView 内容，补充迁移说明与常见问题；历史 flow 文档保持原样。
- **不纳入范围**：
  - Tauri 外壳新功能开发。
  - `desktop_update` 本身的退役（按 [tauri-updater-migration](20261223-tauri-updater-migration.md) 的 Q03 另行决定；若届时 Tauri 版已全面使用 Tauri updater，可在本意图中一并移除，需在 Plan 阶段确认）。
  - Android（`mobile/`）与后端业务功能变更。

## Acceptance criteria / 验收标准

- A01：**门槛达成**——启动实施前，Q01 列出的退役门槛全部满足并有证据记录。
- A02：**自动迁移**——Windows 与 macOS 上，最后一个 PyWebView 版本通过应用内更新升级后，用户直接运行 Tauri 版，无需手动下载或重装；迁移失败时旧版本仍可启动并提示手动下载入口。
- A03：**数据连续**——迁移前后 `~/.conflua` 数据、偏好、窗口状态、远程访问配置、数据库与本地 WebView 存储保持可用（平台差异按 Plan 中确认的方案验收）；快捷方式与 `conflua` CLI 入口可用。
- A04：**代码清零**——`src/`、`web/src`、`packaging/`、`scripts/`、`Makefile`、`.github/workflows/` 与 `pyproject.toml` 中不再存在 PyWebView / pythonnet 依赖或分支（历史 `docs/archives` 等文档除外），`uv.lock` 同步更新。
- A05：**发布收敛**——CI 只构建 Tauri 桌面制品，Release 不再包含 PyWebView 资产；旧 PyWebView 客户端在退役后检查更新时得到明确提示而非报错。
- A06：**质量门禁与文档**——Python、Web、Rust 全量门禁通过，`help/` 与 `docs/guide/` 完成更新并包含迁移说明。

## Workload and decomposition / 工作量与拆分

- 预计拆分为：退役公告与门槛核对、跨外壳桥接版本（含 Windows / macOS 两个平台）、迁移实测、代码与依赖移除、构建入口与 CI 收敛、文档。桥接版本必须先于代码移除发布，并经过至少一个版本周期观察。

## Questions and decisions / 未决问题与决定

- **D01（迁移方式，已决定）**：通过“最后一个 PyWebView 版本”的应用内更新完成跨外壳迁移，而非要求用户手动重装。
- **Q01（退役门槛，待决定）**：建议同时满足：① Windows 与 macOS 均已发布 Tauri 版；② `tauri-updater-migration` 已上线（或明确桥接目标为便携 ZIP）；③ Tauri 版作为预览 / 正式版本稳定发布至少 N 个版本（建议 N≥3）且无未解决 P0 / P1；④ Android 回归矩阵在 Tauri 桌面端通过。
- **Q02（Makefile 命名，待决定）**：退役后是否把 `desktop-tauri-dev` / `desktop-tauri-build` / `desktop-tauri-smoke` 回收为 `desktop-dev` / `desktop-build` / `desktop-smoke`，并保留旧名一个周期作为别名？
- **Q03（GUI 入口，待决定）**：`src/conflua/desktop.py` 与 `conflua_com.cs` 控制台中转的去留，以及 Tauri 版下 `conflua` 命令在 Windows 终端中的使用体验是否需要等效方案。
- **Q04（桥接目标形态，待决定）**：若桥接时 Tauri 版已切换为 NSIS 安装包，PyWebView 便携目录如何处理（保留并提示删除 / 安装后自动清理）。

## Risks and review / 风险与审查记录

- **风险**：
  - 桥接版本缺陷会导致大批量用户升级失败，需要灰度或可回退机制（如撤下桥接资产）。
  - macOS 上 PyWebView（WKWebView）与 Tauri 的本地存储可能无法共用，迁移后部分前端本地状态丢失。
  - 用户自建的快捷方式、脚本或自动启动项依赖旧路径或旧进程名。
  - 退役后仍运行旧版本的用户无法获得修复，需要明确支持终止时间。
- **用户授权与来源**：用户于 2026-12-23 14:31 在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd` 要求“现在就把 PyWebView 退役和 Windows 代码签名先记成两份 flow 意图”。本意图为 Draft，实施时点取决于 Q01 门槛。
