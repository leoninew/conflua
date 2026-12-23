# Intent / 意图：macos-tauri-shell

最后修改时间: 2026-12-23 16:30:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **背景**：
  - [tauri-desktop-shell](20261223-tauri-desktop-shell.md) 已完成 Windows x64 Tauri 2 外壳并跑通 GitHub Actions CI；原 [macos-tauri-signing](20261223-macos-tauri-signing.md) 将“未签名 macOS 打包与功能对等”与“Apple Developer ID 签名公证（卡外部账号 G01）”绑在同一 flow 中。
  - 2026-12-23 16:28 用户采纳方案 A，将无外部凭据阻塞的 macOS Tauri 工程开发独立为本意图，先完成 Tauri 工程侧双平台闭环，签名公证由独立意图 `macos-tauri-signing` 在 Apple 账号就绪后承接。
- **目标**：
  - 交付未签名的 macOS amd64 / arm64 Tauri 2 桌面端（`Conflua.app` 内嵌 Python sidecar），补齐 macOS 平台行为对等，并在 GitHub Actions `macos-15-intel` 与 `macos-15` 上跑通构建、冒烟与制品归档（暂不上传 Release，待签名公证后正式分发）。

## Scope / 范围

- **纳入范围**：
  1. **macOS `.app` 内嵌 sidecar 打包**：Python onedir 产物（`conflua-cli` + `_internal/`）放入 `Conflua.app/Contents/Resources/backend/`，Rust 外壳通过资源目录解析路径启动，开发模式继续支持 `CONFLUA_DESKTOP_HOST_CMD`。
  2. **macOS 平台行为对等**：菜单栏托盘模板图标、`Cmd+Q` 走退出流程、Dock 点击唤起（`RunEvent::Reopen`）、单实例唤起、关闭行为三选项、`Cmd` 缩放与默认右键菜单、sidecar 继承登录 shell 环境（`hydrate_macos_shell_environment`）与父进程看门狗回收。
  3. **更新资产适配**：`desktop_update` 支持 macOS Tauri 资产名 `conflua-<ver>-macos-<arch>-tauri.zip` 及 `Conflua.app/Contents/Resources/backend/conflua-cli` 的 `.app` 定位。
  4. **CI 构建与冒烟**：`.github/workflows/build-desktop.yml` 新增 macOS amd64 / arm64 未签名 Tauri 构建与冒烟（产物仅作为工作流 artifact 保存，不上传 Release；PyWebView 现有三平台任务不变）。
- **不纳入范围**：
  - Apple Developer ID 签名、Hardened Runtime entitlements、`notarytool` 公证与 stapling（归属 [macos-tauri-signing](20261223-macos-tauri-signing.md)）。
  - 为 PyWebView 版 macOS 制品签名（已确认不投入）。
  - Mac App Store 上架、沙盒化与 Universal 二进制合并。

## Acceptance criteria / 验收标准

- A01：CI 在 `macos-15-intel`（amd64）与 `macos-15`（arm64）上产出未签名 `conflua-<ver>-macos-{amd64,arm64}-tauri.zip`，`Conflua.app/Contents/Resources/backend/` 正确内嵌 `conflua-cli` + `_internal/`（零 `webview`/`pywebview` 依赖）。
- A02：macOS CI 冒烟通过（CLI、stdio MCP、`conflua-cli desktop-host` 握手拿到 `ready` → `/static/` 200 → `/local/desktop/shell` 403/200 → 优雅退出 `stopped` 且日志零令牌泄露）。
- A03：Rust 外壳条件编译覆盖 macOS 资源路径解析、菜单栏模板图标、`Reopen` 唤起与退出流程，Rust / Python / Web 全量门禁通过。
- A04：`desktop_update` 支持 macOS Tauri 资产精确匹配（不与 PyWebView 混选）与 `.app` 路径识别，单测覆盖完整。
- A05：现有 Windows Tauri 与三平台 PyWebView 构建与测试零回归；未签名 macOS Tauri 制品不上传至 GitHub Release。

## Workload and decomposition / 工作量与拆分

- 单一工程实施任务 `T01-macos-bundle-and-parity`（含 Rust 平台适配、Python 更新与打包脚本、CI 矩阵与验证文档），完成后经独立验收与 GitHub Actions macOS 双架构实跑闭环。

## Questions and decisions / 未决问题与决定

- **D01（解耦定位，已决定）**：2026-12-23 16:28 用户采纳方案 A，将原 `macos-tauri-signing` T01 拆出为本独立纯工程 flow，不受 Apple 开发者账号阻塞。
- **D02（架构形态，已决定，原 G02）**：分别发布 `amd64` 与 `arm64`，沿用 `macos-15-intel` / `macos-15` CI 矩阵，不做 Universal 合并。
- **D03（分发形态，已决定，原 G03）**：首期保持 ZIP，兼容 `desktop_update` `.app` 原地替换。
- **D04（PyWebView 签名，已决定，原 G04）**：不为 PyWebView 版投入签名维护。

## Risks and review / 风险与审查记录

- **风险**：当前本地主机为 Windows x64，macOS 端构建与无头冒烟在 GitHub Actions `macos-15` / `macos-15-intel` 验证，GUI 视觉/托盘/快捷键需后续在 macOS 真机抽检并如实记入验证文档。
- **用户授权与来源**：2026-12-23 16:03 用户在 Conflua 频道 `0SM4EVTSR0A3Z` 确认 G02–G04 并接受计划；16:28 采纳方案 A 拆分为独立纯工程 flow 并先完成 Tauri 开发。
