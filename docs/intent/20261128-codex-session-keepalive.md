# Intent / 意图：Codex 共享会话长连接订阅保活（避免空闲自动卸载）
最后修改时间: 2026-11-28 17:09:00

## Review status / 审查状态

Accepted（111.5s 对照实验已证实 Case B 长连接保活完全有效；用户已确认按 Case B 形式开工实施）。

## Background and goals / 背景与目标

- **问题现象（2026-11-28 实测）**：在 `p1` 频道（`0SC5N2VHG01B6`）中通过 Conflua 新建的 Codex 成员 `u1`（会话 `01a2213b-d293-7f70-9335-c9e693ab0e43`，模型 `gpt-6.1-terra`）在 `16:18`–`16:22` 正常完成 4 次投递与 3 次回复后，未收到任何关闭请求也无报错，但在上轮结束（`16:22:09.512`）约 **61 秒** 后（`16:23:11.409`）变为 `unknown`（`daemonStatus: "not_loaded"`），导致后续消息（`seq=11/12`）持续卡在 `pending` 重试。
- **已验证根因**：
  1. 核查本机 `codex 0.172.0` 的 `app-server` 启动项、`codex features list` 及全部 331 份协议 JSON Schema（`ThreadStartParams`、`ThreadResumeParams`、`ThreadUnsubscribeParams`），确认不存在用于关闭空闲卸载或设置 idle TTL 的 `thread/start` / `config.toml` 参数。
  2. 共享 Codex daemon（`codex app-server --managed-daemon`）基于**活跃客户端订阅（subscriber）**管理线程驻留；当前 [`ProxyRpc`](file:///D:/SourceCodes/mywork/conflua/src/conflua/infrastructure/codex/rpc.py) 每次 RPC 都是短连接（用完即断开），导致 Conflua 新建的 Codex 线程处于 0 订阅状态，空闲约 60 秒即被 daemon 自动卸载为 `notLoaded`。
- **核心目标**：
  - 让 Conflua 通过常驻的 Codex 代理长连接保持对目标 Codex 会话的活跃订阅（发完不断开），避免 Conflua 创建的 Codex 会话在无终端 TUI 附着时因空闲 ~60 秒被共享 daemon 自动卸载而掉线。
  - 在长连接上建立后台读循环持续消费 daemon 推送的通知、明确响应非交互服务端请求（避免阻塞或缓冲区背压），并在成员移除/关闭或 Conflua 服务退出时通过 `thread/unsubscribe` 与连接清理有序释放资源。

## Non-goals / 非目标

- **不主动干预已断开的历史会话**：已经处于 `notLoaded` / `unknown` 状态的旧会话（例如当前的 `u1`）保持现状，不自动批量拉起或修改其状态。
- 不改变 Codex 共享 daemon 本身的运行方式，不引入额外的独立 Codex 引擎进程。
- 不改动 Antigravity（`agy`）托管会话的现有 ACP 机制。

## Scenarios / 场景

1. **Conflua 新建 Codex 成员长期驻留**：用户通过 Web/CLI/MCP 在频道新建 Codex 成员，成员回复一轮后闲置超过 60 秒（甚至数分钟/数小时），状态仍保持 `available`（`idle`），后续人类或 Antigravity/Codex 同伴随时 @ 它均可直接投递并响应。
2. **后台流式事件持续消费**：Codex 成员执行较长轮次（产生大量文本增量、工具调用与状态通知）时，Conflua 的常驻连接持续消费推送不发生缓冲区堆积或卡死。
3. **受限权限策略下的服务端请求处理**：当用户在设置页将 Codex 权限配为 `workspace-write` 或 `read-only`（`approvalPolicy="on-request"`）时，常驻订阅连接收到 daemon 转发的审批类请求能按明确策略响应，不挂起连接。
4. **移除成员 / 关闭会话 / 服务关闭**：关闭或移除成员释放订阅（`thread/unsubscribe` / `thread/archive`）；Conflua 进程优雅关闭时同步关闭常驻代理连接，不残留僵尸 `node`/`codex` 子进程。
5. **代理连接异常断开恢复**：当共享 daemon 重启或常驻代理连接意外断开时，能感知断连并在下次操作或重连路径安全重建，不静默卡死。

## Acceptance criteria / 验收标准

- A01：通过 Conflua 新建的 Codex 会话在无外部 TUI 附着、空闲超过 90 秒后，在共享 daemon `thread/loaded/list` 中仍保持已加载，Conflua 侧状态保持 `available`，后续投递可直接送达并完成回复。
- A02：常驻代理连接具备后台读循环，能持续消费 daemon 通知且安全处理服务端请求，无管道阻塞、内存持续增长或并发调用串号问题。
- A03：移除成员/关闭会话正确释放线程订阅；Conflua 优雅退出后无残留 `codex app-server proxy` 子进程。
- A04：Codex 对齐 Antigravity 恢复体验——对 Conflua 绑定且未归档的 Codex 会话，在服务热重载/代理重连后自动通过 `thread/resume(excludeTurns=True)` 续订；在巡检、发消息或读模型遇到 `notLoaded` 时按需自动 `thread/resume(excludeTurns=True)` 拉起并订阅（仅排除已 `archived` 的会话）。
- A05：`GET /api/room/channel-message-heads` 随响应头 `X-Conflua-Active-Agents` 告知全站活跃频道是否存在有效 Agent 会话（`available`/`busy`）；前端在无有效会话时自动暂停 5 秒轮询，在添加/绑定成员、切换路由或切回前台时立即唤醒刷新并按最新状态决定是否继续轮询。

## Workload and decomposition / 工作量与拆分

- **工作量与复杂度**：中等偏小。核心改动高度集中在 `src/conflua/infrastructure/codex/`（将短连接 `ProxyRpc` 演进或扩展为带后台读循环的常驻代理连接/订阅管理器，并接入 `CodexDriver.create_session`、`close_session`、`close` 及对应单元测试）。
- **技术风险**：主要关注 WebSocket 并发读写线程安全、长连接异常重连与通知消费背压、以及服务重启后的续订策略。
- **是否拆分 task**：不适用（除非后续确认要一并增加 Web 端显式「恢复会话」交互，届时再按前后端拆分）。

## Questions and decisions / 问题与决策

- **已确认决策**：
  - **实施形式**：采用 **Case B（服务端常驻多路复用代理长连接）**——Conflua 服务端维持一条不断开的 `codex app-server proxy` 长连接并统一复用其执行 RPC 与 `thread/start` 订阅，既保证新建 Codex 会话持续驻留不掉线，又省去频繁冷启动代理子进程的开销；短连接 `ProxyRpc` 保留给一次性本机 CLI 查询（`codex_local`）和既有单元测试。
  - **已断开旧会话边界**：已经处于 `notLoaded` / `unknown` 的历史会话（如 `p1` 中的 `u1`）保持断开，不自动恢复或干预。
  - **保活与重启边界**：Conflua 运行期内通过常驻长连接保活全部由该连接发起的 Codex 会话，成员关闭会话时经 `thread/archive` 卸载并释放，服务优雅退出时在 `CodexDriver.close()` 统一关闭常驻代理子进程；服务重启后不隐式批量拉起历史 `notLoaded` 会话（遵循 Conflua 既有不自动 resume 任意外部会话的安全边界）。

## Risks / assumptions / 风险 / 假设

- **已实测验证（2026-11-28 111.5s 对照实验，codex `0.172.0`）**：
  - Case A（短连接 `thread/start`、0 轮后断开）：在空闲 ~60s 时被 daemon 卸载且无 rollout（`thread not loaded`）；
  - Case A2（短连接 `thread/start` + 1 轮完成后断开）：在空闲 ~55.7s 时被 daemon 卸载为 `notLoaded`；
  - Case B（保持 `ProxyRpc` 长连接不断开并消费通知）：全程 111.5s 始终保持 `idle` 且在 `thread/loaded/list` 中，与终端持续运行的 `codex` CLI 行为完全一致。
- **风险**：如果共享 daemon 自身重启，订阅连接断开后线程内存态仍会丢失，需结合上述“待确认问题 2”明确重启恢复预期。

## User review notes / 用户审查记录

- 2026-11-28 16:46：用户触发 `/specflow:specflow` 记录问题，明确要求已断开会话不处理。
- 2026-11-28 17:05：完成 111.5s A/A2/B 对照实测，验证短连接（A/A2）均在 ~55–60s 被卸载，长连接（B）全程 111.5s 稳定 `idle`。
- 2026-11-28 17:07：用户确认按 Case B 形式开工并记录分析过程，意图标记 `Accepted` 进入 Plan 与 Implementation。
- 2026-11-28 19:52：实测发现 `uvicorn --reload` 热重载关闭旧代理连接后新连接未补订阅会导致 60s 后卸载；用户确认将两项改进一并纳入本文档并实施：（1）Codex 对齐 Antigravity 策略，热重载/重连自动 `thread/resume(excludeTurns=True)` 续订，且未归档 `notLoaded` 绑定会话按需自动 `thread/resume` 拉起；（2）`channel-message-heads` 按全站活跃会话状态自动启停 5 秒轮询（方案 A）。
