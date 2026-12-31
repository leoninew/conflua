# Task / 子任务 T02：remote-http-wiring-and-gate-e2e

最后修改时间: 2026-12-28 11:48:00

## Review status / 审查状态

Accepted

## Scope and plan / 范围与方案

- 总意图与总计划：[20261228-rust-remote-access.md](../../intent/20261228-rust-remote-access.md)、[20261228-rust-remote-access.md](../../plan/20261228-rust-remote-access.md)（修订 1）。
- 交付目标与验收：将 `crates/conflua-remote` 接入 `conflua-http` / `conflua-server` / `conflua-cli`，挂载全部远程访问与多机穿梭 HTTP 路由，并编写 `tests/contract/test_remote_access_parity.py` 完成存量 `device.json`/`remote_access.db` 互认与真实 Go `gate` 隧道端到端实测，满足 `A01`–`A04`。
- 可写范围与前置依赖：前置依赖 `T01`。可写路径：`crates/conflua-http/**`（远程访问端口与路由）、`crates/conflua-server/**`、`crates/conflua-cli/src/desktop_host.rs`、`tests/contract/test_remote_access_parity.py`、本任务文档。
- 实施步骤与检查入口：
  1. 在 `conflua-http` 完整挂载 `local_remote_access.py`、`local_remote_peers.py`、`local_remote_proxy.py` 对应路由与 `RemoteAccessPort` 真实实现；
  2. 在 `conflua-server` 与 `conflua-cli desktop-host` 装配并启动 `RemoteAccessManager`（遵循 `CONFLUA_REMOTE_ACCESS__ENABLED` 配置开关，默认测试可关闭）；
  3. 编写 `tests/contract/test_remote_access_parity.py`：验证 Python 生成的 `device.json` 与 `remote_access.db` 由 Rust 直开验签通过、6 位码配对与授权撤销、以及拉起本仓 Go `gate` 二进制完成 Rust 隧道注册与 HTTP/SSE 透传端到端实测；
  4. 必跑检查：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`、`cargo build --release -p conflua-server -p conflua-cli --locked`、`pytest tests/contract/test_remote_access_parity.py -v`。

## Delivery and evidence / 交付与验证证据

- 工作区与基线：`conflua-pure-rust`，分支 `conflua/pure-rust`，基线 `a700f067`（未修改根 `Cargo.toml`/`Cargo.lock`、`crates/conflua-runtimes/**`、`src/conflua/**`、`gate/**`、`web/**`、`desktop/**`、`migrations/**`，未提交）。
- 实际变更与偏差：
  - 新增 [remote_routes.rs](../../../crates/conflua-http/src/remote_routes.rs)：
    - 实现真实 `LiveRemoteAccessPort` 与 `RemoteAccessHandle`（`prepare_remote_access` / `attach_and_start` / `shutdown`），并由 `conflua-http` re-export；
    - 实现 `snapshot_to_bridge_json`（对齐 Python `snapshot_to_bridge_dict` 全部字段：`lan`/`config`/`gateways`/`connectionStatus`/`lastError`/`connectedAt`/`pendingPairings`/`grants`）；
    - 挂载 `/local/remote-access/*`（`state` 含 SHA-256 ETag 与 `If-None-Match` → `304`、`config`、`enabled`、`lan/config`、`lan/enabled`、`pairings/{id}/approve|reject`、`grants`、`grants/{id}/revoke`、`gateways` CRUD 与 `select`）；
    - 挂载 `/local/remote-peers/*`（list/`projects`/`prepare`/`rename`/`delete`/`access`/`pairing`/`pairing/{id}/claim`）；
    - 挂载 `/local/remote-proxy/{target_id}/api/{*path}`（`RemotePeerProxy` 转发、`service-worker`/`sec-fetch-dest` 拦截、CSP sandbox 头、`401 grant_revoked` 自动标 `revoked`）；
    - 实现 `reject_remote_local_access` 中间件（阻断携带 `RemoteRequestContext` 的远端隧道/LAN 访问及非 loopback IP/Origin），并同步加挂到 `/local/desktop/*`；
  - 更新 [state.rs](../../../crates/conflua-http/src/state.rs)（增加 `remote_manager: Option<RemoteAccessManager>` 与 `with_remote_manager`）和 [lib.rs](../../../crates/conflua-http/src/lib.rs)（挂载三组本地远程访问路由与 `/local/*` 守卫）；
  - 更新 [main.rs](../../../crates/conflua-server/src/main.rs) 与 [desktop_host.rs](../../../crates/conflua-cli/src/desktop_host.rs)：装配 `prepare_remote_access`（遵循 `CONFLUA_REMOTE_ACCESS__ENABLED`）、调用 `attach_and_start(router.clone())` 注入完整 `axum::Router`，停服时在关闭 DB pool 前优雅 `remote_handle.shutdown().await`；
  - 新增 [test_remote_access_parity.py](../../../tests/contract/test_remote_access_parity.py)（临时目录编译真实 Go `gate` `./cmd/gate`，仓库无残留二进制；支持 `CONFLUA_CONTRACT_SERVER_CMD` 双端对拍 Python / Rust）。
- 检查结果：
  - `cargo fmt --all --check`：exit 0；
  - `cargo clippy --workspace --all-targets -- -D warnings`：通过（0 warnings）；
  - `cargo test --workspace --locked`：通过（全部 0 failed / 0 ignored）；
  - `cargo build --release -p conflua-server -p conflua-cli --locked`：通过（1m36s）；
  - `otool -L target/release/conflua-server target/release/conflua-cli | grep -i -E 'openssl|libssl|libcrypto'`：零命中（`RELEASE_ZERO_OPENSSL_OK`）；
  - `CONFLUA_CONTRACT_CMD="$PWD/target/release/conflua-cli" CONFLUA_CONTRACT_SERVER_CMD="$PWD/target/release/conflua-cli desktop-host --shell tauri" uv run --locked --no-sync pytest tests/contract -v`：**25 passed in 11.20s**（含 `test_remote_access_parity.py` 3/3 真实 Go `gate` 配对/透传/撤权与 Python 预置 `device.json`+`remote_access.db` 直开互通全绿）；
  - Python 基准：`uv run --locked --no-sync pytest tests/contract/test_remote_access_parity.py -v` **3 passed in 6.58s**；
  - `ruff check tests/contract`、`ruff format --check tests/contract`、`mypy tests/contract`、`git diff --check`：全部通过（exit 0）。
- 风险与阻塞：无；待 `T23` 独立验收与提交。
