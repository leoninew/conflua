# Task / 子任务 T01：backend-activity-stream-core

最后修改时间: 2026-12-15 20:44:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261215-member-activity-drawer.md`（`Accepted`）
  - 总计划：`docs/plan/20261215-member-activity-drawer.md`（任务 `T01`，方案修订 `r1`）
- 交付与验收：落地后端统一结构化事件 DTO、升级 `SessionTerminalHub` 为单源有界结构化缓冲、实现跨四运行时的 Conflua MCP 语义化摘要器与纯事件 → ANSI 兼容渲染器、升级 WS 路由支持 `?format=events` 并向后兼容 `?format=ansi`，补全单元与线程测试（验收编号：`A01`、`A03`、`A05`）。
- 工作范围与直接依赖：
  - **直接前置任务**：无（基线 `8b5c02f`，与 `T03` 目录完全隔离可并行）。
  - **可写文件范围**（仅限以下后端核心与测试文件，严禁修改 `web/`、`infrastructure/{codex,acp,claude}/` 与 `bootstrap/`）：
    - `src/conflua/application/dto/terminal.py`
    - `src/conflua/application/terminal/ports.py`
    - `src/conflua/application/terminal/service.py`
    - `src/conflua/infrastructure/terminal/__init__.py`
    - `src/conflua/infrastructure/terminal/hub.py`
    - `src/conflua/infrastructure/terminal/ansi.py`
    - `src/conflua/infrastructure/terminal/conflua_mcp.py`（新增）
    - `src/conflua/infrastructure/terminal/dependencies.py`
    - `src/conflua/interfaces/http/terminal/routes.py`
    - `tests/unit/infrastructure/terminal/test_hub.py`
    - `tests/unit/infrastructure/terminal/test_conflua_mcp.py`（新增）
    - `tests/unit/application/test_terminal_service.py`
    - `tests/thread/test_terminal_thread.py`
  - **共享约束**：
    - 严格遵守总计划冻结的 11 种 `TerminalActivityEvent` camelCase JSON 线格式、`ConfluaMcpSummary` 结构与 WS `ready`/`snapshot`/`event` 帧格式；
    - 遵守 `docs/design/backend-architecture.md`：`application` 不导入 `infrastructure` 或 FastAPI，`interfaces` 不导入 `infrastructure`；
    - **过渡期全仓可构建约束**：在 `T02` 尚未切换 `codex`/`acp`/`claude` 适配器之前，`SessionTerminalHub` 与 `TerminalSubscription` 必须平滑兼容既有 `append(session_id, bytes)` / `seed_if_empty(session_id, bytes)` / `initial_bytes` 调用方，保证 `T01` 独立交付时全量 `mypy` 与 `pytest` 100% 绿灯（旧字节兼容桥接将在 `T02` 完成四运行时迁移后统一收口）。
- 技术方案与检查：
  1. **事件 DTO 与安全裁剪（`application/dto/terminal.py`）**：
     - 定义 `TerminalEvent` / `TerminalActivityEvent`（frozen dataclass + `to_wire()` 产出总计划约定的 camelCase 字典）、`TerminalFileChange`、`TerminalPlanEntry`、`ConfluaMcpSummary`、`TerminalStreamFormat = Literal["events", "ansi"]`；
     - 在 `infrastructure/terminal/ansi.py` 保留并扩展控制字符净化、UTF-8 字节边界裁剪（`input` 上限 `8 KiB`、`output`/`prompt`/单步总 `diff` 上限 `16 KiB`、`files` / `entries` 上限 `128` 项）以及 `render_event_to_ansi(event)` 纯函数渲染器（支持为 `format=ansi` 客户端即时将结构化事件转回可读 ANSI 字节流）。
  2. **结构化 `SessionTerminalHub`（`infrastructure/terminal/hub.py` & `application/terminal/ports.py`）**：
     - 内部以单一环形缓冲存储条目（结构化事件为主，并兼容 `T02` 前过渡期的 raw ANSI chunk），由 Hub 在锁内分配会话内单调递增 `seq`（从 1 起）与 UTC `ts`；
     - 保持 `max_session_bytes = 512 * 1024`（按序列化 JSON UTF-8 字节计数淘汰头部旧事件）、`max_sessions = 64`（LRU，仅淘汰无订阅者会话）、`subscriber_queue_size = 256`（慢订阅者丢旧保新绝不阻塞生产线程）；
     - 原子提供 `append_event(session_id, event)`、`append_events(session_id, events)`、`seed_events_if_empty(session_id, events)`、`subscribe_events(session_id)`（在单锁内原子快照历史事件 + 注册订阅），并确保 `close_all()` 唤醒所有阻塞消费者。
  3. **Conflua MCP 语义化摘要器（`infrastructure/terminal/conflua_mcp.py`）**：
     - 提供纯函数 `summarize_conflua_mcp(tool_name, *, server=None, title=None, arguments=None, output=None, error=None) -> ConfluaMcpSummary | None`；
     - 跨 Codex（`server == "conflua"`）、Claude（`mcp__conflua__*`）、ACP（`MCP Tool <tool>` / `conflua.<tool>` / `conflua:<tool>` / `requestId=req_*` 特征 + 已知工具白名单）识别 Conflua MCP 调用；
     - 从 `arguments` 与解包后的结果 JSON（支持纯 JSON 字符串、MCP `content[].text` 包裹的 JSON）提取 `message_publish`、`message_get`/`publication_get`、`member_context`/`message_list`、`member_catalog`/`member_tree`、`task_*`、`member_*`、`channel_*`、`queue_*`、`image_upload` 及通用兜底的结构化 `actionKey` + `fields`，全部异常静默兜底不抛错。
  4. **WS 路由升级（`interfaces/http/terminal/routes.py` & `application/terminal/service.py`）**：
     - 路由签名保留 `/channel/{channel_id}/member/{member_id}/terminal/stream`，增加可选查询参数 `format: TerminalStreamFormat = "ansi"`（非法值自动回退 `"ansi"` 或返回 `4400` 约定错误，保持与 `peer_proxy.py` 兼容）；
     - `format == "events"`：先发 `{"type": "ready", "protocol": "events", "runtime": ..., "sessionId": ..., "hasHistory": bool(snapshot)}`，快照非空时按每帧上限 `256 KiB` 分片发 `{"type": "snapshot", "events": [...]}`，随后逐条发 `{"type": "event", "event": ...}`；
     - `format == "ansi"`：先发 `{"type": "ready", "protocol": "ansi", "runtime": ..., "sessionId": ..., "hasHistory": ...}`，再发送 ANSI 二进制快照与实时增量帧；
     - 保持原有错误帧、close code（`4404`/`4409`/`4400`/`4429`/`4503`）、并发上限释放及 `ping`/`pong` 行为不变。
  5. **测试与检查入口**：
     - 补齐 `test_hub.py`（结构化事件环形裁剪、单调 `seq`、`seed_events_if_empty` 实时优先、LRU、慢订阅者丢旧保新）、`test_conflua_mcp.py`（覆盖 Codex/ACP/Claude 三种命名形态与主要 Conflua MCP 工具成功/失败/畸形 JSON 兜底）、`test_terminal_service.py`、`test_terminal_thread.py`（并发原子快照订阅与 `close_all`）；
     - 遵守 `docs/design/backend-architecture.md` 测试边界（不新增 HTTP/WS 端到端或子进程测试，仅测核心纯逻辑、Hub、Service 与线程并发）；
     - 执行：
       - `uv run --locked --no-sync mypy src tests`
       - `uv run --locked --no-sync ruff check .`
       - `uv run --locked --no-sync ruff format --check .`
       - `uv run --locked --no-sync pytest tests/unit/infrastructure/terminal tests/unit/application/test_terminal_service.py tests/thread/test_terminal_thread.py`
       - `uv run --locked --no-sync pytest tests/unit`
  6. **风险提示**：
     - 注意 `test_terminal_service.py`、`test_codex`、`test_acp_terminal.py`、`test_protocol.py` 在 `T01` 交付时均依赖旧字节写入接口，请勿提前删掉过渡兼容方法；
     - `snapshot` 分片发送时确保事件严格保持 `seq` 升序，且 `snapshot` 期间新到的实时事件不丢不重。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `docs/plan/20261215-member-activity-drawer.md`（`r1`），频道任务 `T2`（`0SHPM11MR010Q`），分配编号 `A01-T01`，执行者 `后端开发`（`0SHPN3CYM0209`），授权依据频道 `0SHPE6MT4019G` `seq: 5`
- 工作区、基线和前置版本：`D:/SourceCodes/mywork/conflua-1215`，基线 `8b5c02f`，无前置交付依赖
- 回报位置与渠道：写入本文档「进展与交付」章节，并在 Conflua 频道 `0SHPE6MT4019G` 定向回报主责 `产品`（`0SHPEARGW02KP`）
- 接收记录：2026-12-15 20:46:00，后端开发（`0SHPN3CYM0209`）已接收 `A01-T01`（频道任务 `T2` / `0SHPM11MR010Q`），确认基线 `8b5c02f`（分支 `conflua/1215`）及文件边界与契约约束，开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成全部实施与自检（无阻塞，待主责审查验收并放行 T02）。
- 交付：
  - `src/conflua/application/dto/terminal.py`：定义冻结契约的 11 种 `TerminalActivityEvent` frozen dataclass（含 camelCase `to_wire()`）、`TerminalFileChange`、`TerminalPlanEntry`、`ConfluaMcpSummary`、`TerminalStreamFormat` 及 `OpenedMemberActivityStream`。
  - `src/conflua/application/terminal/ports.py` & `src/conflua/application/terminal/service.py`：新增 `TerminalEventSubscription` 与 `TerminalStreamHub.subscribe_events` 协议；`SessionTerminalService` 新增 `open_events()` 并与既有 `open()` 共享并发连接配额（`max_subscriptions`）及 `close_all()` 生命周期，零破坏兼容过渡期调用方。
  - `src/conflua/infrastructure/terminal/ansi.py`：保留全部既有 ANSI 工具函数，新增控制字符净化、UTF-8 字节边界裁剪、`sanitize_event()`（落实 `input <= 8 KiB`、`output`/`prompt`/总 `diff <= 16 KiB`、`files`/`entries <= 128` 与 `truncated` 标记）以及纯函数 `render_event_to_ansi()` / `render_events_to_ansi()` / `AnsiEventStreamRenderer`。
  - `src/conflua/infrastructure/terminal/conflua_mcp.py`（新增）：实现跨 Codex（`server=="conflua"`）、Claude（`mcp__conflua__*`）与 ACP（`conflua.*`/`conflua:*`/`MCP Tool <tool>`/`requestId=req_*` 响应特征 + 52 个已知 Conflua 工具白名单）的 `summarize_conflua_mcp()` 纯规则摘要器，输出国际化中立的 `actionKey + fields`（不硬编码中文），所有畸形入参/出参静默兜底不抛错；已与 `web/src/services/terminal/confluaMcpSummary.ts` 及 `activityEvents.ts` 逐字段对齐。
  - `src/conflua/infrastructure/terminal/hub.py` & `__init__.py`：升级 `SessionTerminalHub` 为单锁统一有界环形缓冲（`512 KiB/会话`、`64 会话 LRU`、`256 队列` 慢订阅者丢旧保新），锁内分配会话单调递增 `seq` 与 UTC `ts`，提供原子 `append_event` / `append_events` / `seed_events_if_empty` / `subscribe_events`；结构化事件同步实时渲染推送给 ANSI 订阅者，同时平滑保留过渡期 `append(session_id, bytes)` / `seed_if_empty(session_id, bytes)` / `initial_bytes` 兼容。
  - `src/conflua/interfaces/http/terminal/routes.py`：WS `/channel/{channel_id}/member/{member_id}/terminal/stream` 新增查询参数 `format`（`"events"` / `"ansi"`，缺省及非法值安全回退 `"ansi"`），`ready` 帧携带 `protocol`；`events` 模式按单帧上限 `256 KiB` 分片发送 `snapshot`（`build_snapshot_frames` 保序不丢不重）并逐条推送 `event` JSON 帧；`ansi` 模式保持二进制帧及既有错误码与 `ping`/`pong` 行为不变；严格遵守分层依赖（未导入 `infrastructure`）。
  - 测试：`tests/unit/infrastructure/terminal/test_hub.py`、`tests/unit/infrastructure/terminal/test_conflua_mcp.py`（新增）、`tests/unit/application/test_terminal_service.py`、`tests/thread/test_terminal_thread.py` 补全结构化事件契约、安全裁剪、ANSI 渲染、Conflua MCP 跨运行时摘要、快照分片、服务共享配额与并发原子快照/唤醒测试。
- 版本和证据：工作区 `D:/SourceCodes/mywork/conflua-1215`（分支 `conflua/1215`，基于 `8b5c02f`，未 `git commit`/`git push`，严格限定在 T01 许可文件范围内）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 451 source files`）
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .`：通过（`1050 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit/infrastructure/terminal tests/unit/application/test_terminal_service.py tests/thread/test_terminal_thread.py`：通过（`20 passed in 0.55s`）
  - `uv run --locked --no-sync pytest tests/unit`：通过（`1109 passed in 23.60s`）
  - `git diff --check`：通过（零空白/格式问题）
- 风险与未完成项：
  - `SessionTerminalHub` 中过渡期 `append(session_id, bytes)` / `seed_if_empty(session_id, bytes)` 桥接按计划保留，待 `T02` 完成四大运行时切换后由 `T02` 统一收口评估。
  - 注：工作区初始未初始化 `.venv`，已执行 `uv sync --locked --offline` 从本地缓存离线同步锁文件环境后再运行全部 `--locked --no-sync` 检查。
