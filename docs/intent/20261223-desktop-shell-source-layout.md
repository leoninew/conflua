# Intent / 意图：desktop-shell-source-layout

最后修改时间: 2026-12-23 11:00:04

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **场景**：桌面端将以 PyWebView 与 Tauri **并行发布**（见 [tauri-desktop-shell](20261223-tauri-desktop-shell.md) D04），两种外壳必须共用同一套 Python 后端、同一份 `web/dist` 与同一仓库构建入口。本意图是 `tauri-desktop-shell` 的**前置**意图，先完成源码结构调整，为并行外壳腾出清晰边界。
- **现状问题**：
  - 桌面相关 Python 代码集中在 `src/conflua/bootstrap/desktop*.py`（9 个文件约 3100 行）与 `src/conflua/bootstrap/desktop_update/`，**外壳无关能力**（本机服务 `LocalApiServer`、单实例锁与 `runtime.json`、窗口状态存储、工作区打开、退出会话服务编排、原生文案、更新器、远程访问运行时）与 **PyWebView 专属实现**（`DesktopWindowBridge` / `js_api`、WinForms 托盘、`_start_webview`、窗口事件挂接、Win32 / AppKit 激活）混在一起，Tauri sidecar 无法干净复用。
  - 前端 `isDesktopShell() = Boolean(window.pywebview)` 在 `web/src` 19 个文件约 100 处被直接引用，桌面桥接调用（`desktopExit.ts`、`desktopPathPicker.ts`、`desktopShellUx.ts`、`desktopUpdate.ts`、`remoteAccessBridge.ts` 等）直接访问 `window.pywebview.api`，Android 桥接另走 `capacitorBridgeCore.ts`，缺少统一适配层。
  - `packaging/`（`conflua.spec`、`conflua_com.cs`、`pyi_rth_shared_pyz.py`）、`scripts/desktop_build.py` 与 `Makefile` 的 `desktop-*` 目标只面向单一外壳，没有 Tauri 工程的落位约定。
- **目标**：以**零行为变更**的纯结构调整（参照两阶段架构熵减中的第一阶段纪律）建立：
  1. Python 侧“外壳无关桌面宿主 + 外壳适配器”的分层；
  2. 前端唯一平台判断入口 `shellKind()` 与 `ShellBridge` 适配层；
  3. Tauri Rust 工程、打包脚本与 `Makefile` 目标的目录与命名约定。

## Scope / 范围

- **纳入范围**：
  1. **Python 分层**（`src/conflua/bootstrap/` 内调整）：
     - 抽出外壳无关的桌面宿主模块：本机服务与端口绑定、单实例与运行时端点、窗口状态存储、工作区动作、退出会话与下线通知编排、原生文案、更新器、远程访问运行时。
     - PyWebView 专属代码（`js_api` 桥、WinForms 托盘、webview 启动与窗口事件、平台激活）收敛到独立的 PyWebView 适配器子包。
     - 外壳无关模块不得导入 `webview`、`clr` / pythonnet 等外壳依赖。
     - `src/conflua/desktop.py` 入口、`conflua-cli` 行为与 PyInstaller 产物布局（含 Windows `_internal` 目录与 `conflua-cli.exe`）保持不变。
  2. **前端适配层**（`web/src/services/` 内新增 shell 适配目录）：
     - `shellKind(): "desktop" | "android" | "browser"` 作为唯一平台判断入口；桌面识别兼容现有 `window.pywebview`，并预留外壳显式注入标记（如 `window.__confluaDesktopShell`）的识别约定。
     - `ShellBridge` 接口按能力域组织（退出、路径选择、外壳设置与未读、应用更新、远程访问、工作区动作等），提供 PyWebView 适配器与 Android 适配器；Android 适配器包装现有 `__confluaAndroidShell` 调用，契约不变。
     - 替换 19 个文件中对 `window.pywebview` 与 `isDesktopShell()` 的直接依赖，业务组件只依赖 `shellKind()` / `ShellBridge`。
  3. **目录与构建约定**：
     - 确定 Tauri Rust 工程位置（建议仓库根 `desktop/`，采用 `src-tauri` 结构：`Cargo.toml`、`tauri.conf.json`、`capabilities/`、`src/`），本轮只落位目录说明，不写 Rust 代码。
     - `packaging/` 按外壳分目录（如 `packaging/pywebview/`，预留 `packaging/tauri/`），同步 `scripts/desktop_build.py` 与 CI 中的路径引用。
     - 约定 `Makefile` 中并行外壳的目标命名（现有 `desktop-dev` / `desktop-build` / `desktop-smoke` / `desktop-restart` 保持兼容），并在 `make help` 中可见。
  4. **文档**：更新 `docs/guide/` 中桌面架构说明，记录新目录边界与依赖方向。
- **不纳入范围**：
  - 任何用户可见行为变化、新增 `/local/desktop/*` 接口或 `js_api` 方法签名变更。
  - Tauri Rust 代码、sidecar 入口实现与 Tauri 打包（归属 `tauri-desktop-shell`）。
  - `mobile/` Android 原生壳及 `__confluaAndroidShell` 契约修改。
  - 数据库 Schema、`/api/*` 契约与业务逻辑调整。

## Acceptance criteria / 验收标准

- A01：**零行为变更**——PyWebView 桌面端在 Windows 与 macOS 上窗口、托盘、退出确认、路径选择、远程访问、应用更新、工作区打开等功能与调整前一致；发布制品名称与目录布局不变，已安装旧版本可通过现有 `desktop_update` 原地升级到本版本。
- A02：**Python 依赖方向**——外壳无关桌面宿主模块不导入 `webview`、`clr` / pythonnet 等外壳依赖（有可执行的导入检查或单元测试证明），PyWebView 专属实现全部位于适配器子包内。
- A03：**前端单一平台判断**——`web/src` 中除 shell 适配目录外不存在对 `window.pywebview`、`window.__confluaAndroidShell` 的直接访问；单元测试覆盖桌面 / Android / 浏览器三态与“Android 环境下不得判定为桌面”的反向用例。
- A04：**Android 与浏览器零回归**——`mobile/` 无改动；Android 与浏览器远程访问路径下 `remoteContext`、Android 桥接相关现有单元测试全部通过且断言未被削弱。
- A05：**结构约定落位**——Tauri 工程目录、`packaging/` 分目录、`Makefile` 目标命名在仓库与 `docs/guide/` 中可见；`build-desktop.yml` 在调整后仍产出与调整前同名同布局的三平台制品。
- A06：**质量门禁**——`make check`、`make test`、Web lint / typecheck / test 全部通过；文件移动尽量使用 `git mv` 保留历史。

## Workload and decomposition / 工作量与拆分

- 单一计划，按三个可独立审查的子任务推进：
  - **T01 Python 桌面宿主分层**：模块拆分与导入路径迁移，测试同步迁移。
  - **T02 前端 shell 适配层**：`shellKind()`、`ShellBridge`、PyWebView / Android 适配器与 19 个文件的引用替换。
  - **T03 目录与构建约定**：`packaging/` 分目录、`scripts/desktop_build.py`、`Makefile`、CI 路径与文档。
- T01 与 T02 无相互依赖可并行；T03 依赖 T01 的模块路径。本意图交付后才能进入 `tauri-desktop-shell` 的实施。

## Questions and decisions / 未决问题与决定

- **D01（定位，已决定）**：本意图作为 `tauri-desktop-shell` 的前置意图，承接原计划中的前端平台适配层（原 T01）与 Rust 工程位置决策（原 Q04）。
- **D02（变更纪律，已决定）**：仅做结构调整，不夹带行为、契约或 Schema 变化；发现必须改行为的点记录到 `tauri-desktop-shell`。
- **Q01（Python 包命名，已在 Plan D01 关闭）**：采用 `src/conflua/bootstrap/desktop/host/` 与 `src/conflua/bootstrap/desktop/pywebview/`，不保留旧路径门面。
- **Q02（Makefile 命名，已在 Plan D04 关闭）**：现有 `desktop-*` 目标代表 PyWebView，Tauri 新增独立目标 `desktop-tauri-dev` / `desktop-tauri-build` / `desktop-tauri-smoke`。

## Risks and review / 风险与审查记录

- **风险**：
  - 大量导入路径迁移可能遗漏 PyInstaller `hiddenimports` 或运行时动态导入，需在打包冒烟中验证。
  - 前端 19 个文件引用替换若改变判断时机（如模块初始化时读取全局变量），可能影响冷启动行为，需保持求值时机一致。
  - 单元测试中对私有函数的导入（如 `conflua.bootstrap.desktop.__all__` 暴露的 `_` 前缀符号）需同步迁移，避免削弱断言。
- **用户授权与来源**：用户在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd`（2026-12-23 10:30）答复第 2、4 项：采用并行版本、源码结构需调整并作为前置 flow 意图、Rust 工程位置随本意图确定；2026-12-23 10:57 确认意图理解无误并要求拆分任务，本意图据此接受并进入 Plan。
