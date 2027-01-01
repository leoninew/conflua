# Plan / 计划：rust-conflua-protocol-crate

最后修改时间: 2027-01-01 02:55:00

## Review status / 审查状态

Accepted

## Intent basis / 意图依据

- 意图文档：[20270101-rust-conflua-protocol-crate.md](../intent/20270101-rust-conflua-protocol-crate.md)（`Accepted`）
- 所属频道与任务：`0SPX3FT540FPG` / `T7`（`0SPX3VKEW0ED9`）
- 验收标准映射：`A01`–`A03`、`D01`–`D02`
- 工作目录与基线：`conflua-rust-phase2` worktree 根目录（分支 `conflua/rust-phase2`，基线 `8d5ea705`）

## Technical decisions / 技术设计与决策

1. **新增零重依赖工作区库 `crates/conflua-protocol`（`A01` / `D01`）**：
   - 将 `"crates/conflua-protocol"` 纳入根 `Cargo.toml` `[workspace].members` 与 `[workspace.dependencies]`，同步加入 `scripts/version_calc.py` 的 `WORKSPACE_PACKAGE_NAMES` 保持版本同步；
   - `crates/conflua-protocol/Cargo.toml` 仅声明最薄依赖：`serde`、`serde_json`、`thiserror`（严格零 `tokio`、`axum`、`sqlx`、`reqwest`、`regex`、`tauri` 或任何业务 crate）；
   - 按职责清晰划分 4 个子模块并从 `lib.rs` 统一导出：
     - `frames.rs`：
       - 常量与 Go `gate/protocol/v1/frames.go` 及 `frames.json` 100% 字节级对齐：`VERSION = 1`、`HEADER_SIZE_BYTES = 8`、`MAX_CHUNK_BYTES = 65_536`、`STREAM_WINDOW_BYTES = 524_288`、`MAX_CONCURRENT_STREAMS = 64`、`MAX_BODY_BYTES = 262_144`、`MAX_UPLOAD_BYTES = 10_485_760`、`MAX_WS_MESSAGE_SIZE = 16 * 1024 * 1024`、`HEARTBEAT_INTERVAL_SECONDS = 20`、`HEARTBEAT_TIMEOUT_SECONDS = 10`、`FLAG_NONE = 0`、`FLAG_FIN = 1`、`FLAG_BINARY = 2`；
       - 全部 25 种 `FrameType`（`#[repr(u8)]` + `from_u8` / `is_valid`）、`ProtocolError`（区分 `FrameTooShort` / `UnsupportedVersion(u8)` / `UnknownFrameType(u8)` / `Json(...)` / `ExpectedJsonObject`）、`Frame`、`encode_frame`、`encode_json_frame`（支持泛型 `T: Serialize`）、`decode_frame`、`decode_json_payload<T: DeserializeOwned>`、`decode_json_object`、`extract_stream_id`；
       - 全部强类型 Payload 结构体（严格 `#[serde(rename_all = "camelCase")]` 与 `#[serde(default, skip_serializing_if = "Option::is_none")]` 对齐 Go `omitempty`）：`AuthHelloPayload`、`AuthOkPayload`、`AuthErrorPayload`、`PairRequestPayload`、`PairDecisionPayload`、`GrantRevokedPayload`、`GrantRevokedAckPayload`、`AccessCheckPayload`、`AccessResultPayload`、`DeviceAuthChallengePayload`、`DeviceAuthChallengeResultPayload`、`DeviceAuthExchangePayload`、`DeviceAuthExchangeResultPayload`、`HttpReqHeadPayload`、`HttpRespHeadPayload`、`WsOpenPayload`、`WsOpenedPayload`、`WsClosePayload`、`StreamWindowPayload`、`StreamResetPayload`；
       - 保留全部便捷帧构造函数（`build_auth_hello`、`build_ping`、`build_pong`、`build_pair_decision`、`build_grant_revoked`、`build_access_result`、`build_device_auth_challenge_result`、`build_device_auth_exchange_result`、`build_http_resp_head`、`build_http_resp_body`、`build_ws_opened`、`build_ws_msg`、`build_ws_close`、`build_stream_window`、`build_stream_reset`），确保 `conflua-remote` 无缝复用。
     - `pairing.rs`：
       - 常量与 Go `gate/protocol/v1/pairing.go` 及 `pairing.json` 100% 一致：`GRANT_COOKIE_PREFIX = "conflua_grant_"`、`CLAIM_COOKIE_NAME = "conflua_claim"`、`GRANT_MAX_AGE_SECONDS = 15_552_000`、`PAIRING_TTL_SECONDS = 120`、`MAX_PAIRING_TTL_SECONDS = 180`、`CLAIM_MEMORY_TTL_SECONDS = 60`；
       - 强类型枚举与结构体：`AccessState`（`authorized`/`unpaired`/`revoked`/`offline`）、`AccessResponse`、`CreatePairingRequest`、`PairingStatus`（`pending`/`approved`/`rejected`/`expired`/`offline`）、`PairingTicket`、`ClaimPairingResponse`、`DeviceAuthChallengeRequest`、`DeviceAuthChallengeResponse`、`DeviceAuthExchangeRequest`、`DeviceAuthExchangeResponse`。
     - `errors.rs`：
       - 常量：`REQUEST_ID_HEADER = "X-Request-Id"`、`DEVICE_HEADER = "X-Conflua-Device"`、`DEVICE_QUERY_PARAM = "device"`、`CONTENT_TYPE_JSON = "application/json; charset=utf-8"`、`SERVER_DEVICE_ID_PATTERN = "^[a-zA-Z0-9_-]{4,32}$"`；
       - 13 种 `ErrorCode`（序列化为对应 snake_case 字符串）、`ErrorSpec { http_status: u16, default_message: &'static str }`、`ErrorCode::spec()` / `as_str()` / `from_str()`、`ErrorBody { code, error, request_id }`；
       - 零正则纯字节遍历校验（`D01`）：`is_valid_server_device_id(id: &str) -> bool`（长度 4..=32，`[A-Za-z0-9_-]`）、`is_valid_client_device_id(id: &str) -> bool`（长度 4..=64，`[A-Za-z0-9_-]`）。
     - `routing.rs`：
       - 纯 Rust 目标设备路由解析 `resolve_target_device(header_values: &[&str], query_values: &[&str]) -> Result<String, ErrorCode>`（与 Go `ResolveTargetDevice` 100% 等价：多 header 拒、空 header 拒、多 query 拒、header 与 query 冲突拒、非法 `serverDeviceId` 拒，一律返回 `Err(ErrorCode::InvalidDeviceRouting)`），以及纯查询串解析辅助 `extract_device_query_values(query: &str)` / `raw_request_path(request_uri_or_path: &str)`（无 `http` crate 依赖，便于 `conflua-gate` 与任意调用方直接使用）。
2. **黄金向量与双目录逐字节防漂移守卫（`A02` / `D02`）**：
   - 逐字节复制 `gate/protocol/v1/fixtures/{errors,frames,pairing}.json` 至 `crates/conflua-protocol/fixtures/v1/{errors,frames,pairing}.json`；
   - 在 `crates/conflua-protocol/tests/golden_fixtures.rs` 编写全量契约测试：
     - 断言 `crates/conflua-protocol/fixtures/v1/{errors,frames,pairing}.json` 与 `gate/protocol/v1/fixtures/{errors,frames,pairing}.json` 逐字节相等（`D02`）；
     - 完整复刻 `gate/protocol/v1/protocol_test.go` 全部用例：校验 `frames.json` 全部限流/标志/25 种帧类型与全部 18 个样本的 8 字节大端头编解码与 JSON 往返、校验 `errors.json` 全部 13 种错误码/状态码/默认文案/头部、`pairing.json` 全部策略常量与模型反序列化/序列化往返、旧版 `PairRequestPayload` 可选设备身份字段 `omitempty` 省略断言、`DeviceAuth*` 4 帧强类型往返、非法版本/短帧/未知帧类型拒绝、`is_valid_server_device_id`/`is_valid_client_device_id` 与 `resolve_target_device` 全部边界用例。
3. **`crates/conflua-remote` 切换消费 `conflua-protocol`（`A03`）**：
   - `crates/conflua-remote/Cargo.toml` 添加 `conflua-protocol.workspace = true`；
   - 重构 `crates/conflua-remote/src/protocol.rs` 为对 `conflua_protocol` 的薄 re-export 与适配层（消除重复常量、`FrameType`、`Frame`、编解码与帧构造实现），保持 `crates/conflua-remote` 对外与对内调用面零破坏性回归；
   - 保持 `gate/`、`web/`、`Dockerfile*` 全部原样零改动（留待 Flow 3.2/3.3）。

## Implementation steps / 实施步骤

1. 新增 `crates/conflua-protocol`（`Cargo.toml`、`src/{lib,frames,pairing,errors,routing}.rs`、`fixtures/v1/{errors,frames,pairing}.json`、`tests/golden_fixtures.rs`），加入根 `Cargo.toml` 与 `scripts/version_calc.py`；
2. 改造 `crates/conflua-remote/Cargo.toml` 与 `crates/conflua-remote/src/protocol.rs` 直接复用 `conflua-protocol`；
3. 核验 `cargo tree -p conflua-protocol --locked`、`make check`、`make test`、以及针对真实 Go `gate` 的 `tests/contract/test_remote_access_parity.py`。

## Checks and review / 检查与审查记录

- 必跑质量门禁（全部在 `conflua-rust-phase2` worktree 根目录执行）：
  - `cargo tree -p conflua-protocol --locked`（确认零 `axum`/`tokio`/`sqlx`/`reqwest`/`regex`/`tauri` 或任何业务 crate）
  - `cargo test -p conflua-protocol -p conflua-remote --locked`
  - `uv run --locked --no-sync python scripts/desktop_build.py --check-version`
  - `make check`
  - `make test`
  - `cargo build -p conflua-cli -p conflua-server --locked && uv run --locked --no-sync pytest tests/contract/test_remote_access_parity.py -v`
  - 核查 `gate/`、`web/`、`Dockerfile*` 与主仓零改动，`git diff --check` 零告警。
