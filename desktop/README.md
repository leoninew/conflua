# Conflua Desktop (Tauri 2 — 预留目录)

本目录与 `mobile/`、`web/`、`gate/` 并列，预留给 **Tauri 2 桌面外壳** 工程。

- 归属意图：`docs/intent/20261223-tauri-desktop-shell.md`
- 计划目录结构（由下游意图落地，本轮不创建空目录或脚手架）：

```text
desktop/
  Cargo.toml
  tauri.conf.json
  capabilities/
  src/
  icons/
```

## 与现有 PyWebView 桌面端的关系

- 现有桌面宿主与 PyWebView 适配器位于 `src/conflua/bootstrap/desktop/{host,pywebview}/`。
- 前端外壳抽象位于 `web/src/services/shell/`。
- PyWebView 打包配置位于 `packaging/pywebview/`；`packaging/tauri/` 预留给下游意图创建。

## Makefile 命名约定

- 现有目标（代表 PyWebView 版本，保持不变）：`desktop-dev`、`desktop-build`、`desktop-smoke`、`desktop-restart`。
- 预留目标（由 `tauri-desktop-shell` 新增，当前尚未添加）：`desktop-tauri-dev`、`desktop-tauri-build`、`desktop-tauri-smoke`。
