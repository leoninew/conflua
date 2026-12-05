# Verification / 验证：同级目录 Worktree 布局、可选短名与 CLI 辅助命令

最后修改时间: 2026-12-05 11:24:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 消息 `seq:32` 授权一次闭环实施，经 `T3` 独立审查（`seq:38`）后已完成核心业务逻辑与测试准入修复并复验通过。

## Scope and integration / 范围与集成

- 与 [意图](../intent/20261205-sibling-worktree-layout.md) 及 [计划](../plan/20261205-sibling-worktree-layout.md) 完全对齐。
- 实际变更清单（含 `T3` 审查后吸收的核心修正）：
  - **领域与后端**：
    - `src/conflua/domain/rooms/worktrees.py`：提供 `normalize_worktree_name`（含保留设备名专项提示）、`normalize_worktree_branch_name`、`derive_worktree_slug`、`candidate_worktree_slugs`、`sibling_worktree_path`、`worktree_branch_name`。
    - `src/conflua/infrastructure/git/worktrees.py`：`verify` 改为核对完整 `refs/heads/<branch>`，避免同名 tag 消歧误报。
    - `src/conflua/application/dto/channels.py`、`src/conflua/application/channels/service.py`：`CreateChannel` 支持可选 `worktree_name`（`worktreeName`）；`ChannelService.create` 落盘同级 `<parent>/<repo>-<slug>` 与分支 `conflua/<slug>`，自动短名在 `create` 竞争时复核冲突并递进下一候选，`worktree_operation_uncertain` / `worktree_identity_mismatch` 附带目标目录与分支提示且不静默重试。
  - **Client / MCP / CLI**：
    - `src/conflua/interfaces/client.py`、`src/conflua/interfaces/cmds/channel.py`：`channel_create` 与 `conflua channel create` 透传可选 `worktree_name` / `--worktree-name`。
    - `src/conflua/interfaces/worktree_local.py`、`src/conflua/interfaces/cmds/worktree.py`、`src/conflua/interfaces/cli.py`：新增离线本机命令 `conflua worktree create <name> [--repo PATH] [--branch NAME]`，通过 `--git-common-dir` 解析主仓库根以保证从已有 linked worktree 执行时仍落在主仓同级 `<parent>/<repo>-<slug>`（起始提交为当前 checkout 的 `HEAD`）。
  - **Web UI 与 i18n**：
    - `web/src/domains/channel/worktreeName.ts`、`useChannelCreation.ts`、`ChannelCreateDialog.vue`、`web/src/services/channelApi.ts`、`web/src/domains/room/RoomPage.vue`、`web/src/i18n/zh-CN.ts`、`en.ts`：勾选 Worktree 展示短名输入框、字段级校验（含保留名提示）与同级目录预览（自动模式显示“预计目录”，识别 UNC 共享根）；`worktree_operation_uncertain` / `worktree_identity_mismatch` 保留在 `unknown` 态以防重提建出重复 worktree。
  - **Skill 与插件同步**：
    - `plugins/conflua/skills/conflua/SKILL.md`、`lead/SKILL.md`、`lead/references/dispatch-and-acceptance.md` 按实际 `workingPath` 是否一致划分新建频道/Worktree 走法，补全分组删除双端默认行为提示，并已刷新 4 个客户端已安装插件。
  - **单元测试（遵循 `tests/README.md`）**：
    - 后端：`tests/unit/domain/test_worktrees.py`、`tests/unit/application/test_channel_service.py`、`tests/unit/interfaces/test_worktree_local.py`（纯函数与局部替身，无 CLI/MCP 入口驱动）。
    - 前端：`web/tests/domains/channel/worktreeName.test.ts`、`web/tests/domains/channel/useChannelCreation.test.ts`。

## Acceptance results / 验收结果

| 验收 ID | 结果 | 证据或未满足原因 |
| --- | --- | --- |
| A01 | 通过 | `test_worktrees.py` 与 `test_channel_service.py`（14 项）覆盖显式短名、ASCII 推导、纯中文退化、同级路径、分支校验、冲突拒绝与并发避撞。 |
| A02 | 通过 | `test_worktree_local.py` 覆盖主仓/linked worktree 同级创建与 `ConfluaClient.channel_create(..., worktree_name=...)` 请求体；手工冒烟确认 `conflua worktree create --help` 与 MCP `channel_create` 参数定义。 |
| A03 | 通过 | `worktreeName.test.ts`、`useChannelCreation.test.ts`（含 `worktree_operation_uncertain` 保持 `unknown` 态）、`i18n.test.ts` 与前端检查全量通过。 |
| A04 | 通过 | Skill 更新完成，`scripts/refresh_plugin.py` 已刷新 `claude`、`codex`、`grok`、`agy` 四个客户端。 |
| A05 | 通过 | 见下方全量检查结果（后端 798 项 + 前端 499 项全过）。 |

## Check results / 检查结果

| 命令或检查 | 实际结果或未运行原因 |
| --- | --- |
| `uv run --locked --no-sync mypy src tests` | 通过（343 个源文件，0 issues） |
| `uv run --locked --no-sync mypy migrations` | 通过（8 个源文件，0 issues） |
| `uv run --locked --no-sync ruff check .` | 通过（All checks passed） |
| `uv run --locked --no-sync ruff format --check .` | 通过（766 files already formatted） |
| `uv run --locked --no-sync pytest` | 通过（798 passed in 5.69s） |
| `web`: `pnpm run typecheck` (`vue-tsc --build`) | 通过 |
| `web`: `pnpm run lint` (`eslint .`) | 通过 |
| `web`: `pnpm run format` (`prettier --check .`) | 通过 |
| `web`: `pnpm run test` (`vitest run`) | 通过（60 test files, 499 passed） |
| `uv run --no-project python scripts/refresh_plugin.py` | 通过（4 个客户端均刷新） |
| `git diff --cached --check` | 通过 |
| 真实浏览器 / 真实 Git 创建运行态验收 | 未执行（遵循只读验证边界） |

## Risks and conclusion / 风险与结论

- 符合预期，可交付。
- **使用提示**：后端与前端改动需重启/重新构建运行中的 Conflua 服务后生效；全局 `conflua` CLI 需执行一次 `make install` 刷新安装。
- 建议提交信息：`feat(worktree): use sibling directory layout and add worktree CLI`
