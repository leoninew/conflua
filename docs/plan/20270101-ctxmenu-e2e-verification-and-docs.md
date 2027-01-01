# Plan / 计划：ctxmenu-e2e-verification-and-docs

最后修改时间: 2027-01-01 23:38:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：`docs/intent/20270101-ctxmenu-e2e-verification-and-docs.md`（`Accepted`）
- 所属总蓝图：`docs/design/20270101-pc-context-menu-roadmap.md`（阶段三 / Flow 3.2；前置 Flow 1.1–3.1 已全部独立验收并提交：`69ebd7cc`、`160ae5ac`、`b400ff22`、`1383a052`、`390d8ca8`、`389c013f`、`0cb1a85e`、`e8cde46e`）
- 验收标准：`A01`–`A03`

## Technical decisions / 技术设计与决策

1. **端到端跨模块一致性与跨端边界巡检（覆盖 `d571d62c..e8cde46e` 全量交付）**：
   - **单实例与性能红线核验**：确认全仓仅在 `web/src/App.vue` 挂载 1 个 `<AppContextMenuHost />`；大列表（`MessageRow.vue`、`WorkspaceTreeBranch.vue`、`MemberPanel.vue`、`TaskPanel.vue`）无逐行菜单组件挂载；`web/src/domains/room/MessageRow.vue` 与 `MessageTimeline.vue` 的 `v-memo` 依赖数组相对基线 `d571d62c` 零退化改动。
   - **层级、高亮与弹窗协同核验**：核对 `z-index` 叠层秩序（`AppDialog` 50 < `room-switcher-menu` 60 < `ImageLightbox` 70/75 < `desktop-exit-dialog` 90 < `AppContextMenuHost` 95/96 < `app-toast-viewport` 100）；核对整块画布/视口区域（`TaskDagView` 画布、`WorkspaceMarkdownView`、`MemberActivityDrawer` 三视图、`ImageLightbox` 预览图）均显式传 `targetEl: null` 避免整块 `.is-context-target` 蓝框；核对所有自管下拉与模态层（`AppDialog`、`ImageLightbox`、`MemberActivityDrawer`、`RoomSwitcher`、`RoomOverviewDialog`、`ChannelBar`、`MemberPanel`、`MessageTimeline`、`MemberActionMenuButton`、`TaskPanel`、设置页 3 张卡片）的互斥与防误关闭环。
   - **跨端与安全边界核验**：核对桌面 Release 空白区拦截与 DEV / `Shift+右键` / 输入框 / TipTap / 非空选区 / `.monaco-editor` 放行；核对 PC Web 空白区零劫持、移动端（`<= 720px`）/ 粗指针 / Android 零介入；核对只读工作区与归档频道严守只读；核对 Rust `shell_actions.rs` / `commands.rs` 多根白名单与 `canonicalize` 防逃逸，且 `desktop/src/capabilities.rs` 与 `desktop/capabilities/` 相对 `develop` 零扩权改动。
   - 若巡检发现任何跨模块微瑕，在本 Flow 内一并修复并全量复验。

2. **全栈质量门禁实跑（A01）**：
   - 执行全栈只读检查与测试：
     - Python 脚本/打包门禁：`check-python`（`mypy` / `ruff check` / `ruff format --check`）与 `test-python`（`pytest tests/unit/packaging scripts/test_agent.py`）；
     - Web 前端门禁：`check-web`（`typecheck` / `lint` / `format`）、`test-web`（`vitest run`）与 `pnpm run build`（Release 构建）；
     - Rust / Tauri 工作空间门禁：`check-rust`（`cargo fmt --all --check` / `cargo clippy --workspace --all-targets -- -D warnings`）与 `test-rust`（`cargo test --workspace --locked`）；
     - Git 空白与冲突核查：`git diff --check`。
   - 如实记录每项命令的真实退出码、耗时与覆盖范围；对跨 OS 真机行为（Windows `explorer /select`、macOS `open -R`、WebView2/WKWebView 真机视觉交互）明确区分单测/构建已验证项与真机手工复核项。

3. **中英文 `help/` 使用手册同步更新（A03）**：
   - 保持现有语气、标题结构、锚点与配图路径不变，对称更新以下 5 组（共 10 个）中英文文档，避免空话铺垫，聚焦用户可直接判断与使用的右键操作与边界说明：
     - `help/content/collaboration/projects-channels.md` & `help/content/en/collaboration/projects-channels.md`：项目标签/总览行、侧栏频道右键（不强切当前视图，含外部 IDE、导出 Markdown、本机资源管理器/终端打开），以及只读工作区文件台（标签栏、多根文件树、跨根搜索、Git 变更、Markdown 预览、Monaco 源码/Diff 行号复制与引用位置到聊天框、文件级定位/子目录终端）；
     - `help/content/collaboration/members-sessions.md` & `help/content/en/collaboration/members-sessions.md`：侧栏成员与分组右键（不切当前筛选、已绑定 Agent 支持复制会话 ID、归档频道仅留只读项）；
     - `help/content/collaboration/messages-terminal.md` & `help/content/en/collaboration/messages-terminal.md`：消息时间线按点击上下文分流右键、搜索结果右键、图片灯箱右键、投递队列右键与活动抽屉（活动流/原始日志/Xterm）右键；
     - `help/content/collaboration/tasks.md` & `help/content/en/collaboration/tasks.md`：任务列表行、DAG 节点/分组头（含 5 态子菜单、定位来源消息、复制 `T#`）与 DAG 画布空白右键；
     - `help/content/reference/settings-updates.md` & `help/content/en/reference/settings-updates.md`：设置页实体卡片右键与「PC 端右键菜单与空白区规则」（桌面 Release 空白区拦截、输入区/TipTap/选区/Monaco 放行、`Shift + 右键` 调试逃生口、PC Web 不劫持空白区、移动端/Android 零介入）。

4. **蓝图与终局验证报告收口（A03）**：
   - 更新 `docs/design/20270101-pc-context-menu-roadmap.md`：回填 Flow 3.1 提交哈希 `e8cde46e`，将 Flow 3.2 标为已完成并汇总全量交付状态；
   - 产出终局验证报告 `docs/verification/20270101-pc-context-menu.md`（`Accepted`），完整汇总 10 个提交清单（基线 + 9 个 Flow）、A01–A03 核验证据、跨端/跨 OS 验证矩阵与全栈命令实跑记录；
   - 独立本地提交至 `conflua/context-menu`（不 merge 回 `develop`，不 `git push`），关单 `T12` 与阶段三父任务 `T3` 并向 `@用户` 汇报交付。

## Implementation steps / 实施步骤

1. （并行派发）`@实现` 按上述 5 组目录对称更新 10 份中英文 `help/` 文档并校验链接与格式；`@验收` 同步开展 `d571d62c..e8cde46e` 跨模块一致性/跨端边界巡检及全栈门禁（Python / Web / Rust）独立复验。
2. 如巡检发现任何微瑕，在统筹协调下精准修复并重跑受影响门禁。
3. `@验收` 独立核对 `help/` 中英文文档变更准确性与对称性，确认 A01–A03 全部达标。
4. 统筹更新 `docs/design/20270101-pc-context-menu-roadmap.md`、撰写 `docs/verification/20270101-pc-context-menu.md`、执行最终 `git diff --check` 并在 `conflua/context-menu` 创建独立收口提交，关单 `T12` 与 `T3` 后向 `@用户` 做终局汇报。

## Checks and review / 检查与审查记录

- **必跑全栈入口**：
  - Python：`uv run --locked --no-sync mypy scripts/android_run.py scripts/desktop_build.py scripts/desktop_restart.py scripts/install_cli.py scripts/project_meta.py scripts/uninstall.py scripts/version_calc.py tests/unit/packaging && uv run --locked --no-sync ruff check . && uv run --locked --no-sync ruff format --check . && uv run --locked --no-sync pytest tests/unit/packaging scripts/test_agent.py`
  - Web：`cd web && corepack.cmd pnpm run typecheck && corepack.cmd pnpm run lint && corepack.cmd pnpm run format && corepack.cmd pnpm run test && corepack.cmd pnpm run build`
  - Rust：`cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --locked`
  - 帮助站（如依赖可用）：`cd help && corepack.cmd pnpm run build`
  - Git：`git diff --check`
- **风险与回退**：如当前 worktree 未安装 `.venv` 或 `help/node_modules`，按 `Makefile` 锁定命令离线核查或如实说明并在验证报告中透明标注，不跳过必跑的 Web 与 Rust 门禁。
