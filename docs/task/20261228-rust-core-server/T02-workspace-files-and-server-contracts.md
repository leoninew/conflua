# Task / 子任务 T02：workspace-files-and-server-contracts

最后修改时间: 2026-12-28 11:24:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-core-server.md](../../intent/20261228-rust-core-server.md)、[20261228-rust-core-server.md](../../plan/20261228-rust-core-server.md)（修订 1）。
- 交付目标与验收：100% 复刻只读文件工作台 `crates/conflua-workspace`（路径安全、本地文件浏览、Git 状态/diff/worktree 发现），并编写核心服务端黑盒契约测试 `tests/contract/test_core_server_parity.py`（先在现有 Python 服务端全绿，并支持环境变量无缝切换至 Rust `conflua-server`），满足 `A02`、`A04`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `crates/conflua-workspace/**`
  - `tests/contract/test_core_server_parity.py`（及如需扩展 `tests/contract/conftest.py` 以支持 `CONFLUA_CONTRACT_SERVER_CMD` 切换被测 HTTP 服务端）
  - 本任务文档。
  - **严禁触碰**：`Cargo.toml`、`Cargo.lock`、`crates/conflua-{domain,storage,desktop-host,http,server,cli}/**`、`src/conflua/**`、`web/**`、`desktop/**`。
- 实施步骤与检查入口：
  1. 逐文件对照 `src/conflua/application/workspace_files/**`（903 行）与 `infrastructure/workspace_files/{local_files,local_git}.py`（1,079 行），在 `crates/conflua-workspace` 中 100% 复刻：
     - `path_policy.rs`：工作区根边界校验、相对路径归一化、符号链接逃逸拦截、忽略目录/敏感文件规则；
     - `local_files.rs`：目录树列出、只读文件内容读取、二进制/大文件检测与截断、图片/静态文件元数据；
     - `local_git.rs`：Git 仓库检测、分支/worktree 列表、变更文件 status、单文件 diff 查询（全部只读、超时保护、无 shell 注入）；
     - 完整单元测试（含符号链接逃逸拦截、相对 `..` 穿越拦截、真实临时 Git 仓库 status/diff/worktree 实测）。
  2. 编写 `tests/contract/test_core_server_parity.py`（支持通过 `CONFLUA_CONTRACT_SERVER_CMD` 指向 Python 或 Rust 服务端）：
     - 覆盖健康检查、房间/频道/成员/分组完整 CRUD 与错误码（400/404/409/422 + `requestId`）、消息发布/引用/分页/高级检索（keyword + member_id）、任务 DAG 创建/依赖环拒绝/状态流转、SSE 事件流连通、本地图片上传与读取、偏好与 UI 排序读写、`workspace_files` 目录/文件/Git/越界拦截。
  3. 必跑检查：
     - `cargo fmt --all --check`
     - `cargo clippy -p conflua-workspace --all-targets -- -D warnings`
     - `cargo test -p conflua-workspace --locked`
     - `uv run --locked --no-sync pytest tests/contract/test_core_server_parity.py -v`（针对默认 Python 服务端 100% 全绿！）
     - `uv run --locked --no-sync ruff check tests/contract && ruff format --check tests/contract && mypy tests/contract`
     - `git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `2bac52f1`）；未执行 `git commit` / `git push`，未触碰任何禁改路径。
- 实际变更（严格限定在 `crates/conflua-workspace/**`、`tests/contract/conftest.py`、`tests/contract/test_core_server_parity.py` 与本任务文档）：
  - `crates/conflua-workspace/src/`：
    - `errors.rs`：`WorkspaceFilesError`（含 `code` 与精确 HTTP `status_code`）。
    - `models.rs`：根/条目/换行/Git 状态枚举、`WorkspaceChannelRef`（解耦并行演进的 `conflua-domain::Channel`）、`WorkspaceRoot`、`GitWorktreeInfo`、`WorkspaceRawImage`、纯 Rust FIPS 180-4 SHA-256 `make_git_worktree_root_id`（与 Python `hashlib.sha256` 字节级一致且零新增依赖）、`build_workspace_roots` 与 `resolve_workspace_root`。
    - `dto.rs`：全部 9 个只读工作台 DTO（`#[serde(rename_all = "camelCase")]`，严格对齐 Python `RoomModel`）。
    - `path_policy.rs`：全部常量与限制、`normalize_relative_path`（拦截 NUL/控制字符、绝对路径、Windows 盘符、`..` 穿越返回 422、`.git` 返回 403）、`resolve_sandboxed_path`（对现存与缺失叶子节点均逐级上溯防符号链接逃逸并返回 403）、`detect_binary`（含 UTF-8 截断尾字节处理）、`detect_line_ending`、`infer_language_hint`、`raw_image_media_type` / `delivery_raster_image_media_type`。
    - `local_files.rs`：`LocalWorkspaceFileReader`（`list_tree` / `search_paths` / `read_file` / `read_raw_image`，屏蔽 `.git`、拦截符号链接与重解析点、支持隐藏与忽略目录、目录优先大小写不敏感排序、二进制与超大文件截断、图片 MIME 415 与大小 413 校验）。
    - `local_git.rs`：`LocalWorkspaceGitReader`（`probe_root` / `list_worktrees` / `changes` / `diff`，无 shell 注入、`GIT_OPTIONAL_LOCKS=0`/`GIT_TERMINAL_PROMPT=0`、超时强杀返回 503、Windows `CREATE_NO_WINDOW`、`parse_porcelain_z` / `parse_numstat_z` / `parse_worktree_list_porcelain` 及带 3 行上下文的 LCS `build_unified_diff`）。
    - `service.rs` & `lib.rs`：导出 `WorkspaceFilesService` 完整只读门面接口与单测（路径逃逸、符号链接文件/目录/缺失叶子逃逸拦截、树/搜索/二进制/截断/图片 MIME 与 camelCase 序列化、真实临时 Git 仓库 worktree 发现/changes/modified+added+deleted diff）。
  - `tests/contract/conftest.py`：抽取 `_start_server_fixture(...)`，保留 `live_server`，新增 session 级 `core_server` fixture 读取 `CONFLUA_CONTRACT_SERVER_CMD`（默认指向 Python `desktop-host --shell tauri --parent-pid <pid>`）。
  - `tests/contract/test_core_server_parity.py`：6 条全链路黑盒测试，覆盖 `GET /api/app` 与 `X-Request-Id`、房间/频道/成员/分组 CRUD 及 404/409/422 错误信封、消息发布/引用/分页/关键词+成员检索、任务 DAG 创建/409 循环依赖拦截/状态流转时间戳、`/local/desktop/events` SSE 连通、偏好与 `ui-order` 读写、本地 PNG 上传与读取、`workspace` roots/tree/file/git changes/git diff 及 `../` 422 / `.git/config` 403 拦截。
- 实证偏差与关键发现（供 `T14` 装配对齐）：
  1. Python HTTP API 的应用/健康检查端点为 `GET /api/app`（无 `/api/health`）；频道实时流为 WebSocket `/api/channel/{channel_id}/event/stream`，桌面控制面 SSE 为 `GET /local/desktop/events`（`text/event-stream; charset=utf-8`）。
  2. `DELETE /api/channel/{channel_id}/member/{member_id}` 实测返回 HTTP **`200`**，而 `DELETE /api/channel/{channel_id}/member/group/{group_id}` 返回 HTTP **`204`**。
  3. 任务依赖环返回 HTTP **`409`** + `code: "task_dependency_cycle"`；重复频道名返回 **`409`** + `channel_name_conflict`；不存在频道返回 **`404`** + `channel_not_found`；工作区 `../` 返回 **`422`** + `workspace_path_invalid`、`.git/config` 返回 **`403`** + `workspace_path_forbidden`。
  4. 并行执行期间 `T11` 正在编辑 `conflua-domain`/`conflua-storage`，故本任务验证针对本包执行 `cargo fmt -p conflua-workspace -- --check`、`cargo clippy -p conflua-workspace --all-targets -- -D warnings` 与 `cargo test -p conflua-workspace --locked`；全仓 `cargo fmt --all --check` 待 `T11`/`T13` 合流后在 `T14`/`T15` 统一跑通。
- 检查结果（全部通过）：
  - `cargo fmt -p conflua-workspace -- --check`：通过
  - `cargo clippy -p conflua-workspace --all-targets -- -D warnings`：通过（0 warning）
  - `cargo test -p conflua-workspace --locked`：`6 passed in 0.50s`
  - `uv run --locked --no-sync pytest tests/contract/test_core_server_parity.py -v`：`6 passed in 3.16s`
  - `uv run --locked --no-sync ruff check tests/contract`：`All checks passed!`
  - `uv run --locked --no-sync ruff format --check tests/contract`：`8 files already formatted`
  - `uv run --locked --no-sync mypy tests/contract`：`Success: no issues found in 8 source files`
  - `git diff --check`：通过
- 风险与阻塞：无阻塞。`T14` 可直接通过 `WorkspaceFilesService` 挂载 `/api/room/{room_id}/workspace/*` 路由并用 `CONFLUA_CONTRACT_SERVER_CMD=...` 执行双端对拍。
