# Task / 子任务 T01：backend-directory-browse-api

最后修改时间: 2026-12-11 08:30:00

## Review status / 审查状态

Accepted（随总计划 `r1` 同步接受，授权来源：频道 `0SG83BQCW03MX` `seq:4`）。

## Parent and scope / 父任务与范围

- **总意图与权威总计划**：
  - 总意图：`docs/intent/20261211-remote-directory-picker.md`
  - 总计划：`docs/plan/20261211-remote-directory-picker.md`（方案修订 `r1`，任务 ID `T01`，频道任务 `T2` / `0SG8579A8014N`）
- **交付与验收**：
  - 实现宿主机只读目录枚举接口 `GET /api/filesystem/directories` 及其 DTO、异常类、服务逻辑、路由/中间件/异常注册与单元测试；对应意图验收标准 **A01、A06**。
- **工作范围与直接依赖**：
  - 直接前置依赖：无。
  - **可写范围（仅限后端 Python 与测试）**：
    - 新增：`src/conflua/application/dto/filesystem.py`
    - 新增：`src/conflua/application/errors/filesystem.py`
    - 新增：`src/conflua/application/filesystem/__init__.py`、`src/conflua/application/filesystem/service.py`
    - 新增：`src/conflua/interfaces/http/filesystem/__init__.py`、`src/conflua/interfaces/http/filesystem/routes.py`
    - 修改：`src/conflua/interfaces/http/routes.py`、`src/conflua/interfaces/http/exception_handlers.py`、`src/conflua/interfaces/http/middleware.py`
    - 新增测试：`tests/unit/application/test_filesystem_service.py`、`tests/unit/interfaces/http/test_filesystem_routes.py`
    - 仅更新本任务文档的「接收记录」与「进展与交付」章节。
  - **禁止修改**：`web/` 下所有文件、`gate/`、`mobile/`、`src/conflua/bootstrap/desktop.py` 及他人未提交文件。
- **技术方案与检查**：
  - 严格遵守总计划冻结的 `GET /api/filesystem/directories` 请求参数（`path`、`include_hidden`、`limit`）、响应 JSON 字段（`currentPath`、`parentPath`、`homePath`、`roots`、`entries`、`truncated`、`fallbackFrom`）与错误码契约（`directory_path_unsupported` 422、`directory_permission_denied` 403、`directory_unreadable` 422、`validation_error` 422）。
  - 路径规范化风格与 `normalize_workspace_path` 一致（POSIX 斜杠，Windows 盘符根 `D:/`，POSIX 根 `/`）。
  - Windows 盘符枚举使用 `os.listdrives()`（并规范为 `{ name: "C:", path: "C:/" }`）；隐藏目录过滤覆盖 `.` 开头及 Windows `FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM`；损坏符号链接或单个子项 `OSError` 安全跳过不致整次请求失败。
  - `RequestTransactionMiddleware` 跳过 `"/api/filesystem/directories"`。
  - 完成后必跑检查：
    - `uv run --locked --no-sync mypy src tests`
    - `uv run --locked --no-sync ruff check src tests`
    - `uv run --locked --no-sync ruff format --check src tests`
    - `uv run --locked --no-sync pytest tests/unit/application/test_filesystem_service.py tests/unit/interfaces/http/test_filesystem_routes.py`

## Handoff and reception / 交接与接收

- **分配与授权**：频道 `0SG83BQCW03MX` 任务 `T2`（`0SG8579A8014N`），分配编号 `A01-20261211-T01`，执行者 `开发`（`0SG83P2TW03FX`），授权依据 `seq:4`。
- **工作区、基线和前置版本**：`D:/SourceCodes/mywork/conflua`，基线 `develop@68c2141`（工作区 `web/` 含无关未提交改动，T01 勿触碰），无前置产物依赖。
- **回报位置与渠道**：先在本文件「接收记录」与「进展与交付」记录，再在频道 `0SG83BQCW03MX` 通过 `message_publish` 定向 `@产品`（`0SG83E1QR02CH`）汇报，并维护本人名下频道任务 `T2` 状态（开工设 `in_progress`，遇阻设 `blocked`）。
- **接收记录**：2026-12-11 08:26 由 `开发`（`0SG83P2TW03FX`）接收，分配编号 `A01-20261211-T01`，对应频道任务 `T2`（`0SG8579A8014N`）已置为 `in_progress`；已核对工作区 `D:/SourceCodes/mywork/conflua`、冻结接口契约与可写范围（仅限 `src/conflua/`、`tests/unit/` 及本任务文档），避让 `web/` 未提交文件，无阻塞开始实施。

## Progress and submission / 进展与交付

- **进展与阻塞**：已完成 T01 全部实现与必跑检查，无阻塞；待主责 `@产品`（`0SG83E1QR02CH`）审查验收（当前频道任务 `T2` 保持 `in_progress` 待验收）。
- **交付**：
  - 新增 `src/conflua/application/dto/filesystem.py`：定义 `DirectoryRoot`、`DirectoryEntry`、`DirectoryListing`（均继承 `RoomModel`，camelCase 序列化）。
  - 新增 `src/conflua/application/errors/filesystem.py`：定义 `DirectoryAccessError`（携带 `code` 与 `status_code`）。
  - 新增 `src/conflua/application/filesystem/__init__.py`、`src/conflua/application/filesystem/service.py`：实现 `DirectoryBrowseService`，支持默认/空白路径定位 `Path.home()`、POSIX 斜杠路径规范化、Windows 盘符根（`os.listdrives()`）与 POSIX `/` 根、仅列子目录、跳过损坏符号链接及单项 `OSError`、`.` 开头及 Windows `FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM` 隐藏过滤、`(name.casefold(), name)` 排序、`limit` 截断（`1..500`）与 `truncated` 标记、不存在/非目录/相对路径向上回溯父目录或主目录并填 `fallbackFrom`、拒绝 `\x00` 与 UNC 路径（422 `directory_path_unsupported`）、权限不足（403 `directory_permission_denied`）与其他不可读 `OSError`（422 `directory_unreadable`）。
  - 新增 `src/conflua/interfaces/http/filesystem/__init__.py`、`src/conflua/interfaces/http/filesystem/routes.py`：暴露同步 `GET /api/filesystem/directories`（Query 参数 `path`、`include_hidden`、`limit`）。
  - 修改 `src/conflua/interfaces/http/routes.py`、`src/conflua/interfaces/http/exception_handlers.py`、`src/conflua/interfaces/http/middleware.py`：挂载 `filesystem_router`、注册 `DirectoryAccessError` 异常处理、将 `"/api/filesystem/directories"` 加入 `RequestTransactionMiddleware` 跳过集合。
  - 新增单元测试 `tests/unit/application/test_filesystem_service.py`、`tests/unit/interfaces/http/test_filesystem_routes.py`。
- **版本和证据**：
  - 工作区：`D:/SourceCodes/mywork/conflua`（当前 `HEAD` `62c56cf`，相对 `62c56cf` 的未提交改动仅限 T01 可写范围 `src/conflua/`、`tests/unit/` 与本任务文档；未触碰 `web/`、`gate/`、`mobile/` 与 `desktop.py`）。
  - `git diff --check` 通过。
- **检查和验收**：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 400 source files`）。
  - `uv run --locked --no-sync ruff check src tests`：通过（`All checks passed!`）。
  - `uv run --locked --no-sync ruff format --check src tests`：通过（`403 files already formatted`）。
  - `uv run --locked --no-sync pytest tests/unit/application/test_filesystem_service.py tests/unit/interfaces/http/test_filesystem_routes.py`：通过（`8 passed in 2.16s`）。
- **风险与未完成项**：
  - 本次已执行 T01 指定单测与静态检查，全量 `make check` / `make test` 与前后端联调留待 T03（`T4`）统一收口；`web/` 中无本次无关未提交文件（已有移动端 composer 聚焦改动已在上一轮随用户指令提交至 `62c56cf`）。
