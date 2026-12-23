# Intent / 意图：tauri-desktop-shell

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **现状**：
  - PC 桌面端由 PyWebView 6.2.1（`desktop` 可选依赖）承载：`src/conflua/desktop.py` 为 GUI/CLI 双入口，`src/conflua/bootstrap/desktop*.py` 负责启动本机 FastAPI（`LocalApiServer`）并以 `create_window(url=f"{url}/static/", js_api=DesktopWindowBridge)` 加载 `web/dist`。
  - PyWebView 实际承担四类职责：
    1. **`js_api` 桥**：`DesktopWindowBridge` 约 30 个方法（退出确认 / 强制退出 / 取消、目录与文件选择、远程访问 13 项、应用更新 6 项、在资源管理器/终端打开工作区、关闭行为与托盘未读同步），其中大部分是纯 Python 业务逻辑，窗口只是转发通道。
    2. **窗口生命周期**：`closing` 拦截与退出确认（含活跃会话数 / 关闭会话 / 下线通知）、最小化到托盘、隐藏启动 + `loaded` 后显现、几何与最大化记忆、Win32 置前激活、WebView2 默认右键菜单。
    3. **原生能力**：文件/目录选择框、原生确认框。
    4. **托盘**：经 pythonnet 调用 WinForms `NotifyIcon`，**仅 Windows 可用**。
  - 单实例锁（`desktop.lock`）、`runtime.json`、`/local/desktop/activate` 激活路由、窗口状态存储、`desktop_update/` 更新器与 PyWebView 无直接耦合。
  - 前端以 `isDesktopShell() = Boolean(window.pywebview)` 作为桌面 / 浏览器远程 / Android 三态分流开关；Android（`mobile/`，Capacitor 9）经 LAN / Gate 加载目标桌面下发的同一份 `web/dist`，原生能力走独立的 `window.__confluaAndroidShell`（V5）契约。
- **痛点**：PyWebView + pythonnet 的线程模型与 WinForms 绑定脆弱、托盘无法跨平台、桥接契约与窗口生命周期分散在 Python 中难以演进。
- **目标**：
  - 以 **Tauri 2** 新增桌面外壳，Python 后端以 **sidecar** 进程运行，前端继续通过本机 HTTP 访问后端；**首期在 Windows x64 上**与 PyWebView 版本功能对等并**并行发布**。
  - 外壳“变薄”：业务桥接下沉为后端 `/local/desktop/*` HTTP 接口，Tauri 只负责窗口、托盘、对话框、单实例与进程生命周期；PyWebView 外壳改为调用同一服务层，两种外壳共享后端行为。
- **约束**：
  - 工作目录为 Git worktree `D:/SourceCodes/mywork/conflua-tauri`（分支 `conflua/tauri`）。
  - 前置依赖 [desktop-shell-source-layout](20261223-desktop-shell-source-layout.md)：Python 宿主分层、前端 `shellKind()` / `ShellBridge` 适配层与 Rust 工程位置在该意图中完成。
  - 保持 `web/dist` 为桌面、浏览器远程与 Android 三端共用的单一前端产物；不修改 `mobile/`。

## Scope / 范围

- **纳入范围**：
  1. **后端桥接下沉**（`src/conflua/`）：把 `DesktopWindowBridge` 中的业务方法（远程访问、应用更新、工作区打开、带会话关闭的退出流程、关闭行为与未读状态等）迁为 `/local/desktop/*` 路由，复用现有 loopback 客户端 + loopback Origin 校验，拒绝 `conflua_remote` 请求，并由 `lan_gate` 的 `/local/*` 拦截保证 LAN / Gate 不可达；新增优雅关闭接口供外壳退出前调用；PyWebView `js_api` 改为委托同一服务层。
  2. **sidecar 入口**：外壳无关桌面宿主提供无窗口（headless）运行模式，供 Tauri 拉起，包含端口与就绪握手、activation token 传递与单实例协作。
  3. **Tauri 外壳**（落位于前置意图确定的 Rust 工程目录）：
     - 主窗口加载 `http://127.0.0.1:<port>/static/`（不打包为 Tauri 内置资产），隐藏启动、背景色防白屏、页面就绪后显现，并注入桌面外壳标记供 `shellKind()` 识别。
     - 窗口几何 / 最大化记忆与越界回退、单实例与重复启动唤起置前、`CloseRequested` 拦截与“询问 / 最小化到托盘 / 直接退出”关闭行为、退出确认（复用前端 `DesktopExitDialog`）。
     - 托盘（打开 / 退出 / 未读图标与提示）、原生文件与目录选择、确认框、默认右键菜单、界面缩放。
     - sidecar 生命周期：拉起、启动失败提示、退出前优雅关闭（完成下线通知）、外壳异常退出时不遗留孤儿后端进程。
     - Tauri capability 最小化：远程 IPC 仅放行 `http://127.0.0.1:*` 与 `http://localhost:*`。
  4. **前端 Tauri 适配器**：在前置意图建立的 `ShellBridge` 下新增 Tauri 实现，业务组件无需改动。
  5. **打包与发布（Windows x64）**：PyInstaller 产出 sidecar（保留 `conflua-cli` 命令行入口与 stdio MCP），Tauri 打包为与 PyWebView 版本并列的独立制品；更新 `Makefile`、`scripts/desktop_build.py`、`build-desktop.yml` 与冒烟测试。
  6. **更新沿用 `desktop_update`**：Tauri 版本通过后端更新接口继续使用 GitHub Release ZIP + SHA-256 机制；更新器按外壳版本选择对应制品（Tauri 版只升级到 Tauri 制品、PyWebView 版只升级到 PyWebView 制品），并适配 Tauri 版的安装目录布局与进程退出协调。
  7. **文档**：`help/` 与 `docs/guide/` 增补 Tauri 版本说明与两种版本的差异。
- **不纳入范围**：
  - macOS Tauri 版本打包、签名、公证与功能对等（见 [macos-tauri-signing](20261223-macos-tauri-signing.md)）；并行期内 macOS 继续使用 PyWebView 版本。
  - 迁移到 Tauri updater（见 [tauri-updater-migration](20261223-tauri-updater-migration.md)）。
  - 移除 PyWebView 外壳与 `pywebview` / pythonnet 依赖（并行期结束后另行决定）。
  - 源码结构调整与前端平台适配层（见前置意图 `desktop-shell-source-layout`）。
  - Android（`mobile/`）任何改动或迁移到 Tauri Mobile；原生自绘 UI 重写；新增 Linux 发行目标。
  - 后端业务功能、数据库 Schema 与 `/api/*` 契约变更（`/local/desktop/*` 除外）。

## Acceptance criteria / 验收标准

- A01：**Windows 功能对等**——Windows x64 Tauri 版本覆盖 PyWebView 版本能力：窗口几何与最大化恢复（多屏越界回退）、单实例重复启动唤起置前（含最小化 / 隐藏到托盘状态）、关闭行为三选项、带活跃会话数的退出确认与“关闭会话后退出”、退出前下线通知、托盘与未读指示、文件与目录选择、在资源管理器 / 终端打开已登记目录、远程访问管理、应用更新、界面缩放、默认右键菜单、启动失败提示、无白屏闪烁。
- A02：**并行发布**——同一版本发布中 PyWebView 与 Tauri 两种 Windows 制品同时可用、互不干扰；两者共用用户数据目录时由单实例锁保证同一时刻只运行一个实例；PyWebView 版本行为无回归。
- A03：**更新沿用**——Tauri 版本通过 `desktop_update` 完成检查、下载、校验与原地升级到下一个 Tauri 制品，不会误装 PyWebView 制品；PyWebView 版本同理。
- A04：**Android 零回归**——`mobile/` 无改动；使用当前已发布的 Release APK 连接 Tauri 桌面端，LAN 与 Gate 两种通道下的设备选路、配对 / 撤销、聊天室、返回键浮层、TTS、通知与更新提示行为与 PyWebView 桌面端一致。
- A05：**接口安全边界**——`/local/desktop/*` 仅接受 loopback 客户端与 loopback Origin，拒绝 `conflua_remote` 请求，LAN / Gate 访问被拒绝；Tauri 远程 IPC capability 仅授权 loopback 源；单元测试覆盖拒绝路径。
- A06：**单一前端产物**——Tauri 窗口加载本机 FastAPI 提供的 `web/dist`，与 PyWebView、浏览器远程及 Android 加载的产物为同一构建结果；`shellKind()` 在 Tauri 下判定为桌面。
- A07：**进程生命周期可靠**——正常退出、托盘退出、更新安装触发退出、外壳崩溃或被强制结束等场景下不遗留 Python 后端孤儿进程；后端启动失败或中途退出时外壳给出可读提示。
- A08：**打包与 CI**——CI 产出 Windows x64 Tauri 制品，`conflua-cli` 命令行与 stdio MCP 冒烟测试通过；现有三平台 PyWebView 制品照常产出。
- A09：**质量门禁与文档**——Python（`ruff` / `mypy` / `pytest`）、Web（lint / typecheck / test）与 Rust（`cargo fmt --check` / `clippy` / `test`）门禁通过；`help/` 与 `docs/guide/` 同步更新。

## Workload and decomposition / 工作量与拆分

- 跨后端、新增 Rust 工程、前端适配器与 CI 打包，需要拆分子任务（前置意图交付后启动）：
  - **T01 后端桥接下沉**：`/local/desktop/*` 路由与安全校验、优雅关闭接口，PyWebView `js_api` 委托同一服务层。
  - **T02 sidecar 入口**：headless 宿主模式、端口与就绪握手、单实例协作（依赖 T01）。
  - **T03 Tauri 外壳**：窗口、单实例、几何记忆、关闭行为、托盘、对话框、sidecar 生命周期（依赖 T02）。
  - **T04 前端 Tauri 适配器**（依赖 T01、T03）。
  - **T05 打包、更新适配与 CI**：sidecar 打包、Tauri 制品、`desktop_update` 按外壳选择制品与安装布局适配、Makefile 与工作流（依赖 T03）。
  - **T06 集成验收**：Windows 功能对等、并行发布、Android 回归矩阵与文档（依赖 T04、T05）。
- T01 在 PyWebView 外壳下即可独立交付。

## Questions and decisions / 未决问题与决定

- **D01（技术路线，已决定）**：Tauri 2 外壳 + Python sidecar，前端保留 Vue 并经本机 HTTP 访问后端。
- **D02（Android，已决定）**：保留 Capacitor 原生壳不迁移，Android 只受共用前端平台判断影响，由 A04 与前置意图约束。
- **D03（前端加载方式，已决定）**：窗口加载本机 FastAPI 的 `/static/`，不使用 Tauri 内置资产。
- **D04（并行版本，已决定）**：PyWebView 与 Tauri 并行发布，源码结构调整作为前置意图 `desktop-shell-source-layout`；Rust 工程位置随前置意图确定。
- **D05（更新机制，已决定）**：首期沿用 `desktop_update`，最终过渡到 Tauri updater，另立意图 `tauri-updater-migration`。
- **D06（平台顺序，已决定）**：首期只走通 Windows x64；macOS Tauri 版本与签名公证延后，另立意图 `macos-tauri-signing`。
- **Q01（制品命名，待 Plan 确定）**：Tauri 制品命名（如 `conflua-<ver>-windows-x64-tauri.zip`）与 `desktop_update` 资产匹配规则。

## Risks and review / 风险与审查记录

- **风险**：
  - 前端平台判断误判会导致 Android 桥接与远程模式整体失效（前置意图 A03 与本意图 A04 重点防护）。
  - 双进程生命周期（sidecar 拉起、端口握手、优雅关闭、孤儿进程）与 `desktop_update` 的“旧进程退出后替换目录”流程需要协调两个进程。
  - 两种外壳共用用户数据目录，切换使用时窗口状态、托盘设置等需保持兼容。
  - CI 新增 Rust 工具链会增加 Windows 构建时长与缓存复杂度。
  - 远程页面开放 Tauri IPC 的 capability 范围配置不当会扩大攻击面。
- **用户授权与来源**：
  - 2026-12-23 10:03，用户在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd` 以 `/flow` 采纳评估意见，要求在 `D:/SourceCodes/mywork/conflua-tauri` 中使用 Tauri 重写桌面端并记录意图。
  - 2026-12-23 10:30，用户答复 Q01–Q04：最终过渡 Tauri updater 但先保持 `desktop_update`（D05）、并行版本且源码结构调整作为前置意图（D04）、macOS 签名延后先走通 Windows（D06）、Rust 工程位置同 D04。
  - 2026-12-23 11:14，用户在同一会话中要求“采纳处理意见，每个意图文档的任务项都要拆分出来”，本意图据此接受并进入 Plan。
