# Intent / 意图：rust-conflua-protocol-crate

最后修改时间: 2027-01-01 00:38:00

## Review status / 审查状态

Accepted

## Background and goals / 背景与目标

- **所属阶段**：[Phase II 核心业务全 Rust 与 Tauri 原生化实施蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) — **阶段三 / Flow 3.1**（前置依赖：Flow 1.3，按主线顺序在 Flow 2.3 后推进）。
- **目标定位（对等实现）**：将公网隧道 v1 线协议、配对/设备认证载荷、13 种网关错误码与设备路由规则抽离为零重依赖的独立共享库 `crates/conflua-protocol`，与 `gate/protocol/v1/fixtures/*.json` 黄金向量实现 100% 字节级对等，并先将 `crates/conflua-remote` 切换为直接消费该 crate，同时保持与现网 Go `gate/` 100% 线协议互通。
- **现状问题**：`gate/protocol/v1/*.go` 与 `crates/conflua-remote/src/protocol.rs` 各自维护一份隧道帧、常量与错误规范，缺乏跨客户端/服务端的单一事实源。

## Scope / 范围

- **纳入本轮范围**：
  1. 新增工作区成员 `crates/conflua-protocol`（零数据库、零 Web 框架、零 GUI 依赖，仅依赖 `serde`、`serde_json`、`thiserror`）：
     - v1 二进制帧头（8 字节大端头：`version=1`、`FrameType` 25 种帧类型、`stream_id`、`flags` `FLAG_NONE/FLAG_FIN/FLAG_BINARY`）编解码与全部限流/超时常量（`MaxChunkBytes=65536`、`StreamWindowBytes=524288`、`MaxConcurrentStreams=64`、`MaxBodyBytes=262144`、`MaxUploadBytes=10485760`、`MaxWSMessageSize=16MiB`、`HeartbeatInterval=20s`、`HeartbeatTimeout=10s`、`PairingTTL=300s` 等）；
     - 全部强类型 JSON Payload 结构体（`AuthHello`/`AuthOk`/`AuthError`、`PairRequest`/`PairDecision`、`GrantRevoked`/`GrantRevokedAck`、`AccessCheck`/`AccessResult`、`DeviceAuthChallenge*`/`DeviceAuthExchange*`、`HttpReqHead`/`HttpRespHead`、`WsOpen`/`WsOpened`/`WsClose`、`StreamWindow`/`StreamReset`）及兼容辅助构造函数；
     - 13 种网关 `ErrorCode`、对应 HTTP 状态码与默认错误文案、`ErrorBody` 序列化、设备 ID 合法性校验（`serverDeviceId` 4..=32 字符、`clientDeviceId` 4..=64 字符，字符集 `[A-Za-z0-9_-]`）与目标设备路由解析（`X-Conflua-Device` 与 `device` query 参数冲突检测）；
  2. 在 `crates/conflua-protocol/fixtures/v1/` 落盘与 `gate/protocol/v1/fixtures/{errors,frames,pairing}.json` 逐字节一致的黄金测试向量，并在 `conflua-protocol` 单测中同时校验两处向量一致性（在 Flow 3.3 移除 Go `gate/` 前由单测防漂移）；
  3. 重构 `crates/conflua-remote/src/protocol.rs` 直接复用 `conflua-protocol` 的类型与编解码实现，消除重复帧实现，保持与 Go `gate/` 100% 互通。
- **明确不纳入范围**：
  - 不修改 `gate/` Go 源码或删除 `gate/protocol/v1/fixtures/`（留待 Flow 3.3）；
  - 不实现 `conflua-gate` 服务本身（留待 Flow 3.2）；
  - 不更改 `web/` 或 `Dockerfile*` 的 fixture 引用路径（留待 Flow 3.3 统一切换）。

## Acceptance criteria / 验收标准

- **A01（零重依赖且分层纯净）**：`cargo tree -p conflua-protocol` 不包含 `axum`、`tokio`、`sqlx`、`reqwest`、`tauri` 或任何业务 crate。
- **A02（黄金向量 100% 字节级对等）**：`crates/conflua-protocol` 单测完整覆盖 `errors.json`、`frames.json`、`pairing.json` 全部用例、25 种帧类型、非法版本/短帧/未知帧拒绝、设备 ID 与 `ResolveTargetDevice` 边界，并断言 `crates/conflua-protocol/fixtures/v1/*` 与 `gate/protocol/v1/fixtures/*` 逐字节一致。
- **A03（`conflua-remote` 消费切换零回归）**：`cargo test -p conflua-protocol -p conflua-remote --locked` 全绿；`tests/contract/test_remote_access_parity.py` 挂接真实 Go `gate` 全绿；`make check` 与 `make test` 全绿。

## Workload and decomposition / 工作量与拆分

- 单一计划实施（① 创建 `crates/conflua-protocol` 与全量黄金向量单测；② `conflua-remote` 切换消费并复跑远程访问单测与真实 Go `gate` 契约测试），不拆分 `docs/task/`。

## Questions and decisions / 未决问题与决定

无未决项，全部关键决策已拍板：

- **D01（零正则依赖校验）**：设备 ID 校验（`^[a-zA-Z0-9_-]{4,32}$` / `{4,64}`）直接使用纯字节遍历函数实现，避免给极薄协议 crate 引入 `regex` 体积开销。
- **D02（双份黄金向量防漂移守卫）**：在 Flow 3.1–3.2 并存期内，由 `conflua-protocol` 单测强制断言 `crates/conflua-protocol/fixtures/v1/*.json` 与 `gate/protocol/v1/fixtures/*.json` 逐字节相等，杜绝过渡期协议漂移；Flow 3.3 退役 Go `gate/` 后移除跨目录比对断言并保留 `crates/conflua-protocol/fixtures/v1/` 作为全仓唯一黄金向量真源。

## Risks and review / 风险与审查记录

- **风险**：JSON 字段名大小写（camelCase）或 `omitempty`（`skip_serializing_if = "Option::is_none"`）若与 Go 侧微小不一致可能破坏既有 Android/Web/Go Gate 互通，须严格由黄金向量与真实 Go `gate` 端到端测试双重锁死。
- **来源与审查**：属于 [Phase II 蓝图](../design/20270101-rust-tauri-phase2-roadmap.md) 阶段三 Flow 3.1，无待定项。
