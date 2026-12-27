# Intent / 意图：workspace-file-workbench

最后修改时间: 2026-12-26 20:58:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **背景与痛点**：
  - Conflua 当前以“多 Agent 频道协作 + 任务编排 + 成员活动终端”为核心，但针对工作区内的代码与文档仍缺少一体化的查看与变更审阅能力：后端 `GET /api/filesystem/directories` 仅用于新建项目时浏览宿主机目录；桌面端 `shell_actions.py` 仅支持打开系统资源管理器与系统终端；前端缺少文件树、文档预览、Git 变更 Diff 与源码浏览入口。
  - 在多 Agent 协作高频场景下，用户最主要的诉求是**阅读文档（如 Markdown 意图/计划/设计说明）与审阅 Agent 产出的 Git 变更（Diff）**；频繁在 Conflua、外部 IDE 与多 Worktree 窗口间来回切换造成协作链路断裂，且在跨 PC 远程代理（LAN / Gate）场景下无法借助本机 IDE 查看远端开发机上的文档与改动。
  - 经多轮产品与原型收敛（频道 `0SMXQB39806WF` `seq:1`–`seq:34`），最终确立**「内置全量只读多根工作区（PC 端基于只读 Monaco / DiffEditor）+ 一键本机外部 IDE 深度联动」**方案：
    - **本期严格全量只读**（不引入任何文件编辑、保存或 Git 写操作，彻底消除写盘并发冲突与误改风险；所有实际改代码需求通过「在外部 IDE 打开」一键承接）；
    - **现网 1:1 融合 + 左面板「频道 / 文件」切换**：顶栏横向项目切页（`Conflua / Deskit / ...`）完全保持原样；左面板顶部提供 **`频道 | 文件 (N)`** 切换：
      - **`频道` 视图**：与现网三栏（左 `频道/成员` + 中 `聊天室 | 流程` + 右 `详情 | 队列`）100% 一致；
      - **`文件` 视图**：左侧标题栏右侧用单图标一键切换「目录 ↔ 变更」（移除 `+` 与下方胶囊条），自动聚合主工作区与活跃 Worktree 频道作为同级目录；右侧彻底隐藏 `聊天室`、`流程` 与 `详情 | 队列`，顶部 `50px` Tab 栏直接专供打开的文件、独立 Markdown 预览 Tab（移除分栏，同 VS Code）与 Monaco Diff Tab 使用；
    - **变更视图极简纯审阅**：移除「全部 / 已暂存 / 未暂存」筛选条与暂存子分组，按根目录扁平展示相对 `HEAD` 的全部改动文件与双侧 Diff。
- **目标**：
  1. **全宽多根文件树与 VS Code 式独立预览 Tab（只读）**：左面板切至 `文件` 后展示主工作区与各活跃 Worktree 频道目录（支持跨根搜索与跨根 Tab 同屏对照）；Markdown 文档默认以独立渲染预览 Tab（`预览 <filename>`）全宽居中阅读（无分栏），可一键「查看源码」在独立只读 Monaco Tab 浏览。
  2. **多根 Git 变更（Diff）一站只读审阅**：点击左栏标题栏切换图标进入「变更」视图，直接按根目录扁平列出相对 `HEAD` 的改动清单与行增删统计，PC 端使用全宽只读 **Monaco `DiffEditor`** Tab 展示并排/行内对比及差异跳转。
  3. **只读源码浏览（Monaco `readOnly: true`）**：支持语法高亮、代码折叠、`Ctrl/Cmd+F` 页内搜索、自由选中复制与行号跳转高亮，零写盘、零保存、零并发冲突弹窗。
  4. **聊天消息路径直达「文件」视图**：在「聊天室」中点击消息里引用的项目内文件路径（含行号），自动将左面板切至 `文件` 视图并锚定当前频道所属根在右侧纯文件 Tab 舞台打开定位；点回左栏 `频道` 即刻恢复原有聊天/流程位置。
  5. **本机外部 IDE 深度联动**：在桌面端补齐「在外部 IDE 打开」（支持自动探测或配置 VS Code / Cursor / Windsurf / 自定义命令），承接全部实际代码/文档修改诉求，支持针对主目录、Worktree 或指定文件行号一键唤起。
  6. **天然复用多 PC 远程只读架构（本期仅做 PC 桌面端）**：只读工作区与 Git 变更接口挂载于项目级 `/api/room/{room_id}/workspace/*`，自动经由 `/local/remote-proxy`、LAN 与 Gate 穿透生效；移动端（`<= 720px`）按 `seq:36` 拍板本期不做，保持现网 4 页签零回归。
- **核心约束**：
  - **严格只读**：后端不提供任何文件写盘或 Git 写操作路由；前端 Monaco 强制 `readOnly: true`。
  - **注册多根白名单沙箱**：严格限制所有读取与 Git 查询在当前聊天室数据库已注册的 `room.workspace_path` 及隶属该聊天室频道的 `working_path` 内，严禁未注册/跨房间 `root_id`、路径穿越、符号链接/目录联接逃逸及读取 `.git/` 内部元数据。
  - **事务边界隔离**：严禁在数据库连接事务内执行磁盘扫描或 `git` 子进程调用（沿用 `20261223-fs-tx-isolation-and-lan-reconcile` 红线）。
  - **离线按需懒加载**：Monaco 零外部 CDN、不打入聊天首屏主 chunk、兼容 Vite `base: "/static/"`；零数据库 Schema 变更与迁移。

## UI prototype / 界面原型（Ardot）

- **原型画布**：Ardot 文件 `架构`（`cocraft://localhost/file/752885863984881?node_id=0%3A1`，页面 `0:1`），已完成 **v7 全量只读 PC 桌面版** 5 块高保真画板与全量高分截图核验（移动端画板已按 `seq:36` 移除）：
  - `88:1`：`01 · 现网聊天室还原 · 左面板「频道 / 文件」切换与消息路径直达`（1440×900）
  - `89:1`：`02 · 文件视图（只读）· 左栏多根目录 + Markdown 独立预览 Tab`（1440×900）
  - `90:1`：`03A · 变更视图（只读）· 左侧多根变更列表 + 全屏 Monaco Diff（Light）`（1440×900）
  - `91:1`：`03B · 变更视图（只读）· 左侧多根变更列表 + 全屏 Monaco Diff（Dark）`（1440×900）
  - `92:1`：`04 · 源码只读 Tab、外部 IDE 设置与关键边界态`（1440×900）

## Scope / 范围

- **纳入本轮范围**：
  1. **后端项目级多根工作区全量只读 API（`src/conflua/`）**：
     - 6 个纯 `GET` 接口：`roots`、`tree`、`search`、`file`、`git/changes`（相对 `HEAD` 扁平去重列表）、`git/diff`（`HEAD` vs 工作区双侧内容 + `unifiedDiff`）；
     - 排除长事务中间件（`RequestTransactionMiddleware`），短只读事务解析注册根表后释放 DB 连接再执行有界超时的磁盘与 `git` 子进程操作；
     - 跨房间 `root_id` 拒斥、`.git/` 拒读、二进制/超限大文件保护与非 Git 根优雅降级。
  2. **后端外部 IDE 偏好与桌面本机唤起（`src/conflua/`）**：
     - 偏好设置扩展 `externalEditor` / `externalEditorCommand`；
     - 桌面端本地接口新增 `POST /local/desktop/workspace/editor`，复用 `X-Conflua-Desktop-Token` 与多根沙箱校验，支持按 `rootId` / `channelId` 打开主目录、Worktree 目录或指定文件及行/列号。
  3. **前端多根只读工作区、独立 Markdown 预览 Tab 与 Monaco Diff 核心（`web/`）**：
     - 引入 `monaco-editor` 并完成 Vite 离线按需懒加载与 worker 资源配置；
     - 新建 `web/src/domains/workspace/`：左面板多根侧栏（标题栏右侧「文件 / 变更」单图标切换 + 刷新，零胶囊、零 `+`、零暂存分组）与右侧纯净全屏只读舞台（顶部 `50px` 独占文件/预览/Diff Tab 栏、Markdown 独立预览 Tab、只读 Monaco 源码浏览、全宽 Monaco `DiffEditor`）。
  4. **前端左面板「频道 / 文件」切换整合、消息路径直达与外部 IDE 入口（`web/`）**：
     - 保持 `App.vue` 顶栏横向项目切页原样不动；在左面板顶部落地 **`频道 | 文件 (N)`** 切换，切至 `文件` 时右侧彻底隐藏 `聊天室`、`流程` 与 `详情 | 队列`；
     - 聊天消息中项目内相对路径（含 `:line` / `#L10-L20`）点击直接切至左面板 `文件` 视图并定位对应根与行号；
     - 接入桌面外部 IDE 桥接、设置页「常规」外部编辑器选项、Monaco 页内查找快捷键防冲突隔离与中英文 `i18n`。
  5. **单元测试、构建验证与工程文档收口**：覆盖后端、前端单测、全仓 `make check` / `make test` 及 Vite release 构建产物核验。
- **明确不纳入本轮范围**：
  - **本期不做移动端文件与变更视图**（按 `seq:36` 决定，仅做 PC 桌面端，移动端保持现网 4 页签 `频道 / 成员 / 聊天室 / 流程` 零回归）；
  - **本期不引入任何文件编辑、保存、脏状态、ETag 并发冲突或写盘接口**（按 `seq:34` 决定，文件与变更全部只读；修改动作统一由外部 IDE 承接）；
  - **不提供 Markdown 左右分栏预览功能**（按 `seq:26` 决定，预览作为独立 Tab 页）；
  - **不提供 Git 写操作以及变更视图中的「全部 / 已暂存 / 未暂存」筛选与暂存子分组**（按 `seq:28` 决定）；
  - **不在左侧文件栏提供手动添加任意外部目录 `+` 按钮**（按 `seq:30` 决定，零 DB Schema 变更）；
  - 不接入完整 LSP 语言服务器与断点调试器，不内嵌 `code-server` / Theia，不修改 `desktop/` Rust 壳与 `mobile/` Android 原生代码；
  - 未经用户明确授权不执行 `git commit` / `git push` 或远程发版。

## Acceptance criteria / 验收标准

- **A01（后端项目级多根文件只读沙箱与跨根检索）**：
  - `/api/room/{room_id}/workspace/roots` 返回以项目主工作区（`root_id="main"`）为首、去重聚合当前聊天室各独立 `working_path`（Worktree 频道 `root_id="channel:<id>"`）的多根清单；
  - `/api/room/{room_id}/workspace/tree`、`/search`（跨根或单根）、`/file`（仅 `GET` 只读）均严格校验 `root_id` 隶属当前聊天室且路径限定在对应根目录下；
  - 未注册/跨房间 `root_id`、路径穿越（`..`）、绝对路径、NUL 字节、符号链接/目录联接逃逸以及读取 `.git/` 内部均被明确拒绝（`400`/`403`/`404`/`422`）；不暴露任何文件写入端点；
  - 读取二进制文件或超限大文件（默认 `> 2 MiB`）返回结构化标记（`isBinary` / `truncated`）而不崩溃或乱码。
- **A02（后端只读多根 Git 变更与双侧 Diff 契约及事务隔离）**：
  - `/api/room/{room_id}/workspace/git/changes` 支持按单根或按多根分组返回 `isGitRepo`、`branch` 及相对 `HEAD` 的统一去重变更文件列表 `files`（含新增、修改、删除、重命名、未跟踪及增删行统计，不拆分暂存/未暂存维度）；非 Git 目录返回 `isGitRepo=false` 与空列表而非报错；
  - `/api/room/{room_id}/workspace/git/diff` 返回供 Monaco `DiffEditor` 直接消费的双侧文本（`HEAD` 原始版本 `originalContent` vs 当前工作区 `modifiedContent`、存在标记、`isBinary`、`truncated`）与轻量 `unifiedDiff`，正确覆盖新增未跟踪文件、删除文件、重命名文件与多 Worktree 仓库；
  - `RequestTransactionMiddleware` 跳过 `/api/room/{room_id}/workspace/*`，单测验证在磁盘扫描与 `git` 子进程执行时 DB 会话已释放，且 `git` 调用具备有界超时与无控制台窗口标记。
- **A03（Monaco 离线只读懒加载、纯文件 Tab 与 Markdown 独立预览 Tab 体验）**：
  - `web/` 引入 `monaco-editor` 并通过动态导入 + Vite 原生 `?worker` 打包进 `web/dist/assets/`（无外部 CDN 请求），聊天室首屏初始 bundle 不包含 Monaco 主体；
  - 桌面端左面板切至「文件」后，左侧标题栏右侧以单图标切换「目录 ↔ 变更」（无 `+`、无胶囊条、无暂存分组）；右侧彻底不显示 `聊天室`、`流程` 与 `详情 | 队列`，顶部 `50px` Tab 栏直接专供文件/预览/Diff Tab 使用，支持跨 Worktree 同名文件消歧；
  - Markdown 与 VS Code 一致采用独立预览 Tab（`预览 <filename>`）全宽阅读，不提供分栏模式；工具栏支持一键「查看源码」在独立只读 Monaco Tab 浏览（无保存按钮、无脏标记）；
  - Git 变更列表点击任意变更项以独立 Diff Tab 进入全宽只读 Monaco `DiffEditor`（支持并排/行内切换、上下处差异跳转、查看源文件）；
  - Monaco 主题实时跟随 Conflua 浅色/深色主题切换，编辑器聚焦时 `Ctrl/Cmd+F` 等查找快捷键不被 Conflua 全局快捷键误劫持。
- **A04（与现网零失真融合及消息文件路径直达）**：
  - 顶栏横向项目切页（`App.vue` / `RoomSwitcher`）与左面板 `频道` 视图下的现网三栏（左 `频道/成员`、中 `聊天室 | 流程`、右 `详情 | 队列`）零回归；
  - 聊天消息中的项目内相对文件路径（含 `:line`、`#L10`、`#L10-L20`）可点击直接切至左面板 `文件` 视图并自动锚定当前频道所属根定位目标文件与行号，同时不破坏既有外链、代码块复制与图片灯箱交互。
- **A05（本机外部 IDE 安全联动与偏好设置）**：
  - 桌面端本地接口 `POST /local/desktop/workspace/editor` 经 `X-Conflua-Desktop-Token` 与多根沙箱校验，支持按用户偏好（`auto` / `vscode` / `cursor` / `windsurf` / `custom`）与 `rootId` / `channelId` 打开主工作区、对应 Worktree 或指定文件及行/列号；
  - 前端在设置页「常规」提供外部编辑器配置，在多根文件工具栏、根节点菜单与本地频道菜单提供「在外部 IDE 打开」，且仅在本机桌面目标态可见（切至远程主机、普通浏览器或 Android 时自动隐藏）。
- **A06（多 PC 远程只读透明复用及移动端零回归）**：
  - 所有 `/api/room/{room_id}/workspace/*` 只读请求经现有 `apiClient` 拦截器在多 PC 远程目标态（`/local/remote-proxy`）、LAN 与 Gate 场景下无缝工作；
  - 移动端/窄屏（`<= 720px`）保持现网 4 页签（`频道 / 成员 / 聊天室 / 流程`）零回归，不展示桌面工作区切换入口且不加载 Monaco。
- **A07（质量门禁、构建与测试全绿）**：
  - 补齐覆盖多根只读沙箱、多 Worktree Git 变更、外部 IDE、只读 Monaco 封装、左面板切换整合与消息路径解析的单元测试；
  - 全仓 `make check`、`make test`、前端 `pnpm run build`（验证 `web/dist` 包含离线 Monaco worker 产物且首屏分包合理）与 `git diff --check` 全部通过。

## Workload and decomposition / 工作量与拆分

- 本变更横跨 **后端项目级多根只读文件/Git API**、**后端偏好与桌面外部 IDE 唤起**、**前端独立多根只读 Monaco 工作台领域模块** 以及 **前端左面板「频道/文件」切换与外部 IDE 联动**，并需独立审查与全仓门禁验收，模块边界清晰、适合拆分并行推进：
  - `T01`（频道任务 `T2`）：后端项目级多根工作区全量只读文件与 Git Diff API（无前置依赖）
  - `T02`（频道任务 `T3`）：后端外部 IDE 偏好与多根安全本机编辑器唤起接口（无前置依赖，与 `T01` 零文件重叠）
  - `T03`（频道任务 `T4`）：前端多根只读工作区左侧栏 + 右侧纯文件/独立 Markdown 预览/Diff Tab 舞台核心（独立 `web/src/domains/workspace/` 与 `workspaceFilesApi.ts`，按计划锁定契约与 `T01`/`T02` 并行）
  - `T04`（频道任务 `T5`）：前端左面板 `频道 | 文件` 一级切换、文件态隐藏聊天室/流程/详情直出只读文件 Tab 舞台、消息路径直达、外部 IDE 联动与 i18n 收口（依赖 `T01`、`T02`、`T03`）
  - `T05`（频道任务 `T6`）：独立 diff 审查、全仓门禁复验与验证报告收口（依赖 `T04`）

## Questions and decisions / 未决问题与决定

- **D01（产品路线，已确认）**：不将 Conflua 改为 VS Code 插件，也不内嵌完整 Web VS Code Server；采用「内置只读工作区文件/变更工作台 + 本机外部 IDE 一键联动」组合方案（`seq:5`）。
- **D02（渲染内核，已确认）**：PC 端源码与 Diff 浏览内核选用离线按需懒加载的 **Monaco Editor / DiffEditor**（`seq:5`）。
- **D03（Git 只读极简审阅边界，已确认）**：暂不做任何 Git 操作，变更视图移除「全部 / 已暂存 / 未暂存」筛选条与暂存分组，直接按根列出相对 `HEAD` 的全部改动文件（`seq:28`）。
- **D04（多根工作区 + 左面板切换 + 纯文件 Tab，已确认）**：顶栏横向项目切页不动，左面板顶部提供 **`频道 | 文件`** 切换；切至 `文件` 后右侧彻底不展示 `聊天室`、`流程` 与 `详情 | 队列`，顶部 Tab 栏专供打开的文件/预览/Diff 使用（`seq:20`、`seq:22`、`seq:24`、`seq:25`）。
- **D05（Markdown 独立预览 Tab、移除分栏，已确认）**：与 VS Code 一致，Markdown 预览作为独立 Tab 页展示，移除左右分栏模式（`seq:26`）。
- **D06（左侧文件栏极简操作区，已确认）**：移除标题栏添加目录 `+` 图标与下方「目录 / 变更」胶囊条，改为标题栏右侧单图标切换「目录 ↔ 变更」（`seq:30`）。
- **D07（本期全量只读，已确认）**：本期不引入编辑能力，文件内容与 Git 变更均为只读（无 `PUT /file`、无保存按钮、无 ETag 并发冲突弹窗），实际编辑全部一键交由外部 IDE 承接（`seq:34`）。
- **D08（本期不做移动端，已确认）**：按 `seq:36` 拍板，本期仅实现 PC 桌面端（`> 720px`）多根只读文件与变更工作台，移动端保持现网 4 页签不变且零回归。

## Risks and review / 风险与审查记录

- **风险与缓解措施**：
  1. **Monaco 打包体积与 worker 路径兼容**：Vite 构建基址为 `/static/` 且 Tauri 桌面端需全离线运行；计划通过 Vite 原生 `?worker` + 动态 `import()` 严格验证 `make web` 与 `pnpm run build` 产物，并在 `T05` 核验分包与静态加载。
  2. **多根聚合扫描与慢磁盘阻塞**：文件树采用按根单层懒加载，跨根搜索跳过 `.git`/`node_modules`/`.venv`/`dist`/`target` 等重型目录并限制每根与总结果条数及 2s 超时，且完全在 DB 事务外执行，避免拖死连接池。
  3. **多 Worktree 下的路径归属混淆**：Tab 与面包屑显式标注归属根标识（`主工作区` / `WT · <channel>`），跨根读取强制 `root_id` 白名单校验，杜绝越界访问。
  4. **外部 IDE 在 Windows/macOS 路径与命令差异**：对常见 IDE（VS Code / Cursor / Windsurf）采用参数列表无 `shell=True` 安全拉起，支持自定义可执行路径并在缺失时返回明确可诊断错误码。
- **用户确认与授权来源**：频道 `0SMXQB39806WF` `seq:1`、`seq:3`、`seq:5`、`seq:20`、`seq:22`、`seq:24`、`seq:25`、`seq:26`、`seq:28`、`seq:30`、`seq:32`–`seq:34`、`seq:36`（用户确认「本期不做移动端。新建工作区。按需拉起 AGY+helium 成员作为开发，拉起 AGY+neon 成员作为验收，本会话统筹协作，推进实现」）。状态已置为 `Accepted`，进入 Implementation。
