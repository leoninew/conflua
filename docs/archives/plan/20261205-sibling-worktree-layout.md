# Plan / 计划：同级目录 Worktree 布局、可选短名与 CLI 辅助命令

最后修改时间: 2026-12-05 11:02:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 消息 `seq:32` 授权一次闭环实施。当前基线：`703e57e`（含本频道 `seq:25` 待提交的 Skill/MCP 精简改动）。

## Intent basis / 意图依据

- [意图](../intent/20261205-sibling-worktree-layout.md) A01–A05；频道 `0SEAGZ6R8008V` 消息 `seq:28`、`seq:30`、`seq:32`。

## Technical decisions / 技术设计与决策

1. **领域层同级 Worktree 规则（`src/conflua/domain/rooms/worktrees.py`）**：
   - `normalize_worktree_name(value: str) -> str`：去首尾空白并转小写，匹配 `^[a-z0-9](?:[a-z0-9_-]{0,46}[a-z0-9])?$`，拒绝 Windows 保留设备名，非法抛出 `RoomInputError(..., code="worktree_name_invalid")`。
   - `derive_worktree_slug(channel_name: str, *, now: datetime | None = None) -> str`：提取 ASCII 字母数字片段用 `-` 拼接并截断至 48 字符；若无有效 ASCII 或命中保留名，退化为 `wt-<MMDD>-1`（基于本地/UTC 日期）。
   - `candidate_worktree_slugs(base_slug: str, *, max_attempts: int = 99)`：依次产出基础短名及递增序号候选（若以 `wt-<MMDD>-1` 结尾则递增为 `-2`、`-3`...，否则追加 `-2`、`-3`...），总长不超过 48 字符。
   - `sibling_worktree_path(source_workspace_path: str, slug: str) -> str`：使用 `PureWindowsPath` / `PurePosixPath` 解析主仓目录，若位于根目录无父目录抛出 `RoomInputError(..., code="worktree_parent_required")`，返回规范化后的 `<parent>/<repo>-<slug>`。
   - `worktree_branch_name(slug: str) -> str`：返回 `f"conflua/{slug}"`。
2. **频道服务与 DTO（`dto/channels.py`、`channels/service.py`）**：
   - `CreateChannel` 新增 `worktree_name: NulFreeText | None = None`（JSON 别名 `worktreeName`）。
   - `ChannelService.create` 校验：非 worktree 传入非空 `worktree_name` 抛出 `worktree_name_requires_worktree`；`use_worktree=True` 且显式传入时校验格式并严格检查路径/分支可用性（冲突即报 `worktree_path_exists` / `worktree_branch_exists`）；未传时按 `candidate_worktree_slugs` 依次避开已占用路径和 Git 路径/分支冲突。
   - 保留 `ChannelService.__init__(..., root: Path)` 签名向后兼容（不再把新 worktree 建在 `root` 下，也不影响已落库历史频道的 `worktree_path`）。
3. **Client / MCP / CLI**：
   - `ConfluaClient.channel_create` 增加 `worktree_name: str | None = None`，非空时在请求体附带 `"worktreeName"`；MCP `channel_create` 自动同步暴露该参数。
   - `conflua channel create` 增加 `--worktree-name`。
   - 新增 `src/conflua/interfaces/cmds/worktree.py` 并在 `cli.py` 注册 `worktree` 命令组（归入本机命令，不校验服务端 URL）：`conflua worktree create <slug> [--repo PATH] [--branch NAME]`，通过 `GitWorktrees` 解析仓库根并按 `sibling_worktree_path` 创建并校验同级 worktree，支持文本与 `-o json` 输出。
4. **Web 创建弹窗与 i18n（`web/src/`）**：
   - 新增 `web/src/domains/channel/worktreeName.ts` 提供 `validateWorktreeName`、`deriveWorktreeSlug` 与 `previewSiblingWorktreePath` 纯函数。
   - `channelApi.ts`、`useChannelCreation.ts` 支持可选 `worktreeName`（仅 `useWorktree && trimmed` 时发送，并参与草稿/unknown 态恢复）。
   - `RoomPage.vue` 将当前房间 `workspacePath` 传入 `ChannelCreateDialog.vue`；勾选 Worktree 时展示短名输入框（不加 `*`、不加“可选/optional”冗余文案）、字段级错误反馈及目标同级路径预览。
   - 同步 `web/src/i18n/zh-CN.ts` 与 `en.ts`。
5. **Skill 与插件同步**：
   - 在 `plugins/conflua/skills/conflua/SKILL.md`、`lead/SKILL.md`、`lead/references/dispatch-and-acceptance.md` 补充同级目录规则、`worktree_name` 与 `conflua worktree create` 说明，执行 `scripts/refresh_plugin.py` 刷新本机插件。

## Implementation steps / 实施步骤

1. 新增 `src/conflua/domain/rooms/worktrees.py` 并更新 `dto/channels.py`、`channels/service.py`、`client.py`、`cmds/channel.py`、`cmds/worktree.py`、`cli.py`。
2. 更新 `web/src/services/channelApi.ts`、`domains/channel/worktreeName.ts`、`useChannelCreation.ts`、`ChannelCreateDialog.vue`、`RoomPage.vue` 与 `i18n/zh-CN.ts`、`en.ts`。
3. 更新 `plugins/conflua/skills/` 文档并运行 `scripts/refresh_plugin.py`。
4. 更新并补充后端/前端单元测试，运行 `make check`、`make test` 与 `git diff --check`，写入验证文档。

## Tasks and coordination / 子任务与协调

- 主责：高级开发（`0SEAH776803K0`），频道任务 `T2`（频道 `0SEAGZ6R8008V`）。

## Checks and review / 检查与审查记录

2026-12-05，高级开发（`0SEAH776803K0`）在工作区 `D:\SourceCodes\mywork\conflua` 完成全部前后端、CLI、MCP、Web 与 Skill 实施及验收，详见[验证记录](../verification/20261205-sibling-worktree-layout.md)。

- 门禁检查：后端 `mypy`（341 + 8 文件）、`ruff check/format`（763 文件）、`pytest`（797 passed），前端 `vue-tsc`、`eslint`、`prettier`、`vitest`（60 files / 498 passed），`scripts/refresh_plugin.py` 与 `git diff --check` 全部通过。
- 未执行 Git 提交，等待用户确认提交范围。
