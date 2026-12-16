# Task / 子任务 T02：cli-message-delete

最后修改时间: 2026-12-16 16:15:30

## Review status / 审查状态

Accepted

## Parent and scope / 父任务与范围

- 总意图与权威总计划：
  - 意图：`docs/intent/20261216-message-speech-and-delete.md`（`Accepted`）
  - 总计划：`docs/plan/20261216-message-speech-and-delete.md`（任务 ID：`T02`，频道任务 `T3`=`0SHYQXM3W03M5`，方案修订：`r1`）
- 交付与验收：
  - 交付：`ConfluaClient.message_delete`、`conflua message delete` CLI 命令、`plugins/conflua/skills/conflua/SKILL.md` CLI 表格更新、MCP 工具白名单不暴露 `message_delete` 的契约测试及接口/CLI 单测。
  - 验收归属：`A05`、`A06`（接口/CLI/Skill 部分）。
- 工作范围与直接依赖：
  - 直接前置任务：`T01`（需 `T01` 已验收通过，依赖 `DELETE /api/channel/{channel_id}/message/{message_id}` 路由与错误码契约）。
  - 允许修改文件范围：
    - `src/conflua/interfaces/_client_messages.py`
    - `src/conflua/interfaces/cmds/message.py`
    - `plugins/conflua/skills/conflua/SKILL.md`
    - 对应接口/CLI/MCP 单元测试（`tests/unit/interfaces/`）
  - 共享约束：不得修改 `web/` 及 `T01` 负责的后端业务/仓储/HTTP 路由文件；禁止将 `message_delete` 加入 `src/conflua/interfaces/mcp.py` 的 `READ_TOOLS`/`WRITE_TOOLS`。
- 技术方案与检查：
  1. 在 `src/conflua/interfaces/_client_messages.py` 新增 `message_delete(self, message_id: str | None = None, *, message_seq: int | None = None) -> ApiResult`，复用 `self._message_id(message_id, message_seq)` 校验二选一并按需解析序号，发送 `DELETE {channel_path}/message/{target_id}`；
  2. 在 `src/conflua/interfaces/cmds/message.py` 新增 `@message_commands.command("delete")`：
     - 支持位置参数 `MESSAGE_ID`（可选）与 `--message-seq`（`IntRange(min=1)`）二选一，以及 `@channel_id_option`；
     - 命令帮助文案明确“删除单条消息（按消息 ID 或 --message-seq，仅移除 Conflua 记录与未完成投递）”；
  3. 核对 `src/conflua/interfaces/mcp.py` 不暴露 `message_delete`；
  4. 更新 `plugins/conflua/skills/conflua/SKILL.md` 中消息管理的 CLI 列，补充 `conflua message delete`（不改动 MCP 列）；
  5. 补齐单元测试：
     - 按 `message_id` 删除成功与按 `--message-seq` 解析后删除成功；
     - 同时传入或同时省略 `message_id` 与 `--message-seq` 时报 `message_selector_invalid`；
     - 服务端返回 `404 message_not_found` / `409 channel_archived` 正确映射退出码与错误结构；
     - MCP 工具注册表不包含 `message_delete`；
  6. 检查入口：
     - `uv run --locked --no-sync mypy src tests`
     - `uv run --locked --no-sync ruff check .`
     - `uv run --locked --no-sync ruff format --check .`
     - `uv run --locked --no-sync pytest tests/unit/interfaces scripts/test_agent.py`
  7. 风险：确认 CLI `-o json` 在 `204 No Content` 下的输出格式与 `conflua task delete`、`conflua channel delete` 保持一致。

## Handoff and reception / 交接与接收

- 分配与授权：权威总计划 `r1` ｜ 分配编号 `A01-T02` ｜ 执行者 `后端开发`（`0SHYZ51AG01HW`） ｜ 授权依据：频道 `0SHYNFFS002J4` `seq: 5`
- 工作区、基线和前置版本：工作区 `D:/SourceCodes/mywork/conflua`，基线 `2ca823e`（`develop`）+ 已验收 `T01`（`A01-T01`）工作区变更
- 回报位置与渠道：本文件 `Progress and submission` 章节 + 频道 `0SHYNFFS002J4` 定向回报主责 `产品`（`0SHYNJ4T8023P`）
- 接收记录：2026-12-16 16:14:30 已由 `后端开发`（`0SHYZ51AG01HW`）按 `A01-T02` 接收，确认前置 `T01`（`A01-T01`）已验收且工作区 `D:/SourceCodes/mywork/conflua`（分支 `develop`）与总计划 `r1` 契约一致，已将频道任务 `T3`（`0SHYQXM3W03M5`）置为 `in_progress` 并开始实施。

## Progress and submission / 进展与交付

- 进展与阻塞：已完成 `T02`（`A01-T02`）全部代码、Skill 文档与契约单测实施及检查验证，无阻塞，未执行 `git commit`。
- 交付：
  - `src/conflua/interfaces/_client_messages.py`：新增 `ConfluaClient.message_delete(self, message_id: str | None = None, *, message_seq: int | None = None) -> ApiResult`，复用 `self._message_id(message_id, message_seq)` 校验二选一并按需通过 `GET /api/channel/{ch}/message/by-seq/{seq}` 解析消息 ID，向 `DELETE /api/channel/{ch}/message/{target_id}` 发请求；
  - `src/conflua/interfaces/cmds/message.py`：新增 `@message_commands.command("delete")`（`conflua message delete [MESSAGE_ID] [--message-seq SEQ] --channel-id CH`），帮助文案明确仅移除 Conflua 记录与未完成投递、不撤回智能体会话上下文；
  - `plugins/conflua/skills/conflua/SKILL.md`：仅更新「管理聊天室、频道、消息与任务」表格中「上下文与消息」行的 CLI 列为 `conflua message list/get/updates/delete`，MCP 列保持不变；
  - `src/conflua/interfaces/mcp.py`：未改动，核对确认 `READ_TOOLS` / `WRITE_TOOLS` 与实际注册工具均不包含 `message_delete`；
  - `tests/unit/interfaces/test_message_delete_interfaces.py`：新增 5 个单测用例，覆盖按 `message_id` 与 `--message-seq` 删除成功、二选一校验报 `message_selector_invalid`（退出码 `2`）、`404 message_not_found` 与 `409 channel_archived` 映射退出码 `3` 与标准错误结构、`-o json` 在 `204 No Content` 下的 `{"requestId": ..., "data": null}` 输出与 `conflua task delete` 一致、CLI `--help` 文案校验，以及显式断言 `READ_TOOLS`、`WRITE_TOOLS` 与 `create_mcp_server().list_tools()` 均不包含 `message_delete`。
- 版本和证据：
  - 工作区：`D:/SourceCodes/mywork/conflua`（分支 `develop`，基于基线 `2ca823e` + 已验收 `T01`，严格限定在 `T02` 授权可写文件范围内，未改动 `web/`、`T01` 文件或 `src/conflua/interfaces/mcp.py`）。
- 检查和验收：
  - `uv run --locked --no-sync mypy src tests`：通过（`Success: no issues found in 460 source files`）
  - `uv run --locked --no-sync ruff check .`：通过（`All checks passed!`）
  - `uv run --locked --no-sync ruff format --check .`：通过（`1077 files already formatted`）
  - `uv run --locked --no-sync pytest tests/unit/interfaces scripts/test_agent.py`：通过（`111 passed in 17.54s`）
  - `git diff --check -- src/conflua/interfaces/_client_messages.py src/conflua/interfaces/cmds/message.py plugins/conflua/skills/conflua/SKILL.md tests/unit/interfaces/test_message_delete_interfaces.py`：通过
- 风险与未完成项：
  - 已更新仓库内 `plugins/conflua/skills/conflua/SKILL.md`，本机插件目录同步（`uv run --no-project python scripts/refresh_plugin.py`）按总计划由 `T04` 整体验证阶段统一执行；
  - 频道任务 `T3` 保持 `in_progress` 待主责复核关闭。
