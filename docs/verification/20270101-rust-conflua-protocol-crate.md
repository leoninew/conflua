# Verification / 验证：rust-conflua-protocol-crate

最后修改时间: 2027-01-01 03:00:30

## Review status / 审查状态

Accepted

## Scope and integration / 范围与集成

- **审查基线与对象**：`conflua/rust-phase2` 分支（基线 `8d5ea705`，当前 `conflua-rust-phase2` worktree 根目录），对照 [意图文档](../intent/20270101-rust-conflua-protocol-crate.md)（`A01`–`A03`、`D01`–`D02`）与 [计划文档](../plan/20270101-rust-conflua-protocol-crate.md)，逐文件完成 `crates/conflua-protocol/` 与 `gate/protocol/v1/*.go` 字节级对等审计、`crates/conflua-remote` 切换核验与全量门禁实跑。
- **实际差异范围**：
  - 新增零重依赖协议库：`crates/conflua-protocol/`（`Cargo.toml`、`src/{lib,frames,pairing,errors,routing}.rs`、`fixtures/v1/{errors,frames,pairing}.json`、`tests/golden_fixtures.rs`）；
  - 工作区与版本真源对齐：`Cargo.toml`、`Cargo.lock`、`scripts/version_calc.py`（`WORKSPACE_PACKAGE_NAMES` 已纳入 `conflua-protocol`）；
  - 远程访问消费切换：`crates/conflua-remote/Cargo.toml`、`crates/conflua-remote/src/protocol.rs`（收敛为薄 re-export + `decode_json_payload` 兼容封装，净删约 350 行重复实现）与 `crates/conflua-remote/src/types.rs`（委托 `conflua_protocol::is_valid_{server,client}_device_id`）。
- **协议字节级对等与红线核查（全部通过）**：
  - **依赖树纯净**：`crates/conflua-protocol/Cargo.toml` 与 `cargo tree -p conflua-protocol --locked` 仅包含 `serde`、`serde_json`、`thiserror` 及其极小传递依赖，零 `tokio`、`axum`、`sqlx`、`reqwest`、`regex`、`tauri` 或任何业务 crate。
  - **逐项对等核对**：对照 `gate/protocol/v1/{frames,pairing,errors,routing}.go`，全部协议限流/标志/Cookie 策略常量、25 种 `FrameType` 数值、8 字节大端二进制头编解码、20 个 Payload 结构体（`camelCase` 与 `skip_serializing_if = "Option::is_none"` 严格对齐 Go `omitempty`）、13 种 `ErrorCode` 与 HTTP 状态码/默认错误文案、纯 ASCII 字节遍历设备 ID 校验（`D01`：`4..=32` / `4..=64`、`[A-Za-z0-9_-]`）、`resolve_target_device` 与 `extract_device_query_values` / `raw_request_path` 全部 100% 等价。
  - **黄金向量防漂移（`D02`）**：`crates/conflua-protocol/fixtures/v1/{errors,frames,pairing}.json` 与 `gate/protocol/v1/fixtures/{errors,frames,pairing}.json` 经 `cmp -s` 与 `golden_fixtures_match_go_gate_fixtures_byte_for_byte` 双重证实逐字节一致；`tests/golden_fixtures.rs` 完整覆盖 `protocol_test.go` 全部断言、18 组帧样本强类型往返、畸形帧拒绝与路由边界。
  - **红线核查**：`gate/`、`web/`、`Dockerfile`、`Dockerfile.cn` 与主仓库均零改动（两份 `Dockerfile*` 均执行 `COPY crates ./crates`，天然兼容新成员）；`git diff --check` 零告警；T7 文档相对链接 0 断链、0 宿主机个人绝对路径泄露。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `cargo tree -p conflua-protocol --locked` 仅含 `serde` / `serde_json` / `thiserror`（零 `axum`/`tokio`/`sqlx`/`reqwest`/`regex`/`tauri`/业务 crate），设备 ID 校验采用纯 ASCII 字节遍历（满足 `D01`）。 |
| A02 | 通过 | `crates/conflua-protocol/fixtures/v1/{errors,frames,pairing}.json` 与 `gate/protocol/v1/fixtures/` 逐字节一致（`cmp -s` 与防漂移单测双验，满足 `D02`）；`cargo test -p conflua-protocol --locked` 8 项集成测试全通过，覆盖 25 种帧类型、18 组样本强类型往返、13 种错误码、配对与设备认证 DTO、非法版本/短帧/未知帧拒绝及设备路由全部边界。 |
| A03 | 通过 | `crates/conflua-remote` 已无缝切换复用 `conflua-protocol`；`cargo test -p conflua-protocol -p conflua-remote --locked`（`8 + 15 + 7 = 30 passed`）、针对真实 Go `gate` 的 `pytest tests/contract/test_remote_access_parity.py -v`（`3 passed in 3.47s`）、`scripts/desktop_build.py --check-version`（`0.251.0`）、`make check` 与 `make test`（`pytest` 214、`web` 1428、Cargo workspace `459 passed, 0 failed`）全绿。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| 红线与逐字节对比（`cmp -s` 3 份黄金向量、主仓与 `gate/`/`web/`/`Dockerfile*` `git status`、`git diff --check`） | 全部通过：3 份黄金向量与 `gate/protocol/v1/fixtures/` 逐字节相等；主仓及禁止改动目录均为 0 变更；`git diff --check` 零告警。 |
| `cargo tree -p conflua-protocol --locked` | 通过：仅 `serde`、`serde_json`、`thiserror` 及极薄派生/序列化传递依赖。 |
| `uv run --locked --no-sync python scripts/desktop_build.py --check-version` | 通过（exit 0，输出 `0.251.0`）。 |
| `cargo test -p conflua-protocol -p conflua-remote --locked` | 通过（exit 0）：`conflua-protocol` `golden_fixtures` 8 passed、`conflua-remote` 15 unit + 7 `remote_access_core` 全部通过。 |
| `make check` | 通过（exit 0）：`mypy`（14 源文件）、`ruff check` / `ruff format --check`（982 文件）、`web` `vue-tsc` / `eslint` / `prettier --check`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 全绿。 |
| `make test` | 通过（exit 0）：`pytest tests/unit/packaging scripts/test_agent.py`（214 passed in 5.45s）、`web` Vitest（210 files / 1428 passed）、`cargo test --workspace --locked`（全工作区 459 passed, 0 failed）。 |
| `cargo build -p conflua-cli -p conflua-server --locked && uv run --locked --no-sync pytest tests/contract/test_remote_access_parity.py -v` | 通过（exit 0）：`3 passed in 3.47s`（含真实 Go `gate` 配对、代理、吊销与遗留身份兼容）。 |
| T7 文档相对链接与个人绝对路径扫描 | 通过：`docs/{intent,plan,verification}/20270101-rust-conflua-protocol-crate.md` 相对链接 0 断链、0 宿主机个人绝对路径泄露。 |

## Risks and conclusion / 风险与结论

- **验收结论**：**`Accepted`**（`A01`–`A03` 与 `D01`–`D02` 全部满足，无阻塞项；本验收未修改业务/脚本/测试源码，未触碰宿主机应用，未执行 `git commit` / `git push`）。
- **低优先级观察项（非阻塞，供 Flow 3.2 `conflua-gate` 参考）**：
  - `HttpReqHeadPayload` / `HttpRespHeadPayload` / `WsOpenPayload` 的 `headers: Vec<Vec<String>>` 当前使用 `#[serde(default)]`（可容忍字段缺失，但若对端显式发送 `"headers": null` 会反序列化失败）；Go 侧与当前测试均发送 JSON 数组 `[]`，在 Flow 3.2 实现 `conflua-gate` 时保持始终序列化为数组（或在需要容忍历史 nil 切片时补充 null-as-empty 反序列化器）即可。
