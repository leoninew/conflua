# Task / 子任务 T02：blackbox-contract-and-bench

最后修改时间: 2026-12-28 10:38:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-backend-foundation-poc.md](../../intent/20261228-rust-backend-foundation-poc.md)、[20261228-rust-backend-foundation-poc.md](../../plan/20261228-rust-backend-foundation-poc.md)（修订 1）。
- 交付目标与验收：固化跨语言黑盒契约测试套件（先在现有 Python 后端全绿）与双后端基准实测脚本，满足 `A02`、`A04`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `tests/contract/**`（独立于 `tests/unit/`，不破坏 `pytest tests/unit`）
  - `scripts/bench_rust_poc.py`
  - 本任务文档。
  - **严禁触碰**：`Cargo.toml`、`Cargo.lock`、`crates/**`、`desktop/**`、`Makefile`、`src/conflua/**`、`web/**`、`tests/unit/**`。
- 实施步骤与检查入口：
  1. 先读取现有 Python 实现的精确契约细节（`src/conflua/interfaces/cli.py`、`interfaces/cmds/migrate.py`、`interfaces/mcp.py`、`bootstrap/desktop/host/sidecar.py`、`bootstrap/desktop/host/desktop_api.py`、`migrations/sqlite/versions/` 里的精确 revision ID），确保契约断言 100% 源自真实行为而非臆测。
  2. 编写 `tests/contract/conftest.py` 与契约测试用例：
     - 支持通过 `CONFLUA_CONTRACT_CMD`（或默认 `uv run --locked --no-sync conflua`）指向任意被测 CLI 二进制，全部在临时隔离 `HOME` 与临时数据库运行（零污染宿主机与工作区）；
     - `test_cli_version.py`：核验 `--version` 退出码 0 及包含当前版本号 `0.239.2`；
     - `test_migrate_sqlite.py`：空库首次 `migrate -o json` 建表与 `alembic_version` 精确 revision ID 校验、二次幂等运行、坏 DSN 返回退出码 2/5 校验；
     - `test_mcp_stdio.py`：stdio JSON-RPC `initialize`、`notifications/initialized`、`tools/list` 握手与 `stdout` 零杂音校验（PoC 模式下不要求全部 55 工具，通过标记区分 PoC 最小握手与全量 55 工具）；
     - `test_desktop_host_d02.py`：`desktop-host --shell tauri` D02 `ready` JSON Lines 必填字段校验、非法 `--shell pywebview` 拒绝退出、`/local/desktop/shell` 四重守卫（缺 token 403/401、伪造 Origin 403、合法 token 200）、以及 `/local/desktop/shutdown` 或 stdin EOF 优雅退出并输出 `stopped` 事件。
  3. 编写 `scripts/bench_rust_poc.py`：
     - 隔离 `/tmp` 与临时 `HOME`，支持同时测量 Python（当前 `uv run conflua`）与 Rust PoC（`target/release/conflua-cli`）的：二进制体积（MiB）、1 次预热后 5 次中位数 `--version` / 离线 `migrate -o json` / `mcp` stdio 握手耗时（ms）、空载常驻 RSS（MiB，via `psutil`），并输出 Markdown 对照表与 JSON 摘要。
  4. 必跑检查：
     - `uv run --locked --no-sync pytest tests/contract`（针对默认 Python 后端全绿）；
     - `uv run --locked --no-sync ruff check tests/contract scripts/bench_rust_poc.py`；
     - `uv run --locked --no-sync ruff format --check tests/contract scripts/bench_rust_poc.py`；
     - `uv run --locked --no-sync mypy tests/contract scripts/bench_rust_poc.py`；
     - `git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `c0309a96`）；未执行 `git commit` / `git push`。
- 实际变更（严格限定在可写范围内）：
  - `tests/contract/__init__.py`：包标识，使 `mypy --strict` 与 `pytest` 均可从 `tests` 路径导入共享契约定义。
  - `tests/contract/conftest.py`：提供 `ContractTarget`（读取 `CONFLUA_CONTRACT_CMD` 并按 `shlex.split` 拆分，默认定位当前 venv 的 `conflua`；`CONFLUA_CONTRACT_POC=1` 启用 PoC 最小 MCP 工具集开关）、`IsolatedEnv`（每用例独立 `tmp_path` 下的 `HOME` / `USERPROFILE` / `.conflua/.env`、`CONFLUA_PROFILE=""`、`CONFLUA_SERVER__PORT=0`、`CONFLUA_REMOTE_ACCESS__ENABLED=false`、`CONFLUA_STATIC__DIRECTORY` 最小 `index.html`）以及带超时的 `read_json_line` / 禁用代理的 `http_request` / `terminate_process`。
  - `tests/contract/test_cli_version.py`：核验 `--version` 退出码 `0`、`stdout` 包含 `conflua` 与 `0.239.2`、`stderr` 为空。
  - `tests/contract/test_migrate_sqlite.py`：核验 `migrate -o json`（及前置参数 `-o json migrate`）退出码 `0`、JSON 信封 `{"requestId": null, "data": {"backend": "sqlite", "status": "migrated"}}`、16 张业务表建齐、`alembic_version` 精确单行 `sqlite_channel_base_branch_20261215`、二次幂等执行、以及坏 DSN（`CONFLUA_DATABASE__URL=not-a-valid-url`）返回退出码 `2` 或 `5` 且 `stderr` 输出合法 JSON 错误信封。
  - `tests/contract/test_mcp_stdio.py`：交互式逐行 JSON-RPC 2.0 `initialize` -> `notifications/initialized` -> `tools/list` 握手校验、`stdout` 零杂音与 EOF 干净退出（退出码 `0`）；默认模式断言全量 `55` 个工具且含 `member_catalog`，`CONFLUA_CONTRACT_POC=1` 模式断言 `>= 1` 且含 `member_catalog`。
  - `tests/contract/test_desktop_host_d02.py`：核验非法 `--shell pywebview` 被拒（非零退出码）、合法 `--shell tauri` 输出含全部 12 个必填键及 7 个 `window` 键的 D02 `ready` 行、`/local/desktop/shell` 守卫（缺 token `403`、错 token `403`、伪造 `Origin: https://evil.example` `403`、合法 loopback `Origin: http://127.0.0.1:1420` `200`、合法 token `200`）、`POST /local/desktop/shutdown` 与 `stdin` EOF 双路径均输出 `{"event":"stopped"}` 并以退出码 `0` 退出、且 `desktopToken` 未泄漏至日志。
  - `scripts/bench_rust_poc.py`：在隔离 `/tmp` + 临时 `HOME` 下对 Python（默认）与可选 `--rust-bin` 测量二进制体积（MiB）、1 次预热后 5 次中位数 `--version` / 离线 `migrate -o json` / `mcp` stdio 握手耗时（ms）、`desktop-host` 就绪耗时（ms）与进程树空载 RSS（MiB，`psutil`），打印 Markdown 对照表并支持 `--json-out`。
- 实证偏差与关键发现（供 `T01`/`T03` 对齐）：
  1. **`alembic_version` 精确 revision ID**：`migrations/sqlite/versions/0004_channel_base_branch.py` 实值为 **`sqlite_channel_base_branch_20261215`**（而非计划文档简写的 `0004_channel_base_branch`）；契约测试已按真实 Python 行为断言，请 `T01` SQL-first 迁移器与 `T03` 验收以此为准。
  2. **`desktop-host` 静态资源目录**：源码仓库未构建 `web/dist/index.html` 时 Python `desktop-host` 会报 `startup_failed`，因此隔离测试与基准脚本统一注入临时 `CONFLUA_STATIC__DIRECTORY`（含最小 `index.html`）以零污染运行。
  3. **MCP stdio 交互顺序**：Python MCP 服务在 `stdin` 立即 EOF 时会在回复 `initialize` 后直接退出而不处理后续 `tools/list`，故测试与基准脚本均采用交互式逐行读写并在收到 `tools/list` 响应后再关闭 `stdin`。
  4. **Python `/local/desktop/*` 真实守卫状态码**：`security.py` 对缺 token、错 token、伪造 `Origin` 均返回 HTTP **`403`**（无 `401`），对合法 loopback `Origin` 与合法 token 返回 **`200`**。注意 Python `security.py` 未做 `Host` 头拦截，测试使用 `http://127.0.0.1:<port>` 访问，对两端均兼容。
  5. **Python `desktop-host` 启动与体积**：Python 入口为 venv 脚本而非独立单文件二进制，故 `binary_size_mib` 如实记为 `N/A (venv)`（Rust PoC 将记录实际文件体积）。
- 检查结果：
  - `uv run --locked --no-sync pytest tests/contract -v`：`7 passed in 6.61s`
  - `uv run --locked --no-sync ruff check tests/contract scripts/bench_rust_poc.py`：`All checks passed!`
  - `uv run --locked --no-sync ruff format --check tests/contract scripts/bench_rust_poc.py`：`7 files already formatted`
  - `uv run --locked --no-sync mypy tests/contract scripts/bench_rust_poc.py`：`Success: no issues found in 7 source files`（另有既有 `pyproject.toml: unused section(s): module = ['dynaconf']` 提示）
  - `git diff --check`：通过（零输出，退出码 `0`）
  - `uv run --locked --no-sync python scripts/bench_rust_poc.py --warmup 1 --runs 5 --json-out /tmp/conflua-py-bench.json && rm -f /tmp/conflua-py-bench.json`：退出码 `0`，Python 基线实测（`Darwin arm64` / `macOS-26.5.2-arm64-arm-64bit`）：
    - Binary size: `N/A (venv)`
    - `--version`: median `190.62 ms` (min `188.80`, max `197.53`)
    - Offline `migrate -o json`: median `661.09 ms` (min `601.67`, max `891.36`)
    - `mcp` stdio handshake: median `474.59 ms` (min `469.42`, max `508.30`)
    - `desktop-host` ready: median `2120.04 ms` (min `981.64`, max `3666.20`)
    - `desktop-host` idle RSS: median `300.42 MiB` (min `243.94`, max `342.28`)
- 风险与阻塞：无阻塞。`T01` 完成后可由 `T03` 通过 `CONFLUA_CONTRACT_CMD=<rust-bin> CONFLUA_CONTRACT_POC=1 uv run --locked --no-sync pytest tests/contract` 与 `uv run --locked --no-sync python scripts/bench_rust_poc.py --rust-bin <rust-bin>` 完成双端对拍。本机为 macOS arm64，Windows x64 数据仍需后续 CI 或 Windows 环境补测。
