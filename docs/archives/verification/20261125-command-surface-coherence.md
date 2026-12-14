# Verification / 验证：CLI/MCP 命令面自洽与完整性

最后修改时间: 2026-11-25 09:44:47

## Review status / 审查状态

Accepted

## Intent alignment / 意图对齐

- 对齐 `docs/intent/20261125-command-surface-coherence.md`：CLI、MCP 和共享 client 已覆盖本轮纳入的 room/channel/topic、member/model/role、message/queue/activity、image 能力。
- 明确非目标 Codex attach/reconnect 未实现；HTTP 后端和前端未改动。

## Plan alignment / 计划对齐

- `docs/plan/20261125-command-surface-coherence.md` 的 T01-T04 按串行顺序集成，实际修改集中在接口适配、命令注册、MCP schema 和文档测试。
- 所有任务当前交付已在总计划登记为 accepted；共享 `ConfluaClient`、CLI 和 MCP 文件由当前主会话统一审查，未产生并行写入冲突。

## Task deliveries and integration / 子任务交付与集成

| ID | 当前有效交付版本 / 位置 | 必要检查与审查证据 | 集成与基线核对 | 验收归属与结果 |
| --- | --- | --- | --- | --- |
| T01 | 当前工作区 `client.py`、room/channel/topic/message CLI diff | client/CLI 定向测试、Ruff、mypy、全量测试 | 频道路径继续显式 `channel_id`，兼容 get 保留 | A01、A03、A04 通过 |
| T02 | 当前工作区 member/member_role CLI 与 client diff | MCP catalog、全量测试、Ruff、mypy | role 工具加入 unscoped 白名单，成员工具仍频道 scoped | A04 通过 |
| T03 | 当前工作区 queue/message/image CLI 与 client diff | multipart 行为测试、全量测试、Ruff、mypy | JSON 与 multipart 共用错误/request ID 处理，二进制不打印 | A03、A05 通过 |
| T04 | 当前工作区 `mcp.py`、skill/help、测试 diff | MCP catalog、全量测试、格式、diff check | 工具集合与 client 方法一致，文档说明未覆盖项 | A02、A06、A07 通过 |

## Actual diff summary / 实际差异摘要

- `ConfluaClient` 增加资源生命周期、成员控制/模型、角色、活动/消息更新/队列单消息清理、图片上传/定位和 multipart 编码。
- Click 增加 room/channel/topic/member/message/queue 命令，并新增 `image` 与 `member-role` 命令组；兼容 room get/metadata 文案改为频道语义。
- MCP 增加对应 typed tool catalog，区分频道 scoped 与全局 role/room/channel 管理工具，并更新 annotations。
- 更新仓库 help、用户级 Conflua skill 和 SpecFlow 过程文档。

## Expected vs actual changed files / 预期与实际修改文件对比

- 预期的 client、CLI、MCP、测试、help 和 SpecFlow 文件均已覆盖。
- 额外新增 `src/conflua/interfaces/cmds/image.py` 与 `member_role.py`，这是将新增能力保持为独立 Click 命令组所需的局部拆分。
- 用户级 skill 缓存 `C:/Users/wangm25/.codex/plugins/cache/conflua-local/conflua/0.1.0/skills/conflua/SKILL.md` 已同步，但不在仓库工作区状态中。

## Acceptance criteria checklist / 验收标准检查清单

- [x] A01：client/CLI 覆盖本轮 HTTP 资源，频道资源显式传 channel ID。
- [x] A02：MCP 工具目录、typed schema 和全局/频道作用域一致。
- [x] A03：snapshot 命名与频道作用域修正，publish 空目标本地拒绝。
- [x] A04：room/channel/topic/member/model/role 管理入口可用。
- [x] A05：activity、message updates、queue message delete、image upload/read 入口可用并有测试。
- [x] A06：skill/help 记录完整工作流、未知写入结果、队列/历史投递区别及 attach/reconnect 非目标。
- [x] A07：项目检查命令通过，实际风险和未运行项已记录。

## Test / command results / 测试 / 命令结果

- `uv run --locked --no-sync pytest -q tests/unit/interfaces/test_cli_client.py tests/unit/interfaces/test_mcp_catalog.py`：28 passed。
- `uv run --locked --no-sync pytest -q`：518 passed。
- `uv run --locked --no-sync mypy src`：Success, no issues found in 191 source files。
- `uv run --locked --no-sync ruff check src tests`：All checks passed。
- `uv run --locked --no-sync ruff format --check src tests`：252 files already formatted。
- `git diff --check`：通过。
- `conflua --help`、`room --help`、`member-role --help`、`image --help`：命令均可发现。

## Missed or expanded scope / 遗漏或扩大的范围

- 未实现 Codex attach/reconnect，符合用户明确的本轮非目标。
- 未运行真实 Codex daemon、真实图片存储 E2E；前一轮 session creation E2E 证据仍适用于会话创建链路，本轮只增加接口适配。

## Risks / 风险

- 图片读取是二进制 HTTP 端点，CLI/MCP 只返回 URL，不验证实际下载内容；真实存储配置下应另做一次 E2E。
- 不同共享 daemon 版本可能继续返回 `unknown`/`session_not_connected`；入口保留诊断语义，不自动重复创建。
- 破坏性命令映射现有服务端行为，调用者仍需确认 room/channel/queue 作用域。

## Incomplete items / 未完成事项

无本轮目标内未完成项。真实图片 E2E 和 attach/reconnect 作为后续工作，不影响本轮验收。

## Conclusion / 结论

本轮 CLI/MCP 命令面已与现有 Conflua HTTP 能力在纳入范围内对齐，资源作用域、发布目标校验和 MCP schema 具备一致行为，检查结果支持交付。
