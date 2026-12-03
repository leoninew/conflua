# Plan / 计划：WebView 桌面端路径点选与编辑定位能力

最后修改时间: 2026-12-04 07:32:30

## Review status / 审查状态

Accepted。用户在频道 `0SDV56DAW02FP` 的消息 `seq:7` 授权派发实施与协同验收。共享工作区基线为 `develop@1338840`。

## Intent basis / 意图依据

- [意图](../intent/20261203-webview-path-picker.md) A01–A05；频道 `0SDV56DAW02FP` 用户消息 `seq:3`、`seq:5`。

## Technical decisions / 技术设计与决策

1. **PyWebView JS-Python 桥接契约（`src/conflua/bootstrap/desktop.py`）**：
   - **桥接组合结构**：保持 `DesktopExitBridge` 职责纯粹（退出确认流程不变），在 `run_desktop` 中新增 `DesktopPathBridge`（或组合 `DesktopWindowBridge` 统一暴露 `confirm_exit`、`force_exit`、`cancel_exit`、`pick_directory`、`pick_file` 给 `create_window(..., js_api=...)`）。这样既兼容 `tests/unit/bootstrap/test_desktop.py` 对 `bridge.cancel_exit()` 等既有调用的断言，也隔离了文件选择逻辑。
   - **方法签名与返回契约**：
     - `pick_directory(initial_path: str = "") -> dict[str, str | None]`：调用 `window.create_file_dialog(folder_dialog_type, directory=resolved_dir, allow_multiple=False)`。
     - `pick_file(initial_path: str = "") -> dict[str, str | None]`：调用 `window.create_file_dialog(open_dialog_type, directory=resolved_dir, allow_multiple=False, file_types=...)`（Windows 下提供可执行文件筛选如 `("Executable files (*.exe;*.cmd;*.bat;*.com)", "All files (*.*)")`，macOS/Linux 保持全文件可选以免过滤掉无后缀二进制）。
     - 统一返回值结构：`{"status": "selected", "path": <str>}` 或 `{"status": "cancelled", "path": None}`；若窗口未就绪或对话框调用异常，抛出明确异常（或由 PyWebView 转成 rejected Promise 传回前端）。
     - 兼容 `webview_api` 枚举与单元测试替身：通过 `getattr(getattr(webview_api, "FileDialog", None), "FOLDER", 20)` 与 `OPEN`（`10`）读取对话框常量，不直接依赖废弃的 `FOLDER_DIALOG`。
2. **初始目录解析与自动定位（`resolve_initial_directory`）**：
   - 在 `pywebview` `Window.create_file_dialog` 中，若传入不存在的路径会被直接清空为 `""`，Windows WinForms 实现下空串会回退到 `os.environ["HOMEPATH"]`（缺少盘符）。因此在 Python 侧显式实现 `resolve_initial_directory(raw_path: str, *, resolve_command: bool = False) -> str`：
     1. 对 `raw_path` 去除首尾空白（及成对双/单引号，兼容用户从终端或资源管理器“复制文件地址”粘贴带引号路径的场景）。
     2. 若为空串，直接回退 `str(Path.home())`。
     3. 若 `resolve_command=True`（用于 Agent 路径）且输入不含路径分隔符（`/` 或 `\`）且非绝对路径，先用 `shutil.which(text)` 查找命令；找到则取 `Path(resolved).parent` 检查。
     4. 对候选路径做 `expanduser()`；若该路径本身已是存在的目录，直接返回 `str(candidate)`；若为存在的文件或尚不存在的路径，沿 `candidate` 及 `candidate.parents` 逐级向上查找第一个 `is_dir()` 的目录。
     5. 若均不可达（例如不存在的盘符），最终回退 `str(Path.home())`。
3. **前端桌面路径选择服务与能力探测（`web/src/services/desktopPathPicker.ts`）**：
   - 定义 `PyWebViewPathApi` 接口（扩展 `window.pywebview?.api` 类型，与 [desktopExit.ts](file:///D:/SourceCodes/mywork/conflua/web/src/services/desktopExit.ts) 的类型声明兼容或共用基础类型）：
     - `isDesktopDirectoryPickerAvailable(): boolean` / `isDesktopFilePickerAvailable(): boolean`（检查 `typeof window.pywebview?.api?.pick_directory === "function"` 等）。
     - 提供响应式能力 hook/composable 或订阅 `pywebviewready` 事件（如 `useDesktopPathPickerCapabilities()`），确保即便脚本挂载早于 PyWebView 注入 `window.pywebview.api`，按钮也能及时响应显现；卸载时清理事件监听。
     - `pickDesktopDirectory(initialPath?: string): Promise<string | null>` 与 `pickDesktopFile(initialPath?: string): Promise<string | null>`：严格校验返回对象 `{ status: "selected" | "cancelled", path }`，取消返回 `null`，选中返回路径字符串，非法响应或异常抛出错误。
     - 纯 Web 端（无 `window.pywebview?.api`）下能力判定固定为 `false`，不会调用任何桥接方法或后端接口。
4. **前端表单集成（`RoomSetupDialog.vue` 与 `AgentSettingsCard.vue`）**：
   - **项目工作目录（`web/src/domains/room/RoomSetupDialog.vue`）**：
     - 保持 `#setup-path` 的 `AppInput`（手输、粘贴、清空、校验）不变。
     - 当 `canPickDirectory` 为 `true` 时，用横向网格容器（如 `.setup-path-row.has-action`，`grid-template-columns: minmax(0, 1fr) auto; column-gap: 8px`）在其右侧放置 `AppButton`（`variant="secondary"`，文案 `t("setup.browsePath")`，`aria-label` 清晰）。
     - 选择中状态 `pickingPath` 期间禁用提交、取消与浏览按钮（`busy` 协同），防止并发弹窗或弹窗未关先关闭对话框。
     - 选中非空路径后赋值 `workspacePath.value = selected`；取消则保持原值；异常时写入 `errors.workspacePath`（或显示局部错误提示）。
   - **Agent 路径（`web/src/domains/settings/AgentSettingsCard.vue`）**：
     - 保持 `:id="pathInputId"` 的 `AppInput`（手输、粘贴命令名或路径、清空、回车/失焦提交）不变。
     - 当 `canPickFile` 为 `true` 时，在右侧放置 `AppButton`（`variant="secondary"`，文案 `t("settings.browseAgentPath")`）。
     - 处理 `@blur="commitPath"` 竞态：在按钮上注意 `pickingPath` 状态保护——如果用户点击「浏览」前输入框原本内容有效或刚好被清空，点击浏览完成并拿到 `selected` 后，应显式清除 `pathError.value = null`、更新 `agentPath.value = selected` 并调用 `await commitPath()` 持久化；若用户取消弹窗且先前无错误（或原值为空导致误触 `blur`），避免破坏原有已保存路径或根据当前真实输入保持一致性（例如点浏览前若先记录或仅在取消时不做额外修改、仅按当前值决定状态，推荐：若用户只是点击浏览按钮而输入框值等于 `currentConfig.value.path`，`commitPath` 本就会早退不发请求；若用户在取消后值未变且非空则无错误，仅在选完后统一清除错误并提交）。
   - **i18n 文案（`web/src/i18n/zh-CN.ts` 与 `web/src/i18n/en.ts`）**：
     - 同步补充中英文按钮文案、辅助说明与调用失败错误提示键，保证 `web/tests/i18n.test.ts` 通过。

## Implementation steps / 实施步骤

1. **T01（桌面端 WebView 桥接与路径解析）**：在 `src/conflua/bootstrap/desktop.py` 实现 `resolve_initial_directory`、`DesktopPathBridge` 与组合 `js_api` 注入，并在 `tests/unit/bootstrap/test_desktop.py` 补充单元测试。
2. **T02（前端桌面路径选择能力接入）**：在 `web/src/services/` 新增桌面路径选择模块与响应式能力检测，接入 `RoomSetupDialog.vue` 与 `AgentSettingsCard.vue`，补齐中英文 i18n 文案及前端单测。
3. **T03（全量门禁与桌面联调验收）**：执行 `make check`、`make test`、Web 生产构建及桌面端 PyWebView 实测（覆盖目录新建/编辑定位、4 个 Agent 路径点选保存与取消、纯 Web 模式隐藏验证），完成验证文档。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：修订 `r1`，权威协调根 `D:/SourceCodes/mywork/conflua`（频道 `0SDV56DAW02FP` 工作目录），主责为 `高级开发`（`0SDVVXQ6W00TQ`）。
- 阶段授权：用户通过 `seq:5` 授权记录并分析任务，通过 `seq:7` 授权派发开发与测试任务并进入实施验收阶段。
- 频道任务登记（频道 `0SDV56DAW02FP`）：根任务 `T1`（`0SDVYTHGG0393`），子任务对应 `T2`（T01）、`T3`（T02）、`T4`（T03）。

| ID | 频道任务 | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`0SDVYV8P801B8`） | [T01 桌面端路径选择桥接](../task/20261203-webview-path-picker/T01-desktop-path-picker-bridge.md) | 无 | `desktop.py` 路径选择 `js_api`、初始目录解析与 `test_desktop.py` 单测；对应 A01–A03、A05 |
| T02 | `T3`（`0SDVYVDFM01Q4`） | [T02 前端路径选择接入](../task/20261203-webview-path-picker/T02-web-path-picker-ui.md) | 无（按总计划冻结的 `window.pywebview.api` 契约并行实施） | `desktopPathPicker.ts`、`RoomSetupDialog.vue`、`AgentSettingsCard.vue`、i18n 与 `web/tests/` 单测；对应 A01–A04、A05 |
| T03 | `T4`（`0SDVYW63G03HA`） | [T03 全量门禁与桌面验证](../task/20261203-webview-path-picker/T03-integration-verification.md) | T01、T02 已验收交付 | `make check`、`make test`、生产构建及 WebView / Web 双模式实测记录；对应 A01–A05 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 中级开发（`0SDV5ESWR01WK`） | `A01-20261203-T01` | `develop@1338840` + 共享工作区 `src/`/`tests/` 变更 | 已验收：Codex 离线前已完成代码与单测，架构核对 diff 并实跑 `pytest` 49 项、`mypy`/`ruff` 全通过 |
| T02 | accepted | 高级开发（`0SDVYZZV800GJ`） | `A02-20261203-T02` | `develop@1338840` + 共享工作区 `web/` 变更（`seq:11`） | 已验收：`vue-tsc`/`eslint`/`prettier` 与 Vitest 58 文件 435 项通过 |
| T03 | accepted | 高级开发（`0SDVYZZV800GJ`） | `A03-20261203-T03` | `develop@1338840` + T01/T02 合流工作区（`seq:15`） | 已验收：全量门禁、构建与双模式隔离实测通过 |

- 集成顺序与责任：T01 仅修改 `src/conflua/bootstrap/desktop.py` 与 `tests/unit/bootstrap/test_desktop.py`，T02 仅修改 `web/` 下文件，两者写入目录完全隔离、无文件冲突；主责在用户授权后并行派发 T01 与 T02，并在双方交付后合流审查与派发 T03 完成全量检查与桌面端联调验收。
- 分配历史：
  - 2026-12-03 22:52（依据 `seq:7`）：向中级开发派发 T01（`T2`，`A01-20261203-T01`），向高级开发派发 T02（`T3`，`A02-20261203-T02`），并在频道任务 `T4`（T03）预指定测试。
  - 2026-12-03 23:16（依据 `seq:12`）：Codex 会话离线后，核验验收中级开发已落盘的 T01 交付并关闭 `T2`；将 `T4`（T03，`A03-20261203-T03`）改派给当前空闲的 agy 成员 `高级开发` 执行全量验证。

## Checks and review / 检查与审查记录

- **计划阶段检查**：已核对 `src/conflua/bootstrap/desktop.py`、`pywebview==6.2.1`（`Window.create_file_dialog` 与 Windows `OpenFolderDialog` 源码）、`web/src/services/desktopExit.ts`、`web/src/domains/room/RoomSetupDialog.vue`、`web/src/domains/settings/AgentSettingsCard.vue` 与 `tests/unit/bootstrap/test_desktop.py`。
- **实施与合流终验（2026-12-04，主责 `架构` 在 `develop@1338840` + 共享工作区变更复验）**：[验证报告](../verification/20261203-webview-path-picker.md)
  - `uv run --locked --no-sync mypy src tests`（337 source files）、`mypy migrations`（8 source files）通过。
  - `uv run --locked --no-sync ruff check .`、`ruff format --check .`（749 files）通过。
  - `uv run --locked --no-sync pytest`：782 passed in 5.93s。
  - `web/` `pnpm typecheck`、`pnpm lint`、`pnpm format`、`pnpm test`（58 files / 435 passed）与 `pnpm build`（T03 实测 3024 modules）通过；`git diff --check` 通过。
  - 纯 Web（Chrome 无头 32/32 passed）与桌面 WebView（真实 EdgeChromium WebView2）隔离实测通过；原生 Win32/WinForms 模态文件对话框点击留待用户在桌面端现场点选确认。
- **回滚安排**：本变更不涉及数据库迁移或配置文件 Schema 变更，纯增量扩展 `js_api` 方法与 WebView 条件渲染按钮；如需回滚，撤销对应代码提交即可，不影响既有数据与纯 Web 端行为。
