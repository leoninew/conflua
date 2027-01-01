# PC 端 / GUI 鼠标右键菜单分阶段实施蓝图

最后修改时间: 2027-01-01 23:45:00

本文档基于主线 `develop @ d571d62c` 的全仓 PC 端 / GUI 模块盘点与 Tauri 2 / Rust 单进程架构现状，将 Conflua PC 端鼠标右键菜单支持拆分为 **3 个阶段、9 个独立可验收且可独立提交的 `/conflua:flow` 任务**，在独立 Worktree 分支 `conflua/context-menu`（`D:/SourceCodes/mywork/conflua-context-menu`）上逐项推进。

## 1. 背景、现状与已拍板架构决策

Conflua 已完成从 Python / PyWebView 到 **Tauri 2 + 纯 Rust 单进程** 的架构演进，但前端与桌面壳目前除只读工作区 Monaco 编辑器沿用内置右键外，全应用无自定义右键菜单：

- Windows WebView2 / macOS WKWebView 在非 Monaco 区域右键会弹出浏览器原生菜单（「返回/前进/刷新/另存为/打印/检查」），破坏桌面端质感且易误触；
- 项目、频道、成员、分组、消息、任务与设置卡片已通过 `more-menu-governance` 收口为统一 `...` 下拉菜单，动作模型成熟但缺乏高频桌面右键入口；
- 只读工作区文件工作台（多根文件树、搜索结果、Git 变更、顶部文件/预览/Diff 标签栏）与任务 DAG 画布当前完全缺失行内/节点快捷菜单。

### 全局红线与已锁定决策（来源：频道 `0SQ61NJM406A0` `seq:2`–`seq:3`）

1. **技术方案（方案 A）**：采用 **前端统一单实例右键菜单（`AppContextMenuHost` + `useContextMenu`，PC GUI 与 PC Web 共享）+ Rust / Tauri 轻量扩展原生工作区能力**，不采用 OS 原生 `window.popup_menu` 承载主界面菜单；系统托盘继续由 `desktop/src/tray.rs` 原生维护。
2. **单实例性能红线**：大列表（消息时间线、文件树、成员树、任务列表、DAG）禁止逐行挂载独立 `ContextMenuRoot` 实例，统一通过轻量 `@contextmenu` 委托至全局单实例宿主，保持 `MessageRow` `v-memo` 与懒加载性能零退化。
3. **单一动作真源（Single Source of Truth）**：与既有 `...` 下拉菜单共享纯函数动作构建器与只读/禁用守卫，避免菜单项漂移与重复维护。
4. **空白区治理与基本编辑权底线**：
   - Tauri 桌面壳 Release 态拦截空白/壳层区浏览器默认右键；
   - **严格放行**：自定义右键宿主、Monaco 编辑器（`.monaco-editor`）、可编辑输入区（`input`/`textarea`/`[contenteditable]`，含 `RoomComposer` TipTap）、存在非空文本选区的区域，以及 Debug 构建或 `Shift + 右键` 调试逃生口；
   - 普通 PC Web 浏览器访问时，仅在挂载了自定义右键菜单的节点上阻止默认行为，绝不劫持页面空白区原生右键。
5. **交互与跨端约束**：
   - 右键非当前项目、非当前频道或非当前文件 Tab 时**不自动切换当前视图**，仅对被右键项呈现 `.is-context-target` 轻高亮并作用于该目标；
   - 仅桌面指针端启用（`<= 720px` / 触屏 / Android 零介入，不干扰移动端长按选字与既有点击 `...`）；
   - 只读工作区继续严格坚守只读边界（零文件写盘、零 Git 写操作），本机原生打开能力沿用注册多根白名单 + `canonicalize` 防逃逸沙箱。
6. **独立交付纪律**：每个 Flow 均单独完成 **Plan → Implementation → Verification → 门禁全绿 → 独立 Commit**，任意 Flow 提交后主分支/工作区保持零回归可运行态。

## 2. 总体实施路线图（3 阶段 · 9 个独立 Flow）

```mermaid
flowchart TB
  subgraph S1["阶段一：基础设施、Rust 原生扩展与核心高频区"]
    F11["Flow 1.1: ctxmenu-foundation-and-shell-policy<br/>全局单实例右键底座 + 桌面空白区治理"]
    F12["Flow 1.2: ctxmenu-rust-workspace-reveal<br/>Rust/Tauri 文件级 Reveal 与子目录终端"]
    F13["Flow 1.3: ctxmenu-nav-projects-channels-members<br/>项目栏/总览、频道树与成员分组树右键"]
    F14["Flow 1.4: ctxmenu-workspace-file-workbench<br/>只读工作区文件台与标签栏右键"]
    F11 --> F13
    F12 --> F13
    F11 --> F14
    F12 --> F14
  end

  subgraph S2["阶段二：消息时间线、任务 DAG 与辅助协作区"]
    F21["Flow 2.1: ctxmenu-chat-timeline-and-search<br/>消息上下文分流与搜索结果右键"]
    F22["Flow 2.2: ctxmenu-tasks-and-dag<br/>任务列表与 DAG 节点/画布右键"]
    F23["Flow 2.3: ctxmenu-queue-and-activity-drawer<br/>投递队列、活动抽屉/Xterm 与输入区校验"]
    F11 --> F21
    F12 --> F21
    F11 --> F22
    F11 --> F23
  end

  subgraph S3["阶段三：设置卡片、灯箱、Monaco 快捷与终局验收"]
    F31["Flow 3.1: ctxmenu-settings-cards-and-lightbox<br/>设置实体卡片、图片灯箱与 Monaco 快捷动作"]
    F32["Flow 3.2: ctxmenu-e2e-verification-and-docs<br/>全栈回归、跨端核验、帮助文档与交付收口"]
    F14 --> F31
    F21 --> F31
    F13 --> F32
    F22 --> F32
    F23 --> F32
    F31 --> F32
  end
```

## 3. 分阶段独立任务总表（每项可独立验收与提交）

### 阶段一：基础设施、Rust 原生扩展与核心高频区（4 个独立任务）

| 序号 | Flow 标识与 Intent 文档 | 可并行关系 | 直接前置 | 核心交付与独立验收边界 |
| --- | --- | --- | --- | --- |
| **1.1** | [ctxmenu-foundation-and-shell-policy](../intent/20270101-ctxmenu-foundation-and-shell-policy.md) | 与 1.2 并行 | 无 | 全局单实例 `AppContextMenuHost` + `useContextMenu`（碰撞避让、子菜单、互斥关闭、键盘导航、目标高亮、移动端门控）+ Tauri 空白区默认右键守卫（放行输入/选区/Monaco/Debug/`Shift+右键`）与全量单测 |
| **1.2** | [ctxmenu-rust-workspace-reveal](../intent/20270101-ctxmenu-rust-workspace-reveal.md) | 与 1.1 并行 | 无 | Rust `shell_actions.rs` + `commands.rs` + 前端 `desktopBridge`/`desktopShellUx` 扩展 `open_workspace_in_explorer`（文件级 `explorer /select` & `open -R`）与 `open_workspace_in_terminal` 支持可选 `root_id + relative_path`，沿用多根沙箱与向后兼容 |
| **1.3** | [ctxmenu-nav-projects-channels-members](../intent/20270101-ctxmenu-nav-projects-channels-members.md) | 与 1.4 并行 | 1.1、1.2 | 抽取共享动作真源；顶栏项目 Tab & 总览行（补齐外部 IDE 打开）、左侧频道树（补齐导出 Markdown 与本机目录/终端/IDE 打开）、左侧成员与分组树（补齐复制会话 ID）右键全覆盖且不强切当前视图 |
| **1.4** | [ctxmenu-workspace-file-workbench](../intent/20270101-ctxmenu-workspace-file-workbench.md) | 与 1.3 并行 | 1.1、1.2 | 只读工作区顶部 Tab（关本页/其他/右侧/全部/刷新/切视图/复制路径/外部 IDE/资源管理器显示）、多根文件树与搜索结果、Git 变更列表、Markdown 预览右键，以及「引用路径到聊天框」协作闭环 |

### 阶段二：消息时间线、任务 DAG 与辅助协作区（3 个独立任务）

| 序号 | Flow 标识与 Intent 文档 | 可并行关系 | 直接前置 | 核心交付与独立验收边界 |
| --- | --- | --- | --- | --- |
| **2.1** | [ctxmenu-chat-timeline-and-search](../intent/20270101-ctxmenu-chat-timeline-and-search.md) | 与 2.2、2.3 并行 | 1.1、1.2 | 消息时间线按命中上下文分流（文本选区 / 代码块 / 文件或外链 / 图片 / 消息卡片），保持 `v-memo` 性能零退化；补齐消息搜索结果右键菜单 |
| **2.2** | [ctxmenu-tasks-and-dag](../intent/20270101-ctxmenu-tasks-and-dag.md) | 与 2.1、2.3 并行 | 1.1 | 任务列表行、DAG 节点与分组头右键（含 5 态子菜单、子任务、编辑、来源消息、复制 `T#`、删除）+ DAG 画布空白右键（新建/适应视图/重置布局/缩放）+ 右键与平移/拖拽隔离 |
| **2.3** | [ctxmenu-queue-and-activity-drawer](../intent/20270101-ctxmenu-queue-and-activity-drawer.md) | 与 2.1、2.2 并行 | 1.1 | 投递队列行右键（查看消息/移出队列）、成员活动抽屉右键（活动流 / 原始日志 / Xterm 终端复制与清空），并锁死输入框/TipTap 编辑区原生右键回归单测 |

### 阶段三：低频实体打磨、Monaco 协作快捷与终局验收（2 个独立任务）

| 序号 | Flow 标识与 Intent 文档 | 可并行关系 | 直接前置 | 核心交付与独立验收边界 |
| --- | --- | --- | --- | --- |
| **3.1** | [ctxmenu-settings-cards-and-lightbox](../intent/20270101-ctxmenu-settings-cards-and-lightbox.md) | 串行收口前 | 1.1、1.2、1.4、2.1 | 设置页设备/网关/授权卡片右键复用既有动作；图片灯箱右键（下载/缩放切换/原图）；Monaco 源码与 Diff 通过 `addAction` 注入「复制 `path:line`」「引用位置到聊天」「外部 IDE 打开当前行」 |
| **3.2** | [ctxmenu-e2e-verification-and-docs](../intent/20270101-ctxmenu-e2e-verification-and-docs.md) | 终局收口 | 1.1–3.1 全部 | 全仓 `make check` / `make test` / `pnpm run build` / `cargo test --workspace` 复验；桌面/Web/移动端跨端边界验收；同步 `help/` 使用手册与终局验证报告 `docs/verification/20270101-pc-context-menu.md` |

## 4. 交付与提交跟踪表

| 阶段 | Flow | 状态 | 提交哈希 | 备注 |
| --- | --- | --- | --- | --- |
| 阶段一 | `1.1` `ctxmenu-foundation-and-shell-policy` | 已完成 | `69ebd7cc` | 独立复验 PASS，Web 全量门禁与构建全绿 |
| 阶段一 | `1.2` `ctxmenu-rust-workspace-reveal` | 已完成 | `160ae5ac` | 独立验收 PASS，Rust/Tauri/Web 全绿 |
| 阶段一 | `1.3` `ctxmenu-nav-projects-channels-members` | 已完成 | `b400ff22` | 独立验收 PASS，Web 217 文件 1466 用例与构建全绿 |
| 阶段一 | `1.4` `ctxmenu-workspace-file-workbench` | 已完成 | `1383a052` | 独立复验 PASS，Web 217 文件 1469 用例与构建全绿 |
| 阶段二 | `2.1` `ctxmenu-chat-timeline-and-search` | 已完成 | `390d8ca8` | 独立验收 PASS，`MessageRow` 零改动，Web 221 文件 1484 用例全绿 |
| 阶段二 | `2.2` `ctxmenu-tasks-and-dag` | 已完成 | `389c013f` | 独立复验 PASS（同步根治 `contextMenu` `targetEl: null`），Web 224 文件 1493 用例全绿 |
| 阶段二 | `2.3` `ctxmenu-queue-and-activity-drawer` | 已完成 | `0cb1a85e` | 独立验收 PASS，活动抽屉防误关与输入区放行全绿，Web 226 文件 1504 用例全绿 |
| 阶段三 | `3.1` `ctxmenu-settings-cards-and-lightbox` | 已完成 | `e8cde46e` | 独立复验 PASS（同步修复灯箱暗色背景点击穿透与 `/\` 外链拦截），Web 226 文件 1504 用例全绿 |
| 阶段三 | `3.2` `ctxmenu-e2e-verification-and-docs` | 已完成 | 本次终局提交 | 跨模块巡检归零（同步修复 `RoomWorkbench` 紧凑桌面抽屉守卫）、10 份中英 `help/` 文档与全栈门禁全绿，终局报告见 `docs/verification/20270101-pc-context-menu.md` |
