# 任务 T01：补齐近期功能的 MCP 注解与 Conflua Skill 文档对齐
最后修改时间: 2026-11-29 16:03:30

## 审查状态

Accepted & Reviewed（2026-11-29 16:03 架构独立复审通过，`MS01-20261129-dev1-01` 验收完成）。

## 背景与评估结论

对近期三项主要功能（`2575119` 可用模型筛选与会话模型快照、`ecd0040` 归档频道可选关闭无其他活跃绑定的关联会话、当前工作区 Antigravity 离线状态与单成员会话恢复）逐一核对了 `src/conflua/interfaces/mcp.py` 与 `plugins/conflua/skills/conflua/SKILL.md`，发现：

1. **MCP 工具与 instructions 已全部覆盖（45 个工具均已对齐），仅 `ToolAnnotations` 存在 3 处遗漏**：
   - `channel_archive` 与 `member_group_delete` 默认会调用底层运行时关闭不再被引用的会话，与 `member_remove`/`session_close` 同属触达外部世界的写操作，但 `open_world_hint` 漏列了这两个工具；
   - `member_resume` 对已在线/忙碌成员幂等返回不打断轮次，`idempotent_hint` 可补入 `member_resume`。
2. **`plugins/conflua/skills/conflua/SKILL.md` 存在 3 处功能遗漏 + 1 处过时事实错误**：
   - **遗漏 1（可用模型筛选，`2575119`）**：
     - `session_models` 表格（约第 39 行）未说明 `include_all=True` / CLI `--all`（默认仅返回允许模型，查全量需传 `include_all=true` / `--all`）；
     - `preferences_update` 表格与说明（约第 63 行）未包含 `codex_models` / `antigravity_models`（传 `[]` 恢复全部可用）与 CLI `--codex-models` / `--antigravity-models`（逗号分隔，空串恢复全部）。
   - **遗漏 2 + 事实错误（归档频道关闭未绑定会话，`ecd0040`）**：
     - 第 54 行仍误写「关闭前服务端会复核全部绑定（含归档频道）」，与当前行为（**仅复核活跃频道绑定**，归档频道不再阻止关闭）矛盾；
     - 第 87、92 行 `channel_archive` 未说明默认 `close_session=True`（关闭不再绑定其他活跃频道的会话）、`close_session=False` / CLI `--no-close-session` 保留会话，以及部分关闭失败返回 `channel_archive_partial`（`outcome: partial` + `sessionCloseFailures`）的排查方式。
   - **遗漏 3（Antigravity 离线态与单成员会话恢复，当前 `T01`）**：
     - 成员表格（约第 37–50 行）和正文未列出 `member_resume(channel_id=CH, member_id=M)` 与 CLI `conflua member resume M --channel-id CH`；
     - 未说明 Antigravity 重启后未建立托管连接时呈现 `offline`（离线）而非假空闲，以及 `member_resume` 幂等不打断在线/忙碌轮次、对已归档/失效会话明确报错且不静默新建替代会话的边界。

## 范围与文件

- `plugins/conflua/skills/conflua/SKILL.md`：按上述 3 项遗漏与 1 项事实错误精准修订（保持原有简洁、面向判断的技术文档风格，不堆砌废话、不臆造不存在的参数或工具）。
- `src/conflua/interfaces/mcp.py`：
  - `open_world_hint` 补入 `"channel_archive"`、`"member_group_delete"`；
  - `idempotent_hint` 补入 `"member_resume"`。
- `tests/unit/interfaces/test_mcp_catalog.py`：补充针对 `channel_archive` / `member_group_delete` 的 `open_world_hint` 及 `member_resume` 的 `idempotent_hint` + `open_world_hint` 断言。
- **非目标与隔离约束**：
  - 不修改业务行为、不增删 MCP 工具、不改插件版本号，不自动执行 `make install` 修改用户全局目录；
  - 严禁触碰 `.env.dev` 及其他频道未跟踪的 `docs/*/20261129-member-session-terminal*`；
  - 严禁执行 `git add` / `git commit` / `git push`。

## 检查门禁

- 后端（Windows 统一加 `--locked --no-sync`）：
  - `uv run --locked --no-sync mypy src tests migrations`
  - `uv run --locked --no-sync ruff check .`
  - `uv run --locked --no-sync ruff format --check .`
  - `uv run --locked --no-sync pytest tests/unit/interfaces/test_mcp_catalog.py`
- 插件校验与补丁格式：
  - `agy plugin validate plugins/conflua`
  - `git diff --check`

## 交接依据

- 分配与授权：频道 `seq: 220`、`seq: 221` 用户直接授权；基线：`ecd0040` + 已验收的 `20261129-antigravity-presence-and-member-resume` 工作区快照；执行者：`开发1`（`0SCCFQ5M400X4`）；分配编号：`MS01-20261129-dev1-01`。
- 可写回报位置：本文「接收与进展」「交付与审查」章节。
- 回报渠道：完成后通过 Conflua 频道 `0SCCF2HWM02MZ` 的 `message_publish` `@架构`（`0SCCZAP1M01ZR`）汇报交付摘要。

## 接收与进展

- `开发1` 已接收 `MS01-20261129-dev1-01`，按频道 `seq: 224` 的范围补齐三处 MCP 注解及断言，并同步仓库中的 Conflua Skill。

| 时间 | 分配编号 / 执行者 | 接收、进展或阻塞 | 证据 / 回报位置 |
| --- | --- | --- | --- |
| 2026-11-29 15:59:06 | `MS01-20261129-dev1-01` / 开发1 | 核对分配编号、独占文件与共享工作区基线 `ecd0040` 加已验收的会话恢复改动，接收实施。 | 频道 `seq: 224` |

## Delivery and review / 交付与审查

- `MS01-20261129-dev1-01` 基于 `ecd0040` 和已验收的会话恢复工作区提交复审。交付位置为本任务指定的三个文件及本文。
- `channel_archive` 和 `member_group_delete` 标记 `open_world_hint`。`member_resume` 标记 `idempotent_hint`，测试覆盖这三处标记及 `member_resume` 原有的 `open_world_hint`。
- 仓库 Skill 补齐模型筛选与清空限制、频道归档时保留会话与部分失败处理，以及 Antigravity 离线状态和恢复原会话。关闭会话前的绑定检查范围修订为活跃频道。
- `uv run --locked --no-sync mypy src tests migrations` 通过（299 个文件）。相同前缀下的 `ruff check .`、`ruff format --check .`（581 个文件）和 `pytest tests/unit/interfaces/test_mcp_catalog.py`（6 项）均通过。`git diff --check` 通过。
- `agy plugin validate plugins/conflua` 通过。校验器识别 1 项 Skill 和 1 项 MCP 服务，并报告现有 Claude Code `.mcp.json` 不被 Antigravity 加载的兼容性警告，以及未配置图标的提示。插件配置属于本次交付范围之外。
- 架构复审验收（2026-11-29 16:03，`accepted`）：已逐行核对 `SKILL.md`、`mcp.py` 与 `test_mcp_catalog.py` diff，独立复跑 `mypy`（299 files, 0 issues）、`ruff check .`、`ruff format --check .`（581 files）、`pytest tests/unit/interfaces/test_mcp_catalog.py`（6 passed）、`agy plugin validate plugins/conflua` 与 `git diff --check` 全绿，零越界。
