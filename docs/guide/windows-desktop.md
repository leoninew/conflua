# Windows 桌面使用指南

下载和启动 Windows 桌面应用所需的环境见帮助站点。[桌面版入口](https://leoninew.github.io/conflua/reference/cli.html#desktop-entry)

从源码构建发布包的步骤见[桌面发布指南](./releases.md)。

## 源码结构

- `src/conflua/bootstrap/desktop/host/`：外壳无关的桌面宿主层（本地服务生命周期、单实例锁、窗口状态、系统菜单动作、本地化消息、启动参数、退出编排、托盘协议与空实现、应用更新），禁止导入 `webview`、`clr`、`System`、`AppKit` 或 `pywebview` 子包。
- `src/conflua/bootstrap/desktop/pywebview/`：PyWebView 外壳适配器（`app.py`、`bridge.py`、`window.py`、`launch.py`、`tray.py`），依赖方向严格为 `pywebview → host → application / infrastructure`。
- `src/conflua/desktop.py`：打包与源码桌面启动入口，委托 `conflua.bootstrap.desktop.pywebview.app.main`。
- `web/src/services/shell/`：前端外壳适配层，统一平台判定（`shellKind()`）与桌面桥接访问（`pywebviewAdapter.ts` 为唯一访问 `window.pywebview` 与 `pywebviewready` 的位置）。
- `packaging/pywebview/`：PyWebView 打包配置（`conflua.spec`、`conflua_com.cs`、`pyi_rth_shared_pyz.py`）；`packaging/tauri/` 预留给后续 Tauri 2 外壳。
- `desktop/`：预留给 Tauri 2 桌面外壳工程（见 [desktop/README.md](../../desktop/README.md)）。
- Makefile 约定：`desktop-dev` / `desktop-build` / `desktop-smoke` / `desktop-restart` 代表 PyWebView 版本；Tauri 2 版本预留独立目标 `desktop-tauri-dev` / `desktop-tauri-build` / `desktop-tauri-smoke`（由后续意图添加）。
