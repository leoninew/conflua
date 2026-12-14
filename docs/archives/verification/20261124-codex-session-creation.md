# Verification / 验证：创建指定模型的 Codex 共享会话并加入聊天室

最后修改时间: 2026-11-25 00:41:29

## Review status / 审查状态

Accepted

## Intent alignment / 意图对齐

- 对照[意图](../intent/20261124-codex-session-creation.md)的 A01–A06，代码已提供共享 daemon `thread/start`、频道作用域创建并入会、CLI、MCP 和 skill 的统一入口。
- A07 已完成受控真实端到端验证：指定模型 `sub2api/gpt-6.1-terra`、工作目录 `d:\SourceCodes\mywork\conflua`、房间 `0S9AKJ92KZZFC`、频道 `0SAZC4N40002R` 创建并加入成功，并通过聊天室消息确认新成员收到投递。
- 非目标保持不变：不托管独立 daemon，不扫描 TUI 猜测身份，不对未知创建结果自动重试，不把模型输出当作成员加入成功依据。

## Plan alignment / 计划对齐

- 对照[总计划](../plan/20261124-codex-session-creation.md)，T01 → T02 → T03 → T04 已按依赖顺序集成到当前工作区。
- 实现复用现有 `ProxyRpc`、成员服务、频道目录校验、HTTP client 和 MCP 适配；未新增 migration，未改变已有 `member add` 和普通消息投递语义。
- 计划中的最终受控端到端检查已执行；真实外部创建产生的 session/member 保留，未自动删除、归档或重复创建。

## Task deliveries and integration / 子任务交付与集成

| ID | 当前有效交付版本 / 位置 | 必要检查与审查证据 | 集成与基线核对 | 验收归属与结果 |
| --- | --- | --- | --- | --- |
| T01 | 当前工作区 `src/conflua/infrastructure/codex/driver.py`、`src/conflua/application/members/sessions.py` 及对应测试 | `thread/start` 成功、拒绝、未知和元数据校验测试；全量单测、mypy、Ruff 通过 | T02 复用 `create_session` 和稳定的拒绝/未知异常；无重复 RPC 实现 | A01、A02：通过 |
| T02 | 当前工作区 `src/conflua/application/members/service.py`、`src/conflua/interfaces/http/rooms/routes.py`、DTO/错误处理及 `tests/integration/test_session_creation.py` | 成功、目录不匹配、加入冲突、partial 和 unknown 集成覆盖 | T01 的确认 session 身份先于成员写入；外部创建与 SQLite 写入边界明确 | A03、A06：通过 |
| T03 | 当前工作区 `src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/member.py`、`src/conflua/interfaces/cmds/codex.py` 及 CLI 测试 | 文本/JSON、频道参数、partial/unknown 恢复提示测试 | 复用 T02 HTTP 契约；`member add` 既有语义保持不变 | A04：通过 |
| T04 | 当前工作区 `src/conflua/interfaces/mcp.py`、`plugins/conflua/skills/conflua/SKILL.md` 及 MCP 测试 | 工具目录、必填参数、显式频道和恢复规则检查 | 复用 T03 client 方法；当前 MCP thread 不被当作新 session | A05：通过 |

所有 task 均已集成；上游变化未使下游交付过时，共享 client 和 HTTP 字段由主责会话统一复核。

## Actual diff summary / 实际差异摘要

- 新增共享 daemon `thread/start` 创建适配，原样传递完整模型和规范化工作目录，并校验返回的 session ID、cwd、provider、model 和状态。
- 新增频道作用域的创建并入会 API，区分成功、明确拒绝、未知结果和创建成功但成员写入失败的 partial 结果。
- 新增 `member create` 与 `codex session create` CLI；新增 MCP `member_create`；更新 Conflua skill 的目录发现、恢复和禁止盲重试规则。
- 新增并通过应用、driver、CLI、MCP 和 HTTP 集成测试；未修改数据库 schema 或消息投递状态机。

## Expected vs actual changed files / 预期与实际修改文件对比

- 预期的 driver/session、成员 DTO/service、HTTP route/error、CLI/client、MCP/skill 和相邻测试均已修改。
- 实际额外新增 `tests/integration/test_session_creation.py` 作为 HTTP 创建并入会契约测试，以及本验证报告；没有超出意图的产品范围变更。
- 工作区保留用户/当前任务已有的未提交改动，不执行提交、分支创建或清理。

## Acceptance criteria checklist / 验收标准检查清单

- A01：通过。共享 daemon `app-server proxy` 的 `thread/start` 创建返回并确认真实 session 元数据，不启动独立 daemon 或 TUI。
- A02：通过。绝对 cwd 按现有规范化规则校验，`sub2api/gpt-6.1-terra` 原样传递并确认。
- A03：通过。先创建外部 session，再写入频道成员；成员写入失败保留 `sessionId` 和 `recovery=member_add`。
- A04：通过。CLI 默认文本和 `-o json` 均返回稳定身份字段；已有绑定命令未改变。
- A05：通过。MCP `member_create` 显式要求 `room_id`、`channel_id`、`name`、`model`，skill 提供最短流程和恢复规则。
- A06：通过。模型拒绝、daemon 不可确认、cwd 不匹配、成员冲突和 partial 均有稳定结果边界；unknown 不自动重试。
- A07：通过。真实共享 daemon 创建 → 加入指定频道 → 聊天室消息投递已完成并收到 `received` 回执。

## Test / command results / 测试 / 命令结果

- `pytest tests/unit`：515 passed。
- `pytest tests/integration`：26 passed。
- `mypy src tests`：通过。
- `ruff check src tests`：通过。
- `ruff format --check src tests`：通过。
- `git diff --check`：通过。
- 真实 E2E：房间 `0S9AKJ92KZZFC`、频道 `0SAZC4N40002R`、模型 `sub2api/gpt-6.1-terra`、cwd `d:\SourceCodes\mywork\conflua`；session `01a20e69-9959-7d72-b810-c02101d5e3dc`，member `0SB00NP5R01FM`，话题 `0SAZC4N6M017F`，探测消息 `0SB00V3T0037J`，确认消息 `0SB0119KW02TN`（seq `676`），投递状态 `received`。
- 未运行前端浏览器验收；本次范围是后端、CLI、MCP 和 skill 创建能力，未修改前端。

## Missed or expanded scope / 遗漏或扩大的范围

- 无计划范围遗漏或扩大。
- MCP 暂未单独暴露“只创建会话”工具；该低层能力由 `codex session create` CLI 提供，高层 MCP 创建并入会路径已覆盖目标工作流。

## Risks / 风险

- 外部 Codex thread 创建与本地 SQLite 成员写入不是原子事务；partial 结果必须使用原 `sessionId` 恢复绑定。
- RPC 超时、断开或坏回执只能报告 unknown；调用者必须先查询原 session，不得盲目再次创建。
- 真实 E2E 证明当前机器和当前 daemon/model 配置可用，不保证其他 Codex 版本或机器的模型目录与 provider 行为完全一致。

## Incomplete items / 未完成事项

- 无阻塞的未完成事项。
- 真实创建的 session/member 按约定保留，后续清理或归档需要明确的用户操作，不由验证流程自动执行。

## Conclusion / 结论

通过。A01–A07 均有代码、自动化测试或真实 E2E 证据；指定模型、指定工作目录的共享 daemon 会话可以通过 CLI/MCP 易用入口创建，并加入指定 Conflua 房间和频道。当前工作区未提交 Git。
