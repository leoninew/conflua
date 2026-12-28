# Task / 子任务 T02：cli-mcp-blackbox-contract-suite

最后修改时间: 2026-12-28 11:00:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-cli-and-mcp.md](../../intent/20261228-rust-cli-and-mcp.md)、[20261228-rust-cli-and-mcp.md](../../plan/20261228-rust-cli-and-mcp.md)（修订 1）。
- 交付目标与验收：扩展 `tests/contract/` 黑盒契约测试套件，增加隔离 Python FastAPI 服务端 fixture、全量 CLI 命令对拍测试与全量 55 工具 MCP Schema / annotations / `tools/call` 对拍测试，并先在现有 Python CLI 上 100% 跑绿，满足 `A01`、`A02`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `tests/contract/**`
  - 本任务文档。
  - **严禁触碰**：`Cargo.toml`、`Cargo.lock`、`crates/**`、`desktop/**`、`src/conflua/**`、`web/**`、`scripts/**`。
- 实施步骤与检查入口：
  1. 在 `tests/contract/conftest.py` 新增 session/function 级隔离 Python 服务端 fixture（基于临时 SQLite 数据库 + `CONFLUA_REMOTE_ACCESS__ENABLED=false` + 随机端口 `127.0.0.1:0`），供 CLI 与 MCP 黑盒测试直连。
  2. 升级 `tests/contract/test_mcp_stdio.py`：
     - 保留 `CONFLUA_CONTRACT_POC=1` 兼容分支，默认（无 PoC 开关）执行**全量 55 工具精确比对**：实时对比 Python MCP `tools/list` 黄金基准，逐一校验工具名集合完全一致（55 个）、每个工具的 `annotations`（`readOnlyHint`/`destructiveHint`/`idempotentHint`/`openWorldHint`）与 `inputSchema` 的属性名与 `required` 字段完全一致；
     - 新增直连隔离 Python 服务端的真实 `tools/call` 闭环测试（如 `preferences_get`、`room_create`/`room_list`、`channel_create`/`channel_get`/`channel_list`、`member_tree`/`member_catalog`、`task_create`/`task_list`/`task_update`、`message_publish` 缺上下文报错与合法调用、`codex_queue_list` 等）。
  3. 新增 `tests/contract/test_cli_parity.py`：
     - 直连隔离 Python 服务端，覆盖 `--help` 顶级命令树校验、`preferences get`、`room create/list/update`、`channel create/list/get/update`、`member tree/catalog/group`、`task create/list/get/update/delete`、`queue list`、`message list`、`worktree`、`image` 参数校验及全局 `-o json` 前后置与退出码（2/3/4/5）。
  4. 必跑检查：
     - `uv run --locked --no-sync pytest tests/contract -v`（针对默认 Python 后端 100% 全绿！）
     - `uv run --locked --no-sync ruff check tests/contract`
     - `uv run --locked --no-sync ruff format --check tests/contract`
     - `uv run --locked --no-sync mypy tests/contract`
     - `git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `386e3ada`）；未执行 `git commit` / `git push`，未触碰任何禁改路径。
- 实际变更（严格限定在 `tests/contract/**` 与本任务文档）：
  - `tests/contract/conftest.py`：
    - 清理环境中的 `CONFLUA_SESSION_ID`、`CODEX_THREAD_ID`、`ANTIGRAVITY_CONVERSATION_ID`、`CONFLUA_CHANNEL_ID`、`CONFLUA_URL`、`CONFLUA_DATABASE__URL`，杜绝宿主机/Agent 会话污染；
    - 导出 `default_python_cli_command()` 与 `python_reference_target`（即使 `CONFLUA_CONTRACT_CMD` 指向 Rust 二进制，也能拉取当前 Python 后端作为黄金基准）；
    - 新增 session 级 `live_server` fixture（在 `tmp_path_factory` 隔离目录中通过 Python `desktop-host --shell tauri` 启动真实 FastAPI + Uvicorn + 临时 SQLite 服务端，`CONFLUA_REMOTE_ACCESS__ENABLED=false` + `127.0.0.1:0`，测试结束通过 `/local/desktop/shutdown` 优雅退出并清理）；
    - 提供 `LiveServer.bind_test_session(...)` 仅向隔离临时 SQLite 的 `sessions`/`members` 写入测试绑定行，支持真实 `message_publish` / `member_catalog` / `task_*` 端到端闭环。
  - `tests/contract/test_mcp_stdio.py`：
    - 保留 `CONFLUA_CONTRACT_POC=1` 兼容分支；
    - 默认模式实时拉取 Python MCP `tools/list` 黄金基准，逐项断言 **55 个工具名集合**、每个工具的 4 个 `annotations` 布尔值（`readOnlyHint` / `destructiveHint` / `idempotentHint` / `openWorldHint`）、`inputSchema.properties` 键集合及 `required` 排序列表 100% 一致；
    - 新增 `test_mcp_tools_call_missing_session_and_local_tool`（缺会话上下文调用 `preferences_get` / `message_publish` 返回 `isError=true` 与 `session_required`；本地工具 `codex_queue_list` 无需 Conflua 会话上下文并校验不存在目录返回 `codex_directory_invalid`）；
    - 新增 `test_mcp_tools_call_end_to_end_loop`（直连隔离 Python 服务端，完整覆盖 `preferences_get`、`room_create`/`room_list`、`channel_create`/`channel_get`/`channel_list`、`member_tree`/`member_catalog`、`task_create`/`task_list`/`task_update`/`task_delete`、`message_publish`（以绑定 agent 成员向人类 `用户` 发布）与 `message_list`）。
  - `tests/contract/test_cli_parity.py`：
    - `test_cli_help_lists_all_top_level_commands`：校验 `--help` 输出全部 15 个可见顶级命令；
    - `test_cli_crud_parity_and_output_flag_positions`：直连隔离 Python 服务端，校验全局前后置 `-o json`、`preferences get`、`room create/list/update`、`channel create/list/get/update`、`member tree/create/catalog/group create`、`task create/list/get --task-seq/update/delete`、`queue list`、`message publish`（绑定 agent 后 `--as-member` 向 `用户` 发布）与 `message list`；
    - `test_cli_offline_worktree_and_help`：核验 `worktree --help`（仅含 `create` 子命令）并在临时 Git 仓库实测离线 `worktree create`；
    - `test_cli_exit_codes_2_3_4_5`：覆盖退出码 `2`（缺参数 / 缺 `--file` / `invalid_base_url` / `session_required`）、`3`（HTTP 4xx `channel get nonexistent-id`）、`4`（临时 500 stub 服务）、`5`（连接拒绝 `http://127.0.0.1:1`）。
- 实证偏差与关键发现（供 `T01`/`T03` 对齐）：
  1. `worktree` 子命令组仅含 `worktree create`（无 `worktree list`），已按真实实现验证。
  2. CLI `message publish` 默认发送身份为人类 `用户`，若 `--mention` 人类自己会触发 HTTP 422 `self_recipient_forbidden`；测试改为绑定测试 agent 后通过 `--as-member <agent_id> --mention <human_id>` 完成合法发布。
  3. 隔离环境中无共享 Codex daemon，`codex_queue_list` 仅带 UUID 时会在调 `codex app-server proxy` 阶段抛出非 JSON 异常文本；改用不存在 `cwd` 断言在连 daemon 之前返回 `codex_directory_invalid`，既验证本地工具免 Conflua 会话注册又零外部依赖。
  4. `tests/contract/conftest.py` 必须剥离环境中的 `ANTIGRAVITY_CONVERSATION_ID` / `CODEX_THREAD_ID` / `CONFLUA_SESSION_ID`，否则会误将宿主会话带入隔离服务端导致 `session_not_joined`。
- 检查结果（默认 Python 后端，全部通过）：
  - `uv run --locked --no-sync pytest tests/contract -v`：`13 passed in 16.58s`
  - `uv run --locked --no-sync ruff check tests/contract`：`All checks passed!`
  - `uv run --locked --no-sync ruff format --check tests/contract`：`7 files already formatted`
  - `uv run --locked --no-sync mypy tests/contract`：`Success: no issues found in 7 source files`（含既有 `pyproject.toml: unused section(s): module = ['dynaconf']` 提示）
  - `git diff --check`：通过（零输出，退出码 `0`）
- 风险与阻塞：无阻塞。`T6` + `T8` 完成后可直接运行不带 `CONFLUA_CONTRACT_POC` 的 `CONFLUA_CONTRACT_CMD=<rust-bin> uv run --locked --no-sync pytest tests/contract -v` 执行全量双端对拍。
