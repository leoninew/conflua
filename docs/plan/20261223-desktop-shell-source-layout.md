# Plan / 计划：desktop-shell-source-layout

最后修改时间: 2026-12-23 11:17:16

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[desktop-shell-source-layout](../intent/20261223-desktop-shell-source-layout.md)（Accepted），验收 A01–A06。
- 下游：[tauri-desktop-shell](../intent/20261223-tauri-desktop-shell.md) 以本计划交付为前置。
- 变更性质：两阶段架构治理中的**第一阶段纯结构调整**——零业务逻辑、零 Schema、零 HTTP 契约、零文案与视觉变更；发现的行为问题只登记为观察项。

## Technical decisions / 技术设计与决策

### 调查基线（分支 `conflua/tauri`，基线 commit `1baca124`）

- Python 桌面代码：`src/conflua/bootstrap/desktop.py`（612 行）、`desktop_bridge.py`（681）、`desktop_tray.py`（448）、`desktop_window_state.py`（358）、`desktop_server.py`（335）、`desktop_runtime.py`（295）、`desktop_startup.py`（160）、`desktop_shell_actions.py`（159）、`desktop_messages.py`（49），以及 `desktop_update/`（6 个文件，`manager.py` 715 行）。
- 外壳依赖实际出现位置：`desktop_startup.py`（`import_module("webview")`、AppKit 弹窗）、`desktop_bridge.py`（AppKit 激活、`window.native` / Win32 句柄、`evaluate_js`）、`desktop_tray.py`（`clr` / `System.Windows.Forms`）、`desktop_window_state.extract_screen_rects(webview_api)`。
- 后端向页面推送事件依赖 `window.evaluate_js`：`desktop_update/manager.py`（`attach_window` + `dispatchEvent`）与 `bootstrap/remote_access.py`（`_REMOTE_ACCESS_UPDATED_SCRIPT`），两者本身不导入外壳库。
- 外部导入方：`bootstrap/http.py`、`interfaces/cli.py`、`interfaces/client.py`、`src/conflua/desktop.py`；测试 21 个文件，其中 11 个含字符串形式的 patch 目标（`"conflua.bootstrap.desktop..."`）。
- 前端：`window.pywebview` 直接访问集中在 `desktopExit.ts`、`desktopPathPicker.ts`、`desktopShellUx.ts`、`desktopUpdate.ts`、`remoteAccessBridge.ts`；`pywebviewready` 监听另见 `appUpdate.ts`、`AppMenu.vue`、`SettingsPage.vue`；`window.__confluaAndroidShell` 仅在 `capacitorBridgeCore.ts`、`pwa.ts` 访问；`isDesktopShell()` 在 19 个文件约 100 处调用；涉及的 Web 测试 18 个。
- 打包：`scripts/desktop_build.py` 引用 `packaging/conflua_com.cs` 与 `packaging/conflua.spec`；`tests/unit/packaging/test_desktop_build.py` 引用 `packaging/pyi_rth_shared_pyz.py` 与 `packaging/conflua.spec`；`build-desktop.yml` 只调用 `make`，不直接引用 `packaging/`。

### 决策

- **D01（Python 包结构，关闭意图 Q01）**：把 `conflua.bootstrap.desktop` 从模块改为包：

  ```text
  src/conflua/bootstrap/desktop/
    __init__.py            # 仅包说明，不做重导出
    host/                  # 外壳无关桌面宿主，禁止导入 webview / clr / System.* / AppKit 与 pywebview 子包
      server.py            # ← desktop_server.py
      runtime.py           # ← desktop_runtime.py
      window_state.py      # ← desktop_window_state.py（不含 extract_screen_rects）
      shell_actions.py     # ← desktop_shell_actions.py
      messages.py          # ← desktop_messages.py
      startup.py           # ← desktop_startup.py 中与外壳无关的函数
      exit_flow.py         # ← desktop.py 中退出会话 / 下线通知编排函数 + desktop_bridge._serialize_exit_failures
      dialog_paths.py      # ← desktop_bridge.resolve_initial_directory
      tray.py              # ← desktop_tray.py 中的托盘协议、空实现、图标与提示文案渲染
      update/              # ← desktop_update/（整包 git mv）
    pywebview/             # PyWebView 外壳适配器
      app.py               # ← desktop.py 的 DesktopExitBridge、run_desktop、main
      bridge.py            # ← desktop_bridge.py 的 DesktopPathBridge、DesktopWindowBridge
      window.py            # ← desktop_bridge.py 的窗口挂载、生命周期、几何持久化、平台激活 + extract_screen_rects
      launch.py            # ← desktop_startup.py 的 webview 加载与启动、启动准备、原生启动错误弹窗
      tray.py              # ← desktop_tray.py 的 WinForms 托盘实现与 create_desktop_tray
  ```

  - 依赖方向：`pywebview → host → application / infrastructure`，`host` 不得反向导入 `pywebview`。
  - **不保留旧路径的兼容门面**：`conflua` 是应用而非对外库，旧模块路径只被仓库内代码与测试使用，统一改为新路径，避免长期双路径。`src/conflua/desktop.py` 入口文件路径与行为不变，仅更新导入。
  - 类名、函数名（含 `_` 前缀的测试依赖符号）、常量名、参数列表与日志 logger 名称（`conflua.desktop`）保持不变。
  - `bootstrap/remote_access.py` 被 HTTP / CLI / client 共用，不属于桌面专属，本轮原地保留。
- **D02（推送事件不抽象）**：`update/manager.py` 与 `remote_access.py` 继续以鸭子类型 `attach_window(window)` + `evaluate_js` 推送事件（二者未导入外壳库，满足 A02），本轮不引入事件端口；Tauri 版本的推送通道由 `tauri-desktop-shell` T01 设计。登记为观察项 O01。
- **D03（前端适配层）**：

  ```text
  web/src/services/shell/
    shellKind.ts           # shellKind(): "desktop" | "android" | "browser"，每次调用实时读取，不缓存
    desktopBridge.ts       # DesktopShellBridge 能力接口（退出、路径选择、外壳设置与未读、应用更新、远程访问、工作区动作）
                           # + getDesktopShellBridge() + onDesktopShellReady(listener) => unsubscribe
    pywebviewAdapter.ts    # 唯一访问 window.pywebview 与 "pywebviewready" 的位置，含 Window.pywebview 全局类型声明
  ```

  - 桌面判定：`window.__confluaDesktopShell` 显式标记（为 Tauri 预留，本轮无外壳注入）或 `window.pywebview` 存在；Android 判定：非桌面且存在 `window.__confluaAndroidShell`；其余为浏览器。判定时机与现有 `isDesktopShell()` 一致（调用时读取）。
  - **门面保留**：`remoteContext.isDesktopShell()` 保留导出并委托 `shellKind() === "desktop"`，约 100 处调用点不改；`desktopExit.ts` 等服务文件保持路径与全部命名导出（含 `PyWebViewExitApi`、`PyWebViewPathApi`、`PyWebViewUpdateApi` 等类型），内部改走 `getDesktopShellBridge()` / `onDesktopShellReady()`。
  - **Android 适配器沿用现有模块**：`capacitorBridgeCore.ts` 与 `capacitorShell*.ts` 已是 Android 适配层，仅把平台判定改为使用 `shellKind()`；`pwa.ts` 的原生壳识别同样改走 `shellKind()`。不强行合并桌面与 Android 的能力接口（二者能力域差异大），重叠的应用更新等能力统一登记为观察项 O02。
  - `shell/` 模块不得导入 `remoteContext.ts` 或 `capacitor*` 模块，避免循环依赖。
- **D04（Makefile 命名，关闭意图 Q02）**：现有 `desktop-dev` / `desktop-build` / `desktop-smoke` / `desktop-restart` 保持不变并代表 PyWebView 版本；Tauri 版本在 `tauri-desktop-shell` 中新增独立目标 `desktop-tauri-dev` / `desktop-tauri-build` / `desktop-tauri-smoke`。不采用参数化变量：`SHELL` 与 make 内置变量冲突，且 `desktop-restart` 已有多个参数，叠加外壳参数易误用。本轮只在文档中写明约定，不提前加入尚不存在的目标。
- **D05（目录约定）**：
  - Tauri 工程位于仓库根 `desktop/`（与 `mobile/`、`web/`、`gate/` 并列），本轮仅新增 `desktop/README.md` 说明预留结构（`Cargo.toml`、`tauri.conf.json`、`capabilities/`、`src/`、`icons/`）与归属意图。
  - `packaging/` 现有文件 `git mv` 到 `packaging/pywebview/`，预留 `packaging/tauri/`（不建空目录，由下游意图创建）。
- **D06（回退策略）**：三个子任务各自独立提交；任一任务验收失败时整体 `git revert` 该任务提交即可恢复，不涉及数据迁移。

## Implementation steps / 实施步骤

1. **T01 与 T02 并行**：各自按子任务文档实施并在本地跑通对应门禁。
2. **T03**：在 T01 合入后实施打包路径迁移、目录说明与文档。
3. **集成验收**：在 Windows 上运行全量门禁与 `make desktop-build` + `make desktop-smoke`，并对打包产物做人工冒烟（见检查清单）；macOS 以 CI 构建通过为准。
4. 编写 `docs/verification/20261223-desktop-shell-source-layout.md`，逐条核对 A01–A06。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 1；工作目录 `D:/SourceCodes/mywork/conflua-tauri`（分支 `conflua/tauri`）；用户于 2026-12-23 10:57 在 Antigravity 会话 `dfb664d8-a90a-4edf-a7f1-ecdafba297bd` 确认意图理解并要求拆分任务。2026-12-23 11:31 用户在 Conflua 频道 `1223 tauri`（`0SM4EVTSR0A3Z`）要求开始实施：主责“产品”统筹，“后端开发”“前端开发”实施，“验收”独立验收；父任务 T1，集成验收任务 T5（依赖 T2–T4）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | T2（后端开发） | [T01-python-desktop-host](../task/20261223-desktop-shell-source-layout/T01-python-desktop-host.md) | 无 | `bootstrap/desktop/{host,pywebview}` 分层、导入迁移、依赖方向守护测试；A01、A02、A06 |
| T02 | T3（前端开发） | [T02-web-shell-adapter](../task/20261223-desktop-shell-source-layout/T02-web-shell-adapter.md) | 无 | `web/src/services/shell/` 适配层、服务文件改造、三态测试；A03、A04、A06 |
| T03 | T4（后端开发） | [T03-packaging-and-layout](../task/20261223-desktop-shell-source-layout/T03-packaging-and-layout.md) | T01 | `packaging/pywebview/`、`desktop/README.md`、构建脚本与文档同步；A01（制品）、A05、A06 |

- 集成顺序与责任：T01 与 T02 可写文件无交集（`src/`、`tests/` 对 `web/`），可并行；T03 只修改 `packaging/`、`scripts/desktop_build.py`、`tests/unit/packaging/`、`desktop/`、`docs/guide/` 与 `Makefile` 帮助文本，并引用 T01 的最终模块路径。由主责完成集成验收与验证文档。

## Checks and review / 检查与审查记录

- **必跑门禁**：
  - `make check`（ruff / mypy / web lint / typecheck 等，以 Makefile 实际定义为准）与 `make test`。
  - `cd web && corepack pnpm lint && corepack pnpm typecheck && corepack pnpm test && corepack pnpm build`。
  - Windows：`make desktop-build` 与 `make desktop-smoke`。
- **人工冒烟（Windows 打包产物）**：窗口尺寸与位置恢复、重复启动唤起置前、托盘显示与未读、三种关闭行为与退出确认、目录 / 文件选择、在资源管理器与终端打开、远程访问设置页、检查更新。
- **差异审查要点**：修改文件零越界；`git diff -M --stat` 确认移动被识别为重命名；无行为、文案、契约变化；Python 无反向依赖；前端无新增循环依赖。
- **观察项（不在本轮修改）**：
  - O01：后端经 `evaluate_js` 向页面推送事件，Tauri 下需改为外壳无关的推送通道（归属 `tauri-desktop-shell` T01）。
  - O02：桌面与 Android 的应用更新等重叠能力可统一为共享 `ShellBridge` 接口（第二阶段评估）。
  - O03：`host/update/manager.py`（715 行）与 `tests/unit/bootstrap/test_desktop.py`（1101 行）超过单文件规模建议，本轮只移动不拆分。
  - O04：桌面相关测试文件本轮原位保留，仅更新导入；是否按 `host/`、`pywebview/` 镜像目录重组另行决定。
- **未覆盖风险**：当前无 macOS 真机验证条件时，macOS 仅以 CI 构建与单元测试为证据，需在验证文档中如实记录。
- **审查结论**：2026-12-23 11:14 用户采纳 D01–D06 处理意见，计划与 T01–T03 子任务方案标记为 Accepted。
