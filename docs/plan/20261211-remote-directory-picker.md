# Plan / 计划：移动端及非本机桌面端项目目录浏览与选取能力

最后修改时间: 2026-12-11 08:38:00

## Review status / 审查状态

Accepted。用户在频道 `0SG83BQCW03MX` 消息 `seq:4` 采纳路径评估并授权按 SpecFlow + Lead 组织实施与验收。权威工作区基线为 `develop@68c2141`。

## Intent basis / 意图依据

- [意图](../intent/20261211-remote-directory-picker.md) A01–A06；频道 `0SG83BQCW03MX` 消息 `seq:1`、`seq:3`、`seq:4`。

## Technical decisions / 技术设计与决策

### 1. 冻结 HTTP 接口契约：`GET /api/filesystem/directories`

- **请求路径与参数**（所有参数走 Query String，避免触发 `gate/internal/proxy/proxy.go` `HasUnsafePath` 对 URL 路径中 `\`、`%2f`、`..` 的拦截，确保 Gate / LAN / `local_remote_proxy.py` 零改动透传）：
  - `path`: `str | None`（最大 1000 字符，拒绝 `\x00`，复用 `NulFreeText`）。省略或为空白时定位到 `Path.home()`。
  - `include_hidden`: `bool = False`。为 `False` 时过滤隐藏目录（名称以 `.` 开头；Windows 下额外检查 `stat_result.st_file_attributes` 的 `FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM`）。
  - `limit`: `int = 200`（范围 `1..500`）。限制单次返回目录数，防止超大目录拖慢移动端与远程隧道。
- **中间件配置**：将 `"/api/filesystem/directories"` 加入 `src/conflua/interfaces/http/middleware.py` 的 `RequestTransactionMiddleware` 跳过集合，不创建数据库事务。
- **成功响应（HTTP 200，`RoomModel` camelCase JSON）**：
  ```json
  {
    "currentPath": "D:/SourceCodes/mywork",
    "parentPath": "D:/SourceCodes",
    "homePath": "C:/Users/leon",
    "roots": [
      { "name": "C:", "path": "C:/" },
      { "name": "D:", "path": "D:/" }
    ],
    "entries": [
      {
        "name": "conflua",
        "path": "D:/SourceCodes/mywork/conflua",
        "hidden": false
      }
    ],
    "truncated": false,
    "fallbackFrom": null
  }
  ```
- **字段与语义约定**：
  - 所有返回路径均按 `normalize_workspace_path` 风格规范化为 POSIX 斜杠绝对路径（Windows 如 `D:/SourceCodes/mywork`、盘符根 `D:/`；POSIX 如 `/Users/alice`、根 `/`），直接满足前端 `RoomSetupDialog.vue` 校验与后端创建项目校验。
  - `parentPath`：当前目录为根目录（Windows 盘符根如 `D:/` 或 POSIX `/`）时返回 `null`；否则返回规范化父目录路径。
  - `homePath`：规范化的用户主目录路径。
  - `roots`：Windows 下通过 `os.listdrives()` 列出可用磁盘根（如 `{"name": "C:", "path": "C:/"}`）；POSIX 下返回 `[{"name": "/", "path": "/"}]`。
  - `entries`：仅包含子目录（跳过普通文件及不可达/断裂符号链接），按 `(name.casefold(), name)` 排序，最多返回 `limit` 条；实际目录数超过 `limit` 时 `truncated = true`。
  - `fallbackFrom`：当调用方显式传入 `path` 但目标不存在或不是目录时，回溯 `candidate.parents` 到最近存在的目录（或最终回退到 `Path.home()`），并在 `fallbackFrom` 返回清理后的原输入路径；命中原目录或未传 `path` 时为 `null`。
- **路径校验与错误码契约**（遵循 `{ code, error, requestId }` 统一 HTTP 错误契约）：
  - 路径含 `\x00` 或参数超限：HTTP `422`，`code: "validation_error"`（由现有中间件与校验处理器保证）。
  - Windows UNC 路径（以 `\\` 或 `//` 开头）：HTTP `422`，`code: "directory_path_unsupported"`（避免 SMB 网络探测阻塞超时）。
  - 目标目录存在但无读权限（`PermissionError`）：HTTP `403`，`code: "directory_permission_denied"`。
  - 其他无法读取目标目录的 `OSError`：HTTP `422`，`code: "directory_unreadable"`。

### 2. 后端分层与文件规划（T01）

- `src/conflua/application/dto/filesystem.py`：`DirectoryRoot`、`DirectoryEntry`、`DirectoryListing`（均继承 `RoomModel`）。
- `src/conflua/application/errors/filesystem.py`：`DirectoryAccessError`（携带 `code` 与 `status_code`，支持 `403` / `422` 统一映射）。
- `src/conflua/application/filesystem/service.py`：`DirectoryBrowseService`（及路径规范化、回溯解析、Windows 盘符与隐藏属性过滤、排序截断逻辑；`os.scandir` 在路由或服务层安全执行）。
- `src/conflua/interfaces/http/filesystem/__init__.py`、`routes.py`：FastAPI `APIRouter(prefix="/filesystem", tags=["filesystem"])`，暴露 `GET /directories`（通过 `def` 由 FastAPI 在线程池运行阻塞文件系统 I/O，不阻塞事件循环）。
- `src/conflua/interfaces/http/routes.py`：挂载 `filesystem_router`。
- `src/conflua/interfaces/http/exception_handlers.py`：注册 `DirectoryAccessError` 异常处理器。
- `src/conflua/interfaces/http/middleware.py`：`RequestTransactionMiddleware` 跳过 `"/api/filesystem/directories"`。
- `tests/unit/application/test_filesystem_service.py` 与 `tests/unit/interfaces/http/test_filesystem_routes.py`：覆盖正常枚举、隐藏过滤、排序、截断、不存在路径回溯、UNC 拒绝、权限不足 403、NUL 拒绝、Windows 盘符模拟及路由集成测试。

### 3. 前端架构与移动端交互设计（T02）

- **API 封装**（`web/src/services/filesystemApi.ts`）：
  - 导出类型 `DirectoryRoot`、`DirectoryEntry`、`DirectoryListing`、`FetchDirectoriesOptions`。
  - 导出 `fetchDirectories(options)`：调用 `api.get("/api/filesystem/directories", { params, signal })`，严格校验返回结构（不符合契约抛 `ApiClientError("...", "contract_mismatch")`）。
- **纯逻辑辅助模块**（`web/src/domains/room/directoryPicker.ts`）：
  - `parseDirectoryBreadcrumbs(currentPath: string)`: 将 `D:/SourceCodes/mywork` 拆分为 `[{ label: "D:", path: "D:/" }, { label: "SourceCodes", path: "D:/SourceCodes" }, { label: "mywork", path: "D:/SourceCodes/mywork" }]`；将 `/Users/alice/app` 拆分为 `[{ label: "/", path: "/" }, { label: "Users", path: "/Users" }, ...]`。
  - `deriveProjectNameFromPath(path: string)`: 提取末级目录名（根目录如 `D:/`、`/` 返回 `""`，并截断至 80 字符）。
  - `deriveQuickParentPaths(rooms, excludePaths)`: 从已有项目路径提取去重后的常用父目录列表（上限 4 个，过滤与 `homePath`/根盘符重复项）。
  - `normalizeDirectoryCompareKey(path: string)`: 用于比对某子目录是否已被现有项目占用（Windows 盘符路径大小写不敏感）。
- **目录选择器组件**（`web/src/domains/room/DirectoryPickerDialog.vue`）：
  - Props：`open: boolean`、`initialPath?: string`、`quickPaths?: readonly string[]`、`occupiedPaths?: readonly string[]`。
  - Emits：`close: []`、`select: [path: string]`。
  - **响应式承载**：监听 `(max-width: 720px)`，移动端使用 `AppSheet`（底部大屏抽屉，行高 `>= 44px`，适配安全区），宽屏使用 `AppDialog`（居中 560px 宽弹窗）。两者均内置 `useBackHandler`，打开后 Android 返回键自动先关闭选择器而不误关外层 `RoomSetupDialog`。
  - **核心交互**：
    - 快捷栏：主目录芯片 + 多盘符切换芯片（`roots.length > 1` 时）+ 已有项目常见父目录芯片。
    - 导航栏：返回上级按钮 + 横向可滚动面包屑 + 刷新按钮。
    - 筛选栏：当前目录子项过滤输入框 + 「隐藏目录」开关。
    - 状态反馈：`fallbackFrom` 轻提示条、`truncated` 截断提示、加载中（`AppLoading`）、加载失败含「重试」按钮、空列表提示、已关联项目目录徽标。
    - 列表区：点击目录行进入该目录（不直接关闭，防误选）。
    - 底部栏：显示当前将选中的完整路径 + 「取消」+ 「选择当前目录」主按钮。
  - **健壮性**：切路径/关弹窗/卸载时 `AbortController` 取消在途请求；订阅 `onRemoteInstanceChange` 并校验 `getRemoteSessionGeneration()`，远端实例切换时立即关闭并丢弃过时响应。
- **表单接入**（`web/src/domains/room/RoomSetupDialog.vue` 与 `RoomSwitcher.vue`）：
  - `RoomSetupDialog.vue` 中工作目录右侧「浏览」按钮在所有环境下始终显示（`.setup-path-row.has-action`）。
  - 点击「浏览」时：若 `canPickDirectory`（桌面连本机）为 `true`，继续执行 `roomPicker.browse()`；否则打开 `DirectoryPickerDialog`。
  - 任意路径选择来源确认回填时：更新 `workspacePath`、清除 `errors.workspacePath`；若处于新建项目模式（`!props.room`）且 `!name.value.trim()`，调用 `deriveProjectNameFromPath(selected)` 自动预填 `name`。
  - 从 `useRoomsStore()` 读取已有项目列表推导 `quickPaths` 与 `occupiedPaths`（编辑当前项目时排除自身 `props.room.id`）。
- **i18n 与测试**：
  - 同步补充 `web/src/i18n/zh-CN.ts`、`web/src/i18n/en.ts` 的目录选择器文案与错误码翻译（`errors.directory_permission_denied`、`errors.directory_path_unsupported`、`errors.directory_unreadable`）。
  - 新增前端单测：`web/tests/services/filesystemApi.test.ts`、`web/tests/domains/room/directoryPicker.test.ts`、`web/tests/domains/room/DirectoryPickerDialog.test.ts`、`web/tests/domains/room/RoomSetupDialog.test.ts`。

## Implementation steps / 实施步骤

1. **T01（后端宿主机只读目录浏览接口）**：按上述冻结契约实现后端 DTO、错误类、目录浏览服务、HTTP 路由、异常/中间件注册及单元测试。
2. **T02（前端内嵌目录选择器与表单接入）**：按冻结契约并行实现 `filesystemApi.ts`、`directoryPicker.ts`、`DirectoryPickerDialog.vue`、`RoomSetupDialog.vue` 集成、i18n 文案与前端单元测试。
3. **T03（合流审查、全量门禁与验证记录）**：主责核对 T01/T02 真实 diff，修复潜在集成问题，运行 `make check`、`make test`、Web 生产构建、后端接口联调验证与 `git diff --check`，并落盘验证文档。

## Tasks and coordination / 子任务与协调

- 方案修订、权威协调根与主责：修订 `r1`，权威协调根 `D:/SourceCodes/mywork/conflua`（频道 `0SG83BQCW03MX` 工作目录），主责为 `产品`（`0SG83E1QR02CH`）。
- 阶段授权：用户通过 `0SG83BQCW03MX` `seq:4` 采纳路径评估并授权 SpecFlow 记录与 Lead 协同推进至完成。
- 工作区现场避让清单（他人未提交改动，**严禁触碰**）：`web/src/domains/room/RoomPage.vue`、`web/src/domains/room/useComposerFocus.ts`、`web/tests/domains/room/useComposerFocus.test.ts`。
- 频道任务登记（频道 `0SG83BQCW03MX`）：根任务 `T1`（`0SG8561JC02PY`），子任务对应 `T2`（T01）、`T3`（T02）、`T4`（T03）。

| ID | 频道任务 | 任务文档 | 直接前置任务与版本要求 | 预期交付与验收归属 |
| --- | --- | --- | --- | --- |
| T01 | `T2`（`0SG8579A8014N`） | [T01 后端目录浏览接口](../task/20261211-remote-directory-picker/T01-backend-directory-browse-api.md) | 无 | `filesystem` DTO/Error/Service/Route、路由/异常/中间件注册及后端单测；对应 A01、A06 |
| T02 | `T3`（`0SG857A3R02KS`） | [T02 前端目录选择器接入](../task/20261211-remote-directory-picker/T02-frontend-directory-picker-ui.md) | 无（按总计划冻结 HTTP 契约并行） | `filesystemApi.ts`、`directoryPicker.ts`、`DirectoryPickerDialog.vue`、`RoomSetupDialog.vue` 集成、i18n 与前端单测；对应 A02–A06 |
| T03 | `T4`（`0SG8580CC02XZ`） | [T03 联调审查与全量验证](../task/20261211-remote-directory-picker/T03-integration-verification.md) | T01、T02 已验收交付 | 合流 diff 审查、`make check`、`make test`、前端构建、联调实测与验证记录；对应 A01–A06 |

| ID | 执行状态 | 执行者 | 分配编号 | 工作基线或交付位置 | 审查结论或阻塞 |
| --- | --- | --- | --- | --- | --- |
| T01 | accepted | 开发（`0SG83P2TW03FX`） | `A01-20261211-T01` | `develop@62c56cf` + 共享工作区 `src/`、`tests/` 变更（`seq:11`） | 已验收：主责核对真实 diff 与冻结契约一致，复跑 8 项单测通过，频道任务 `T2` 已置 `done` |
| T02 | accepted | 开发2（`0SG84ZX5C02RF`） | `A02-20261211-T02` | `develop@62c56cf` + 共享工作区 `web/` 变更（`seq:13`） | 已验收：主责核对真实 diff 与 T01 冻结契约完全一致，Vitest 104 文件 758 项通过，频道任务 `T3` 已置 `done` |
| T03 | accepted | 产品（`0SG83E1QR02CH`） | `A03-20261211-T03` | `develop@62c56cf` + T01/T02 合流工作区 | 已验收：补齐引号/`~` 展开微调，全量前后端检查、单测、生产构建与真实宿主机冒烟全绿，频道任务 `T4`/`T1` 已置 `done` |

- 集成顺序与责任：T01 仅写 `src/conflua/` 与 `tests/unit/`，T02 仅写 `web/`（且避开工作区已有未提交的 `RoomPage.vue` 与 `useComposerFocus*` 文件），写入完全隔离；主责同步派发 T01 与 T02，交付后审查真实 diff 并执行 T03 全量门禁与联调验证。
- 分配历史：
  - 2026-12-11 08:24（依据 `seq:4`）：创建频道根任务 `T1` 及子任务 `T2`–`T4`；并行派发 T01（`T2`，`A01-20261211-T01`）至 `开发`，派发 T02（`T3`，`A02-20261211-T02`）至 `开发2`。

## Checks and review / 检查与审查记录

- **计划阶段检查**：已核对 `RoomSetupDialog.vue`、`MobileRoomPicker.vue`、`RoomSwitcher.vue`、`desktopPathPicker.ts`、`desktop.py`、`AppDialog.vue`、`AppSheet.vue`、`mobileBack.ts`、`remoteContext.ts`、`gate/internal/proxy/proxy.go`、`local_remote_proxy.py`、`src/conflua/interfaces/http/routes.py`、`middleware.py`、`exception_handlers.py` 及 `20261203-webview-path-picker` 历史记录。
- **实施与合流终验（2026-12-11，主责 `产品` 在 `develop@62c56cf` + 合流工作区复验）**：详见 [验证报告](../verification/20261211-remote-directory-picker.md)
  - 后端：`mypy src tests`（400 files）、`mypy migrations`（8 files）、`ruff check .`、`ruff format --check .`（896 files）、`pytest tests/unit`（979 passed in 21.67s）全通过。
  - 前端：`vue-tsc --build`、`eslint .`、`prettier --check .`、`vitest run`（104 files / 758 passed）、`vite build --mode prod`（3138 modules, 17.46s）全通过。
  - 实测本机 Windows 宿主机 FastAPI HTTP 冒烟（7 类路径场景）与 `git diff --check` 全通过。
- **回滚安排**：纯增量后端只读接口与前端目录选择器组件，不涉及数据库迁移或 Gate 协议变更；如需回滚，撤销对应代码即可恢复原状。
