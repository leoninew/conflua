# Plan / 计划：tauri-desktop-shell

最后修改时间: 2026-12-23 13:05:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[tauri-desktop-shell](../intent/20261223-tauri-desktop-shell.md)（Accepted），验收 A01–A09，决定 D01–D06。
- 前置计划：[desktop-shell-source-layout](20261223-desktop-shell-source-layout.md) 全部子任务验收后方可开始本计划实施（依赖其 `bootstrap/desktop/{host,pywebview}` 分层、`web/src/services/shell/` 适配层与 `desktop/` 目录约定）。
- 关联意图：[tauri-updater-migration](../intent/20261223-tauri-updater-migration.md)、[macos-tauri-signing](../intent/20261223-macos-tauri-signing.md) 依赖本计划交付。

## Technical decisions / 技术设计与决策

### 调查结论

- `user_data_root()` 为 `~/.conflua`，与安装目录无关；两种外壳天然共用数据目录，现有 `desktop.lock` 单实例锁可跨外壳生效。
- `/local/remote-access/*` 已有 12 个 HTTP 路由（loopback + Origin 校验），覆盖 `DesktopRemoteAccessBridge` 13 个方法中的 12 个，仅 `remote_access_refresh_state`（刷新网卡）缺少对应参数。
- `desktop_update/release.py` 以精确文件名 `conflua-{version}-{target.suffix}.zip` 匹配资产，新增带后缀的 Tauri 资产不会被旧 PyWebView 客户端误选。
- `desktop_update/installer.py` 的 Windows 脚本等待 `os.getpid()` 退出后替换目录，并在完成后启动安装目录下的 `conflua.exe`；`scripts/desktop_restart.py` 同样以 `conflua.exe` 为主程序。
- 前端界面缩放由 `web/src/services/uiZoom.ts` 实现，与外壳无关。

### 决策

- **D01（Windows 制品布局：扁平同名）**：Tauri 版 Windows 制品沿用现有目录布局，仅替换主程序：

  ```text
  conflua-<version>-windows-x64-tauri/
    conflua.exe        # Tauri 外壳（替代 PyWebView GUI 程序）
    conflua-cli.exe    # Python 后端，兼作 sidecar（desktop-host 子命令）与命令行入口
    _internal/         # PyInstaller onedir 运行时（不含 pywebview / pythonnet）
  ```

  依据：`desktop_update` 的 `_internal` 布局检测、更新后启动 `conflua.exe`、`desktop_restart.py`、CLI 安装路径均可复用；用户快捷方式无需变化。sidecar 不使用 Tauri `externalBin`（只支持单文件），由 Rust 以 `std::process::Command` 启动同目录的 `conflua-cli.exe`。
- **D02（sidecar 协议）**：
  - 启动：`conflua-cli.exe desktop-host --shell tauri --parent-pid <pid>`（隐藏子命令），`CREATE_NO_WINDOW` 启动，stdout 输出 JSON Lines 事件，stdin 关闭视为退出请求。
  - 事件：`ready`（`url`、`activationToken`、`desktopToken`、`userRoot`、`webviewDataDir`、`backgroundColor`、`window` 几何、`closeBehavior`、`language` 与托盘 / 原生文案）、`error`（`code` + 已本地化 `message` + `logPath`）、`activate`（其他进程请求唤起）、`stopped`。
  - 退出码：`0` 正常；`3` 已有实例运行且已请求其唤起（外壳静默退出）；其他非零为启动失败。
  - 父进程看门狗：sidecar 轮询 `--parent-pid`，父进程消失即执行优雅关闭；Windows 另由外壳把 sidecar 放入 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 的 Job Object，外壳崩溃时由系统回收整棵进程树（A07）。
- **D03（`/local/desktop/*` 接口与安全）**：
  - 路由只在桌面宿主模式挂载（与现有 `/local/desktop/activate` 同为 bootstrap 层挂载），普通 `conflua serve` 不暴露。
  - 校验：loopback 客户端 + loopback Origin + 拒绝 `conflua_remote` + **每次运行随机生成的 `X-Conflua-Desktop-Token`**。原 `js_api` 仅窗口可调，迁为 HTTP 后其他本机进程也能访问 loopback，需要令牌把调用方限定为外壳注入的页面。令牌仅经 sidecar 握手交给外壳，再由外壳初始化脚本注入页面。
  - 接口：外壳状态与关闭行为、窗口几何、退出（活跃会话、关闭会话、下线通知）、优雅关闭、应用更新、工作区打开、对话框初始目录解析、托盘图标、事件流；远程访问复用现有 `/local/remote-access/*`，为 `GET /state` 增加刷新网卡参数。
- **D04（后端推送事件，承接前置计划 O01）**：`host` 新增 `DesktopUiEventSink` 端口，`update/manager.py` 与 `remote_access.py` 改为向端口发布事件；PyWebView 实现保持现有 `evaluate_js` 脚本字符串不变，Tauri 模式由 `GET /local/desktop/events`（SSE）推送，前端 Tauri 适配器收到后派发与现有脚本相同名称与 `detail` 的 `CustomEvent`，现有监听代码不改。
- **D05（外壳职责边界）**：
  - Rust 外壳只负责：sidecar 生命周期、主窗口、导航白名单、单实例（`tauri-plugin-single-instance`）、关闭拦截、托盘（核心 `tray-icon` 特性）、原生对话框（`tauri-plugin-dialog`）、外链打开（`tauri-plugin-opener`）。
  - 不使用 `tauri-plugin-window-state`：几何与关闭行为继续存放在 Python `DesktopWindowStateStore`，两种外壳共享同一份状态。
  - 不使用 `tauri-plugin-shell`：需要拿到原生进程句柄放入 Job Object。
  - Windows WebView2 数据目录设为握手返回的 `~/.conflua/webview`，与 PyWebView 共用 localStorage / Cookie；单实例锁保证不会并发占用。
- **D06（窗口与导航安全）**：主窗口加载 `http://127.0.0.1:<port>/static/`；`on_navigation` 只放行该 origin，其他 `http/https` 链接交给系统浏览器；capability `remote.urls` 仅放行 `http://127.0.0.1:*` 与 `http://localhost:*`，权限只包含实际用到的命令与插件权限。初始化脚本注入 `window.__confluaDesktopShell = { kind: "tauri", apiVersion: 1, token }`。
- **D07（关闭与退出流程）**：`CloseRequested` 一律先 `prevent_close`，按缓存的关闭行为与托盘可用性决定：隐藏到托盘；无活跃会话直接退出；有活跃会话时执行 `window.__confluaRequestDesktopExit({activeSessionCount})`，页面未就绪或返回 `false` 时退回原生确认框。退出顺序：`POST /local/desktop/shutdown`（下线通知、关闭运行时）→ 等待 sidecar 退出（超时后终止）→ 外壳退出。
- **D08（Makefile 与 CI）**：新增 `desktop-tauri-dev`、`desktop-tauri-build`、`desktop-tauri-smoke`；`build-desktop.yml` 新增 Windows Tauri 构建并把 `conflua-<ver>-windows-x64-tauri.zip` 及 `.sha256` 加入 Release 资产；现有三平台 PyWebView 任务不变。
- **D09（更新沿用 `desktop_update`）**：宿主接收 `shell_edition`（`pywebview` / `tauri`），资产名在 Tauri 版追加 `-tauri` 后缀；Windows 更新脚本额外等待外壳进程退出（握手时由外壳提供 PID）后再替换目录。
- **D10（回退策略）**：PyWebView 版本全程并行发布且行为不变（A02）；Tauri 版本出现阻断问题时只需从 Release 中撤下 `-tauri` 资产，不影响 PyWebView 用户。

### 修订 2 契约补充（2026-12-23 13:05，实施前由主责确定）

- **C01（契约先行并行）**：T03 与 T04 不等待 T02 / T01 交付，以本计划 D02、T01 路由表与 T03 命令清单为契约先行开发，上游交付后联调校正；契约需要变更时先由主责更新本计划再同步各方。
- **C02（开发环境）**：本机 Rust 1.90（MSVC）可用，未安装 `tauri-cli`；T03 / T05 以 `cargo build` / `cargo build --release` 为必需路径，`cargo tauri` 仅作可选；新增 Rust 依赖以 crates.io 当前 Tauri 2 稳定版为准并提交 `Cargo.lock`。
- **C03（取消退出命令）**：外壳命令清单增加 `cancel_exit`，用于页面关闭退出确认框后清除外壳的“退出确认进行中”标记；完整命令清单为 `exit_app`、`cancel_exit`、`shell_set_unread`、`shell_sync_language`、`shell_info`。
- **C04（SSE 鉴权）**：`GET /local/desktop/events` 与其他 `/local/desktop/*` 一样只接受请求头 `X-Conflua-Desktop-Token`，不接受查询参数令牌；前端以 `fetch` 流式读取 SSE。
- **C05（页面令牌来源）**：前端只从外壳注入的 `window.__confluaDesktopShell.token` 读取令牌，`/local/desktop/*` 一律使用同源相对路径。
- **C06（Job Object 只约束 sidecar 本身，2026-12-23 13:20 补充）**：Job Object 同时设置 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 与 `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`，只有外壳直接拉起的 sidecar 进程归入 Job；sidecar 再拉起的进程（“在终端打开”的终端窗口、`desktop_update` 更新脚本、智能体子进程等）自动脱离 Job，与 PyWebView 版的子进程生命周期一致，外壳退出不会误杀它们。开发模式下 `uv run` 包装导致的真实 Python 进程脱离 Job，由 sidecar 的 `--parent-pid` 看门狗兜底。
- **C07（Tauri 版本对齐，2026-12-23 13:20 补充）**：本机 Rust 为 1.90，Rust 侧锁定兼容 1.90 的 Tauri 2 版本（`tauri ~2.12`、`tauri-plugin-dialog ~2.8`），`desktop/Cargo.toml` 声明 `rust-version = "1.90"`；前端 `@tauri-apps/api` 与 `@tauri-apps/plugin-dialog` 的 minor 版本与 Rust 侧对齐，避免 JS 与 Rust 插件命令或权限不一致；CI 使用与 `rust-version` 一致或更高的工具链并以 `Cargo.lock` 锁定依赖。
- **C08（退出语义对齐 PyWebView，2026-12-23 13:20 补充，13:55 细化 A01 对等）**：主窗口关闭时，若 `tray_available && close_behavior == "minimize_to_tray"` 直接最小化到托盘；若 `tray_available && close_behavior == "ask"` 即使 0 活跃会话仍弹页面确认框（与 PyWebView `app.py:242-255` 一致，区分「每次询问」与「直接退出」）；其余场景（托盘点退出、`close_behavior == "exit"` 或无托盘）无活跃会话直接退出且不发下线通知，有活跃会话时置前并弹确认框；确认框已打开时重复触发只置前窗口。页面 `confirm_exit(true)` 只关闭会话（失败返回 `partial`），`confirm_exit(false)` 先下线通知再退出，`force_exit` 直接退出；外壳发起的 `POST /local/desktop/shutdown` 一律 `notifyOffline: false`。

## Implementation steps / 实施步骤

1. 前置计划 `desktop-shell-source-layout` 验收完成。
2. T01 后端接口与事件端口（PyWebView 行为保持不变）。
3. T02 sidecar 宿主入口与握手协议。
4. T03 Tauri 外壳与 T04 前端适配器（T04 可在 T01 完成后先行开发 HTTP 部分，联调依赖 T03）。
5. T05 打包、更新适配与 CI。
6. T06 Windows 集成验收、Android 回归与文档，编写验证文档。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 2；工作目录 `D:/SourceCodes/mywork/conflua-tauri`（分支 `conflua/tauri`，基线 `945fe47c`）；用户于 2026-12-23 11:14 在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd` 要求拆分任务；2026-12-23 12:59 在 Conflua 频道 `1223 tauri`（`0SM4EVTSR0A3Z`）按主责建议接受本计划并要求继续推进、提高实现完成度。主责“产品”统筹，“后端开发”负责 T01 → T02 → T05，“外壳开发”负责 T03，“前端开发”负责 T04，“验收”负责阶段验收与 T06；父频道任务 T6。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T7（后端开发） | [T01-local-desktop-api](../task/20261223-tauri-desktop-shell/T01-local-desktop-api.md) | 前置计划全部任务 | `/local/desktop/*`、令牌校验、事件端口与 SSE、PyWebView 委托；A05 |
| T02 | T8（后端开发） | [T02-desktop-host-sidecar](../task/20261223-tauri-desktop-shell/T02-desktop-host-sidecar.md) | T01 | `desktop-host` 子命令、握手协议、看门狗、优雅关闭；A07 |
| T03 | T9（外壳开发） | [T03-tauri-shell](../task/20261223-tauri-desktop-shell/T03-tauri-shell.md) | T02 | `desktop/` Rust 外壳；A01、A02、A06、A07 |
| T04 | T10（前端开发） | [T04-web-tauri-adapter](../task/20261223-tauri-desktop-shell/T04-web-tauri-adapter.md) | T01、T03 | `tauriAdapter` 与事件桥；A01、A06 |
| T05 | T11（后端开发） | [T05-windows-packaging-and-update](../task/20261223-tauri-desktop-shell/T05-windows-packaging-and-update.md) | T02、T03 | 后端 spec、制品组装、`desktop_update` 版本区分、Makefile 与 CI；A03、A08 |
| T06 | T12（验收） | [T06-windows-integration-acceptance](../task/20261223-tauri-desktop-shell/T06-windows-integration-acceptance.md) | T04、T05 | 集成验收、Android 回归、文档与验证记录；A01–A09 |

- 集成顺序与责任：T01 → T02 → T03 为主链（修订 2 按 C01 让 T03、T04 契约先行并行开发）；T04 的可写范围限于 `web/`，与 T03（`desktop/`）无交集，可并行开发；T05 修改 `packaging/`、`scripts/`、`Makefile`、`.github/workflows/` 与 `host/update/`，在 T02、T03 合入后进行；T06 由主责执行并负责验证文档。

## Checks and review / 检查与审查记录

- **门禁**：`make check`、`make test`；`cd web && corepack pnpm lint && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build`；`cd desktop && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`；`make desktop-tauri-build && make desktop-tauri-smoke`；PyWebView 版本 `make desktop-build && make desktop-smoke` 保持通过。
- **安全审查要点**：令牌不写日志、不落盘（`runtime.json` 只保存激活令牌）；`/local/desktop/*` 拒绝路径单测齐全；导航白名单与 capability 范围最小。
- **风险**：WebView2 数据目录共享时两种外壳的 WebView2 版本差异；Job Object 与 `desktop_update` 更新脚本的进程退出顺序；Rust 工具链增加 CI 时长；macOS 相关代码路径本计划只保证可编译，不做运行验收。
