# Task / 子任务 T01：rust-http-client-cli-and-local

最后修改时间: 2026-12-28 11:05:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-cli-and-mcp.md](../../intent/20261228-rust-cli-and-mcp.md)、[20261228-rust-cli-and-mcp.md](../../plan/20261228-rust-cli-and-mcp.md)（修订 1）。
- 交付目标与验收：在 `crates/conflua-cli` 中 100% 复刻现有 Python HTTP 客户端（`ConfluaClient`）、全部离线/本地命令（`worktree`、`codex`、`agy`）及全部 14 组 CLI 命令树，满足 `A01`、`A03`。
- 可写范围与前置依赖：无前置依赖。可写路径严格限定为：
  - `Cargo.toml`、`Cargo.lock`（仅新增必要依赖如 `reqwest`（`default-features = false`, `rustls-tls`, `json`, `multipart`），确保 `cargo tree -d` 零 `tokio`/`rustls`/`ring` 重复）
  - `crates/conflua-domain/**`（按需补充共享错误码或基础类型）
  - `crates/conflua-cli/Cargo.toml`、`crates/conflua-cli/src/main.rs`、`crates/conflua-cli/src/client/**`、`crates/conflua-cli/src/local/**`、`crates/conflua-cli/src/commands/**`
  - 本任务文档。
  - **严禁触碰**：`crates/conflua-cli/src/mcp.rs`（保留 Stage 0 最小可用态，留待 `T03` 扩展）、`tests/**`、`scripts/**`、`src/conflua/**`、`web/**`、`desktop/**`。
- 实施步骤与检查入口：
  1. 逐文件对照 `src/conflua/interfaces/{cli,client,_client_rooms,_client_members,_client_messages,timeouts,errors,dto,worktree_local,codex_local,agy_local}.py` 及 `interfaces/cmds/*.py`（全 16 份文件），100% 复刻：
     - 全局选项解析与环境变量回退（`CONFLUA_CHANNEL_ID`、`CONFLUA_SESSION_ID` → `CODEX_THREAD_ID` → `ANTIGRAVITY_CONVERSATION_ID`、`CONFLUA_URL`、runtime endpoint 发现、`CONFLUA_HTTP_TIMEOUT`、前后置 `-o/--output text|json`）；
     - `pub struct ConfluaClient` 全部方法（`rooms`、`channels`、`preferences`、`members`、`member_groups`、`sessions`、`messages`、`tasks`、`queue`、`deliveries`、`images` multipart 上传），清晰导出供 `T03` MCP 复用；
     - `pub mod local`：`worktree`、`codex`（含 `codex_queue_list` 供 MCP 复用）、`agy` 本地诊断；
     - 全部 CLI 命令组（`room`、`channel`、`member`、`message`、`task`、`queue`、`delivery`、`image`、`session`、`preferences`、`codex`、`agy`、`worktree`、`migrate`、`mcp`、`desktop-host`）的文本与 JSON 输出、错误信封与退出码。
  2. 为 HTTP client、错误映射、URL 校验、CLI 解析与本地工具编写单元测试（无外部网络依赖，使用本地 mock HTTP server）。
  3. 必跑检查：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`、`cargo build --release -p conflua-cli --locked`、`cargo tree -d`、`git diff --check`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`（分支 `conflua/pure-rust`，基线 `386e3ada`）。
- 实际变更与偏差：
  - `Cargo.toml` / `Cargo.lock` / `crates/conflua-cli/Cargo.toml`：引入共享 `reqwest 0.13`（`default-features = false`, `rustls-no-provider`, `json`, `multipart`）、`rustls 0.23`（复用工作区 `ring`，无 OpenSSL 与 `aws-lc-rs`）、`uuid 1`、`percent-encoding 2`。
  - `crates/conflua-cli/src/client/`（`pub mod client`，供 CLI 与后续 `T03`/`T8` MCP 复用）：
    - `mod.rs`：`ConfluaClient`、`ApiResult`、`ConfluaClientError`、`HttpTimeoutProfile`（15s/60s/120s + `CONFLUA_HTTP_TIMEOUT`）、URL 严格校验（仅 `http`/`https`、禁凭据/query/fragment）、`redirect::Policy::none()`、loopback `.no_proxy()`（防止开启系统代理/VPN 时误走代理）、loopback `ConnectionRefused` + `~/.conflua/` desktop-exited 检测（`File::try_lock` 跨平台无 unsafe flock）与友好提示（区分发布 `/message` 与常规请求）、`multipart` 上传、HTTP 错误信封解析与退出码映射（2/3/4/5）、`session_model_unavailable` recovery 文案翻译与 `member_update_partial` `details` 透传。
    - `rooms.rs`：`preferences_*`、`room_*`、`channel_*`（含自动 `issue-id` 与错误回填 `channelId`、多 `runtime` 查询 `skills`）。
    - `members.rs`：`member_*`、`member_group_*`、`session_*`（含 `session_close` 回执校验、`session_create`/`session_close` unknown `recovery` 注入）。
    - `messages.rs`：`list/get/create/update/delete/clear_tasks`、`message_*`（含 `updates`、`publish`、`publication_get`）、`queue_*`（含 `clear_codex` 回执校验）、`delivery_*`、`image_upload`/`image_read`。
  - `crates/conflua-cli/src/local/`（`pub mod local`，供 CLI 与 `T03`/`T8` MCP 复用）：
    - `mod.rs`：目录校验、工作区路径归一化、显示控制字符清洗、最小 stdio JSON-RPC 2.0 单次会话探针。
    - `worktree.rs`：`create_sibling_worktree`（规范名/Windows 保留名/Git ref 校验、同级目录路径推导、基准分支解析、冲突检测 `exit 3`、创建与身份回验）。
    - `codex.rs`：`list_models`、`list_sessions`、`get_session`、`list_queue`（含目录/UUID 校验与 `codex_queue_unsupported` 映射）。
    - `agy.rs`：`list_models`、`list_sessions`、`get_session`。
  - `crates/conflua-cli/src/commands/`（14 文件）+ `crates/conflua-cli/src/main.rs`：
    - 全局选项：`--version`/`-V`、`--channel-id`（`CONFLUA_CHANNEL_ID`，使用独立 clap `id = "global_channel_id"` 避免与子命令位置参数冲突）、`--session-id`（`CONFLUA_SESSION_ID` → `CODEX_THREAD_ID` → `ANTIGRAVITY_CONVERSATION_ID`）、`--base-url`（`CONFLUA_URL` + `~/.conflua/runtime.json` 发现 + `http://127.0.0.1:9081`）、`--timeout`（`CONFLUA_HTTP_TIMEOUT`）、全局前后置 `-o/--output text|json`；
    - 全部 16 个顶层子命令：`room`、`channel`、`member`、`message`、`task`、`queue`、`delivery`、`image`、`session`、`preferences`、`codex`、`agy`、`worktree`、`migrate`、`mcp`、`desktop-host`；
    - `crates/conflua-cli/src/mcp.rs`、`migrate.rs`、`desktop_host.rs` 未做任何修改。
  - 排查修复记录：
    - 在 `--workspace` 下 `tauri-plugin-updater` 启用了 `reqwest/system-proxy`，导致 loopback 连接拒绝测试经本机 `HTTPS_PROXY`/`http_proxy` 超时；已在 `ConfluaClient::with_desktop_exited` 对 loopback URL 显式设置 `.no_proxy()`。
    - 试跑 `tests/contract/test_cli_parity.py` 发现 clap 默认生成 `help` 子命令导致 `--help` 命令集多出一项，已在 `Cli` 补充 `disable_help_subcommand = true` 并通过复测。
- 检查结果：
  - `cargo fmt --all --check`：通过（exit 0）。
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（exit 0）。
  - `cargo test --workspace --locked`：通过（exit 0；共 87 passed / 0 failed：`conflua-cli` 21、`conflua-desktop` 47、`conflua-domain` 8、`conflua-storage` 11；含 `Cli::command().debug_assert()`、mock HTTP header/redirect/multipart、desktop-exited、真 git worktree 创建与重复冲突测试）。
  - `cargo build --release -p conflua-cli --locked`：通过（exit 0，`target/release/conflua-cli` 体积 `10M`）。
  - `git diff --check`：通过（exit 0）。
  - `tests/contract/test_cli_parity.py -k "help or worktree"`：2 passed in 1.50s（`test_cli_help_lists_all_top_level_commands`、`test_cli_offline_worktree_and_help`）。
  - `cargo tree -d -p conflua-cli --depth 0`：无 `tokio`、`rustls`、`ring`、`hyper`、`http`、`reqwest`、`sqlx`、`axum`、`serde`、`url` 多版本重复，无 OpenSSL/`aws-lc-rs`；仅 4 组传递依赖多版本（`base64` 0.22.1/0.23.1、`getrandom` 0.2.17/0.4.4、`hashbrown` 0.15.5/0.17.2、`webpki-roots` 0.26.11/1.0.12）。
- 风险与阻塞：
  - 试跑 `tests/contract/test_cli_parity.py` 其余 2 项时发现 `tests/contract/conftest.py` 的 `live_server` fixture 未剥离 `CONFLUA_CONTRACT_CMD` 环境变量，导致 Python `Settings` 校验报 `contract_cmd Extra inputs are not permitted`（因 `tests/**` 不在 `T01` 可写范围未修改，已同步反馈 `@产品`）。
  - `local::codex` / `local::agy` 在本机无活跃 daemon 场景下仅覆盖参数校验与失败退出路径单测，真实 daemon 在线联调待后续环境验证。
