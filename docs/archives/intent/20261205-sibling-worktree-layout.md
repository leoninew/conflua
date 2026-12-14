# Intent / 意图：同级目录 Worktree 布局、可选短名与 CLI 辅助命令

最后修改时间: 2026-12-05 11:02:00

## Review status / 审查状态

Accepted。用户在频道 `0SEAGZ6R8008V` 消息 `seq:28`、`seq:30` 与 `seq:32` 确认规则并授权一次闭环实施。

## Background and goals / 背景与目标

- 当前 Conflua 在新建 worktree 频道时固定将目录落盘在用户数据目录 `~/.conflua/data/worktrees/<room_id>/<channel_id>`、分支名为 `conflua/<room_id>/<channel_id>`，存在用户目录磁盘空间不确定（Windows 下常跨盘占 C 盘）、路径过深、频道/房间 ID 不易读以及不利于代码集中管理的问题；同时不同 Agent 在手工建 worktree 时习惯不一（有的放用户目录、有的放同级目录）。
- 本次变更将新建 worktree 统一约束到主仓库同级目录 `<parent>/<repo>-<slug>` 与分支 `conflua/<slug>`，避免深层目录和 ID 暴露，支持调用方/用户传入可选英文短名 `worktree_name`，并在 CLI 中提供一致的本机 `conflua worktree create` 辅助命令（不强制所有操作必须走该命令），同时同步 Web 弹窗与 Skill 规范。

## Scope / 范围

- **领域规则与后端服务**：
  - 新增纯领域规则 `src/conflua/domain/rooms/worktrees.py`：校验与规范化可选英文短名（ASCII 小写字母/数字/`-`/`_`，首尾字母或数字，最长 48 字符，拒绝 Windows 保留名与路径穿越）、未传时从频道名推导短名或退化为短日期序号 `wt-<MMDD>-1`、生成同级路径 `<parent>/<repo>-<slug>` 与分支 `conflua/<slug>`、自动避撞递增序号。
  - 更新 `CreateChannel` 与 `ChannelService.create`：支持可选 `worktree_name`（JSON `worktreeName`），`use_worktree=True` 时在同级目录建 worktree；显式传参遇目录/分支冲突直接拒绝，省略传参自动避撞；主仓在盘符根目录无父目录时拒绝并报错 `worktree_parent_required`；已有历史频道的 `worktree_path` 与 `branch` 保持兼容不变。
- **Client / MCP / CLI**：
  - `ConfluaClient.channel_create`、MCP `channel_create` 与 `conflua channel create --worktree` 新增可选 `worktree_name` / `--worktree-name`。
  - 新增本机 CLI 命令 `conflua worktree create <slug> [--repo PATH] [--branch NAME]`（不连 Conflua 服务），按同一同级目录规则调用 `GitWorktrees` 创建并校验 worktree。
- **Web 界面与国际化**：
  - `ChannelCreateDialog.vue`、`useChannelCreation.ts`、`channelApi.ts` 在勾选创建 Worktree 时提供可选英文短名输入框、字段级本地校验与目标同级路径实时预览；同步 `zh-CN` / `en` 文案与错误码映射。
- **Skill 同步**：
  - 更新 `plugins/conflua/skills/conflua/SKILL.md`、`lead/SKILL.md`、`lead/references/dispatch-and-acceptance.md`，明确同级目录 `<parent>/<repo>-<slug>`、`worktree_name` 传参建议及 `conflua worktree create` 辅助命令，并刷新本机已安装插件。
- **不在本轮范围**：不迁移既有历史 worktree 频道的磁盘目录或数据库记录；不修改数据库表结构。

## Acceptance criteria / 验收标准

- A01：`ChannelService.create(..., use_worktree=True)` 在主仓同级目录创建 `<parent>/<repo>-<slug>`，分支名为 `conflua/<slug>`；显式传 `worktree_name` 时精确采用该短名并在冲突时报错；未传时从频道名提取 ASCII 或退化为 `wt-<MMDD>-1` 并自动避撞；主仓无父目录或非法短名/非 worktree 传短名时返回明确错误码。
- A02：`ConfluaClient.channel_create`、MCP `channel_create` 与 CLI `conflua channel create --worktree --worktree-name` 贯通透传 `worktreeName`；`conflua worktree create <slug> [--repo PATH] [--branch NAME]` 离线可用并按同一同级规则调用 `GitWorktrees`。
- A03：Web 创建频道弹窗勾选 Worktree 后展示短名输入框（无多余“可选”文案）、实时预览同级路径，并遵循字段级校验与错误清理；未勾选时提交不携带 `worktreeName`。
- A04：`conflua` / `lead` Skill 写清同级目录规则与 `worktree_name` / `conflua worktree create` 用法，且本机插件已同步刷新。
- A05：`make check`（Python `mypy`/`ruff` + Web `typecheck`/`lint`/`format`）与 `make test`（后端 `pytest` + 前端 `vitest`）全量通过。

## Workload and decomposition / 工作量与拆分

- 涉及领域纯函数、频道服务、CLI/MCP、Web 创建弹窗与 Skill 文档，变更边界清晰且高度内聚，采用单一计划闭环实施与验证。

## Questions and decisions / 未决问题与决定

- **2026-12-05（频道 `0SEAGZ6R8008V` `seq:28`–`seq:32`）**：用户确认约束在同级目录 `<parent>/<repo>-<slug>`、分支 `conflua/<slug>`、支持可选英文短名、一次做完后端/CLI/MCP/Web/Skill 并提供独立的 `conflua worktree create` 命令（不做强制要求）。

## Risks and review / 风险与审查记录

- **测试约束**：遵循 [tests/README.md](../../tests/README.md)，后端新增用例使用局部替身，不启动真实 Git 子进程或 `TestClient`；前端遵循 [frontend-form-validation](../../) 表单校验规范并补充 `vitest` 单元测试。
