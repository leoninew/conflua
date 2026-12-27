# Plan / 计划：workspace-file-workbench

最后修改时间: 2026-12-26 20:58:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图：[20261225-workspace-file-workbench.md](../intent/20261225-workspace-file-workbench.md)（`Accepted`，验收 `A01`–`A07`；本期全量只读、仅做 PC 桌面端）。
- 工作区与基线：独立 Worktree `D:/SourceCodes/mywork/conflua-file-workbench`，分支 `conflua/file-workbench`，基于 `develop` `41de43a3`。

## Technical decisions / 技术设计与决策

### C01（后端项目级多根工作区全量只读文件与 Git 变更接口契约）
- **路由命名与远程代理复用**：新增独立只读 HTTP 路由模块 `src/conflua/interfaces/http/workspace_files/routes.py` 并挂载至 `api_router`（`/api`），采用**聊天室（项目）作用域 `/api/room/{room_id}/workspace/*`**，天然经由 `/local/remote-proxy/{target_id}/api/*`、LAN 与 Gate 穿透生效（**本期严格只读，不提供任何写盘接口**）：
  1. `GET /api/room/{room_id}/workspace/roots`
     - 返回 `{ roomId, roots: [{ rootId, kind: "main"|"worktree", label, branch, channelId, channelName, path, isGitRepo }] }`：
       - 根节点 1 始终为 `rootId="main"`（映射 `room.workspace_path`）；
       - 后续根节点按聊天室频道顺序去重追加所有与主目录不同的活跃 `working_path`（每个 Worktree 频道生成 `rootId="channel:<channel_id>"`，`kind="worktree"`）；共享主目录的普通频道不产生重复根节点；
       - DTO `kind` 预留 `"extra"` 枚举值，便于后续按需扩展。
  2. `GET /api/room/{room_id}/workspace/tree?root_id=main&path=&include_hidden=false&limit=500`
     - 返回 `{ rootId, rootPath, currentPath, entries: [{ name, path, kind: "dir"|"file", size, mtimeMs, hidden, ignored }], truncated }`；单层懒加载，目录优先按名称排序；默认标记 `.git` / `node_modules` / `.venv` / `target` / `dist` 等忽略目录（不在路径搜索中递归展开）。
  3. `GET /api/room/{room_id}/workspace/search?q=&root_id=&limit=100`
     - 传入 `root_id` 时限定单根检索，省略 `root_id` 时跨当前聊天室所有活跃根节点检索（跳过 `.git` 及重型依赖目录，单次遍历受最大节点数与 2s 总超时保护），返回 `{ query, matches: [{ rootId, rootLabel, path, name, directory }], truncated }`。
  4. `GET /api/room/{room_id}/workspace/file?root_id=main&path=`
     - 返回只读内容 `{ rootId, path, content, size, mtimeMs, isBinary, truncated, encoding, lineEnding, languageHint }`；超过读上限（默认 `2 MiB`）或检测含 NUL 字节/非文本时返回 `content=""` 与 `truncated=true` / `isBinary=true`。
  5. `GET /api/room/{room_id}/workspace/git/changes?root_id=`
     - 执行 `git -C <root_path> status --porcelain=v1 -z -uall` 与 `git diff HEAD --numstat`（无 `HEAD` 的空仓库退化统计索引/工作区），将暂存区与工作区改动去重归并为相对 `HEAD` 的统一 `files` 列表（不区分 `staged` / `unstaged`）；传入 `root_id` 时仅查该根，省略 `root_id` 时返回当前聊天室所有活跃根的分组聚合结果 `{ roomId, totalCount, roots: [{ rootId, rootLabel, kind, channelId, channelName, isGitRepo, branch, headSha, files: [{ path, oldPath, status, insertions, deletions }], truncated }] }`。非 Git 目录返回 `isGitRepo=false` 与空数组。
  6. `GET /api/room/{room_id}/workspace/git/diff?root_id=main&path=`
     - 面向 Monaco `DiffEditor` 直接返回相对 `HEAD` 的结构化双侧内容：`{ rootId, path, oldPath, status, languageHint, originalExists, modifiedExists, originalContent, modifiedContent, isBinary, truncated, unifiedDiff }`：左侧固定取 `HEAD`（初始仓库或未跟踪/新增文件则为空），右侧固定取当前工作区文件（已删除文件则为空）。`unifiedDiff` 同步提供受控长度的统一差异文本，如需在移动端或降级场景展示可直接复用。

### C02（多根白名单、只读沙箱安全校验与 DB 事务边界隔离）
- **路径沙箱（`src/conflua/application/workspace_files/path_policy.py`）**：
  - 先通过当前聊天室注册根清单白名单解析 `root_id`（仅接受 `"main"` 或隶属当前 `room_id` 的 `"channel:<channel_id>"`），绝不信任前端传入的任何绝对路径；
  - 相对路径统一规范为 POSIX 形态（允许空串代表根目录）；拒绝 `\x00`、绝对路径、盘符前缀、`..` 段以及任何 `Path.resolve()` 后不在目标 `root_path.resolve()` 子树内的符号链接或 Windows Junction；
  - 额外禁止读取 `.git/` 内部元数据文件（防止误暴露仓库配置或凭证）。
- **DB 事务零持有磁盘 I/O**：
  - 在 `src/conflua/interfaces/http/middleware.py` 的 `RequestTransactionMiddleware` 新增 `is_workspace_files_path(path)` 豁免匹配 `/api/room/<id>/workspace/` 的路径；
  - 路由层通过轻量依赖先在独立短 `scope.read()` 中查询聊天室 `workspace_path` 及频道 `(channel_id, name, working_path, status)` 构建注册根表并立即退出事务块，释放 SQLAlchemy 连接后，再调用 `WorkspaceFilesService` 执行磁盘或有界超时（默认 `5s`，`CREATE_NO_WINDOW`、`stdin=DEVNULL`）的 `git` 子进程操作。

### C03（本机外部 IDE 偏好与桌面桥接安全唤起）
- **偏好持久化**：在 `PreferencesSnapshot` / `PreferencesUpdate` / `FilePreferencesStore`（`src/conflua/application/dto/preferences.py`、`application/preferences/`、`infrastructure/preferences/`）扩展可选字段：
  - `externalEditor`: `"auto" | "vscode" | "cursor" | "windsurf" | "custom"`（默认 `"auto"`）；
  - `externalEditorCommand`: `str`（默认 `""`，仅在 `"custom"` 时使用自定义可执行路径，复用既有 NUL/空白校验）。
- **桌面本机唤起接口**：在 `src/conflua/bootstrap/desktop/host/shell_actions.py` 与 `desktop_api.py` 新增 `open_workspace_in_editor(room_id, channel_id=None, root_id=None, relative_path=None, line=None, column=None)` 及 `POST /local/desktop/workspace/editor`（受 `X-Conflua-Desktop-Token` 与 loopback 守卫保护）：
  - 多根解析：`root_id="main"`（或两者皆空）解析 `room.workspace_path`；`root_id="channel:<id>"` 或显式 `channel_id` 解析对应频道 `working_path`（校验隶属同一 `room_id`）；
  - `auto` 模式按顺序探测 `code` / `cursor` / `windsurf`（兼容 Windows `code.cmd`/`Code.exe` 与 macOS CLI/应用路径）；
  - 若提供 `relative_path`，复用与 `C02` 一致的相对路径沙箱校验确保不越界；对 VS Code 系列传 `["--goto", f"{target}:{line}:{column}"]`（或仅打开工作区目录），所有子进程严格 `shell=False` 防止命令注入；未找到可用编辑器时返回 `{ status: "unsupported", code: "editor_unavailable" }`。

### C04（Monaco Editor 离线按需懒加载与打包策略）
- 在 `web/package.json` 添加 `monaco-editor`（锁定版本），**禁止**从外部 CDN 加载脚本或 worker。
- 在 `web/src/domains/workspace/monacoLoader.ts` 集中封装动态导入（`await import("monaco-editor/...")`）与 `self.MonacoEnvironment.getWorker`（使用 Vite 原生 `?worker` 导入 `editor.worker`、`json.worker`、`css.worker`、`html.worker`、`ts.worker`），确保：
  - 聊天室默认加载不引入 Monaco chunk；
  - 生产构建 `base: "/static/"` 下 worker URL 由 Vite 正确改写至 `/static/assets/*`，兼容 `make web` 与 `make desktop-build`；
  - 同步注册协调的自定义深浅色主题 `conflua-light` / `conflua-dark`，监听 `document.documentElement.dataset.theme` 实时切换。

### C05（前端左面板「频道 / 文件」切换与右侧纯文件 Tab 舞台架构）
- **独立领域目录 `web/src/domains/workspace/`**：
  - `WorkspaceMultiRootSidebar.vue`：当左侧面板切换至 **`文件`** 视图时渲染于 `RoomWorkbench` 左侧 `#sidebar` 槽位（`268px`，与频道栏同宽，底部原样保留 `DesktopPeerSwitcher` / `RemoteInstanceButton` 与收起按钮）；左侧标题栏右侧不再放置「添加目录 `+`」按钮，也不在下方额外堆叠「目录 / 变更」胶囊条，而是直接在标题栏右侧提供 **「文件 / 变更」切换图标按钮** + **「刷新」图标按钮**：
    - **目录模式（默认）**：标题栏下方直接展示跨根路径搜索框（`Ctrl+P`）与类 VS Code Multi-Root Explorer 树（主工作区为根 1，活跃 Worktree 频道追加为同级根节点，自动展开/高亮当前所在频道对应的根）；
    - **变更模式（切换图标高亮激活）**：标题栏下方直接按根节点扁平列出相对 `HEAD` 的全部改动文件与增删统计（零胶囊占位、不展示暂存筛选与分组，保留非 Git 根降级提示）。
  - `WorkspaceEditorStage.vue`：当左侧面板处于 **`文件`** 视图时独享右侧全部视口（**不再展示 `聊天室`、`流程` 以及右侧 `详情 | 队列` 面板**，1440px 视口下整整 `1117px` 宽且垂直直顶对齐；**本期全量只读，不含任何保存按钮、脏状态或写冲突弹窗**）：
    - **顶部 `50px` Tab 栏直接专供打开的文件、Markdown 预览与 Diff Tab 使用**（与左侧 `频道 | 文件` 标题栏水平对齐，沿用 Conflua 统一 `2px` 蓝色下划线激活样式），按 `(rootId, path, viewKind: "preview"|"source"|"diff")` 唯一标识，跨根打开同名文件时自动附带轻量根标识胶囊（如 `file-wb`、`主工作区`）；次级 `42px` 面包屑工具栏左侧展示归属根与路径、右侧承接当前 Tab 只读动作（如「查看源码」/「打开预览」/「刷新」/「在 VS Code 打开」或 Diff 的 `并排 | 行内` / 差异跳转 /「查看源文件」）；
    - **Markdown 独立预览 Tab（`WorkspaceMarkdownView.vue`，移除分栏模式）**：与 VS Code 保持一致，彻底不提供左右分栏；`.md` / `.mdx` 默认以独立渲染预览 Tab（`预览 <filename>`，复用 `markdown-it` + `codeHighlight.ts`）全宽居中阅读；点击工具栏「查看源码」在独立只读源码 Tab（`<filename>`）以懒加载只读 Monaco 浏览，源码 Tab 工具栏亦可一键「打开预览」或「在 VS Code 打开」；
    - **Git 变更审阅（`WorkspaceDiffView.vue`）**：PC 端（`> 720px`）使用懒加载只读 Monaco `DiffEditor`（提供并排/行内切换、下一处/上一处改动导航、「查看源文件」与「在 VS Code 打开」）；
    - **只读源码浏览（`WorkspaceMonacoEditor.vue`）**：PC 端以 `readOnly: true`（`domReadOnly: false`）配置 Monaco，支持语法高亮、代码折叠、`Ctrl/Cmd+F` 页内搜索、选中复制与消息行号跳转高亮，彻底去掉保存与冲突逻辑。
- **与现网 Conflua 壳层 1:1 融合（`T04`）**：
  - **顶栏 `App.vue` 与横向项目切页 `RoomSwitcher.vue` 保持完全原样，零侵入改动**；
  - 在左侧面板（`RoomPage.vue` `#sidebar` 顶部 `50px` 标题栏）提供 **`频道 | 文件 (N)`** 一级切换（左栏折叠为 `40px` 窄轨时，在窄轨提供快速图标及全局快捷键 `Alt+1`/`Alt+2` 切换）；
  - 处于 **`频道`** 视图时：左侧展示 `频道 + 成员`，中间展示原样 **`聊天室 | 流程`**，右侧展示原样 **`详情 | 队列`**（100% 保持现网布局）；
  - 切换至 **`文件`** 视图时：左侧切换为 `WorkspaceMultiRootSidebar`，右侧直接替换为全宽全高 `WorkspaceEditorStage`（顶部 Tab 栏专供打开的文件/预览/Diff 使用，彻底隐藏 `聊天室`、`流程` 与 `详情 | 队列`）；点回左栏 **`频道`** 瞬间恢复原有聊天/流程状态；
  - 移动窄屏（`<= 720px`）按 `seq:36` 本期不做：保持现网 4 页签（`频道 / 成员 / 聊天室 / 流程`）不变，不展示桌面工作区切换入口且不加载 Monaco；
  - `keyboardShortcuts.ts` 增加编辑容器豁免检查（焦点位于 `.monaco-editor` 内时放行 Monaco 原生 `Ctrl/Cmd+F` 等查找/复制快捷键，不触发全局搜索弹窗劫持）。

### C06（消息文件路径识别与直达策略）
- 在 `web/src/domains/room/messageMarkdown.ts` 与 `MessageTimeline.vue`（及任务详情 Markdown）增强路径识别：
  - 仅针对符合项目内相对路径形态的行内代码或本地相对链接（例如 `docs/plan/xxx.md`、`src/conflua/interfaces/http/middleware.py:30`、`web/src/App.vue#L10-L20`，排除 `http(s)://`、`mailto:`、含 `..` 路径与纯命令片段）附加可点击语义属性 `data-workspace-file-path` / `data-workspace-file-line`；
  - 在「聊天室」中点击路径后，自动将左面板切换至 **`文件`** 视图并锚定当前频道所属根（Worktree 频道映射到 `channel:<id>`，普通频道映射到 `main`），在右侧纯净文件 Tab 舞台全屏打开对应文件（Markdown 默认预览，源码或带行号定位高亮目标行）；点击左栏 **`频道`** 瞬间回到原聊天滚动位置；若文件不存在则 Toast 友好提示，不影响既有消息选择、外链、图片灯箱与代码块复制。

### C07（风险回退策略）
- 本轮零数据库迁移、零持久化表结构改动；所有新接口与新 UI 领域模块均呈增量挂载，必要时可按子任务或整批 Git 回退而不影响既有聊天、任务、终端与多端同步功能。

## Implementation steps / 实施步骤

1. **阶段 1（并行零冲突实施：`T01`、`T02`、`T03`）**：
   - **`T01`**：实现后端项目级多根 `workspace_files` 应用层/设施层/HTTP 路由（`/api/room/{room_id}/workspace/*`）、`middleware.py` 事务豁免与 `routes.py` 注册，补齐后端单元测试。
   - **`T02`**：实现后端 `preferences` 外部编辑器字段、`shell_actions.py` / `desktop_api.py` 多根外部 IDE 安全唤起接口及单元测试。
   - **`T03`**：在 `web/` 引入 `monaco-editor` 并配置 Vite 离线按需懒加载与 worker，实现 `workspaceFilesApi.ts` 与独立领域模块 `web/src/domains/workspace/`（`WorkspaceMultiRootSidebar`、`WorkspaceEditorStage`、Markdown 预览、Monaco 编辑器与 DiffEditor、移动端多根轻量降级）及组件单元测试。
2. **阶段 2（集成收口：`T04`，依赖 `T01`、`T02`、`T03`）**：
   - 在 `useRoomPanel.ts` / `RoomPage.vue` / `RoomWorkbench.vue` 落地左面板 `频道 | 文件` 切换（切至文件时右侧直接渲染纯文件 Tab 舞台，彻底隐藏 `聊天室`、`流程` 与 `详情 | 队列`，零改动顶栏 `App.vue`）；
   - 实现消息文件路径解析直达左面板「文件」视图、前端外部 IDE 桌面桥接与设置页配置、Monaco 聚焦快捷键隔离与中英文 `i18n`，补齐集成单元测试。
3. **阶段 3（独立验收：`T05`，依赖 `T04`）**：
   - 对照 `A01`–`A08` 独立审查全部 diff，运行全仓 `make check`、`make test`、前端 release 构建产物核验与 `git diff --check`，产出 `docs/verification/20261225-workspace-file-workbench.md`。

## Tasks and dependencies / 任务拆解与依赖

- 方案修订与授权依据：修订 6（`Accepted`，按 `seq:36` 确定本期仅做 PC 桌面端、全量只读，在独立 Worktree `D:/SourceCodes/mywork/conflua-file-workbench` / 分支 `conflua/file-workbench` 实施）；频道父任务 `T1`（`0SMXZ0Z4M05P7`，主责 `产品`）。

| ID | 频道任务 | 任务文档 | 直接前置依赖 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`0SMXZ32R006CR`，`后端开发`） | [T01-backend-workspace-files-and-git.md](../task/20261225-workspace-file-workbench/T01-backend-workspace-files-and-git.md) | 无 | 后端项目级多根工作区全量只读 API（根清单、文件树、跨根搜索、文件读取、相对 `HEAD` 变更列表与双侧 Diff）、DB 事务隔离及单测；`A01`、`A02`、`A06`、`A07` |
| T02 | `T3`（`0SMXZ35RR07F2`，`桌面联动开发`） | [T02-external-ide-integration.md](../task/20261225-workspace-file-workbench/T02-external-ide-integration.md) | 无 | 后端外部编辑器偏好、支持 `rootId`/`channelId` 的 `POST /local/desktop/workspace/editor` 安全唤起及单测；`A05`、`A07` |
| T03 | `T4`（`0SMXZ38S4052C`，`前端开发`） | [T03-frontend-monaco-and-workbench-core.md](../task/20261225-workspace-file-workbench/T03-frontend-monaco-and-workbench-core.md) | 无 | Monaco 离线只读懒加载、Vite worker 配置、`workspaceFilesApi.ts`、`web/src/domains/workspace/` 多根侧栏/右侧纯文件与独立预览/Diff Tab 舞台及单测；`A03`、`A06`、`A07` |
| T04 | `T5`（`0SMXZ516C063D`，`前端开发`） | [T04-frontend-room-integration-and-ide-links.md](../task/20261225-workspace-file-workbench/T04-frontend-room-integration-and-ide-links.md) | `T2`、`T3`、`T4` | 左面板 `频道 / 文件` 一级切换、切至文件隐藏聊天室/流程/详情直出只读文件 Tab 舞台、消息路径直达、桌面外部 IDE 桥接与设置页、快捷键隔离、中英 i18n、移动端零回归及集成单测；`A03`、`A04`、`A05`、`A06`、`A07` |
| T05 | `T6`（`0SMXZ6D2805AS`，`验收审查`） | [T05-verification-and-review.md](../task/20261225-workspace-file-workbench/T05-verification-and-review.md) | `T5` | 独立 diff 审查、全仓 `make check`/`make test`、Vite release 产物与 worker 核验、验证报告；`A01`–`A07` |

- 集成顺序与责任：`T01`、`T02`、`T03` 可写文件零重叠，可并行执行；三者全部完成且通过各自定向检查后，启动 `T04` 做 `RoomWorkbench` 单侧栏整合、外部 IDE 桥接与 `i18n` 统一收口；最后由 `T05` 完成独立 diff 审查、全仓质量门禁复验与验证文档收口。

## Checks and review / 检查与审查记录

- 计划检查入口：
  - 后端：`uv run --locked --no-sync mypy src tests`、`uv run --locked --no-sync ruff check .`、`uv run --locked --no-sync ruff format --check .`、`uv run --locked --no-sync pytest tests/unit`
  - 前端（`web/`）：`corepack pnpm run typecheck`、`corepack pnpm run lint`、`corepack pnpm run format`、`corepack pnpm run test`、`corepack pnpm run build`
  - 全仓：`make check`、`make test`、`git diff --check`
- 审查状态：`Accepted`（`seq:36` 用户授权进入 Implementation，在 `D:/SourceCodes/mywork/conflua-file-workbench` / `conflua/file-workbench` 推进）。
