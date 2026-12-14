# Verification / 验证：webview-path-picker

最后修改时间: 2026-12-04 07:32:30

## Review status / 审查状态

Accepted。`架构`（`0SDVVXQ6W00TQ`）已完成合流代码审查与独立复验（`mypy`、`ruff`、`pytest` 782 passed、`web` 检查与 `vitest` 435 passed、`git diff --check` 全通过）。

## Scope and integration / 范围与集成

- 对照 [意图](file:///D:/SourceCodes/mywork/conflua/docs/intent/20261203-webview-path-picker.md) 与 [总计划](file:///D:/SourceCodes/mywork/conflua/docs/plan/20261203-webview-path-picker.md) 核对本轮合流交付（基线 `develop@1338840` + T01 + T02）：
  - **T01（桌面端 WebView 桥接与初始目录解析）**：[desktop.py](file:///D:/SourceCodes/mywork/conflua/src/conflua/bootstrap/desktop.py) 新增 `resolve_initial_directory`、`DesktopPathBridge`、`DesktopWindowBridge` 并在 `run_desktop` 注入组合 `js_api`；[test_desktop.py](file:///D:/SourceCodes/mywork/conflua/tests/unit/bootstrap/test_desktop.py) 覆盖目录解析与桥接契约单测。
  - **T02（前端桌面路径点选接入与纯 Web 降级）**：[desktopExit.ts](file:///D:/SourceCodes/mywork/conflua/web/src/services/desktopExit.ts) 与 [desktopPathPicker.ts](file:///D:/SourceCodes/mywork/conflua/web/src/services/desktopPathPicker.ts) 协调全局 `PyWebViewApi` 类型、实现桥接严格校验、`pywebviewready` 能力探测及共享字段控制器 `useDesktopPathPickerField`；[RoomSetupDialog.vue](file:///D:/SourceCodes/mywork/conflua/web/src/domains/room/RoomSetupDialog.vue) 与 [AgentSettingsCard.vue](file:///D:/SourceCodes/mywork/conflua/web/src/domains/settings/AgentSettingsCard.vue) 条件挂载「浏览」按钮并处理忙碌锁与 `@blur` 竞态；[zh-CN.ts](file:///D:/SourceCodes/mywork/conflua/web/src/i18n/zh-CN.ts)、[en.ts](file:///D:/SourceCodes/mywork/conflua/web/src/i18n/en.ts) 及 [desktopPathPicker.test.ts](file:///D:/SourceCodes/mywork/conflua/web/tests/services/desktopPathPicker.test.ts) 完成文案与单测。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或实测边界 |
| --- | --- | --- |
| A01 | 通过（带桌面原生弹窗交互边界） | 实测隔离 PyWebView（EdgeChromium WebView2）桌面窗口下 `window.pywebview.api.pick_directory` 已注入，`RoomSetupDialog` 保留 `#setup-path` 输入框并在 `.setup-path-row.has-action` 右侧渲染可点击的「Browse/浏览」按钮；`test_desktop.py` 与 `desktopPathPicker.test.ts` 覆盖 `FileDialog.FOLDER`、回填与取消保留原值。原生 Win32/WinForms 模态目录弹窗的鼠标点击需用户现场点选确认。 |
| A02 | 通过（带桌面原生弹窗交互边界） | 实测隔离 PyWebView 桌面窗口 `/static/preferences` 下 `codex`、`antigravity`、`grok`、`claude` 4 张卡片均渲染 `.agent-path-row.has-action` 与可用「Browse/浏览」按钮，`window.pywebview.api.pick_file` 已就绪；`desktopPathPicker.test.ts` 与组件 `@mousedown.prevent` + `controlsDisabled` 验证了 `@blur` 竞态隔离与选完即调用 `commitPath()`。原生 Win32/WinForms 模态文件弹窗的鼠标点击需用户现场点选确认。 |
| A03 | 通过（带桌面原生弹窗交互边界） | 在临时隔离目录与真实 `cmd` 命令上验证 `resolve_initial_directory`：已存在目录直定位、成对引号剥离、文件路径取父目录、半截不存在路径向上回溯到最近存在目录、命令名经 `shutil.which("cmd")` 定位所在目录、空串兜底 `Path.home()`，全部返回预期目录；`test_desktop.py` 额外覆盖不可达路径与权限异常兜底。 |
| A04 | 通过 | 实测隔离 HTTP 服务加载 `web/dist` 并在无头 Chrome 访问，确认 `window.pywebview` 未定义，新建聊天室弹窗、编辑聊天室弹窗及 `/static/preferences` 4 个 Agent 卡片均不渲染「浏览」按钮（直接子按钮计数为 0，无 `.has-action` 类），无控制台或网络报错；空路径校验、手动新建/编辑房间及手动输入并回车保存 `codex` CLI 路径并刷新持久化均正常。 |
| A05 | 通过 | 后端 `mypy`（`src tests`、`migrations`）、`ruff check/format`、`pytest`（782 passed）与前端 `vue-tsc`、`eslint`、`prettier --check`、`vitest run`（58 files / 435 passed）、`vite build --mode prod` 及 `git diff --check` 全部通过。 |

## Check results / 检查结果

| 命令或检查 | 实际结果 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（`Success: no issues found in 337 source files`） |
| `uv run --locked --no-sync mypy migrations` | 通过（`Success: no issues found in 8 source files`） |
| `uv run --locked --no-sync ruff check .` | 通过（`All checks passed!`） |
| `uv run --locked --no-sync ruff format --check .` | 通过（`748 files already formatted`） |
| `uv run --locked --no-sync pytest` | 通过（`782 passed in 5.28s`，含 `tests/unit/bootstrap/test_desktop.py`） |
| `web/` `pnpm typecheck` (`vue-tsc --build`) | 通过 |
| `web/` `pnpm lint` (`eslint .`) | 通过 |
| `web/` `pnpm format` (`prettier --check .`) | 通过（`All matched files use Prettier code style!`） |
| `web/` `pnpm test` (`vitest run`) | 通过（58 个测试文件、435 项测试全部通过，含 `desktopPathPicker.test.ts` 5 项、`i18n.test.ts` 4 项） |
| `web/` `pnpm build` (`vue-tsc --build && vite build --mode prod`) | 通过（3024 modules，`dist/index.html`、`dist/assets/index-CLoFUC0d.css`、`dist/assets/index-CCRIPDP_.js`） |
| `git diff --check` | 通过（无空白/冲突标记问题） |

## Dual-mode runtime verification / 双模式实测记录

### 1. 纯 Web 模式（隔离服务 + 临时库 + 无头 Chrome）

- **隔离环境**：临时目录 `%TEMP%/conflua-t03-web-*` 独立 SQLite 数据库（经 `migrate_database` 迁移）与 `preferences.json`，通过 `LocalApiServer` 加载 `web/dist` 并绑定随机端口 `127.0.0.1:0`（未占用生产库及 9081 端口），使用 `pomelo-pw` 驱动系统 Chrome 158（无头模式）执行 32 步校验流程。
- **实测结果（32/32 步骤通过，`errors: []`）**：
  - `initial_env`：`hasPywebview: false`、`hasPickDir: false`、`hasPickFile: false`。
  - 新建聊天室（`RoomSetupDialog`）：`.setup-path-row` 存在、`hasActionClass: false`、直接子按钮数 `0`、`#setup-path` 可输入；空路径提交触发 `#setup-path-error`，填入临时工作目录后成功创建房间。
  - 编辑聊天室：`.setup-path-row` `hasActionClass: false`、直接子按钮数 `0`、`#setup-path` 保留已保存工作目录值。
  - 设置页（`/static/preferences`）：4 个运行时（`codex`、`antigravity`、`grok`、`claude`）输入框全部存在，`.agent-path-row` 共 4 项且 `hasActionCount: 0`、直接子按钮总数 `0`；在 `#settings-codex-path` 手动输入 `codex-web-verify` 并按 `Enter` 保存后刷新页面，值仍为 `codex-web-verify`。

### 2. 桌面 WebView 模式（隔离 `user_root` + 真实 PyWebView EdgeChromium WebView2）

- **隔离环境**：使用独立临时 `user_root`（`%TEMP%/conflua-t03-desktop-*`，不触碰运行中的 `~/.conflua/desktop.lock`）、`port=0` 与临时迁移 SQLite，调用真实 `run_desktop` 启动 EdgeChromium WebView2 窗口并在页面加载后通过 `window.evaluate_js` 核验 DOM 与 JS-Python 桥接，随后销毁窗口退出。
- **实测结果（退出码 0，`ok: true`）**：
  - `bridge`：`hasApi: true`、`hasPickDirectory: true`、`hasPickFile: true`、`hasConfirmExit: true`。
  - `room_dialog`：在实时 WebView2 DOM 中点击新建房间，`.setup-path-row` 存在 `hasActionClass: true`、`#setup-path` 保留且右侧渲染 `Browse` 按钮（`browseDisabled: false`）。
  - `settings_page`：跳转 `/static/preferences` 后，4 个 `.agent-path-row` 均存在 `hasActionClass: true` 并渲染 4 个可用的 `Browse` 按钮（`allEnabled: true`）。
  - `initial_dir_checks`：`existing_dir`、`quoted_dir`、`existing_file_parent`、`partial_fallback`、`command_which_cmd`、`empty_home` 全部为 `true`。
  - `bridge_roundtrip_checks`：通过 `DesktopWindowBridge` 替身 `create_file_dialog` 返回值核对 `pick_directory` 返回 `{"status": "selected", "path": ...}` 与 `pick_file` 取消返回 `{"status": "cancelled", "path": null}`。

### 3. 实测边界与需用户现场确认项

- **未自动点击原生 Win32/WinForms 模态文件对话框**：`Window.create_file_dialog` 在 Windows 上会阻塞 UI 线程并弹出系统原生模态窗口，为避免阻塞无人值守验证与在用户桌面弹出干扰窗口，本次自动化未触发真实 OS 模态对话框的鼠标点选；建议用户在日常使用的桌面端（重新打包或以源码桌面模式启动后）现场快速点选确认以下 3 项：
  1. 新建/编辑项目工作目录点击「浏览」弹出系统文件夹选择器、确认回填与取消不覆盖。
  2. 设置页任一 Agent（如 `codex` / `antigravity`）点击「浏览」弹出系统文件选择器、自动定位展开到命令/文件所在目录，选中 `.exe` 后自动保存提示。
  3. 在输入框输入半截路径或清空后直接点击「浏览」，确认无多余错误提示且取消保留原输入。

## Risks and conclusion / 风险与结论

- **已知边界**：按 `pywebview==6.2.1` 与总计划确认的平台边界，编辑 Agent 路径打开 `FileDialog.OPEN` 时定位到其所在目录而非预填文件名；纯 Web 模式保持原手输与粘贴体验，不渲染浏览按钮。
- **结论**：T01 与 T02 合流后全量后端/前端门禁、单元测试、Web 生产构建及双模式核心链路均验证通过，未发现跨端契约或样式回归，满足合流与交付标准。
