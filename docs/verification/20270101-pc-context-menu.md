# Verification / 终局验证报告：PC 端 / GUI 鼠标右键菜单（全 3 阶段 · 9 Flow）

最后修改时间: 2027-01-01 23:45:00

## Review status / 审查状态

Accepted

## Scope and integration / 范围与交付总览

- **基线与分支**：基于 `develop @ d571d62c`，在独立 Worktree 分支 `conflua/context-menu`（`D:/SourceCodes/mywork/conflua-context-menu`）上按「Plan → 实现 → 独立代码审查与门禁复验 → 验证留痕 → 独立本地提交」闭环交付全部 3 个阶段、9 个独立 Flow。
- **依据文档**：
  - 实施蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`
  - Flow 3.2 意图与计划：`docs/intent/20270101-ctxmenu-e2e-verification-and-docs.md`、`docs/plan/20270101-ctxmenu-e2e-verification-and-docs.md`
- **团队协作分工**：统筹（`统筹`，计划、派发、合流、提交）、实现（`实现` / `实现-2`，分阶段及两拍零重叠并行编码与文档）、独立验收（`验收`，基于真实 `git diff` 逐项代码审查与全栈门禁独立复验）。

### 分阶段提交总账（`d571d62c..HEAD`）

| 序号 | 阶段 / Flow | 独立提交哈希 | 提交主题 | 独立验证文档 |
| --- | --- | --- | --- | --- |
| 基线 | 蓝图与 9 份 Intent 基线 | `d27dfa39` | `docs(context-menu): add phased roadmap and nine flow intents` | — |
| 1 | 阶段一 · Flow 1.2 `ctxmenu-rust-workspace-reveal` | `160ae5ac` | `feat(desktop): support workspace file reveal and subdir terminal` | `docs/verification/20270101-ctxmenu-rust-workspace-reveal.md` |
| 2 | 阶段一 · Flow 1.1 `ctxmenu-foundation-and-shell-policy` | `69ebd7cc` | `feat(web): add global context menu host and desktop guard` | `docs/verification/20270101-ctxmenu-foundation-and-shell-policy.md` |
| 3 | 阶段一 · Flow 1.3 `ctxmenu-nav-projects-channels-members` | `b400ff22` | `feat(web): add context menus for projects, channels, and members` | `docs/verification/20270101-ctxmenu-nav-projects-channels-members.md` |
| 4 | 阶段一 · Flow 1.4 `ctxmenu-workspace-file-workbench` | `1383a052` | `feat(web): add read-only workspace workbench context menus` | `docs/verification/20270101-ctxmenu-workspace-file-workbench.md` |
| 5 | 阶段二 · Flow 2.1 `ctxmenu-chat-timeline-and-search` | `390d8ca8` | `feat(web): add chat timeline and search result context menus` | `docs/verification/20270101-ctxmenu-chat-timeline-and-search.md` |
| 6 | 阶段二 · Flow 2.2 `ctxmenu-tasks-and-dag` | `389c013f` | `feat(web): add task list and DAG node/canvas context menus` | `docs/verification/20270101-ctxmenu-tasks-and-dag.md` |
| 7 | 阶段二 · Flow 2.3 `ctxmenu-queue-and-activity-drawer` | `0cb1a85e` | `feat(web): add queue and activity drawer context menus` | `docs/verification/20270101-ctxmenu-queue-and-activity-drawer.md` |
| 8 | 阶段三 · Flow 3.1 `ctxmenu-settings-cards-and-lightbox` | `e8cde46e` | `feat(web): add settings, lightbox, Monaco actions` | `docs/verification/20270101-ctxmenu-settings-cards-and-lightbox.md` |
| 9 | 阶段三 · Flow 3.2 `ctxmenu-e2e-verification-and-docs` | 本次终局提交 | 终局巡检修复（`RoomWorkbench` 紧凑桌面抽屉守卫）、10 份中英 `help/` 文档、蓝图更新与本终局报告 | 本文档 |

### 本轮（Flow 3.2）改动明细

- **跨模块巡检缺陷闭环（2 文件）**：
  - `web/src/domains/room/RoomWorkbench.vue`：为紧凑桌面宽（`721px–1024px`）右侧详情/队列抽屉 `<DialogContent class="room-context-panel room-details-drawer">` 对称补齐 `@escape-key-down` 与 `@interact-outside` 守卫（拦截 `isContextMenuOpen() || isContextMenuDismissEvent(event) || isInteractionInContextMenuHost(event)`），至此全仓 3 个桌面可达 `<DialogContent>`（`AppDialog` / `ImageLightbox` / `RoomWorkbench`）100% 闭环；
  - `web/tests/domains/room/roomWorkbenchShortcuts.test.ts`：新增紧凑桌面抽屉在菜单打开态、宿主点击、已标记 `pointerdown`/`Escape` 下的防误关断言及常规外部交互放行断言。
- **中英文 `help/` 帮助文档对称同步（5 组 10 文件）**：
  - `help/content/collaboration/projects-channels.md` & `help/content/en/collaboration/projects-channels.md`
  - `help/content/collaboration/members-sessions.md` & `help/content/en/collaboration/members-sessions.md`
  - `help/content/collaboration/messages-terminal.md` & `help/content/en/collaboration/messages-terminal.md`
  - `help/content/collaboration/tasks.md` & `help/content/en/collaboration/tasks.md`
  - `help/content/reference/settings-updates.md` & `help/content/en/reference/settings-updates.md`
- **工程文档收口（3 文件）**：
  - `docs/plan/20270101-ctxmenu-e2e-verification-and-docs.md`
  - `docs/design/20270101-pc-context-menu-roadmap.md`
  - `docs/verification/20270101-pc-context-menu.md`（本文档）

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01（全栈门禁全绿） | 通过 | Python（`mypy` / `ruff check` / `ruff format --check` / `pytest` 217 passed, 2 skipped）、Web（`typecheck` / `lint` / `format` / `vitest run` 226 文件 1504 用例 / `vite build --mode release`）、Rust（`cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings` / `cargo test --workspace --locked` 514 passed, 0 failed, 4 ignored）、Help（`vitepress build` 5.88s 无死链）与 `git diff --check` 全部独立实跑退出码 `0`。 |
| A02（跨端边界与架构红线无回归） | 通过 | 独立跨模块巡检逐项核实：全仓仅 `web/src/App.vue` 挂载 1 个 `<AppContextMenuHost />`；`MessageRow.vue` 相对 `d571d62c` 0 行改动，`MessageTimeline.vue` `v-memo` 依赖数组零改动；`z-index` 叠层无冲突（`MemberActivityDrawer` 20 < `room-details-drawer` 30/31 < `AppDialog` 40/50 < `room-switcher-menu` 60 < `ImageLightbox` 70/75 < `desktop-exit-dialog` 80/90 < `AppContextMenuHost` 95/96 < `app-toast-viewport` 100）；全仓 10 处 `onContextMenuOpen` 订阅均有卸载清理；全部视口/画布级右键显式传 `targetEl: null` 无整块蓝框；Tauri Release 空白区拦截与 DEV/`Shift+右键`/输入框/TipTap/选区/Monaco 放行、PC Web 空白区零劫持、移动端（`<= 720px`）/粗指针/Android 零介入、只读工作区与归档频道零写入口均已通过；Rust 侧仅改 4 文件，`desktop/src/capabilities.rs` 与 `desktop/capabilities/` 相对 `develop` 零改动（零扩权）。 |
| A03（文档与证据闭环） | 通过 | 10 份中英文 `help/` 文档已对照实际代码与 i18n 文案逐项核对一致（含 `ImageLightbox` 2× 缩放文案校正）且通过 VitePress 构建；蓝图跟踪表与本终局报告基于真实命令输出完成收口，独立提交至 `conflua/context-menu`。 |

## Independent review defect closure / 独立审查历次阻断项闭环记录

在 9 个 Flow 的独立审查中，共检出并当场根治 **5 项真实运行态交互缺陷**（均已补齐回归单测并通过复验）：

1. **Flow 1.1**：模态 `AppDialog` 打开时外点遮罩同一 `pointerdown` 同时误关菜单与底层弹窗 + `reka-ui@2.11.0` `DropdownMenu` 对非冒泡 `Escape` 空操作 → 新增 `WeakSet<Event>` 消费事件标记 `markContextMenuDismissEvent` / `isContextMenuDismissEvent`，`dismissOtherOpenMenus()` 改为向安全外层派发已标记冒泡 `pointerdown`（零裸 `window` `Escape`）。
2. **Flow 1.4**：从「流程（`tasks`）」页签切到文件台再「引用路径到聊天框」时，Reka `<TabsContent value="chat">` 晚于首个 `nextTick` 挂载导致路径丢失 → 扩展 `useComposerFocus.ts` 支持 `{ kind: "insertText"; text: string }` 与 post-flush watcher 延迟插入。
3. **Flow 2.2**：`contextMenu.ts` 使用 `options.targetEl ?? fallbackTarget` 将显式 `targetEl: null` 误回退到 `event.currentTarget`，导致整块视口出现 `.is-context-target` 蓝框 → 在公共层改为 `options.targetEl === undefined ? fallbackTarget : options.targetEl` 系统根治。
4. **Flow 3.1**：`ImageLightbox` 全屏 `.image-lightbox-stage` 位于 `<DialogContent>` 内部，右键菜单打开后点击暗色背景仍触发 `@click.self="close"` 误关灯箱；另同步拦截 `/\` 伪协议相对 URL → 新增 `handleStageClick` + `suppressStageCloseClick` 与 `/\` 拦截。
5. **Flow 3.2**：全仓巡检发现紧凑桌面宽（`721px–1024px`）下 `RoomWorkbench.vue` 右侧详情/队列抽屉 `<DialogContent>` 缺少 `@escape-key-down` / `@interact-outside` 守卫 → 补齐对称守卫与回归单测，全仓 3 个桌面可达 `<DialogContent>` 全部闭环。

## Check results / 全栈门禁实跑结果

| 检查项 | 实际执行命令 | 结果与真实输出摘要 |
| --- | --- | --- |
| Python 类型检查 | `uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/project_meta.py scripts/uninstall.py scripts/version_calc.py tests/unit/packaging` | 通过（`Success: no issues found in 14 source files`，exit 0） |
| Python Lint / Format | `uv run --locked --no-sync ruff check . && uv run --locked --no-sync ruff format --check .` | 通过（`All checks passed!`，`997 files already formatted`，exit 0） |
| Python 单测 | `uv run --locked --no-sync pytest tests/unit/packaging scripts/test_agent.py` | 通过（`217 passed, 2 skipped` [win32 跳过 2 条既有 POSIX symlink 用例]，6.45s，exit 0） |
| Web 类型检查 | `cd web && corepack.cmd pnpm run typecheck` | 通过（`vue-tsc --build`，exit 0） |
| Web Lint | `cd web && corepack.cmd pnpm run lint` | 通过（`eslint .`，exit 0） |
| Web 格式化 | `cd web && corepack.cmd pnpm run format` | 通过（`All matched files use Prettier code style!`，exit 0） |
| Web 单元与组件测试 | `cd web && corepack.cmd pnpm run test` | 通过（**226/226 文件、1504/1504 用例全绿、零告警**，9.06s，exit 0） |
| Web Release 构建 | `cd web && corepack.cmd pnpm run build` | 通过（`vite build --mode release`，4633 modules，`built in 24.90s`，exit 0） |
| Rust 格式化与 Clippy | `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings` | 通过（零告警，exit 0） |
| Rust / Tauri 全仓单测 | `cargo test --workspace --locked` | 通过（**514 passed, 0 failed, 4 ignored** [4 条为既有 `stress_and_stability` 压测项]，exit 0） |
| Help 文档站构建 | `cd help && corepack.cmd pnpm run build` | 通过（`vitepress v1.6.4`，`build complete in 5.88s`，无死链，exit 0） |
| Git 空白与冲突核查 | `git diff --check`（及全范围 `git diff d571d62c..e8cde46e --check`） | 通过（exit 0） |

## Cross-platform verification boundary / 跨端验证边界与未执行真机项

- **自动化已覆盖项**：
  - 全量前端菜单构建、碰撞定位、子菜单、互斥关闭、焦点恢复、事件委托、键盘导航、弹窗/抽屉协同、桌面壳守卫逻辑、移动端/粗指针/Android 门控与双语对称性（226 文件 / 1504 用例）；
  - Rust 多根路径白名单、`canonicalize` 符号链接/目录联接逃逸拦截、Windows `/select,"<path>"`（无 shell、`CREATE_NO_WINDOW`、双引号与控制字符拒斥）、macOS `/usr/bin/open -R`、Linux 父目录回退、终端环境净化与旧 IPC 载荷向后兼容（`conflua_desktop_host` 23 unit + 13 integration、`conflua` desktop 46 unit）。
- **建议合入前/发版前执行的真机手工抽检项（本机自动化环境未拉起真实 GUI 进程）**：
  1. **Windows 桌面 Release 包（WebView2）**：空白区右键被拦截、`Shift + 右键` 呼出原生菜单、TipTap 输入区与选中文本保留原生菜单、文件树/变更/Tab「在文件管理器中显示」精准选中目标文件（`explorer /select`）、子目录「在终端中打开」落入目标目录、Monaco 右键「在外部 IDE 打开当前行」正确跳转行列号、灯箱与紧凑桌面宽度（`721–1024px`）抽屉内右键不误关。
  2. **macOS 桌面 Release 包（WKWebView）**：文件级 Reveal（`open -R`）在 Finder 中高亮目标文件，以及系统剪贴板/外部 IDE 启动无权限弹窗异常。
  3. **PC Web 浏览器与移动端 / Android**：PC Web 空白页右键保持浏览器原生菜单；手机窄屏（`<= 720px`）与 Android App 长按选字与既有 `...` 菜单零回归。

## Conclusion / 终局结论

全 3 阶段 9 个独立 Flow 已在 `conflua/context-menu` 分支逐项完成 Plan、实现、独立审查、全栈门禁验收与独立本地提交，工作区洁净、零阻断缺陷，具备合入 `develop` 的条件（遵循纪律，未执行 `git merge` 回 `develop` 或 `git push`，交由用户验收后决策）。
