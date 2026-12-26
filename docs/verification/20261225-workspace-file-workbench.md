# Verification / 验证：workspace-file-workbench

最后修改时间: 2026-12-26 21:42:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **被检工作区与基线**：
  - 工作区：`D:/SourceCodes/mywork/conflua-file-workbench`（分支 `conflua/file-workbench`，基线 `41de43a3`）。
  - 主仓 `D:/SourceCodes/mywork/conflua`：`git status --short` 为空，保持完全干净。
  - 范围边界核对：`web/src/App.vue`、`web/src/domains/room/RoomSwitcher.vue`、`web/src/domains/channel/ChannelBar.vue`、`migrations/`、`src/conflua/infrastructure/persistence/`、`desktop/`、`mobile/` 均**零修改**；零 DB Schema 迁移；未执行 `git commit` / `git push`。
- **子任务交付审查与两轮闭环复验（`T01`～`T04` + 首轮发现项定向修复）**：
  - **`T01`（后端多根只读文件与 Git Diff API）**：6 个纯 `GET` 接口（`roots`、`tree`、`search`、`file`、`git/changes`、`git/diff`）完整落位；无任何写入路由（`PUT/POST/PATCH/DELETE` 全返回 `405`）；多根 `root_id` 白名单拒斥跨房间/归档/未知根（`404 workspace_root_not_found`）；路径沙箱严格拦截 `..`、绝对路径、盘符、UNC、NUL/控制字符、symlink & Windows Junction 逃逸以及 `.git` / `.git.` / `.git `（Windows 尾点/尾空格经 `resolve()` 复验仍返回 `403 workspace_path_forbidden`）；`RequestTransactionMiddleware` 豁免 `/api/room/<id>/workspace/`，短 `scope.read()` 先释放 DB 连接再执行磁盘与 Git 子进程（`shell=False`、`CREATE_NO_WINDOW`、`stdin=DEVNULL`、`GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、有界超时 `5s`）。第二轮复验已确认 `P2-2`（`_read_head_blob` 校验 `git cat-file -t == blob`、目录 `git/diff` 返回 `422 workspace_not_a_file`）与 `P2-6`（`RequestLoggingMiddleware` 对 `is_workspace_files_path(path)` 置 `limit = 0` 屏蔽文件响应体日志）闭环。
  - **`T02`（外部 IDE 偏好与桌面本机安全唤起）**：`externalEditor` / `externalEditorCommand` 完整扩展且向后兼容旧 `preferences.json`；`POST /local/desktop/workspace/editor` 纳入既有 loopback + `X-Conflua-Desktop-Token` + `LanAccessAsgiGate` 守卫；支持 `rootId`/`channelId` 解析、跨房间拒绝、`relativePath` 沙箱与 symlink/junction 防逃逸、`shell=False` 参数列表唤起与 `editor_unavailable` 诊断。两轮均零缺陷通过。
  - **`T03`（前端 Monaco 离线只读懒加载与多根工作台核心）**：`monaco-editor@0.58.0` 通过动态 `import("./monacoRuntime")` + 5 个 Vite 原生 `?worker` 打包为独立 chunk，聊天首屏零静态引入 Monaco、零外网 CDN 引用；Monaco 严格配置 `readOnly: true`、`domReadOnly: false`、`originalEditable: false` 并跟随 `conflua-light` / `conflua-dark` 主题；左栏无 `+` 按钮、无胶囊条、无暂存筛选与分组；Markdown 为独立预览 Tab（无分栏）。第二轮复验已确认 `P1-1`（`workspacePaths.ts` 正确映射后端单字符未跟踪状态 `"?"` 为 `"U"` / `"untracked"`）、`P1-3`（`WorkspaceFileTree.vue` 根节点无嵌套按钮外部 IDE 入口 `data-testid="ws-root-open-external"`）、`P2-5`（已删除文件 Diff Tab 禁用「查看源文件」且外部 IDE 打开根目录）、`P2-7`（Markdown Tab `:key="activeTab.key"` 与 Monaco 无目标行重置滚动）全部闭环。
  - **`T04`（前端左面板 `频道 | 文件` 切换整合、消息直达与外部 IDE 联动）**：顶栏 `App.vue` 与 `RoomSwitcher.vue` 零改动；桌面端左面板落地 `频道 | 文件 (N)` 一级切换，切至 `文件` 时右侧彻底隐藏 `聊天室`/`流程`/`详情 | 队列`，`v-show` 保留对话面板状态；窄屏（`<= 720px`）保持现网 4 页签零回归且传空 `roomId` 不发请求、不加载 Monaco；中英 `i18n`（`externalEditor` 19 项、`workspace` 73 项）键名与插值参数 100% 对称；快捷键保持现网 `Alt+1`（聊天室）/`Alt+2`（流程）零回归，文件视图绑定 `Alt+3` 与 `Ctrl/Cmd+P`。第二轮复验已确认 `P1-2`（消息带行号 Markdown 路径自动以 `viewKind: "source"` 定位高亮行号）、`P1-3`（透传根节点外部 IDE 唤起）、`P2-1`（Monaco 聚焦时 `Ctrl/Cmd+P` 不再弹打印且折叠态自动展开左栏聚焦搜索）、`P2-3`（`externalEditor.openIn` 补齐动作词）、`P2-4`（`autoLoad: true` 支持窄屏拉宽自动加载）全部闭环。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `src/conflua/application/workspace_files/{models,path_policy,service}.py`、`infrastructure/workspace_files/local_files.py`、`interfaces/http/workspace_files/routes.py` 完整实现 `roots`/`tree`/`search`/`file` 纯 `GET` 接口；单测与真实工作区 FastAPI `TestClient` 冒烟实测跨房间 `root_id`（`404`）、`../`、盘符、UNC、NUL（`422`）、symlink/Windows Junction 逃逸、`.git/config`、worktree `.git`、Windows `.git.`/`.git ` 均被拒（`403`）；`PUT/POST/PATCH/DELETE` 全部 `405`；二进制与超限大文件（`> 2 MiB`）返回 `isBinary`/`truncated` 与空内容。 |
| A02 | 通过 | `local_git.py` 实现相对 `HEAD` 扁平去重 `git/changes`（无 `staged`/`unstaged` 维度）与双侧 `git/diff`（含 `unifiedDiff`，非 Git 根返回 `isGitRepo=false`，目录路径实测返回 `422 workspace_not_a_file`）；`middleware.py:21-29,46,96-100` 豁免 `/api/room/<id>/workspace/` 出长事务并屏蔽响应体日志，`dependencies.py:20-28` 短 `scope.read()` 先释放连接再做 I/O；单测与真实工作区冒烟验证 `tx_called=0`、子进程 `shell=False`/`CREATE_NO_WINDOW`/`GIT_OPTIONAL_LOCKS=0`/5s 超时。 |
| A03 | 通过 | 第二轮 Vite 生产构建产出独立 `monacoRuntime-A4nwxBoR.js`（4,237.03 kB / gzip 1,096.52 kB）与 5 个 `/static/assets/*.worker-*.js` 离线 worker，主入口 `index-BkIWCuoM.js` 零静态引入 Monaco、零外网 CDN；左面板文件态仅保留单图标「目录 ↔ 变更」+ 刷新（无 `+`、无胶囊条、无暂存筛选/分组），右侧彻底隐藏 `聊天室`/`流程`/`详情 | 队列`，顶部 `50px` 纯文件/独立 Markdown 预览/Diff Tab 与跨根同名消歧胶囊生效；`P1-1` 修复后 `formatStatusLetter("?") === "U"` 且 `statusTone("?") === "untracked"`；Monaco 只读配置、`Ctrl/Cmd+F` 豁免与 `Ctrl/Cmd+P` 跨根聚焦（含折叠自动展开）验证通过。 |
| A04 | 通过 | `App.vue` / `RoomSwitcher.vue` / `ChannelBar.vue` 零改动；`频道` 视图现网三栏零回归；`messageMarkdown.ts` 安全解析相对路径及 `:line` / `:line:col` / `#L10` / `#L10-L20`（拒绝 URL、`..`、`.git/`、绝对路径与命令），`MessageTimeline.vue` 仅桌面端启用点击委派且不破坏外链、代码复制与图片灯箱；`P1-2` 修复后点击带行号的 Markdown 路径自动以 `viewKind: "source"` 打开只读 Monaco 并定位高亮目标行，无行号 Markdown 仍保持独立预览 Tab。 |
| A05 | 通过 | 后端 `preferences` 向后兼容扩展 `externalEditor` / `externalEditorCommand`，`POST /local/desktop/workspace/editor` 经 loopback + token + LAN gate、`shell=False` 与路径沙箱校验通过；前端在设置页「常规」（`ExternalEditorSettingsCard.vue`）、多根文件工具栏（`WorkspaceEditorStage.vue`，已删除 Diff 退化打开根目录）、文件树根节点（`WorkspaceFileTree.vue` `ws-root-open-external`，`P1-3` 已补齐）及本地频道菜单（`MessageDetails.vue`）四处均完整覆盖且受 `canOpenLocalDesktopWorkspace` 门控；中英 `externalEditor.openIn` 补齐动作词。 |
| A06 | 通过 | `workspaceFilesApi.ts` 全部 6 个只读接口复用 `apiClient`（`/api/room/{room_id}/workspace/*`），经 `workspaceFilesApi.test.ts` 验证远程 Peer 态自动重写至 `/local/remote-proxy/{targetId}/api/...`；移动端/窄屏（`<= 720px`）在 `RoomPage.vue` 强制 `sidebarView="channels"`、传空 `roomId`、关闭消息路径直达并隐藏外部 IDE 设置卡，保持 4 页签零回归且不加载 Monaco（拉宽至桌面态后随 `autoLoad: true` 自动补拉）。 |
| A07 | 通过（附 Windows 既有环境项） | 后端 `mypy`、`ruff check`、`ruff format --check` 两轮全绿；首轮全量 `pytest tests/unit` `1634 passed, 1 failed`（唯一失败为无关既有 `test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc` Windows 非提权 `WinError 1314`），第二轮定向回归 `129 passed` 全绿；前端第二轮 `typecheck`、`lint`、`format`、`test`（189 files / 1207 tests）、`build` 全绿；`git diff --check` 通过。 |

## Defect closure / 缺陷复验闭环记录

| 编号 | 级别 | 涉及位置 | 复验结论 |
| --- | --- | --- | --- |
| `P1-1` | P1 | `web/src/domains/workspace/workspacePaths.ts:191`、`workspacePaths.test.ts` | **已闭环**：`"?"` 映射为 `"U"` / `"untracked"`，单测覆盖通过。 |
| `P1-2` | P1 | `web/src/domains/workspace/useWorkspaceMultiRoot.ts:635`、`RoomPage.vue:1242`、`useWorkspaceMultiRoot.test.ts` | **已闭环**：带 `line` 时自动选 `viewKind: "source"` 定位高亮，无行号 Markdown 维持 `preview`，单测通过。 |
| `P1-3` | P1 | `WorkspaceFileTree.vue:4-47`、`WorkspaceMultiRootSidebar.vue:143-147`、`RoomPage.vue:75-77,1293-1302`、`workspaceComponents.test.ts` | **已闭环**：根节点无嵌套按钮提供 `ws-root-open-external`，受 `canOpenLocalDesktopWorkspace` 门控并仅传 `rootId`/`channelId`（`relativePath: null`），单测通过。 |
| `P2-1` | P2 | `RoomPage.vue:1311-1319`、`RoomWorkbench.vue:310-335` | **已闭环**：Monaco 内 `Ctrl/Cmd+P` 正常聚焦跨根搜索且折叠时自动展开左栏。 |
| `P2-2` | P2 | `local_git.py:368-370,486-491`、`test_local_files_and_git.py` | **已闭环**：`cat-file -t == blob` 校验 + 真实工作区冒烟 `git/diff?path=src` 返回 `422 workspace_not_a_file`。 |
| `P2-3` | P2 | `zh-CN.ts:1576`、`en.ts:1686`、`RoomPage.vue:705` | **已闭环**：`externalEditor.openIn` 双语对称且补齐动词。 |
| `P2-4` | P2 | `RoomPage.vue:698` | **已闭环**：`autoLoad: true` 配合窄屏空 `roomId`，拉宽后自动加载。 |
| `P2-5` | P2 | `WorkspaceEditorStage.vue:165,536-545`、`workspaceComponents.test.ts` | **已闭环**：已删除文件 Diff Tab 禁用「查看源文件」，外部 IDE 打开根目录。 |
| `P2-6` | P2 | `middleware.py:96-100` | **已闭环**：`is_workspace_files_path(path)` 关闭请求/响应体日志（`limit = 0`）。注：消息不存在文件沿用 Tab 内错误卡片+重试（可接受交互）。 |
| `P2-7` | P2 | `WorkspaceEditorStage.vue:320`、`WorkspaceMonacoEditor.vue:92-95` | **已闭环**：Markdown 预览绑定 `:key="activeTab.key"`，Monaco 切模型无目标行重置滚动至顶部。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 后端静态检查（第二轮：`uv run --locked --no-sync mypy src tests`、`ruff check src tests`、`ruff format --check src tests`） | 全部通过：`538 source files` 0 errors、`All checks passed!`、`541 files already formatted`（另首轮已验 `mypy migrations` 10 files、`mypy scripts/...` 6 files、`ruff check/format .` 1360 files 全绿） |
| 后端单元测试（首轮全量 + 第二轮定向回归） | 首轮全量 `pytest tests/unit`：`1634 passed, 1 failed in 66.42s`（唯一失败为无关既有用例 `tests/unit/packaging/test_desktop_build.py::test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc` Windows 非提权 `WinError 1314`）；第二轮定向 7 组工作区/外部 IDE/偏好测试：**`129 passed in 6.40s`** |
| 前端质量门禁（第二轮：`cd web && corepack pnpm run typecheck && lint && format && test`） | 全部通过：`vue-tsc` 0 errors、`eslint` 0 errors、`prettier --check` 全匹配、`vitest run` **`189 passed (189)` / `1207 passed (1207)`**（8.01s） |
| 前端生产构建与产物核验（第二轮：`cd web && corepack pnpm run build`） | 通过（`vite v6.4.3`, 25.57s）：`dist/index.html` 仅引用 `/static/assets/index-BkIWCuoM.js`（2,578.74 kB / gzip 771.14 kB）与主 CSS；独立异步 chunk `monacoRuntime-A4nwxBoR.js`（4,237.03 kB / gzip 1,096.52 kB）、`monacoRuntime-DEiXf3CR.css`（191.54 kB）、`codicon-MIjLT6Vj.ttf`（154.52 kB）；5 个离线 worker 均改写为 `/static/assets/{editor,json,html,css,ts}.worker-*.js`；主入口 `MonacoEnvironment=False`、`editor.worker=False`、静态导入 `False`（仅动态 `import("./monacoRuntime-A4nwxBoR.js")`）；全资产目录外网 CDN 扫描 0 命中 |
| FastAPI `TestClient` 真实双根工作区冒烟（第二轮复测） | 全部通过：`git/diff?path=src` 返回 **`422 workspace_not_a_file`**；修改文件与未跟踪文件 `git/diff` 返回 `200`；`.git.` 返回 `403 workspace_path_forbidden`；`tx_called=0`（首轮已覆盖 `roots`/`tree`/`search`/`file`/`git/changes` 全 6 接口、跨房间 `404`、`../`/盘符/UNC `422`、`.git*` `403` 与 `PUT/POST/PATCH/DELETE` `405`） |
| 中英 `i18n` 对称与占位符核验（第二轮） | 通过：`externalEditor`（19 项）、`workspace`（73 项）键集合与 `{param}` 占位符 100% 对称 |
| `git diff --check` & 主仓/受保护文件核验（第二轮） | 通过：`git diff --check` exit `0`；`App.vue` / `RoomSwitcher.vue` / `ChannelBar.vue` / `migrations/` / `persistence/` / `desktop/` / `mobile/` 零修改；主仓 `D:/SourceCodes/mywork/conflua` `git status --short` 为空 |
| `desktop/` Rust 门禁（`cargo fmt` / `cargo clippy` / `cargo test`） | 未运行：本次变更 `desktop/` 目录零修改 |
| 真实浏览器 / Tauri 桌面壳 UI 交互与外部 IDE 实机联调 | 未运行：本轮为无头终端独立审查 + 单测 + 产物静态分析 + FastAPI `TestClient` 冒烟 |

## Risks and conclusion / 风险与结论

- **最终验收结论**：**通过（`Accepted`）**。`A01`–`A07` 全部满足，0 项 P0/P1 缺陷残留，全仓静态检查、单测、生产构建与离线 Monaco worker 分包均已独立复验通过。
- **剩余非阻断风险与交接建议**：
  1. **实机 UI 与桌面壳快速点检**：建议用户或开发在本地 `make desktop` / 浏览器启动后，用 1–2 分钟快速点击验证真实 Chromium/WebView 下 Monaco Worker 语法高亮与 Diff 渲染、浅/深色主题切换、节点点击「在外部 IDE 打开」唤起本机 VS Code/Cursor/Windsurf。
  2. **Windows 非提权环境既有用例**：`tests/unit/packaging/test_desktop_build.py::test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc` 因本机缺少符号链接权限失败，与本特性无关；CI（Linux/macOS 或提权 Windows）环境可验证全量 `pytest` 退出码 `0`。
  3. **子目录型 Git 根与快捷键登记**：若未来将大 Git 仓库的子目录注册为独立房间，`local_git.py` 可按需补充 `rev-parse --show-prefix` 过滤；`Alt+3` / `Ctrl/Cmd+P` 当前独立于 `PC_SHORTCUTS`（保障现网 13 项快捷键零回归），如需支持用户在设置页自定义文件视图快捷键，可作为后续独立小迭代演进。
  4. **Git 提交授权**：当前工作区变更尚未提交，严格遵循规范等待用户明确授权后再执行 `git commit` / `git push`。
