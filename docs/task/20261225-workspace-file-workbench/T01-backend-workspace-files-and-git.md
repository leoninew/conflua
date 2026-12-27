# Task / 子任务 T01：backend-workspace-files-and-git

最后修改时间: 2026-12-26 20:58:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- **总意图与总计划**：
  - 意图：[20261225-workspace-file-workbench.md](../../intent/20261225-workspace-file-workbench.md)
  - 总计划：[20261225-workspace-file-workbench.md](../../plan/20261225-workspace-file-workbench.md)（修订 5 · 全量只读工作台）
  - 频道任务：`T2`（ID `0SMXZ32R006CR`，父任务 `T1` / `0SMXZ0Z4M05P7`）
- **交付目标与验收**：
  - 实现**项目级多根工作区（Room-scoped Multi-Root Workspace）全量只读**后端文件与 Git API：以聊天室主工作区 `room.workspace_path` 为默认根节点（`root_id="main"`），自动聚合当前聊天室所有不同 `working_path` 的活跃 Worktree 频道作为同级根节点（`root_id="channel:<channel_id>"`），提供根清单、文件树懒加载、跨根/单根路径快速检索、只读文本读取与只读 Git 变更/双侧 Diff 接口（**本期不提供任何文件写入接口**），覆盖验收 **`A01`、`A02`、`A06`、`A07`**。
- **可写范围与前置依赖**：
  - 前置依赖：无（可与 `T02`、`T03` 并行）。
  - 可写文件边界：
    - 新增 `src/conflua/application/workspace_files/`（DTO、多根解析模型 `WorkspaceRoot`、错误类型、路径沙箱策略 `path_policy.py`、服务与端口）
    - 新增 `src/conflua/infrastructure/workspace_files/`（本地文件树/跨根搜索/只读文件读取与只读 Git status/diff 执行器）
    - 新增 `src/conflua/interfaces/http/workspace_files/`（`/api/room/{room_id}/workspace/*` 只读路由与短事务根解析依赖装配）
    - 修改 `src/conflua/interfaces/http/routes.py`（注册路由）、`src/conflua/interfaces/http/middleware.py`（豁免 `/api/room/<id>/workspace/` 出长事务中间件）、`src/conflua/interfaces/http/exception_handlers.py`（如有新增工作区错误码映射）、`src/conflua/bootstrap/dependencies.py`（如有服务装配）
    - 新增 `tests/unit/application/workspace_files/`、`tests/unit/infrastructure/workspace_files/`、`tests/unit/interfaces/http/test_workspace_files.py`
  - 共享约束：严禁修改 `preferences`、`desktop/host/*` 与 `web/` 文件；严禁引入数据库迁移或 Schema 变更；严禁暴露写文件路由。
- **实施步骤与检查入口**：
  1. 实现多根解析与只读路径沙箱策略（`path_policy.py`）：
     - 仅允许解析当前 `room_id` 下已注册的 `root_id`（`"main"` 或隶属该房间的 `"channel:<channel_id>"`），未注册或跨房间 `root_id` 明确拒斥（`404`/`403`）；
     - 相对路径拒绝 NUL、绝对路径、`..`、符号链接/Windows Junction 逃逸与 `.git/` 内部元数据读取；定义文件读取大小上限（默认 `2 MiB`）与二进制检测规则。
  2. 实现 `GET /api/room/{room_id}/workspace/roots`、`/tree`、`/search`（支持 `root_id` 留空跨所有活跃根检索或指定单根检索）、`/file`（纯只读）。
  3. 实现只读 Git 变更查询 `GET /api/room/{room_id}/workspace/git/changes`（将相对 `HEAD` 的全部改动去重归并为统一 `files` 列表，不拆分 `staged`/`unstaged`，支持传 `root_id` 查单根或省略 `root_id` 按多根分组汇总返回）与双侧 Diff 查询 `GET /api/room/{room_id}/workspace/git/diff`（固定对比 `HEAD` 与当前工作区，同时返回 Monaco 双侧文本及轻量 `unifiedDiff`，非 Git 根优雅降级，子进程 `shell=False`、`CREATE_NO_WINDOW`、有界超时）。
  4. 接入 HTTP 路由并从 `RequestTransactionMiddleware` 豁免 `/api/room/<id>/workspace/`，仅在独立短 `scope.read()` 内查询聊天室主目录与频道列表生成注册根清单，立即释放 DB 连接后再执行磁盘/Git 操作。
  5. 补齐完整单元测试（含主仓 + 多 Worktree 根聚合、跨根路径搜索、跨房间 `root_id` 越权拒绝、symlink/junction 逃逸、`.git` 拒读、二进制/超限大文件保护、DB 事务释放断言）并运行：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check src tests`
     - `uv run --locked --no-sync ruff format --check src tests`
     - `uv run --locked --no-sync pytest tests/unit`

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`D:/SourceCodes/mywork/conflua-file-workbench`（分支 `conflua/file-workbench`，基线 `41de43a3`）
- 实际变更与偏差：
  - 新增 `src/conflua/application/workspace_files/`（`__init__.py`、`errors.py`、`models.py`、`dto.py`、`path_policy.py`、`ports.py`、`service.py`）：
    - 多根白名单聚合 `build_workspace_roots`（`main` 映射 `room.workspace_path`，按频道顺序去重追加活跃且路径不同的 `channel:<channel_id>`，`kind` 预留 `"extra"`）与 `resolve_workspace_root`（未注册/跨房间/已归档/去重合并 `root_id` 拒斥 `404 workspace_root_not_found`）。
    - 路径沙箱 `path_policy.py`：拒绝 NUL/控制字符、绝对路径、盘符前缀、UNC、`..` 穿越、`.git/`（大小写不敏感）内部元数据以及 `Path.resolve()` 后越界（含 symlink 与 Windows Junction）和符号链接指向 `.git`；定义 `2 MiB` 上限、NUL/UTF-8 二进制探测（含前缀截断时多字节 UTF-8 边界裁剪）、行尾与语言提示推断。
    - DTO 全部继承 `RoomModel`（camelCase 序列化），无 `staged`/`unstaged` 拆分，无 `scope` 参数，无任何写盘 DTO/接口。
  - 新增 `src/conflua/infrastructure/workspace_files/`（`__init__.py`、`local_files.py`、`local_git.py`）：
    - `LocalWorkspaceFileReader`：单层目录树懒加载（目录优先、大小写不敏感排序、`hidden` 与 `ignored` 标记）、跨根/单根路径检索（跳过 `.git`/`node_modules`/`.venv`/`target`/`dist` 等忽略目录与 symlink/reparse point，受 `limit`、`max_search_nodes` 与 `2s` 超时保护）、只读文本读取（`2 MiB` 超限或二进制/非 UTF-8 返回 `content=""` 与 `truncated`/`isBinary`）。
    - `LocalWorkspaceGitReader`：`shell=False`、`CREATE_NO_WINDOW`、`stdin=DEVNULL`、`GIT_OPTIONAL_LOCKS=0`、`GIT_TERMINAL_PROMPT=0`、有界超时 `5s`；`status --porcelain=v1 -z -uall` 与 `diff HEAD --numstat -z`（无 `HEAD` 空仓库退化为 `--cached` + 工作区合并）去重归并相对 `HEAD` 的扁平 `files[]`；`diff()` 固定对比 `HEAD`（重命名取 `old_path`）与工作区双侧文本并同步生成受控长度 `unifiedDiff`；非 Git 根优雅降级 `isGitRepo=false`。
  - 新增 `src/conflua/interfaces/http/workspace_files/`（`__init__.py`、`dependencies.py`、`routes.py`）：挂载 6 个纯 `GET` 只读路由至 `/api/room/{room_id}/workspace/{roots,tree,search,file,git/changes,git/diff}`，使用 `IndependentManagementScopeDependency` 在独立短 `scope.read()` 内加载并去重根清单、立即退出事务释放 DB 连接后再执行磁盘/Git 操作。
  - 修改 `src/conflua/interfaces/http/routes.py`（注册路由）、`src/conflua/interfaces/http/middleware.py`（新增 `is_workspace_files_path(path)` 豁免 `/api/room/<id>/workspace/`）、`src/conflua/interfaces/http/exception_handlers.py`（注册 `WorkspaceFilesError` 统一错误信封映射）。未修改 `bootstrap/dependencies.py`（服务通过路由依赖装配，最小侵入）、`preferences`、`desktop/host/*` 与 `web/`，零 DB 迁移。
  - 新增单元测试：
    - `tests/unit/application/workspace_files/test_workspace_files_policy.py`
    - `tests/unit/infrastructure/workspace_files/test_local_files_and_git.py`
    - `tests/unit/interfaces/http/test_workspace_files.py`（含 `RequestTransactionMiddleware` 豁免断言、DB `scope.read()` 先退出再执行 I/O 顺序断言、`PUT`/`POST`/`PATCH`/`DELETE` 返回 `405` 断言、跨房间 `root_id` 与 `.git` 拒读断言）
- 检查结果：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 538 source files`）
  - `uv run --locked --no-sync ruff check src tests`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check src tests`：通过（`541 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit`：1634 passed, 1 failed（本次新增的 40 个 T01 用例全部通过；唯一失败为无关既有测试 `tests/unit/packaging/test_desktop_build.py::test_sign_macos_app_bundle_inside_out_p12_dev_id_and_adhoc`，因当前 Windows 环境缺少 symlink 权限报 `OSError: [WinError 1314]`）
- 风险与阻塞：无（上述 `test_desktop_build.py` 为 Windows symlink 权限环境限制，与 T01 无关）
